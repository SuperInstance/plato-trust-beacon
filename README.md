# plato-trust-beacon

Trust as signed events: emitters publish observations about a target
("success", "failure", …) with a strength in $\[-1, 1]$, events decay
geometrically when told to, and a target's consensus is the mean of its
surviving event strengths, rescaled to $\[0,1]$.

```toml
[dependencies]
plato-trust-beacon = "0.2.0"
```

## Quick start

```rust
use plato_trust_beacon::TrustBeacon;

let mut beacon = TrustBeacon::new();

// who reports, about whom, what kind, how strong: -1.0 (bad) to 1.0 (good)
beacon.emit("ann", "relay-7", "success", 0.8);
beacon.emit("bob", "relay-7", "success", 0.6);
assert_eq!(beacon.known_consensus("relay-7"), None); // fewer than 3 reports

beacon.emit("cy", "relay-7", "failure", -0.5);
let score = beacon.known_consensus("relay-7").unwrap(); // 0.0 to 1.0, 0.5 is neutral
assert!((score - 0.65).abs() < 1e-6); // the mean, 0.3, moved onto that scale

// Who said what is still there.
assert_eq!(beacon.observe("relay-7")[2].emitter, "cy");
```

To need a different number of reports, start with
`TrustBeacon::new().with_consensus_threshold(2)`. `event_count(target)` gives how many
reports there are, as a `usize`.

Use `known_consensus`, not `compute_consensus`, when "not enough reports" must not look
like a neutral score. `cargo run --example three_reporters` adds decay and a shared log.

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

## Corrections in the 0.2 line

The 0.2.0 line changes eight behaviours; each is pinned by a test in
`tests/repair.rs`:

1. **A score that is set is the score you get.** `set(agent, score)`
   replaces every report about the agent, from any emitter, so its
   consensus is `score`. Before, it emitted one event whose strength
   was the signed distance to the target, which moved consensus
   *toward* the score without reaching it — so `set` never set
   anything. The 0.1.1 documentation described that approximation, and
   it is withdrawn.
2. **Revocation lowers trust.** `revoke(agent)` is
   `set(agent, 0.0)`, so the agent's score goes to 0. Before, it
   emitted a "corruption" event that later positive events could
   outweigh.
3. **Low evidence lowers trust.** `update(agent, evidence, weight)`
   scales the strength by the signed distance of the evidence,
   `(2·evidence − 1)·weight`. Before, the evidence was ignored and
   only the weight counted, so a full failure (evidence 0.0) with a
   heavy weight *raised* trust.
4. **Too few reports means "not known".** `is_trusted` is false and
   `level_of` is `Unknown` when there are fewer reports than the
   threshold, instead of reading the neutral 0.5 as a real score. The
   new `known_consensus(target) -> Option<f32>` returns `None` in the
   same case, so "no consensus" and "a genuinely balanced record" can
   be told apart.
5. **Bad input is refused, not absorbed.** `emit` returns `false` and
   stores nothing when the strength is not finite; `set` and `update`
   return `false` when the score, evidence or weight is outside
   `0.0..=1.0`; a NaN strength in `TrustEvent::new` becomes 0.0 and
   the event is marked decayed; a NaN decay factor changes no strength;
   a decay factor above 1 is clamped to 1, so it can no longer amplify
   events; and the consensus threshold is at least 1.
6. **A score keeps its own level.** Scores are kept in `f32`, so a
   score this close below a level boundary (1e-7) counts as on it.
7. **`propagate_from` does not count the same event twice.** Only the
   events that are not already here (same emitter, target, type and
   time) are copied.
8. **`set`, `update`, `revoke` and `restore` report whether
   anything was stored.**

## Theory

**Events.** `TrustEvent { event_type, emitter, target, strength,
timestamp, generation, decayed }`. Constructors fix strengths:
`success` +0.8, `failure` −0.9, `timeout` −0.5, `corruption` −0.95,
`resurrect` +0.6. `TrustEvent::new` clamps strength to $\[-1,1]$ and
stamps `timestamp` from the system clock in nanoseconds (truncated to
`u64`). A NaN strength is stored as 0.0 and the event is marked
`decayed`, so it is kept out of every score. Fields are public, so a
hand-built event can carry strength outside $\[-1,1]$; consensus then
leaves $\[0,1]$ accordingly.

**Beacon.** `TrustBeacon` holds at most 10 000 events; `emit` returns
`false` at capacity (no eviction of old events — decay or prune to make
room) and also for a non-finite strength. Defaults: decay factor 0.9,
consensus threshold 3 observations; `with_decay_factor` clamps to
$\[0,1]$ (a NaN factor keeps the current one) and
`with_consensus_threshold` is at least 1.

