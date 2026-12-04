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
//!   coverage counters (the per-case baseline in every case it reaches);
//! - `reference-copy`: a fact cloning a growing list of names at every reference: the
//!   allocation count;
//! - `pinned-growth`: a second, counted quadratic in shapes already pinned for one (the nested
//!   callbacks, pinned for oxc's semantic analysis; the taken-names scan charges 16 units per
//!   earlier arrow): the pinned curvature (a ratio pin kept it within its slack);
//! - `universal-input-scan`: the universal emitter scanning the earlier siblings at each
//!   `<input>` inside an `<li>` (review round 3): one case, `universal siblings/inputs@for`,
//!   `Q` 815 → 13,103, still under that case's curvature bound (43,941) and outside the
//!   instruction cover: the per-case baseline (`baseline/`, +12,288 past a tolerance of 128).
//!
//! - `verdict-tag-copy`: the render facts copying an element's tag once per verdict (sol-pr32 4:
//!   n × t bytes for n removed forms on a t-byte tag). A copy is one allocation and no loop of
//!   ours, so the facts charge its bytes by hand (`solid_plan::effective`'s `copied_tag`): the
//!   counters, on the one shape whose tag grows with its removed forms.
//!
//! Caught per pull request by the output meter (what the work produces, not the work):
//!
//! - `unbounded-indentation`: the printer indenting every tree whatever its depth, as before
//!   issue #143 (`solid_kernel::MAX_INDENTED_DEPTH`): output quadratic in the nesting, written
//!   by `std` fills the counters do not see.
//!
//! Not caught by the exact meters, by design (the standard library is not instrumented, and a
//! copy is one allocation whatever its length): only the instruction gate sees them, per pull
//! request on its cover (`scaling` job's Valgrind step), weekly on the whole catalog. The test
//! asserts they pass the exact gate, so the README's list of what needs Valgrind stays true:
//!
//! - `reference-contains`: `slice::contains` over a growing list of distinct names at every
//!   reference, the one searched for last (a full scan; fixed-width names, so no digit step
//!   reaches the counters);
//! - `reference-raw-copy`: a growing text, a 256-byte line per reference, cloned at every
//!   reference (memcpy).
//!
//! The cover's verdict on those two is checked by hand, under Valgrind (README, "The
//! mutants"): 48 and 36 of the 175 `references/` cases on the bump allocator, 47 and 35 on
//! glibc's (the counter meter's build keeps the system allocator).

/// `mutant`, the filter of the cases it is run on, the verdicts the gate may print for it (empty:
/// the exact gate passes), and the fewest cases that must fail with them.
const MUTANTS: [(&str, &str, &[&str], usize); 9] = [
    ("rule-scan", "check siblings/", &["NEW super-linear"], 61),
    // Every one of the 30 cases that reach the loop rises past its baseline; 15 of them are
    // also NEW by the curvature bound (the emitter's sibling scans were linear by PR #45, so no
    // pin is left to grow past).
    (
        "emitter-nested-loop",
        "dom siblings/",
        &["ROSE past its baseline"],
        30,
    ),
    ("reference-copy", "references/", &["NEW super-linear"], 700),
    // Every compile workload's five `nesting/fors@` cases (the check workload does not scan
    // the taken names).
    ("pinned-growth", "nesting/fors@", &["GREW past its pin"], 30),
    (
        "universal-input-scan",
        "siblings/inputs@",
        &["ROSE past its baseline"],
        1,
    ),
    // The one shape with removed forms on a native element, under the check workload (the web
    // compiles refuse it before any fact is asked).
    (
        "verdict-tag-copy",
        "check siblings/removed-native-attributes@",
        &["NEW super-linear"],
        1,
    ),
    // The six compiles of each of the four `nesting/classes@` cases (the check prints no code).
    (
        "unbounded-indentation",
        "nesting/classes@",
        &["(output): NEW super-linear"],
        24,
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
            .filter(|line| {
                line.starts_with("counters:")
                    || line.starts_with("allocations:")
                    || line.starts_with("output:")
            })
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
