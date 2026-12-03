//! The committed per-PR instruction cover (`cover.txt`) is the one `solid-scaling cover`
//! generates from today's catalog and instruction pins, and covers what it says.

use std::collections::BTreeSet;

use solid_scaling::{cover, shapes};

#[test]
fn the_committed_cover_is_the_generated_one() {
    assert_eq!(
        include_str!("../cover.txt"),
        cover::file(),
        "cover.txt is stale: cargo run -p solid_scaling --release -- cover > crates/solid_scaling/cover.txt"
    );
}

#[test]
fn the_cover_holds_every_construct_and_every_pattern_context_pair() {
    let chosen: BTreeSet<&str> = cover::committed().into_iter().collect();
    let all = shapes::all();
    let of = |pick: fn(&shapes::Shape) -> String| -> (BTreeSet<String>, BTreeSet<String>) {
        (
            all.iter().map(pick).collect(),
            all.iter()
                .filter(|shape| chosen.contains(shape.name().as_str()))
                .map(pick)
                .collect(),
        )
    };
    let (constructs, covered) = of(|shape| shape.name().split('@').next().unwrap().to_owned());
    assert_eq!(constructs, covered);
    let (pairs, covered) = of(|shape| format!("{}@{}", shape.pattern().name(), shape.context.name));
    assert_eq!(pairs, covered);
}