**Consensus.** For target $t$ with surviving (non-decayed) strengths
$s_1,\dots,s_k$: if $k <$ threshold, `known_consensus` returns
`None` and `compute_consensus` returns exactly 0.5 ("no consensus"
reads as neutral — use `known_consensus` to tell it apart from a
genuinely balanced record). Otherwise

$$\text{consensus} = \frac{\bar s + 1}{2}, \qquad \bar s = \frac1k\sum s_i,$$

an unweighted mean: emitter identity, event age within the surviving
set, and event type beyond its strength play no role. The mean is
accumulated in `f64` and narrowed to `f32`.

**Decay.** `decay_all()` multiplies every strength by the decay factor,
increments generations (saturating), and removes events with $|s| <
0.05$, returning how many were removed. A +0.8 success at factor 0.9
survives $\lceil\ln(0.05/0.8)/\ln 0.9\rceil = 27$ decay rounds. Decay
is manual: nothing fades with wall-clock time unless the caller calls
it.

**The flux-trust adapter.** `FluxTrustAdapter` translates score-table
operations into events. `set(agent, score)` is exact: it replaces every
report about the agent so that its consensus is `score` (it needs
`consensus_threshold` events to reach the threshold, and reports
`false` when there is no room). `update(agent, evidence, weight)`
emits one event of strength $(2·e − 1)·w$: evidence 1.0 is a full
success, 0.0 a full failure, 0.5 neutral, and the weight scales it.
`revoke` is `set(agent, 0.0)` and `restore` is `set(agent, score)`.
All four report whether anything was stored. Earlier documentation
called these operations "equivalent to flux-trust's"; that claim is
withdrawn — they are a translation into an event log, not the same score
table.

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

// Bad input is refused, not absorbed.
assert!(!beacon.emit("observer-a", "ship-1", "success", f32::NAN));
```

## API guide

| Item | Signature | Failure mode |
|---|---|---|
| `TrustEvent::new/success/failure/timeout/corruption/resurrect` | constructors | strength clamped in `new`; a NaN strength becomes 0.0 and the event is marked decayed |
| `TrustEvent::decay(factor)`, `magnitude()`, `is_negative()` | per-event | the factor is clamped to 0..=1 and a NaN factor changes no strength; `decayed` set below $\|s\|<0.05$ |
| `TrustBeacon::new/with_decay_factor/with_consensus_threshold` | builder | the factor is clamped to 0..=1, the threshold is at least 1 |
| `emit(emitter, target, event_type, strength) -> bool` | append event | `false` at the 10 000-event capacity or for a non-finite strength |
| `observe(target) -> Vec<&TrustEvent>`, `event_count(target)` | queries, O(n) | decayed events excluded from `observe`, included in count until pruned |
| `compute_consensus(target) -> f32` | mean rescaled | 0.5 below the threshold |
| `known_consensus(target) -> Option<f32>` | mean rescaled | `None` below the threshold |
| `decay_all() -> usize`, `prune_target(target) -> usize` | maintenance | returns removed count |
| `emit_batch(Vec<TrustEvent>) -> usize`, `propagate_from(&other) -> usize` | bulk copy | stops at capacity; events with a non-finite strength are skipped; `propagate_from` skips events already held |
| `known_targets() -> HashSet<String>`, `stats() -> BeaconStats` | readings | — |
| `BeaconLayer` trait (`emit_event/observe_events/consensus`) | implemented for `TrustBeacon` | emitter recorded as `"fleet"` |
| `FluxTrustAdapter::wrap(&mut beacon, identity)` + `set/update/get/level_of/is_trusted/revoke/restore/decay_all` | score-style facade | `set`/`update`/`revoke`/`restore` return `false` when nothing was stored |
| `FluxTrustLevel::from_score(score)`, `name()` | Unknown <0.2, Suspicious <0.4, Neutral <0.6, Trusted <0.8, else Verified | a NaN score is Unknown |

## Honest limitations

- Unweighted mean over events: volume beats credibility. Weighting by
  emitter trust is the caller's design problem.
- Capacity is a hard stop, not a ring buffer: a beacon that is never
  decayed or pruned silently refuses new events (`emit` returns
  `false`; ignoring the return value loses data silently).
- `propagate_from` copies only the events it does not already hold,
  but two genuinely distinct events with the same emitter, target, type
  and timestamp are treated as one.
- Timestamps are recorded but never used for decay or ordering.
- `f32` strengths; consensus of many events accumulates rounding. A
  score this close below a level boundary (1e-7) counts as on it.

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

- **Deduplicate `propagate_from` by (emitter, target, timestamp).**
  Done in 0.2.0 — the event type is part of the key as well.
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
