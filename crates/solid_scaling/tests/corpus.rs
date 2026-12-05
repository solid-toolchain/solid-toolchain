//! The corpus regression gate (`src/corpus.rs`): the committed sample is well formed, the judge
//! fails a total or a workload's sum that rose past its threshold over the base's (and only
//! that) and reports one that fell past it, and in the counter meter's build the gate holds on
//! today's code against itself (the counters are exact: +0.000%) and catches two planted
//! constant-factor slowdowns against today's measurement, as a pull request's job compares its
//! head with its base (`scripts/corpus-gate.sh`): `corpus-slowdown` (8 units per node of the
//! taken-names scan, every workload: the total) and `corpus-ssr-slowdown` (72 units per node of
//! the SSR emitter's roots: the SSR workloads past theirs, the total under its own), neither of
//! which any catalog case fails for.
//!
//! The sample's files are the fetched corpus's (`node packages/compiler/scripts/corpus.mjs
//! fetch`): without them the gate's test says so and passes, unless
//! `SOLID_SCALING_REQUIRE_CORPUS` is set (CI sets it).

use solid_scaling::Meter;
use solid_scaling::corpus::{self, Counts, RISE_PERCENT, WORKLOAD_RISE_PERCENT};

#[test]
fn the_sample_is_well_formed() {
    let sample = corpus::sample();
    assert!(!sample.is_empty());
    let mut labels: Vec<String> = sample.iter().map(corpus::SampleFile::label).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(
        labels.len(),
        sample.len(),
        "a file twice in corpus/sample.tsv"
    );
    let mut per_source = std::collections::BTreeMap::<&str, usize>::new();
    for file in &sample {
        assert!(file.bytes >= corpus::MIN_BYTES, "{}", file.label());
        assert_eq!(file.hash.len(), 16, "{}", file.label());
        *per_source.entry(file.source.as_str()).or_default() += 1;
    }
    assert!(
        per_source
            .values()
            .all(|&files| files <= corpus::PER_SOURCE),
        "{per_source:?}"
    );
}

fn counts(pairs: &[(&str, u64)]) -> Counts {
    pairs
        .iter()
        .map(|(file, count)| {
            (
                ("counters".to_owned(), "dom".to_owned(), (*file).to_owned()),
                *count,
            )
        })
        .collect()
}

#[test]
fn the_judge_fails_a_rise_past_the_threshold_over_the_base() {
    let base = counts(&[("a", 600_000), ("b", 400_000)]);
    let within = counts(&[("a", 600_000), ("b", 409_000)]);
    assert!(!corpus::judge(&base, Meter::Counters, &within).failed);
    let past = counts(&[("a", 600_000), ("b", 411_000)]);
    let judgement = corpus::judge(&base, Meter::Counters, &past);
    assert!(judgement.failed, "{}", judgement.summary);
    assert!(
        judgement.report.contains("| dom b | 400000 | 411000 |"),
        "{}",
        judgement.report
    );
    // A fall never fails (the work is less).
    let fell = counts(&[("a", 500_000), ("b", 400_000)]);
    assert!(!corpus::judge(&base, Meter::Counters, &fell).failed);
    // A pair only one side measured (the change re-picked the sample or added a workload) is
    // listed and not compared: the totals are the common pairs'.
    let new = counts(&[("a", 600_000), ("b", 400_000), ("c", 1_000_000)]);
    let judgement = corpus::judge(&base, Meter::Counters, &new);
    assert!(!judgement.failed, "{}", judgement.summary);
    assert!(
        judgement.summary.contains("1 measured on the head only"),
        "{}",
        judgement.summary
    );
    assert!(judgement.report.contains("| dom c | | head only |"));
    let gone = counts(&[("a", 600_000)]);
    let judgement = corpus::judge(&base, Meter::Counters, &gone);
    assert!(!judgement.failed, "{}", judgement.summary);
    assert!(judgement.report.contains("| dom b | base only |"));
    let gone_and_rose = counts(&[("a", 607_000)]);
    assert!(corpus::judge(&base, Meter::Counters, &gone_and_rose).failed);
    // The other meter's lines are not this one's.
    assert!(!corpus::judge(&base, Meter::Instructions, &Counts::new()).failed);
    // Above the instruction counts' largest moves with the counters still, on the arm64 runner
    // (README, "The corpus gate": the total 0.62%, a workload 0.67%), by half and by three times.
    const { assert!(RISE_PERCENT > 1.5 * 0.62) };
    const { assert!(WORKLOAD_RISE_PERCENT >= 2.98 * 0.671) };
    const { assert!(WORKLOAD_RISE_PERCENT >= RISE_PERCENT) };
    // `--tsv` writes what `--against` reads.
    assert_eq!(corpus::parse_counts(&corpus::write_counts(&past)), past);
}

