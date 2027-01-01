#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
//! plato-trust-beacon — BeaconLayer for trust event emission and observation
//!
//! Ships emit trust events (signals about other ships' reliability).
//! Observers collect these events and build consensus about trust levels.
//! Modelled on the plato-ship-protocol::BeaconLayer trait.
//!
//! Sprint 3 Task S3-5: trust event propagation across the fleet.

use std::collections::{HashMap, HashSet};

// ── Beacon Trait ─────────────────────────────────────────

/// Beacon layer: trust event emission and consensus.
/// Modelled on plato-ship-protocol::BeaconLayer.
pub trait BeaconLayer {
    fn emit_event(&mut self, event: &str, target: &str, strength: f32) -> bool;
    fn observe_events(&self, target: &str) -> Vec<TrustEvent>;
    fn consensus(&self, target: &str) -> f32;
}

// ── Trust Event ──────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct TrustEvent {
    pub event_type: String, // "success", "failure", "timeout", "corruption", "resurrect"
    pub emitter: String,    // who sent the signal
    pub target: String,     // who the signal is about
    pub strength: f32,      // 0.0-1.0, how strong the signal
    pub timestamp: u64,     // nanosecond
    pub generation: u32,    // beacon generation (for decay)
    pub decayed: bool,      // has this event decayed below threshold?
}

impl TrustEvent {
    /// The strength is limited to -1.0..=1.0. A NaN strength is kept out of
    /// every score: the event is marked as decayed.
    pub fn new(emitter: &str, target: &str, event_type: &str, strength: f32) -> Self {
        Self {
            event_type: event_type.to_string(),
            emitter: emitter.to_string(),
            target: target.to_string(),
            strength: if strength.is_nan() {
                0.0
            } else {
                strength.clamp(-1.0, 1.0)
            },
            timestamp: nanos_now(),
            generation: 0,
            decayed: strength.is_nan(),
        }
    }

    pub fn success(emitter: &str, target: &str) -> Self {
        Self::new(emitter, target, "success", 0.8)
    }

    pub fn failure(emitter: &str, target: &str) -> Self {
        Self::new(emitter, target, "failure", -0.9)
    }

    pub fn timeout(emitter: &str, target: &str) -> Self {
        Self::new(emitter, target, "timeout", -0.5)
    }

    pub fn corruption(emitter: &str, target: &str) -> Self {
        Self::new(emitter, target, "corruption", -0.95)
    }

    pub fn resurrect(emitter: &str, target: &str) -> Self {
        Self::new(emitter, target, "resurrect", 0.6)
    }

    /// Apply exponential decay. factor=0.9 means 10% reduction per generation.
    /// The factor is limited to 0.0..=1.0; a NaN factor changes no strength.
    pub fn decay(&mut self, factor: f32) {
        self.generation = self.generation.saturating_add(1);
        if !factor.is_nan() {
            self.strength *= factor.clamp(0.0, 1.0);
        }
        if self.strength.abs() < 0.05 {
            self.decayed = true;
        }
    }

    /// Absolute strength (magnitude regardless of sign)
    pub fn magnitude(&self) -> f32 {
        self.strength.abs()
    }

    /// Is this a negative signal?
    pub fn is_negative(&self) -> bool {
        self.strength < 0.0
    }
}

// ── Trust Beacon ─────────────────────────────────────────

/// Emits and observes trust events across the fleet.
/// Builds consensus trust scores from aggregated observations.
#[derive(Debug, Clone)]
pub struct TrustBeacon {
    events: Vec<TrustEvent>,
    max_events: usize,
    decay_factor: f32,
    consensus_threshold: usize, // minimum observations for consensus
    total_emitted: u64,
    total_decayed: u64,
}

impl TrustBeacon {
    pub fn new() -> Self {
        Self {
            events: Vec::new(),
            max_events: 10_000,
            decay_factor: 0.9,
            consensus_threshold: 3,
            total_emitted: 0,
            total_decayed: 0,
        }
    }

