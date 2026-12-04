//! The per-PR instruction cover (`src/cover.rs`, generated from the catalog and the instruction
//! pins, never committed) covers what it says: every construct and every pattern@context pair.

use std::collections::BTreeSet;

use solid_scaling::cover;
use solid_scaling::shapes::{self, Shape};

#[test]
fn the_cover_holds_every_construct_and_every_pattern_context_pair() {
    let chosen: BTreeSet<String> = cover::generate().iter().map(Shape::name).collect();
    let all = shapes::all();
    let of = |pick: fn(&Shape) -> String| -> (BTreeSet<String>, BTreeSet<String>) {
        (
            all.iter().map(pick).collect(),
            all.iter()
                .filter(|shape| chosen.contains(&shape.name()))
                .map(pick)
                .collect(),
        )
    };
    let (constructs, covered) = of(|shape| shape.name().split('@').next().unwrap().to_owned());
    assert_eq!(constructs, covered);
    let (pairs, covered) = of(|shape| format!("{}@{}", shape.pattern().name(), shape.context.name));
    assert_eq!(pairs, covered);
}

/// The file `solid-scaling cover` prints lists the generated cover, once each, after its header.
#[test]
fn the_printed_cover_is_the_generated_one() {
    let file = cover::file();
    let listed: Vec<&str> = file.lines().filter(|line| !line.starts_with('#')).collect();
    let generated: Vec<String> = cover::generate().iter().map(Shape::name).collect();
    assert_eq!(listed, generated);
    assert_eq!(
        listed.iter().collect::<BTreeSet<_>>().len(),
        listed.len(),
        "a shape chosen twice"
    );
}

/// No committed cover: it would conflict between pull requests that add shapes.
#[test]
fn no_cover_file_is_committed() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cover.txt");
    assert!(
        !path.exists(),
        "{}: the cover is generated (solid-scaling cover), never committed",
        path.display()
    );
}
