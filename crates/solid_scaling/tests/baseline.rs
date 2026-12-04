//! The per-case baseline (`baseline/<pattern>/<construct>.tsv`, `src/baseline.rs`): the
//! committed files are whole and valid, one per construct, the tolerance is what its
//! documentation says, and `--record` writes what the check then accepts, touching only the
//! files whose entries must change.

use std::collections::BTreeMap;

use solid_scaling::baseline::{Baseline, Check, FLOOR, file_of, refreshes, tolerance};
use solid_scaling::{Case, Growth, Meter};

#[test]
fn the_committed_baseline_has_every_case_once() {
    let baseline = Baseline::committed();
    assert!(baseline.errors.is_empty(), "{:?}", baseline.errors);
    let cases = Case::all();
    assert_eq!(baseline.entries.len(), cases.len());
    for case in &cases {
        assert!(
            baseline.entries.contains_key(&case.name()),
            "{} is not in the baseline (solid-scaling work --record)",
            case.name()
        );
    }
}

#[test]
fn the_tolerance_is_two_percent_or_the_floor() {
    assert_eq!(tolerance(0), FLOOR);
    assert_eq!(tolerance(-50), FLOOR);
    assert_eq!(tolerance(6_400), FLOOR);
    assert_eq!(tolerance(10_000), 200);
    assert_eq!(tolerance(-10_000), 200);
    assert_eq!(tolerance(98_304), 1966);
    // Record refreshes an entry within its tolerance past half of it only.
    assert!(!refreshes(0, 64));
    assert!(refreshes(0, -65));
    assert!(!refreshes(10_000, 10_100));
    assert!(refreshes(10_000, 9_899));
}

/// Every committed file is named after its construct and holds only its shapes, every construct
/// has one, and recording the committed baseline again writes the very same files (the format is
/// canonical: an unchanged entry keeps its bytes).
#[test]
fn the_committed_files_are_one_per_construct_and_canonical() {
    let files = Baseline::read(&Baseline::dir());
    let constructs: std::collections::BTreeSet<String> = solid_scaling::shapes::all()
        .iter()
        .map(|shape| file_of(&shape.name()).to_owned())
        .collect();
    assert_eq!(
        files
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        constructs
    );
    let (recorded, summary) = Baseline::parse_files(&files).record([&[], &[]]);
    assert!(
        summary.contains("0 entries past their tolerance"),
        "{summary}"
    );
    assert_eq!(
        recorded, files,
        "the committed files are not as --record writes them"
    );
}

/// A stale file (a removed construct), a line in another construct's file, a stale line: errors.
#[test]
fn a_stale_or_misplaced_file_or_line_is_an_error() {
    let committed = Baseline::read(&Baseline::dir());
    let line = |shape: &str| -> String {
        committed[file_of(shape)]
            .lines()
            .find(|line| line.starts_with(&format!("{shape}\t")))
            .unwrap()
            .to_owned()
    };
    let mut files = BTreeMap::new();
    files.insert("siblings/no-such-construct".to_owned(), String::new());
    files.insert(
        "siblings/inputs".to_owned(),
        format!("{}\n", line("siblings/and-chain@const")),
    );
    files.insert(
        "nesting/elements".to_owned(),
        "nesting/elements@no-such-context\t1 2 3 4\n".to_owned(),
    );
    let baseline = Baseline::parse_files(&files);
    assert_eq!(baseline.errors.len(), 3, "{:?}", baseline.errors);
    // In the files' order: nesting/elements, siblings/inputs, siblings/no-such-construct.
    assert!(baseline.errors[0].contains("no shape is named nesting/elements@no-such-context"));
    assert!(baseline.errors[1].contains("belongs in baseline/siblings/and-chain.tsv"));
    assert!(baseline.errors[2].contains("no construct of the catalog"));
}