fn by_workload(pairs: &[(&str, &str, u64)]) -> Counts {
    pairs
        .iter()
        .map(|(workload, file, count)| {
            (
                (
                    "counters".to_owned(),
                    (*workload).to_owned(),
                    (*file).to_owned(),
                ),
                *count,
            )
        })
        .collect()
}

#[test]
fn the_judge_fails_a_workload_past_its_threshold_under_the_total() {
    // Four workloads of 1,000,000 and SSR's 200,000: SSR +3% (6,000) is the total's +0.143%.
    let workloads = ["dom", "dom-hydratable", "universal", "check", "ssr"];
    let sums = |ssr: u64, check: u64| {
        by_workload(
            &workloads
                .iter()
                .map(|&workload| {
                    let count = match workload {
                        "ssr" => ssr,
                        "check" => check,
                        _ => 1_000_000,
                    };
                    (workload, "a", count)
                })
                .collect::<Vec<_>>(),
        )
    };
    let base = sums(200_000, 1_000_000);
    let judge = |head: &Counts| corpus::judge(&base, Meter::Counters, head);
    let within = judge(&sums(203_000, 1_000_000));
    assert!(!within.failed, "{}", within.summary);
    let past = judge(&sums(206_000, 1_000_000));
    assert!(past.failed, "{}", past.summary);
    assert_eq!(past.rose, ["ssr +3.000%"], "{}", past.summary);
    assert!(past.summary.contains("(+0.143%"), "{}", past.summary);
    assert!(
        past.report
            .contains("| ssr | 200000 | 206000 | +3.000% | **rose past +2%: fails** |"),
        "{}",
        past.report
    );
    assert!(
        past.report
            .contains("| **total** | 4200000 | 4206000 | +0.143% | holds |"),
        "{}",
        past.report
    );
    // A fall past the threshold is reported and passes: the next base is measured with it.
    let fell = judge(&sums(200_000, 970_000));
    assert!(!fell.failed, "{}", fell.summary);
    assert_eq!(fell.fell, ["check -3.000%"], "{}", fell.summary);
    assert!(
        fell.summary
            .contains("fell past the threshold: check -3.000%"),
        "{}",
        fell.summary
    );
    assert!(
        fell.report
            .contains("| check | 1000000 | 970000 | -3.000% | fell past -2% |")
    );
    assert!(
        fell.report.contains("nothing to re-record"),
        "{}",
        fell.report
    );
    // One rising and one falling: the rise fails, the fall is still named.
    let both = judge(&sums(206_000, 970_000));
    assert!(both.failed);
    assert_eq!(
        (both.rose.len(), both.fell.len()),
        (1, 1),
        "{}",
        both.summary
    );
}

