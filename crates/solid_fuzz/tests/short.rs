//! The gate: a fixed seed and a fixed number of iterations, generated and mutated, on the gate
//! tasks. Every outcome must have the properties of `solid_fuzz::properties`.
#![cfg(feature = "harness")]

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use solid_diff::inputs::{discover, walks_directory};
use solid_diff::{Input, InputKind, package_dir};
use solid_fuzz::{Config, Mode, gate_tasks, is_seed, run};

const SEED: u64 = 0x5eed;
const ITERATIONS: u64 = 2_000;

/// Iterations of this run that violate a property today, each written up in `findings/`. A new
/// violation fails the gate; so does a listed one that no longer violates (remove it from the
/// list).
const KNOWN: &[(u64, &str)] = &[];

const FETCH_HELP: &str = "From the repository root, move any damaged checkout out of \
    packages/compiler/corpus/.cache, then run `node packages/compiler/scripts/corpus.mjs fetch`. \
    You can also symlink packages/compiler/corpus/.cache to a complete cache for these pins.";

#[derive(Deserialize)]
struct CorpusManifest {
    sources: Vec<CorpusSource>,
}

#[derive(Deserialize)]
struct CorpusSource {
    name: String,
    rev: String,
}

#[derive(Deserialize)]
struct CorpusLedger {
    rev: String,
    files: BTreeMap<String, IgnoredAny>,
}

fn read_json<T: DeserializeOwned>(path: &Path) -> T {
    let text = fs::read_to_string(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn assert_corpus_complete(inputs: &[Input]) {
    let corpus = package_dir().join("corpus");
    let cache = corpus.join(".cache");
    let manifest: CorpusManifest = read_json(&corpus.join("sources.json"));
    let jsx: HashSet<_> = inputs
        .iter()
        .filter(|input| input.kind == InputKind::Jsx && input.path.starts_with(&cache))
        .map(|input| input.path.as_path())
        .collect();

    for source in manifest.sources {
        let ledger: CorpusLedger = read_json(&corpus.join(format!("ledger/{}.json", source.name)));
        assert_eq!(
            ledger.rev, source.rev,
            "the corpus ledger for {} must match sources.json; refresh it with \
             `node packages/compiler/scripts/corpus.mjs run --update --source {}` after fetching",
            source.name, source.name,
        );
        // Match corpus/lib.js's checkoutDir. Compare paths before the mutation size filter:
        // the ledger has no byte lengths, so a missing JSX file could have been a seed.
        let checkout = cache.join(format!("{}@{}", source.name, &source.rev[..12]));
        let expected: Vec<_> = ledger
            .files
            .keys()
            .filter(|file| {
                let (dirs, name) = file.rsplit_once('/').unwrap_or(("", file));
                !name.starts_with('.')
                    && (name.ends_with(".jsx") || name.ends_with(".tsx"))
                    && (dirs.is_empty() || dirs.split('/').all(walks_directory))
            })
            .collect();
        let missing: Vec<_> = expected
            .iter()
            .filter(|file| !jsx.contains(checkout.join(file).as_path()))
            .collect();
        assert!(
            missing.is_empty(),
            "incomplete fuzz corpus cache for {}: discovered {}/{} pinned JSX files \
             (first missing: {}). {FETCH_HELP}",
            checkout.display(),
            expected.len() - missing.len(),
            expected.len(),
            missing.first().map_or("", |file| file.as_str()),
        );
        assert!(
            fs::read_to_string(checkout.join(".corpus-complete"))
                .is_ok_and(|rev| rev == source.rev),
            "missing or invalid corpus completion marker in {}. {FETCH_HELP}",
            checkout.display(),
        );
    }
}

#[test]
fn a_short_run_violates_no_property() {
    let known = KNOWN;
    let tasks = gate_tasks();
    let inputs = discover();
    assert_corpus_complete(&inputs);
    let seeds: Vec<_> = inputs.into_iter().filter(is_seed).collect();
    assert!(seeds.len() > 1_000, "only {} seeds", seeds.len());
    let config = Config {
        seed: SEED,
        start: 0,
        iterations: ITERATIONS,
        threads: std::thread::available_parallelism().map_or(4, usize::from),
        mode: Mode::Both,
        tasks: &tasks,
        seeds: &seeds,
    };
    let (stats, findings) = run(&config);
    eprintln!("{stats:?}");
    let new: Vec<String> = findings
        .iter()
        .filter(|finding| !known.iter().any(|(index, _)| *index == finding.index))
        .map(|finding| match &finding.outcome {
            Err(panic) => format!("#{} panicked: {panic}", finding.index),
            Ok(differences) => format!(
                "#{} {} [{}]\n{}",
                finding.index, differences[0].task, differences[0].field, finding.input.source
            ),
        })
        .collect();
    assert!(new.is_empty(), "{}", new.join("\n\n"));
    for (index, file) in known {
        assert!(
            findings.iter().any(|finding| finding.index == *index),
            "#{index} no longer violates a property: remove it from the known list, and move findings/{file} into \
             solid_diff's probes"
        );
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("findings")
            .join(file);
        assert!(path.exists(), "{}", path.display());
    }
    // The run reaches the rebuild: modules it compiles itself, not only refusals and errors.
    assert_eq!(stats.iterations, ITERATIONS);
    assert!(stats.rebuilt_dom >= 500, "{stats:?}");
    assert!(stats.rebuilt_ssr >= 500, "{stats:?}");
    // The properties reach the rebuild's outputs and compare spans.
    assert!(stats.outputs_checked >= 10_000, "{stats:?}");
    assert!(stats.spans_compared >= 1_000, "{stats:?}");
}
