//! The gate's teeth: each deliberate super-linear mutant (`solid_kernel::work::mutant`, compiled
//! only into the counter meter's build, `--cfg solid_scaling`) is run on the shapes that reach
//! it, and the gate must say what is expected.
//!
//! Caught per pull request by the exact meters (the regressions PR #47's reviews planted, which
//! the hand-instrumented counter let through, and one it absorbed):
//!
//! - `rule-scan`: a rule scanning the module's text again at every JSX element
//!   (`bytes().filter(..)`, no counter of its own): the coverage counters;
//! - `emitter-nested-loop`: the DOM emitter looping over every sibling at every child: the
//!   coverage counters;
//! - `reference-copy`: a fact cloning a growing list of names at every reference: the
//!   allocation count;
//! - `pinned-growth`: a second, counted quadratic in shapes already pinned for one: the pinned
//!   curvature (a ratio pin kept it within its slack);
//! - `universal-input-scan`: the universal emitter scanning the earlier siblings at each
//!   `<input>` inside an `<li>` (review round 3): one case, `universal siblings/inputs@for`,
//!   `Q` 815 → 13,103, still under that case's curvature bound (43,941) and outside the
//!   instruction cover: the per-case baseline (`baseline.tsv`, +12,288 past a tolerance of 128).
//!
//! Not caught by the exact meters, by design (the standard library is not instrumented, and a
//! copy is one allocation whatever its length): only the instruction gate sees them, per pull
//! request on its cover (`scaling` job's Valgrind step), weekly on the whole catalog. The test
//! asserts they pass the exact gate, so the README's list of what needs Valgrind stays true:
//!
//! - `reference-contains`: `slice::contains` over a growing list at every reference;
//! - `reference-raw-copy`: a growing text cloned at every reference (memcpy).

/// `mutant`, the filter of the cases it is run on, the verdicts the gate may print for it (empty:
/// the exact gate passes), and the fewest cases that must fail with them.
const MUTANTS: [(&str, &str, &[&str], usize); 7] = [
    ("rule-scan", "check siblings/", &["NEW super-linear"], 61),
    // Every one of the 30 cases that reach the loop: the 15 pinned for the emitter's sibling
    // scans grow past their pin, and so do the 15 the ratio rule called linear (Q 37k–62k at a
    // marginal ratio of 2.05–2.08), pinned now for the same scans by the curvature rule. On a
    // shape that is linear today the mutant is NEW (`tests/pins.rs`).
    (
        "emitter-nested-loop",
        "dom siblings/",
        &["NEW super-linear", "GREW past its pin"],
        30,
    ),
    ("reference-copy", "references/", &["NEW super-linear"], 700),
    (
        "pinned-growth",
        "dom siblings/static-elements",
        &["GREW past its pin"],
        3,
    ),
    (
        "universal-input-scan",
        "siblings/inputs@",
        &["ROSE past its baseline"],
        1,
    ),
    ("reference-contains", "references/", &[], 0),
    ("reference-raw-copy", "references/", &[], 0),
];

#[test]
#[cfg_attr(
    not(solid_scaling),
    ignore = "the counter meter's build: crates/solid_scaling/coverage/cargo test -p solid_scaling --release"
)]
fn every_mutant_does_what_the_readme_says() {
    let mut wrong = Vec::new();
    for (mutant, filter, verdict, fewest) in MUTANTS {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_solid-scaling"))
            .args(["work", "--filter", filter])
            .env("SOLID_SCALING_MUTANT", mutant)
            .output()
            .expect("solid-scaling runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let summaries: Vec<&str> = stderr
            .lines()
            .filter(|line| line.starts_with("counters:") || line.starts_with("allocations:"))
            .collect();
        match verdict {
            [_, ..] => {
                let fails = stderr
                    .lines()
                    .filter(|line| {
                        line.starts_with("FAIL ")
                            && verdict.iter().any(|verdict| line.contains(verdict))
                    })
                    .count();
                eprintln!("mutant {mutant}: {fails} cases fail ({verdict:?}); {summaries:?}");
                if output.status.success() || fails < fewest {
                    wrong.push(format!(
                        "{mutant}: {fails} cases fail, fewer than {fewest}:\n{stderr}"
                    ));
                }
            }
            [] => {
                eprintln!("mutant {mutant}: passes the exact gate, as documented; {summaries:?}");
                if !output.status.success() {
                    wrong.push(format!(
                        "{mutant} now fails the exact gate: update this test and the README's list of what needs Valgrind:\n{stderr}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
