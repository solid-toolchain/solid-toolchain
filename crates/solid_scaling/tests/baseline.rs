//! The per-case baseline (`baseline.tsv`, `src/baseline.rs`): the committed file is whole and
//! valid, the tolerance is what its documentation says, and `--record` writes what the check
//! then accepts.

use solid_scaling::baseline::{Baseline, Check, FLOOR, tolerance};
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
            "{} is not in baseline.tsv (solid-scaling work --record)",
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
}

fn growth(counts: [u64; 3]) -> Growth {
    Growth {
        counts,
        exact: true,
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
    let (text, summary) = Baseline::parse("").record([&all, &all]);
    assert!(summary.contains("7 new"), "{summary}");
    let baseline = Baseline::parse(&text);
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
    let (text, summary) = baseline.record([&after_all, &all]);
    assert!(
        summary.contains("1 entries changed (1 rose, 0 fell)"),
        "{summary}"
    );
    assert!(summary.contains("+12288"), "{summary}");
    let recorded = Baseline::parse(&text);
    assert_eq!(recorded.check(&case, Meter::Counters, &after), Check::Same);
    // Within tolerance: no churn.
    let (again, summary) = recorded.record([
        &after_all
            .iter()
            .map(|(other, growth)| {
                (
                    *other,
                    if other.name() == case.name() {
                        step_of(after)
                    } else {
                        *growth
                    },
                )
            })
            .collect::<Vec<_>>(),
        &all,
    ]);
    assert!(summary.contains("0 entries changed"), "{summary}");
    assert_eq!(again, text);
}

fn step_of(growth: Growth) -> Growth {
    Growth {
        counts: [growth.counts[0], growth.counts[1], growth.counts[2] + 100],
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