/// `Baseline::write` writes only the files whose text changed and removes the stale ones.
#[test]
fn write_touches_only_the_changed_files() {
    let dir = std::env::temp_dir().join(format!("solid-scaling-baseline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut files = BTreeMap::new();
    files.insert("siblings/a".to_owned(), "a\n".to_owned());
    files.insert("nesting/b".to_owned(), "b\n".to_owned());
    assert_eq!(Baseline::write(&dir, &files).0.len(), 2);
    files.insert("siblings/a".to_owned(), "a2\n".to_owned());
    files.remove("nesting/b");
    files.insert("size/c".to_owned(), "c\n".to_owned());
    std::fs::write(dir.join("nesting/stale.tsv"), "x\n").unwrap();
    let (written, removed) = Baseline::write(&dir, &files);
    assert_eq!(written, ["siblings/a.tsv", "size/c.tsv"]);
    assert_eq!(removed, ["nesting/b", "nesting/stale"]);
    assert_eq!(Baseline::read(&dir), files);
    // Unchanged: nothing written.
    let (written, removed) = Baseline::write(&dir, &files);
    assert!(written.is_empty() && removed.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

fn growth(counts: [u64; 3]) -> Growth {
    Growth {
        counts,
        meter: Meter::Counters,
        n: 64,
    }
}

#[test]
fn a_small_quadratic_under_the_bound_rises_past_its_baseline() {
    // Sol's round-3 planted scan, `universal siblings/inputs@for` at n = 64: Q 815 → 13,103,
    // linear by the curvature bound (43,941), +12,288 past the baseline.
    let case = Case {
        shape: solid_scaling::shapes::named("siblings/inputs@for").unwrap(),
        workload: solid_scaling::workloads::Workload::Universal,
    };
    let before = growth([1_142_025, 2_214_474, 4_360_187]);
    let after = growth([1_144_233, 2_222_986, 4_393_595]);
    assert_eq!(after.curvature() - before.curvature(), 12_288);
    assert!(after.linear(), "{after}");
    let all: Vec<(Case, Growth)> = solid_scaling::workloads::Workload::ALL
        .into_iter()
        .map(|workload| (Case { workload, ..case }, before))
        .collect();
    let (files, summary) = Baseline::parse("").record([&all, &all]);
    assert!(summary.contains("7 new"), "{summary}");
    assert_eq!(files.keys().collect::<Vec<_>>(), ["siblings/inputs"]);
    let baseline = Baseline::parse_files(&files);
    assert!(baseline.errors.is_empty(), "{:?}", baseline.errors);
    assert_eq!(baseline.check(&case, Meter::Counters, &before), Check::Same);
    assert_eq!(baseline.check(&case, Meter::Counters, &after), Check::Rose);
    // Linear work does not move it; a small step stays within the floor; a fix past it must be
    // recorded.
    let linear = growth(before.counts.map(|count| count + 1000));
    assert_eq!(baseline.check(&case, Meter::Counters, &linear), Check::Same);
    let step = growth([before.counts[0], before.counts[1], before.counts[2] + 100]);
    assert_eq!(baseline.check(&case, Meter::Counters, &step), Check::Within);
    let fixed = growth([before.counts[0], before.counts[1], before.counts[2] - 1000]);
    assert_eq!(baseline.check(&case, Meter::Counters, &fixed), Check::Fell);
    // Accepting the rise is an explicit record, which the check then holds, and its summary
    // names it.
    let after_all: Vec<(Case, Growth)> = all
        .iter()
        .map(|(other, growth)| {
            (
                *other,
                if other.name() == case.name() {
                    after
                } else {
                    *growth
                },
            )
        })
        .collect();
    let (files, summary) = baseline.record([&after_all, &all]);
    assert!(
        summary.contains("1 entries past their tolerance (1 rose, 0 fell)"),
        "{summary}"
    );
    assert!(summary.contains("+12288"), "{summary}");
    let recorded = Baseline::parse_files(&files);
    assert_eq!(recorded.check(&case, Meter::Counters, &after), Check::Same);
    // Within half the tolerance (262 here), or W(4n) alone moved: the entry keeps its numbers,
    // byte for byte, and the summary counts it.
    let small = step_of(after, 100);
    let linear = Growth {
        counts: after.counts.map(|count| count + 1000),
        ..after
    };
    for moved in [small, linear] {
        let (kept, summary) = recorded.record([
            &after_all
                .iter()
                .map(|(other, growth)| {
                    (
                        *other,
                        if other.name() == case.name() {
                            moved
                        } else {
                            *growth
                        },
                    )
                })
                .collect::<Vec<_>>(),
            &all,
        ]);
        assert_eq!(kept, files, "{summary}");
        assert!(
            summary.contains("0 entries (|ΔQ| 0 in all, at most 0); 1 more moved less"),
            "{summary}"
        );
    }
    // Past half the tolerance: refreshed (no drift accumulates), and the drift is reported.
    let (again, summary) = recorded.record([
        &after_all
            .iter()
            .map(|(other, growth)| {
                (
                    *other,
                    if other.name() == case.name() {
                        step_of(after, 200)
                    } else {
                        *growth
                    },
                )
            })
            .collect::<Vec<_>>(),
        &all,
    ]);
    assert!(
        summary.contains("0 entries past their tolerance"),
        "{summary}"
    );
    assert!(
        summary.contains(
            "drift refreshed past half the tolerance: 1 entries (|ΔQ| 200 in all, at most 200)"
        ),
        "{summary}"
    );
    let refreshed = Baseline::parse_files(&again);
    assert_eq!(
        refreshed.check(&case, Meter::Counters, &step_of(after, 200)),
        Check::Same
    );
    // Later steps are measured from today's numbers, not the first ones: two steps of 200 add
    // up past this case's tolerance (262) from the old entry, not from the refreshed one.
    let two = step_of(step_of(after, 200), 200);
    assert_eq!(refreshed.check(&case, Meter::Counters, &two), Check::Within);
    assert_eq!(recorded.check(&case, Meter::Counters, &two), Check::Rose);
}

/// `--record --filter`: the committed baseline with one shape left out, recorded with only that
/// shape measured, is the committed baseline again (the shape added to its construct's file,
/// every other file as it was); the same with a whole construct left out (a pull request adding
/// a construct adds one file); a new shape measured under some workloads only is not written,
/// and the summary says so.
#[test]
fn record_with_a_filter_adds_a_new_shape_and_leaves_the_others_untouched() {
    let committed = Baseline::read(&Baseline::dir());
    let full = Baseline::parse_files(&committed);
    // A shape's committed numbers, as a measure: (Q, W(4n)) → counts with that Q.
    let measured = |shape: &str, meter: usize| -> Vec<(Case, Growth)> {
        solid_scaling::workloads::Workload::ALL
            .into_iter()
            .map(|workload| {
                let case = Case {
                    shape: solid_scaling::shapes::named(shape).unwrap(),
                    workload,
                };
                let entry = full.entries[&case.name()][meter];
                // W(n) = x, W(2n) = w, W(4n) = W4n: Q = W4n − 3w + 2x, so 3w = W4n − Q + 2x,
                // x in 0..3 making it a multiple of 3.
                let d = i128::from(entry.w4n) - entry.curvature;
                let x = (0..3).find(|x| (d + 2 * x).rem_euclid(3) == 0).unwrap();
                let w = u64::try_from((d + 2 * x) / 3).unwrap();
                (case, growth([u64::try_from(x).unwrap(), w, entry.w4n]))
            })
            .collect()
    };
    let shape = "siblings/inputs@for";
    let mut without = committed.clone();
    let file = without.get_mut(file_of(shape)).unwrap();
    *file = file
        .lines()
        .filter(|line| !line.starts_with(&format!("{shape}\t")))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(without, committed);
    let baseline = Baseline::parse_files(&without);
    let (counters, allocations) = (measured(shape, 0), measured(shape, 1));
    for (case, growth) in counters.iter().chain(&allocations) {
        assert_eq!(
            baseline.check(case, Meter::Counters, growth),
            Check::Missing
        );
    }
    let (files, summary) = baseline.record([&counters, &allocations]);
    assert!(summary.contains("7 new"), "{summary}");
    let recorded = Baseline::parse_files(&files);
    assert!(recorded.errors.is_empty(), "{:?}", recorded.errors);
    assert_eq!(recorded.entries.len(), full.entries.len());
    // Every file is byte for byte the committed one: the others untouched, the shape's line
    // back in its place.
    assert_eq!(files, committed);
    for (case, growth) in &counters {
        assert_eq!(recorded.check(case, Meter::Counters, growth), Check::Same);
    }
    // Some workloads only: not written, and said.
    let (files, summary) = baseline.record([&counters[..3], &allocations[..3]]);
    assert!(
        !files[file_of(shape)].contains(&format!("\n{shape}\t")),
        "written partially"
    );
    assert!(
        summary.contains(&format!(
            "NOT WRITTEN: new shape {shape} (3 of 7 workloads measured)"
        )),
        "{summary}"
    );
    // A whole construct left out: recording its shapes adds its file, and only that file.
    let construct = file_of(shape);
    let mut without = committed.clone();
    without.remove(construct);
    let shapes: Vec<String> = solid_scaling::shapes::all()
        .iter()
        .map(solid_scaling::shapes::Shape::name)
        .filter(|name| file_of(name) == construct)
        .collect();
    let counters: Vec<(Case, Growth)> = shapes.iter().flat_map(|s| measured(s, 0)).collect();
    let allocations: Vec<(Case, Growth)> = shapes.iter().flat_map(|s| measured(s, 1)).collect();
    let (files, summary) = Baseline::parse_files(&without).record([&counters, &allocations]);
    assert!(
        summary.contains(&format!("{} new", counters.len())),
        "{summary}"
    );
    assert_eq!(files, committed);
}

fn step_of(growth: Growth, by: u64) -> Growth {
    Growth {
        counts: [growth.counts[0], growth.counts[1], growth.counts[2] + by],
        ..growth
    }
}

#[test]
fn a_missing_case_and_a_bad_line_are_errors_or_failures() {
    let baseline = Baseline::parse("siblings/no-such@shape\t1 2 3 4\nsiblings/inputs@for\t1 2 3\n");
    assert_eq!(baseline.errors.len(), 2, "{:?}", baseline.errors);
    let case = Case {
        shape: solid_scaling::shapes::named("siblings/inputs@for").unwrap(),
        workload: solid_scaling::workloads::Workload::Dom,
    };
    let (checks, failures) = baseline.judge(Meter::Counters, &[(case, growth([1, 2, 4]))]);
    assert_eq!(checks, [Check::Missing]);
    assert_eq!(failures.len(), 3);
}
