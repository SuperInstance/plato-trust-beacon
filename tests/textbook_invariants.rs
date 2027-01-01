use plato_trust_beacon::{FluxTrustAdapter, TrustBeacon};

#[test]
fn consensus_is_rescaled_mean_above_threshold() {
    let mut b = TrustBeacon::new();
    for e in ["a", "b"] {
        b.emit(e, "t", "success", 0.8);
    }
    assert_eq!(b.compute_consensus("t"), 0.5); // below threshold 3
    b.emit("c", "t", "failure", -0.9);
    let expected = ((0.8 + 0.8 - 0.9) / 3.0 + 1.0) / 2.0;
    assert!((b.compute_consensus("t") - expected).abs() < 1e-6);
}

#[test]
fn adapter_revoke_and_failure_are_negative() {
    let mut b = TrustBeacon::new().with_consensus_threshold(1);
    {
        let mut a = FluxTrustAdapter::wrap(&mut b, "me");
        a.update(7, 0.0, 0.9); // failure evidence
        assert!(
            a.get(7) < 0.5,
            "failure must lower consensus, got {}",
            a.get(7)
        );
        a.revoke(7);
        assert!(a.get(7) < 0.5);
    }
    let events = b.observe("agent-7");
    assert!(events.iter().all(|e| e.strength < 0.0));
}

#[test]
fn decay_removes_below_threshold() {
    let mut b = TrustBeacon::new();
    b.emit("a", "t", "success", 0.8);
    let mut removed = 0;
    for _ in 0..40 {
        removed += b.decay_all();
    }
    assert_eq!(removed, 1);
    assert_eq!(b.event_count("t"), 0);
}
