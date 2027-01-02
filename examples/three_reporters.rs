//! Reports from two places are combined, then fade.
use plato_trust_beacon::TrustBeacon;

fn show(label: &str, beacon: &TrustBeacon) {
    match beacon.known_consensus("relay-7") {
        Some(score) => println!("{label}: {score:.2}"),
        None => println!("{label}: not enough reports"),
    }
}

fn main() {
    let mut here = TrustBeacon::new().with_decay_factor(0.5);
    here.emit("ann", "relay-7", "success", 0.9);
    here.emit("bob", "relay-7", "success", 0.7);
    show("here", &here);

    let mut there = TrustBeacon::new();
    there.emit("cy", "relay-7", "timeout", -0.1);
    println!("copied {} report", here.propagate_from(&there));
    println!("copied again: {}", here.propagate_from(&there));
    show("combined", &here);

    here.decay_all();
    show("after fading", &here);
}
