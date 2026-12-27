use plato_trust_beacon::*;

#[test]
fn revoke_drops_the_score_to_zero() {
    let mut b = TrustBeacon::new();
    let mut a = FluxTrustAdapter::wrap(&mut b, "me");
    for _ in 0..3 {
        a.revoke(1);
    }
    assert!(a.get(1) < 1e-6, "{}", a.get(1));
}

#[test]
fn set_gives_the_score_that_was_set() {
    let mut b = TrustBeacon::new();
    let mut a = FluxTrustAdapter::wrap(&mut b, "me");
    for s in [0.9, 0.2, 0.0, 1.0, 0.55] {
        a.set(7, s);
        assert!((a.get(7) - s).abs() < 1e-6, "set {s}, got {}", a.get(7));
    }
}

#[test]
fn bad_evidence_lowers_trust() {
    let mut b = TrustBeacon::new().with_consensus_threshold(1);
    let mut a = FluxTrustAdapter::wrap(&mut b, "me");
    a.update(1, 0.0, 0.8);
    assert!(a.get(1) < 0.5);
}

#[test]
fn no_reports_is_not_trusted() {
    let mut b = TrustBeacon::new();
    let a = FluxTrustAdapter::wrap(&mut b, "me");
    assert!(!a.is_trusted(1, 0.5));
    assert_eq!(a.level_of(1), FluxTrustLevel::Unknown);
}

#[test]
fn nan_and_zero_threshold_never_make_a_nan_score() {
    let mut b = TrustBeacon::new().with_consensus_threshold(1);
    assert!(!b.emit("a", "t", "x", f32::NAN));
    assert!(!b.consensus("t").is_nan());
    let z = TrustBeacon::new().with_consensus_threshold(0);
    assert!(!z.compute_consensus("t").is_nan());
}

#[test]
fn decay_factor_cannot_amplify() {
    let mut b = TrustBeacon::new()
        .with_consensus_threshold(1)
        .with_decay_factor(3.0);
    b.emit("a", "t", "x", 0.5);
    b.decay_all();
    assert!(b.compute_consensus("t") <= 0.75);
}

#[test]
fn propagating_twice_does_not_count_twice() {
    let mut a = TrustBeacon::new();
    a.emit("a", "t", "success", 0.9);
    let mut b = TrustBeacon::new();
    b.propagate_from(&a);
    b.propagate_from(&a);
    b.propagate_from(&a);
    assert_eq!(b.event_count("t"), 1);
}

/// Rounding to f32 must not put a score that was set just below its level.
#[test]
fn a_set_score_keeps_its_level_and_meets_itself() {
    for hundredths in 0..=100 {
        let score = f64::from(hundredths) / 100.0;
        let mut beacon = TrustBeacon::new();
        let mut trust = FluxTrustAdapter::wrap(&mut beacon, "me");
        assert!(trust.set(1, score));
        assert!(trust.is_trusted(1, score), "{score}");
        assert_eq!(
            trust.level_of(1),
            FluxTrustLevel::from_score(score),
            "{score}"
        );
    }
}
