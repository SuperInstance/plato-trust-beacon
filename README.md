# plato-trust-beacon

Trust as signed events: emitters publish observations about a target
("success", "failure", …) with a strength in $\[-1, 1]$, events decay
geometrically when told to, and a target's consensus is the mean of its
surviving event strengths, rescaled to $\[0,1]$. This crate previously
shipped with no README at all; this document is the first statement of
its conventions.

```toml
[dependencies]
plato-trust-beacon = "0.1.1"
```

## Why it exists

What does the fleet collectively believe about one member, when beliefs
arrive as discrete signed reports from named emitters and stale reports
should fade? The event log is the answer's raw material: unlike a single
score table, it keeps *who said what* until decay prunes it. The
negative space: no authentication of emitters, no Sybil resistance (one
emitter may report a thousand times and dominate the mean), no
propagation protocol (moving events between beacons is the caller's
transport problem; `propagate_from` only copies), and no uncertainty
model. For a single authoritative score per agent use
[flux-trust](https://github.com/SuperInstance/flux-trust).

## Theory

**Events.** `TrustEvent { event_type, emitter, target, strength,
timestamp, generation, decayed }`. Constructors fix strengths:
`success` +0.8, `failure` −0.9, `timeout` −0.5, `corruption` −0.95,
`resurrect` +0.6. `TrustEvent::new` clamps strength to $\[-1,1]$ and
stamps `timestamp` from the system clock in nanoseconds (truncated to
`u64`). Fields are public, so a hand-built event can carry strength
outside $\[-1,1]$; consensus then leaves $\[0,1]$ accordingly.

**Beacon.** `TrustBeacon` holds at most 10 000 events; `emit` returns
`false` at capacity and drops the event (no eviction of old events —
decay or prune to make room). Defaults: decay factor 0.9, consensus
threshold 3 observations; both adjustable via builder-style
`with_decay_factor` / `with_consensus_threshold` (unvalidated: a decay
factor above 1 *amplifies* events).

**Consensus.** For target $t$ with surviving (non-decayed) strengths
$s_1,\dots,s_k$: if $k < $ threshold, consensus is exactly 0.5
("no consensus" reads as neutral — indistinguishable from a genuinely
balanced record). Otherwise

$$\text{consensus} = \frac{\bar s + 1}{2}, \qquad \bar s = \frac1k\sum s_i,$$

an unweighted mean: emitter identity, event age within the surviving
set, and event type beyond its strength play no role.

**Decay.** `decay_all()` multiplies every strength by the decay factor,
increments generations, and removes events with $|s| < 0.05$, returning
how many were removed. A +0.8 success at factor 0.9 survives
$\lceil\ln(0.05/0.8)/\ln 0.9\rceil = 27$ decay rounds. Decay is manual:
nothing fades with wall-clock time unless the caller calls it.

**The flux-trust adapter is approximate, not equivalent.**
`FluxTrustAdapter` translates score-table operations into events, but a
mean of events cannot reproduce a clamped additive score: `set(agent,
score)` emits one event whose strength is the signed distance to the
target on the strength scale, which moves consensus *toward* the score
without reaching it (and does nothing observable below the consensus
threshold). Earlier documentation called these operations "equivalent
to flux-trust's"; that claim is withdrawn. Sign errors in the adapter
(revoke/update emitting positive strength) are fixed in this release:
revocation now emits −1.0, a failed update emits negative strength.

## Worked example

Three successes (+0.8 each) meet the threshold of 3:
consensus $= (0.8+1)/2 = 0.9$. Two events would read 0.5.

```rust
use plato_trust_beacon::TrustBeacon;

let mut beacon = TrustBeacon::new();
assert_eq!(beacon.compute_consensus("ship-1"), 0.5); // no events: neutral
assert!(beacon.emit("observer-a", "ship-1", "success", 0.8));
assert!(beacon.emit("observer-b", "ship-1", "success", 0.8));
assert_eq!(beacon.compute_consensus("ship-1"), 0.5); // below threshold 3
assert!(beacon.emit("observer-c", "ship-1", "success", 0.8));
assert!((beacon.compute_consensus("ship-1") - 0.9).abs() < 1e-6);
assert!(beacon.emit("observer-a", "ship-1", "failure", -0.9));
let expected = ((0.8 * 3.0 - 0.9) / 4.0 + 1.0) / 2.0; // 0.6875
assert!((beacon.compute_consensus("ship-1") - expected).abs() < 1e-6);
```

## API guide

| Item | Signature | Failure mode |
|---|---|---|
| `TrustEvent::new/success/failure/timeout/corruption/resurrect` | constructors | strength clamped in `new` |
| `TrustEvent::decay(factor)`, `magnitude()`, `is_negative()` | per-event | `decayed` set below $\|s\|<0.05$ |
| `TrustBeacon::new/with_decay_factor/with_consensus_threshold` | builder | parameters unvalidated |
| `emit(emitter, target, event_type, strength) -> bool` | append event | `false` at 10 000-event capacity |
| `observe(target) -> Vec<&TrustEvent>`, `event_count(target)` | queries, O(n) | decayed events excluded from `observe`, included in count until pruned |
| `compute_consensus(target) -> f32` | mean rescaled | 0.5 below threshold |
| `decay_all() -> usize`, `prune_target(target) -> usize` | maintenance | returns removed count |
| `emit_batch(Vec<TrustEvent>) -> usize`, `propagate_from(&other) -> usize` | bulk copy | stops at capacity; duplicates not detected |
| `known_targets() -> HashSet<String>`, `stats() -> BeaconStats` | readings | — |
| `BeaconLayer` trait (`emit_event/observe_events/consensus`) | implemented for `TrustBeacon` | emitter recorded as `"fleet"` |
| `FluxTrustAdapter::wrap(&mut beacon, identity)` + `set/update/get/level_of/is_trusted/revoke/restore/decay_all` | score-style facade | approximate, see Theory |
| `FluxTrustLevel::from_score(score)`, `name()` | Unknown <0.2, Suspicious <0.4, Neutral <0.6, Trusted <0.8, else Verified | — |

## Honest limitations

- Unweighted mean over events: volume beats credibility. Weighting by
  emitter trust is the caller's design problem.
- Capacity is a hard stop, not a ring buffer: a beacon that is never
  decayed or pruned silently refuses new events (`emit` returns
  `false`; ignoring the return value loses data silently).
- `propagate_from` duplicates events on every call; gossip loops will
  multiply-count unless the caller deduplicates.
- Timestamps are recorded but never used for decay or ordering.
- `f32` strengths; consensus of many events accumulates rounding.

## Not this? Look next

- Need one authoritative clamped score with revocation semantics? Use
  [flux-trust](https://github.com/SuperInstance/flux-trust) directly —
  not this crate's adapter.
- Need a posterior over a success rate with credible intervals? Use
  `BetaPosterior` in
  [lau-probability-theory](https://github.com/SuperInstance/lau-probability-theory).
- Need to gate actions, not score actors? Use
  [plato-deadband](https://github.com/SuperInstance/plato-deadband).

## Goes with

Recipe: observers `emit` signed events → periodic `decay_all()` on a
schedule → gate on `compute_consensus(target)` with
`FluxTrustLevel::from_score` for display → export event counts to
[flux-census](https://github.com/SuperInstance/flux-census) for fleet
summaries. Handoff types: `&str` emitter/target, `f32` strength in
$\[-1,1]$, consensus `f32` in $\[0,1]$ for well-formed events.

## Help improve / expand

- Deduplicate `propagate_from` by (emitter, target, timestamp); done
  when propagating twice leaves consensus unchanged in a test.
- Emitter-weighted consensus as a new method with weights supplied by
  the caller; the unweighted mean must keep its current meaning.
- A consensus outside $\[0,1]$ from constructor-built events falsifies
  the Theory section — submit the event list.

## References

- Jøsang, A., Ismail, R. & Boyd, C. (2007). A survey of trust and
  reputation systems for online service provision. *Decision Support
  Systems* 43(2), 618–644.
- Marsh, S. P. (1994). *Formalising Trust as a Computational Concept.*
  PhD thesis, University of Stirling.

MIT. Zero dependencies.
