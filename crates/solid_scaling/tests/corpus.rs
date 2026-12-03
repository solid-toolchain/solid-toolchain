//! The corpus regression gate (`src/corpus.rs`): the committed sample and baseline agree, the
//! judge fails a total that rose past the threshold (and a sample the baseline does not hold),
//! and in the counter meter's build the gate holds on today's code and catches a planted
//! constant-factor slowdown (`corpus-slowdown`: 8 units per node of the taken-names scan, linear
//! everywhere, which no catalog case fails for).
//!
//! The sample's files are the fetched corpus's (`node packages/compiler/scripts/corpus.mjs
//! fetch`): without them the gate's test says so and passes, unless
//! `SOLID_SCALING_REQUIRE_CORPUS` is set (CI sets it).

use solid_scaling::Meter;
use solid_scaling::corpus::{self, Counts, RISE_PERCENT};
use solid_scaling::workloads::Workload;

#[test]
fn the_sample_and_the_baseline_agree() {
    let sample = corpus::sample();
    assert!(!sample.is_empty());
    let baseline = corpus::committed_baseline();
    for meter in [Meter::Counters, Meter::Instructions] {
        let mut expected: Vec<(String, String, String)> = Vec::new();
        for workload in Workload::ALL {
            for file in &sample {
                expected.push((
                    meter.name().to_owned(),
                    workload.name().to_owned(),
                    file.label(),
                ));
            }
        }
        expected.sort();
        let recorded: Vec<(String, String, String)> = baseline
            .keys()
            .filter(|(other, _, _)| other == meter.name())
            .cloned()
            .collect();
        assert_eq!(
            recorded,
            expected,
            "corpus/baseline.tsv's {} lines are not the sample's (record them: solid-scaling corpus{} --record)",
            meter.name(),
            if meter == Meter::Instructions {
                " --instructions"
            } else {
                ""
            }
        );
    }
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
fn the_judge_fails_a_rise_past_the_threshold_and_a_sample_it_does_not_hold() {
    let baseline = counts(&[("a", 600_000), ("b", 400_000)]);
    let within = counts(&[("a", 600_000), ("b", 409_000)]);
    assert!(!corpus::judge(&baseline, Meter::Counters, &within).failed);
    let past = counts(&[("a", 600_000), ("b", 411_000)]);
    let judgement = corpus::judge(&baseline, Meter::Counters, &past);
    assert!(judgement.failed, "{}", judgement.summary);
    assert!(
        judgement.report.contains("| dom b | 400000 | 411000 |"),
        "{}",
        judgement.report
    );
    // A fall never fails (the work is less).
    let fell = counts(&[("a", 500_000), ("b", 400_000)]);
    assert!(!corpus::judge(&baseline, Meter::Counters, &fell).failed);
    // A file the baseline does not hold, or one it holds and today does not measure.
    let new = counts(&[("a", 600_000), ("b", 400_000), ("c", 1)]);
    assert!(corpus::judge(&baseline, Meter::Counters, &new).failed);
    let gone = counts(&[("a", 600_000)]);
    assert!(corpus::judge(&baseline, Meter::Counters, &gone).failed);
    // The other meter's lines are not this one's.
    assert!(!corpus::judge(&baseline, Meter::Instructions, &Counts::new()).failed);
    // Above the instruction counts' layout noise (about 0.4%).
    const { assert!(RISE_PERCENT > 0.4) };
    // Recording one meter keeps the other's lines.
    let both: Counts = baseline
        .iter()
        .map(|((_, workload, file), count)| {
            (
                ("instructions".to_owned(), workload.clone(), file.clone()),
                *count * 10,
            )
        })
        .chain(baseline.clone())
        .collect();
    let recorded = corpus::parse_baseline(&corpus::record(&both, Meter::Counters, &past));
    assert_eq!(
        recorded
            .iter()
            .filter(|((meter, _, _), _)| meter == "instructions")
            .count(),
        2
    );
    assert_eq!(
        recorded[&("counters".to_owned(), "dom".to_owned(), "b".to_owned())],
        411_000
    );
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
    let run = |mutant: Option<&str>| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_solid-scaling"));
        command.arg("corpus");
        if let Some(mutant) = mutant {
            command.env("SOLID_SCALING_MUTANT", mutant);
        }
        let output = command.output().expect("solid-scaling runs");
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    let (status, stderr) = run(None);
    eprintln!("{stderr}");
    assert_eq!(
        status,
        Some(0),
        "the corpus gate fails on today's code:\n{stderr}"
    );
    let (status, stderr) = run(Some("corpus-slowdown"));
    assert_eq!(status, Some(1), "the planted slowdown passed:\n{stderr}");
    assert!(stderr.contains("rose past the threshold"), "{stderr}");
}
