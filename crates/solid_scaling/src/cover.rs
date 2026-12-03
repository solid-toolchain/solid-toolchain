//! The per-PR instruction cover (`cover.txt`): the shapes the `scaling` job measures under
//! callgrind on every pull request that touches code, in all seven workloads, as the backstop
//! for what the exact meters cannot see (the standard library's closure-free scans, raw copies).
//!
//! Chosen by a greedy set cover, deterministic: every construct of the catalog and every pair of
//! a pattern and a context appear in at least one chosen shape. At each step the shape that
//! covers the most of what is still uncovered wins; among equals, the shape with the most
//! instruction pins (a known cost the cover then watches), then the first in catalog order.
//! `solid-scaling cover` prints the file; `tests/cover.rs` keeps the committed one equal to it.

use std::collections::BTreeSet;

use crate::shapes::{self, Shape};
use crate::{Meter, Pins};

/// What the cover must contain at least once: `construct pattern/name` and
/// `pair pattern@context`.
fn needs(shape: &Shape) -> [String; 2] {
    [
        format!(
            "construct {}/{}",
            shape.pattern().name(),
            shape.construct.name
        ),
        format!("pair {}@{}", shape.pattern().name(), shape.context.name),
    ]
}

/// The cover's shapes, in the order chosen.
pub fn generate() -> Vec<Shape> {
    let all = shapes::all();
    let pins = Pins::of(Meter::Instructions);
    let pinned = |shape: &Shape| {
        let name = shape.name();
        pins.pins.iter().filter(|pin| pin.shape == name).count()
    };
    let mut uncovered: BTreeSet<String> = all.iter().flat_map(needs).collect();
    let mut chosen: Vec<Shape> = Vec::new();
    while !uncovered.is_empty() {
        let best = all
            .iter()
            .enumerate()
            .map(|(at, shape)| {
                let gain = needs(shape)
                    .iter()
                    .filter(|need| uncovered.contains(*need))
                    .count();
                (gain, pinned(shape), std::cmp::Reverse(at), shape)
            })
            .max_by_key(|(gain, pinned, at, _)| (*gain, *pinned, *at))
            .expect("a shape");
        assert!(best.0 > 0, "nothing left to gain");
        for need in needs(best.3) {
            uncovered.remove(&need);
        }
        chosen.push(*best.3);
    }
    chosen
}

/// The committed cover's shape names (`cover.txt`, without its comments).
pub fn committed() -> Vec<&'static str> {
    include_str!("../cover.txt")
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .collect()
}

/// The file `solid-scaling cover` prints: a header with what the cover holds, then a shape per
/// line.
pub fn file() -> String {
    let all = shapes::all();
    let chosen = generate();
    let names: BTreeSet<String> = chosen.iter().map(Shape::name).collect();
    let constructs: BTreeSet<String> = all.iter().map(|shape| needs(shape)[0].clone()).collect();
    let pairs: BTreeSet<String> = all.iter().map(|shape| needs(shape)[1].clone()).collect();
    // The pinned families: a workload and a construct with an instruction pin. The cover hits
    // one when it holds a pinned shape of it (a cost that needs one construct in one context is
    // seen per PR only if that shape is in the cover).
    let pins = Pins::of(Meter::Instructions);
    let family = |workload: &str, shape: &str| {
        format!("{workload} {}", shape.split('@').next().unwrap_or(shape))
    };
    let families: BTreeSet<String> = pins
        .pins
        .iter()
        .map(|pin| family(&pin.workload, &pin.shape))
        .collect();
    let hit: BTreeSet<String> = pins
        .pins
        .iter()
        .filter(|pin| names.contains(&pin.shape))
        .map(|pin| family(&pin.workload, &pin.shape))
        .collect();
    let pinned_cases = pins
        .pins
        .iter()
        .filter(|pin| names.contains(&pin.shape))
        .count();
    let mut out = format!(
        "# The per-PR instruction cover (solid-scaling cover; src/cover.rs says how it is chosen; do not edit).\n\
         # {} of {} shapes, under the {} workloads: {} cases. Every construct ({}) and every pattern@context pair ({})\n\
         # appears at least once. Instruction pins: {} of {} pinned (workload, construct) families and {} of {} pinned\n\
         # cases are in it; the rest are seen weekly (scaling-instructions.yml) and by the work counters per PR.\n",
        chosen.len(),
        all.len(),
        crate::workloads::Workload::ALL.len(),
        chosen.len() * crate::workloads::Workload::ALL.len(),
        constructs.len(),
        pairs.len(),
        hit.len(),
        families.len(),
        pinned_cases,
        pins.pins.len(),
    );
    for shape in &chosen {
        out += &shape.name();
        out.push('\n');
    }
    out
}