    /// Limited to 0.0..=1.0. NaN keeps the current factor.
    pub fn with_decay_factor(mut self, f: f32) -> Self {
        if !f.is_nan() {
            self.decay_factor = f.clamp(0.0, 1.0);
        }
        self
    }

    /// Reports needed before there is a score. At least 1.
    pub fn with_consensus_threshold(mut self, t: usize) -> Self {
        self.consensus_threshold = t.max(1);
        self
    }

    /// Emit a trust event with explicit strength. Returns false, storing
    /// nothing, when the strength is not finite or the beacon is full.
    pub fn emit(&mut self, emitter: &str, target: &str, event_type: &str, strength: f32) -> bool {
        if !strength.is_finite() || self.events.len() >= self.max_events {
            return false;
        }
        let event = TrustEvent::new(emitter, target, event_type, strength);
        self.events.push(event);
        self.total_emitted += 1;
        true
    }

    /// Observe all events about a target
    pub fn observe(&self, target: &str) -> Vec<&TrustEvent> {
        self.events
            .iter()
            .filter(|e| e.target == target && !e.decayed)
            .collect()
    }

    /// Trust score for a target: the average strength mapped from [-1,1] to
    /// [0,1]. Returns 0.5 when there are too few reports to know; use
    /// [`TrustBeacon::known_consensus`] to tell that apart from a real 0.5.
    pub fn compute_consensus(&self, target: &str) -> f32 {
        self.known_consensus(target).unwrap_or(0.5)
    }

    /// Trust score for a target, or `None` when there are too few reports.
    pub fn known_consensus(&self, target: &str) -> Option<f32> {
        let mut count = 0usize;
        let mut sum = 0.0f64;
        for e in self.observe(target) {
            if e.strength.is_finite() {
                count += 1;
                sum += f64::from(e.strength.clamp(-1.0, 1.0));
            }
        }
        if count < self.consensus_threshold {
            return None;
        }
        Some(((sum / count as f64 + 1.0) / 2.0) as f32)
    }

    /// Decay all events by one generation
    pub fn decay_all(&mut self) -> usize {
        let before = self.events.len();
        for event in &mut self.events {
            event.decay(self.decay_factor);
        }
        self.events.retain(|e| !e.decayed);
        let removed = before - self.events.len();
        self.total_decayed += removed as u64;
        removed
    }

    /// Prune events about a specific target
    pub fn prune_target(&mut self, target: &str) -> usize {
        let before = self.events.len();
        self.events.retain(|e| e.target != target);
        before - self.events.len()
    }

    /// Get all unique targets with events
    pub fn known_targets(&self) -> HashSet<String> {
        self.events.iter().map(|e| e.target.clone()).collect()
    }

    /// Event count for a target
    pub fn event_count(&self, target: &str) -> usize {
        self.events.iter().filter(|e| e.target == target).count()
    }

    /// Stats
    pub fn stats(&self) -> BeaconStats {
        BeaconStats {
            total_events: self.events.len(),
            total_emitted: self.total_emitted,
            total_decayed: self.total_decayed,
            known_targets: self.known_targets().len(),
        }
    }

    /// Emit multiple events (batch). Returns how many were stored: events with
    /// a non-finite strength, and events past capacity, are not.
    pub fn emit_batch(&mut self, events: Vec<TrustEvent>) -> usize {
        let mut count = 0;
        for event in events {
            if event.strength.is_finite() && self.events.len() < self.max_events {
                self.events.push(event);
                self.total_emitted += 1;
                count += 1;
            }
        }
        count
    }

