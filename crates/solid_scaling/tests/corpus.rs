//! The corpus regression gate (`src/corpus.rs`): the committed sample is well formed, the judge
//! fails a total that rose past the threshold over the base's (and only that), and in the
//! counter meter's build the gate holds on today's code against itself (the counters are
//! exact: +0.000%) and catches a planted constant-factor slowdown (`corpus-slowdown`: 8 units per
//! node of the taken-names scan, linear everywhere, which no catalog case fails for) against
//! today's measurement, as a pull request's job compares its head with its base
//! (`scripts/corpus-gate.sh`).
//!
//! The sample's files are the fetched corpus's (`node packages/compiler/scripts/corpus.mjs
//! fetch`): without them the gate's test says so and passes, unless
//! `SOLID_SCALING_REQUIRE_CORPUS` is set (CI sets it).

use solid_scaling::Meter;
use solid_scaling::corpus::{self, Counts, RISE_PERCENT};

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
    // Above the instruction counts' layout noise (about 0.4%).
    const { assert!(RISE_PERCENT > 0.4) };
    // `--tsv` writes what `--against` reads.
    assert_eq!(corpus::parse_counts(&corpus::write_counts(&past)), past);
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
    assert!(stderr.contains("rose past the threshold"), "{stderr}");
}