#[test]
fn the_noise_report_reads_the_instructions_where_the_counters_stood_still() {
    let measure = |dom: (u64, u64), ssr: (u64, u64)| -> Counts {
        [
            ("counters", "dom", dom.0),
            ("instructions", "dom", dom.1),
            ("counters", "ssr", ssr.0),
            ("instructions", "ssr", ssr.1),
        ]
        .into_iter()
        .map(|(meter, workload, count)| {
            (
                (meter.to_owned(), workload.to_owned(), "a".to_owned()),
                count,
            )
        })
        .collect()
    };
    let series = [
        ("one".to_owned(), measure((100, 10_000), (100, 10_000))),
        // dom's counters still, its instructions +0.5%: noise. ssr's counters +10%: a change.
        ("two".to_owned(), measure((100, 10_050), (110, 11_000))),
    ];
    let report = corpus::noise(&series);
    assert!(report.contains("| two | +0.500% (=) |"), "{report}");
    assert!(report.contains("+10.000% (+10.000%) |"), "{report}");
    assert!(
        report.contains("| dom | 1 | 0.500% | 0.500% | 0 | | |"),
        "{report}"
    );
    assert!(
        report.contains("| ssr | 0 | | | 1 | 10.000% | 10.000% |"),
        "{report}"
    );
    assert!(report.contains("+0.500% two dom a"), "{report}");
}

#[test]
#[cfg_attr(
    not(solid_scaling),
    ignore = "the counter meter's build: crates/solid_scaling/coverage/cargo test -p solid_scaling --release"
)]
fn the_corpus_gate_holds_and_catches_a_constant_slowdown() {
    if let Err(problem) = corpus::load(&corpus::cache()) {
        assert!(
            std::env::var_os("SOLID_SCALING_REQUIRE_CORPUS").is_none(),
            "{problem}"
        );
        eprintln!("the corpus gate is not run: {problem}");
        return;
    }
    let base = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("corpus-today.tsv");
    let run = |mutant: Option<&str>, side: &str| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_solid-scaling"));
        command.arg("corpus").arg(side).arg(&base);
        if let Some(mutant) = mutant {
            command.env("SOLID_SCALING_MUTANT", mutant);
        }
        let output = command.output().expect("solid-scaling runs");
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    // Today's code measured as a base, then judged against it: the counters are exact.
    let (status, stderr) = run(None, "--tsv");
    assert_eq!(status, Some(0), "{stderr}");
    let (status, stderr) = run(None, "--against");
    eprintln!("{stderr}");
    assert_eq!(
        status,
        Some(0),
        "the corpus gate fails on today's code against itself:\n{stderr}"
    );
    assert!(
        stderr.contains("(+0.000%"),
        "the counts moved between runs: {stderr}"
    );
    let (status, stderr) = run(Some("corpus-slowdown"), "--against");
    assert_eq!(status, Some(1), "the planted slowdown passed:\n{stderr}");
    assert!(
        stderr.contains("rose past the threshold: total"),
        "{stderr}"
    );
    // A slowdown in the SSR emitter alone: the total stays under its threshold (the gate before
    // #51 let it through), the SSR workloads rise past theirs.
    let (status, stderr) = run(Some("corpus-ssr-slowdown"), "--against");
    eprintln!("{stderr}");
    assert_eq!(
        status,
        Some(1),
        "the planted SSR slowdown passed:\n{stderr}"
    );
    let total: f64 = stderr
        .split_once("(head) (")
        .and_then(|(_, rest)| rest.split_once('%'))
        .and_then(|(change, _)| change.parse().ok())
        .unwrap_or_else(|| panic!("no total change in: {stderr}"));
    assert!(
        total > 0.0 && total < RISE_PERCENT,
        "the planted SSR slowdown moved the total {total:+.3}%: keep it under {RISE_PERCENT}% (fewer units per node), or it no longer proves the workload threshold:\n{stderr}"
    );
    assert!(
        stderr.contains("rose past the threshold: ssr +"),
        "{stderr}"
    );
    assert!(stderr.contains(", ssr-hydratable +"), "{stderr}");
    for other in ["| dom |", "| universal |", "| check |"] {
        let row = stderr
            .lines()
            .find(|line| line.starts_with(other))
            .unwrap_or_else(|| panic!("no {other} row in: {stderr}"));
        assert!(row.ends_with("| +0.000% | holds |"), "{row}");
    }
}