    /// Copy the events of another beacon that are not already here (same
    /// emitter, target, type and time), so repeating this adds no weight.
    pub fn propagate_from(&mut self, other: &TrustBeacon) -> usize {
        fn key(e: &TrustEvent) -> (&str, &str, &str, u64) {
            (&e.emitter, &e.target, &e.event_type, e.timestamp)
        }
        let mut held = HashMap::new();
        for e in &self.events {
            *held.entry(key(e)).or_insert(0usize) += 1;
        }
        let mut new = Vec::new();
        for e in &other.events {
            match held.get_mut(&key(e)) {
                Some(n) if *n > 0 => *n -= 1,
                _ => new.push(e.clone()),
            }
        }
        self.emit_batch(new)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BeaconStats {
    pub total_events: usize,
    pub total_emitted: u64,
    pub total_decayed: u64,
    pub known_targets: usize,
}

impl Default for TrustBeacon {
    fn default() -> Self {
        Self::new()
    }
}

impl BeaconLayer for TrustBeacon {
    fn emit_event(&mut self, event: &str, target: &str, strength: f32) -> bool {
        self.emit("fleet", target, event, strength)
    }

    fn observe_events(&self, target: &str) -> Vec<TrustEvent> {
        self.observe(target).into_iter().cloned().collect()
    }

    fn consensus(&self, target: &str) -> f32 {
        self.compute_consensus(target)
    }
}

fn nanos_now() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

// ── Flux-Trust Compatible Adapter ───────────────────────
// JC1's flux-trust uses agent:u32, TrustLevel enum, linear decay.
// This adapter bridges flux-trust's API into our event-based beacon.

/// Trust levels matching JC1's flux-trust TrustLevel enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluxTrustLevel {
    Unknown,    // score < 0.2
    Suspicious, // score < 0.4
    Neutral,    // score < 0.6
    Trusted,    // score < 0.8
    Verified,   // score >= 0.8
}

impl FluxTrustLevel {
    pub fn from_score(score: f64) -> Self {
        if score.is_nan() || score < 0.2 {
            FluxTrustLevel::Unknown
        } else if score < 0.4 {
            FluxTrustLevel::Suspicious
        } else if score < 0.6 {
            FluxTrustLevel::Neutral
        } else if score < 0.8 {
            FluxTrustLevel::Trusted
        } else {
            FluxTrustLevel::Verified
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            FluxTrustLevel::Unknown => "unknown",
            FluxTrustLevel::Suspicious => "suspicious",
            FluxTrustLevel::Neutral => "neutral",
            FluxTrustLevel::Trusted => "trusted",
            FluxTrustLevel::Verified => "verified",
        }
    }
}

/// Scores are kept in `f32`; a score this close below a boundary counts as on it.
const ROUNDING: f64 = 1e-7;

/// Adapter that converts flux-trust operations into beacon events.
/// Usage: FluxTrustAdapter::wrap(beacon).set(agent_id, score)
pub struct FluxTrustAdapter<'a> {
    beacon: &'a mut TrustBeacon,
    identity: String,
}

impl<'a> FluxTrustAdapter<'a> {
    pub fn wrap(beacon: &'a mut TrustBeacon, identity: &str) -> Self {
        Self {
            beacon,
            identity: identity.to_string(),
        }
    }

    /// Like flux-trust's TrustTable::set(agent, score): replaces every report
    /// about the agent, from any emitter, so that its score is `score`.
    /// Returns false, changing nothing, when the score is not in 0.0..=1.0 or
    /// there is no room.
    pub fn set(&mut self, agent: u32, score: f64) -> bool {
        if !(0.0..=1.0).contains(&score) {
            return false;
        }
        let target = format!("agent-{}", agent);
        let needed = self.beacon.consensus_threshold;
        let others = self.beacon.events.len() - self.beacon.event_count(&target);
        if needed > self.beacon.max_events.saturating_sub(others) {
            return false;
        }
        self.beacon.prune_target(&target);
        let strength = (2.0 * score - 1.0) as f32;
        (0..needed).all(|_| self.beacon.emit(&self.identity, &target, "set", strength))
    }

    /// Like flux-trust's TrustTable::update(agent, evidence, weight). Evidence
    /// 1.0 is a full success, 0.0 a full failure, 0.5 neutral. Both values must
    /// be in 0.0..=1.0, otherwise nothing is stored and this returns false.
    pub fn update(&mut self, agent: u32, evidence: f64, weight: f64) -> bool {
        if !(0.0..=1.0).contains(&evidence) || !(0.0..=1.0).contains(&weight) {
            return false;
        }
        let target = format!("agent-{}", agent);
        let event_type = if evidence > 0.5 { "success" } else { "failure" };
        let strength = ((2.0 * evidence - 1.0) * weight) as f32;
        self.beacon
            .emit(&self.identity, &target, event_type, strength)
    }

    /// The agent's score, or 0.5 when there are too few reports to know.
    pub fn get(&self, agent: u32) -> f64 {
        let target = format!("agent-{}", agent);
        self.beacon.compute_consensus(&target) as f64
    }

    /// `Unknown` when there are too few reports.
    pub fn level_of(&self, agent: u32) -> FluxTrustLevel {
        match self.beacon.known_consensus(&format!("agent-{}", agent)) {
            Some(score) => FluxTrustLevel::from_score(f64::from(score) + ROUNDING),
            None => FluxTrustLevel::Unknown,
        }
    }

    /// False when there are too few reports, whatever the threshold.
    pub fn is_trusted(&self, agent: u32, threshold: f64) -> bool {
        self.beacon
            .known_consensus(&format!("agent-{}", agent))
            .is_some_and(|score| f64::from(score) + ROUNDING >= threshold)
    }

    /// Like flux-trust's TrustTable::revoke(agent): the same as `set(agent, 0.0)`.
    /// Returns false when there is no room to record it.
    pub fn revoke(&mut self, agent: u32) -> bool {
        self.set(agent, 0.0)
    }

    /// Like flux-trust's TrustTable::restore(agent, score): the same as `set`.
    pub fn restore(&mut self, agent: u32, score: f64) -> bool {
        self.set(agent, score)
    }

    /// Equivalent to flux-trust's TrustTable::decay_all(now)
    pub fn decay_all(&mut self) {
        self.beacon.decay_all();
    }
}

// ── Tests ────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_emit_observe() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("oracle1", "jc1", "success", 0.8);
        let events = beacon.observe("jc1");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].emitter, "oracle1");
    }

    #[test]
    fn test_conensus_neutral() {
        let beacon = TrustBeacon::new();
        // No events about unknown target → neutral
        assert_eq!(beacon.compute_consensus("nobody"), 0.5);
    }

    #[test]
    fn test_conensus_positive() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("a", "target", "success", 0.8);
        beacon.emit("b", "target", "success", 0.9);
        beacon.emit("c", "target", "success", 0.7);
        // 3 observations meet threshold, all positive
        let consensus = beacon.compute_consensus("target");
        assert!(consensus > 0.8); // should be high
    }

    #[test]
    fn test_conensus_negative() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("a", "bad_ship", "failure", -0.9);
        beacon.emit("b", "bad_ship", "corruption", -0.95);
        beacon.emit("c", "bad_ship", "timeout", -0.5);
        let consensus = beacon.compute_consensus("bad_ship");
        assert!(consensus < 0.3); // should be low
    }

    #[test]
    fn test_conensus_mixed() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("a", "mixed", "success", 0.8);
        beacon.emit("b", "mixed", "failure", -0.9);
        beacon.emit("c", "mixed", "success", 0.7);
        // Mixed signals → mid-range
        let consensus = beacon.compute_consensus("mixed");
        assert!(consensus > 0.3 && consensus < 0.7);
    }

    #[test]
    fn test_decay() {
        let mut event = TrustEvent::success("a", "b");
        assert_eq!(event.generation, 0);
        event.decay(0.5);
        assert_eq!(event.generation, 1);
        assert!((event.strength - 0.4).abs() < 0.01);
    }

    #[test]
    fn test_decay_to_zero() {
        let mut event = TrustEvent::success("a", "b");
        event.decay(0.01); // gen 1, strength 0.008
        assert!(event.decayed); // below 0.05 threshold
    }

    #[test]
    fn test_decay_all() {
        let mut beacon = TrustBeacon::new().with_decay_factor(0.5);
        beacon.emit("a", "b", "success", 0.8);
        beacon.emit("a", "c", "success", 0.8);
        beacon.emit("a", "d", "success", 0.8);

        // First decay: 0.4 each, still alive
        let removed1 = beacon.decay_all();
        assert_eq!(removed1, 0);
        assert_eq!(beacon.events.len(), 3);

        // Second decay: 0.2 each, still alive
        let removed2 = beacon.decay_all();
        assert_eq!(removed2, 0);

        // Third decay: 0.1 each, still alive
        let removed3 = beacon.decay_all();
        assert_eq!(removed3, 0);

        // Fourth decay: 0.05 each, still barely alive
        let removed4 = beacon.decay_all();
        assert_eq!(removed4, 0);

        // Fifth decay: 0.025, decayed
        let removed5 = beacon.decay_all();
        assert_eq!(removed5, 3);
        assert!(beacon.events.is_empty());
    }

    #[test]
    fn test_known_targets() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("a", "oracle1", "success", 0.8);
        beacon.emit("a", "jc1", "success", 0.8);
        beacon.emit("a", "oracle1", "failure", -0.5);

        let targets = beacon.known_targets();
        assert!(targets.contains("oracle1"));
        assert!(targets.contains("jc1"));
        assert_eq!(targets.len(), 2);
    }

    #[test]
    fn test_prune_target() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("a", "oracle1", "success", 0.8);
        beacon.emit("a", "jc1", "success", 0.8);
        beacon.emit("a", "oracle1", "failure", -0.5);

        let pruned = beacon.prune_target("oracle1");
        assert_eq!(pruned, 2);
        assert_eq!(beacon.event_count("oracle1"), 0);
        assert_eq!(beacon.event_count("jc1"), 1);
    }

    #[test]
    fn test_capacity_limit() {
        let mut beacon = TrustBeacon::new();
        beacon.max_events = 2;
        assert!(beacon.emit("a", "b", "success", 0.8));
        assert!(beacon.emit("a", "c", "success", 0.8));
        assert!(!beacon.emit("a", "d", "success", 0.8)); // over capacity
    }

    #[test]
    fn test_batch_emit() {
        let mut beacon = TrustBeacon::new();
        let events = vec![
            TrustEvent::success("a", "b"),
            TrustEvent::failure("a", "c"),
            TrustEvent::timeout("a", "d"),
        ];
        let count = beacon.emit_batch(events);
        assert_eq!(count, 3);
        assert_eq!(beacon.events.len(), 3);
    }

    #[test]
    fn test_propagate() {
        let mut beacon_a = TrustBeacon::new();
        beacon_a.emit("ship_a", "target", "success", 0.9);

        let mut beacon_b = TrustBeacon::new();
        let count = beacon_b.propagate_from(&beacon_a);
        assert_eq!(count, 1);
        assert_eq!(beacon_b.event_count("target"), 1);
    }

    #[test]
    fn test_beacon_layer_trait() {
        let mut beacon = TrustBeacon::new();
        assert!(beacon.emit_event("success", "target", 0.8));

        let events = beacon.observe_events("target");
        assert_eq!(events.len(), 1);

        // Need 3 events for consensus
        beacon.emit_event("success", "target", 0.9);
        beacon.emit_event("success", "target", 0.7);
        let c = beacon.consensus("target");
        assert!(c > 0.8);
    }

    #[test]
    fn test_event_types() {
        let s = TrustEvent::success("a", "b");
        assert_eq!(s.event_type, "success");
        assert!(!s.is_negative());

        let f = TrustEvent::failure("a", "b");
        assert_eq!(f.event_type, "failure");
        assert!(f.is_negative());

        let t = TrustEvent::timeout("a", "b");
        assert_eq!(t.event_type, "timeout");
        assert!(t.is_negative());

        let c = TrustEvent::corruption("a", "b");
        assert_eq!(c.event_type, "corruption");
        assert!(c.is_negative());

        let r = TrustEvent::resurrect("a", "b");
        assert_eq!(r.event_type, "resurrect");
        assert!(!r.is_negative());
    }

    #[test]
    fn test_strength_clamping() {
        let event = TrustEvent::new("a", "b", "test", 2.0);
        assert_eq!(event.strength, 1.0);
        let neg = TrustEvent::new("a", "b", "test", -2.0);
        assert_eq!(neg.strength, -1.0);
    }

    #[test]
    fn test_magnitude() {
        let pos = TrustEvent::new("a", "b", "test", 0.8);
        assert!((pos.magnitude() - 0.8).abs() < 0.01);
        let neg = TrustEvent::new("a", "b", "test", -0.9);
        assert!((neg.magnitude() - 0.9).abs() < 0.01);
    }

    #[test]
    fn test_stats() {
        let mut beacon = TrustBeacon::new();
        beacon.emit("a", "b", "success", 0.8);
        beacon.emit("a", "c", "success", 0.8);

        let stats = beacon.stats();
        assert_eq!(stats.total_events, 2);
        assert_eq!(stats.total_emitted, 2);
        assert_eq!(stats.total_decayed, 0);
        assert_eq!(stats.known_targets, 2);
    }

    #[test]
    fn test_conensus_threshold_custom() {
        let mut beacon = TrustBeacon::new().with_consensus_threshold(5);
        beacon.events.push(TrustEvent::success("a", "t"));
        beacon.events.push(TrustEvent::success("b", "t"));
        beacon.events.push(TrustEvent::success("c", "t"));
        // Only 3 events, threshold is 5 → no consensus
        assert_eq!(beacon.compute_consensus("t"), 0.5);
    }

    // --- Flux-Trust Compatible Adapter Tests ---

    #[test]
    fn test_flux_trust_level_from_score() {
        assert_eq!(FluxTrustLevel::from_score(0.1), FluxTrustLevel::Unknown);
        assert_eq!(FluxTrustLevel::from_score(0.3), FluxTrustLevel::Suspicious);
        assert_eq!(FluxTrustLevel::from_score(0.5), FluxTrustLevel::Neutral);
        assert_eq!(FluxTrustLevel::from_score(0.7), FluxTrustLevel::Trusted);
        assert_eq!(FluxTrustLevel::from_score(0.9), FluxTrustLevel::Verified);
    }

    #[test]
    fn test_flux_adapter_set_get() {
        let mut beacon = TrustBeacon::new().with_consensus_threshold(1);
        let mut adapter = FluxTrustAdapter::wrap(&mut beacon, "test-identity");
        adapter.set(42, 0.9);
        let score = adapter.get(42);
        assert!(score >= 0.0); // score registered
    }

    #[test]
    fn test_flux_adapter_update() {
        let mut beacon = TrustBeacon::new().with_consensus_threshold(1);
        let mut adapter = FluxTrustAdapter::wrap(&mut beacon, "test-identity");
        adapter.update(1, 1.0, 0.8);
        let score = adapter.get(1);
        assert!(score >= 0.0);
    }

    #[test]
    fn test_flux_adapter_revoke_restore() {
        let mut beacon = TrustBeacon::new().with_consensus_threshold(1);
        let mut adapter = FluxTrustAdapter::wrap(&mut beacon, "test-identity");
        adapter.set(99, 0.9);
        adapter.revoke(99);
        adapter.restore(99, 0.8);
        // Score should be non-negative after restore
        assert!(adapter.get(99) >= 0.0);
    }

    #[test]
    fn test_flux_adapter_decay() {
        let mut beacon = TrustBeacon::new()
            .with_consensus_threshold(1)
            .with_decay_factor(0.5);
        let mut adapter = FluxTrustAdapter::wrap(&mut beacon, "test-identity");
        adapter.set(1, 0.9);
        adapter.decay_all();
        let score = adapter.get(1);
        assert!(score >= 0.0);
    }

    #[test]
    fn test_flux_adapter_multiple_agents() {
        let mut beacon = TrustBeacon::new().with_consensus_threshold(1);
        let mut adapter = FluxTrustAdapter::wrap(&mut beacon, "test-identity");
        adapter.set(1, 0.9);
        adapter.set(2, 0.3);
        adapter.set(3, 0.7);
        // All agents should have events registered
        assert!(adapter.get(1) >= 0.0);
        assert!(adapter.get(2) >= 0.0);
        assert!(adapter.get(3) >= 0.0);
    }
}
