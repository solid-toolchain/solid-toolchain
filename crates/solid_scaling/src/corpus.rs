//! The corpus regression gate: what the catalog cannot see. The catalog's shapes are built to
//! grow; a constant-factor slowdown on ordinary code (a pass twice as costly per node, a cache
//! that stopped hitting) leaves every shape linear. This gate compiles and checks a fixed sample
//! of real files under every workload, counts the work by the exact counters (the counter
//! meter's build) and, in the Valgrind job, by instructions, and fails when a meter's total rises
//! past [`RISE_PERCENT`] of the base's: the same sample measured on the pull request's base
//! commit, in the same job (`scripts/corpus-gate.sh`), so the threshold is each pull request's
//! own and nothing committed drifts. The report breaks the totals down by workload and by file.
//!
//! The sample (`corpus/sample.tsv`) names files of the real-world corpus
//! (`packages/compiler/corpus/sources.json`: permissive licenses, each source pinned to a commit)
//! by source and path, with each file's size and content hash. The files themselves are never
//! committed (the corpus's rule for third-party code): CI fetches the pinned sources
//! (`node packages/compiler/scripts/corpus.mjs fetch`, cached by `sources.json`) and the hash
//! proves each file is the one both sides count. `solid-scaling corpus-pick` writes the
//! sample from the fetched sources: in each source, the `.tsx` files of at least 200 bytes
//! sorted by size, the middle one of each of eight equal bands, so the sample spans small leaf
//! components to large pages in every codebase without one huge file dominating the totals.
//!
//! A measurement (`solid-scaling corpus --tsv <file>`, what `--against <file>` reads): `meter TAB
//! workload TAB file TAB count`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::Meter;
use crate::workloads::Workload;

/// How much a meter's total may rise over the base's before the gate fails, in percent. The
/// counters are exact (a rise is real work); the instruction totals move by up to about 0.4%
/// with code layout alone (measured on the compile benchmarks: unchanged passes moved that
/// much), so 1% stays above their noise.
pub const RISE_PERCENT: f64 = 1.0;

/// How many files the sample takes from each source.
pub const PER_SOURCE: usize = 8;

/// The smallest file the sample takes (a re-export or an empty module measures nothing).
pub const MIN_BYTES: usize = 200;

/// One file of the sample.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleFile {
    pub source: String,
    pub path: String,
    pub bytes: usize,
    pub hash: String,
}

impl SampleFile {
    /// `source/path`: the file's name in a measurement and the report.
    pub fn label(&self) -> String {
        format!("{}/{}", self.source, self.path)
    }
}

/// A sample file with its text.
pub struct Loaded {
    pub file: SampleFile,
    pub code: String,
}

pub fn sample_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/sample.tsv")
}

/// Where the fetched sources are: `SOLID_SCALING_CORPUS`, else the corpus's `.cache`.
pub fn cache() -> PathBuf {
    std::env::var_os("SOLID_SCALING_CORPUS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/compiler/corpus/.cache"),
        PathBuf::from,
    )
}

pub fn hash(code: &str) -> String {
    format!("{:016x}", xxhash_rust::xxh3::xxh3_64(code.as_bytes()))
}

/// The committed sample.
pub fn sample() -> Vec<SampleFile> {
    parse_sample(include_str!("../corpus/sample.tsv"))
}

pub fn parse_sample(text: &str) -> Vec<SampleFile> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [source, path, bytes, hash] = fields[..] else {
                panic!("corpus/sample.tsv: not `source path bytes hash`: {line}");
            };
            SampleFile {
                source: source.to_owned(),
                path: path.to_owned(),
                bytes: bytes.parse().expect("a size"),
                hash: hash.to_owned(),
            }
        })
        .collect()
}

/// The checkout of `source` in `cache` (`<source>@<commit>`, as `corpus.mjs fetch` names it),
/// when fetched completely.
fn checkout(cache: &Path, source: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(cache)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.split_once('@'))
                .is_some_and(|(name, _)| name == source)
                && path.join(".corpus-complete").exists()
        })
        .collect();
    found.sort();
    found.pop()
}

/// The sample's files, read from `cache` and checked against their hashes. `Err` names what is
/// missing or changed (the sources not fetched, or fetched at another commit).
pub fn load(cache: &Path) -> Result<Vec<Loaded>, String> {
    let mut loaded = Vec::new();
    let mut problems = Vec::new();
    for file in sample() {
        let Some(checkout) = checkout(cache, &file.source) else {
            problems.push(format!("{}: source not fetched", file.label()));
            continue;
        };
        match std::fs::read_to_string(checkout.join(&file.path)) {
            Ok(code) if hash(&code) == file.hash => loaded.push(Loaded { file, code }),
            Ok(code) => problems.push(format!(
                "{}: changed ({} bytes, hash {}; the sample has {} bytes, hash {})",
                file.label(),
                code.len(),
                hash(&code),
                file.bytes,
                file.hash
            )),
            Err(error) => problems.push(format!("{}: {error}", file.label())),
        }
    }
    if problems.is_empty() {
        Ok(loaded)
    } else {
        Err(format!(
            "the corpus sample is not available in {} (node packages/compiler/scripts/corpus.mjs fetch; a source moved to another commit: solid-scaling corpus-pick):\n  {}",
            cache.display(),
            problems.join("\n  ")
        ))
    }
}

/// The sample `corpus-pick` writes from the fetched sources (see the module documentation).
pub fn pick(cache: &Path) -> String {
    let mut checkouts: Vec<PathBuf> = std::fs::read_dir(cache)
        .unwrap_or_else(|error| panic!("{}: {error}", cache.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.join(".corpus-complete").exists())
        .collect();
    checkouts.sort();
    let mut text = String::from(
        "# The corpus regression gate's sample (crates/solid_scaling/src/corpus.rs): files of the\n\
         # pinned real-world sources (packages/compiler/corpus/sources.json, fetched into its\n\
         # .cache, never committed): source, path, bytes, xxh3 of the text. Written by\n\
         # `solid-scaling corpus-pick`: in each source the .tsx files of at least 200 bytes by\n\
         # size, the middle one of each of eight equal bands.\n",
    );
    for checkout in checkouts {
        let name = checkout.file_name().unwrap().to_string_lossy().into_owned();
        let source = name.split('@').next().unwrap().to_owned();
        let mut files = Vec::new();
        collect_tsx(&checkout, &checkout, &mut files);
        files.retain(|(bytes, _, _)| *bytes >= MIN_BYTES);
        files.sort();
        if files.is_empty() {
            continue;
        }
        // The middle of each of `PER_SOURCE` equal bands of the files by size: neither the
        // smallest nor the one largest file of a source weighs on the totals.
        let ranks = PER_SOURCE.min(files.len());
        let mut chosen: Vec<usize> = (0..ranks)
            .map(|rank| (2 * rank + 1) * files.len() / (2 * ranks))
            .collect();
        chosen.dedup();
        for at in chosen {
            let (bytes, path, code) = &files[at];
            let _ = writeln!(text, "{source}\t{path}\t{bytes}\t{}", hash(code));
        }
    }
    text
}

/// The `.tsx` files under `directory` (no `node_modules`, no dot directories, no declarations):
/// (bytes, path relative to `root`, text).
fn collect_tsx(root: &Path, directory: &Path, out: &mut Vec<(usize, String, String)>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            collect_tsx(root, &path, out);
        } else if name.ends_with(".tsx")
            && let Ok(code) = std::fs::read_to_string(&path)
        {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((code.len(), relative, code));
        }
    }
}

/// Counts by meter, workload and file label.
pub type Counts = BTreeMap<(String, String, String), u64>;

/// A measurement as `write_counts` writes it.
pub fn parse_counts(text: &str) -> Counts {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [meter, workload, file, count] = fields[..] else {
                panic!("a corpus measurement: not `meter workload file count`: {line}");
            };
            (
                (meter.to_owned(), workload.to_owned(), file.to_owned()),
                count.parse().expect("a count"),
            )
        })
        .collect()
}

/// A measurement (`--tsv`): one line per meter, workload and file.
pub fn write_counts(counts: &Counts) -> String {
    let mut text = String::from(
        "# A corpus measurement (crates/solid_scaling/src/corpus.rs): meter, workload, file of\n\
         # corpus/sample.tsv, count.\n",
    );
    for ((meter, workload, file), count) in counts {
        let _ = writeln!(text, "{meter}\t{workload}\t{file}\t{count}");
    }
    text
}

/// One meter's verdict on the head's counts against the base's.
pub struct Judgement {
    pub failed: bool,
    pub summary: String,
    pub report: String,
}

fn percent(today: u64, before: u64) -> f64 {
    (today as f64 - before as f64) * 100.0 / (before as f64).max(1.0)
}

/// `base`: the same sample measured on the base commit (its lines of the other meter ignored).
/// The totals are compared over the pairs both sides measured; a pair only one side measured (the
/// pull request changed the sample or the workloads) is listed, and does not fail the gate: its
/// cost has nothing to compare with.
pub fn judge(base: &Counts, meter: Meter, measured: &Counts) -> Judgement {
    let ours: Counts = base
        .iter()
        .filter(|((other, _, _), _)| other == meter.name())
        .map(|(key, count)| (key.clone(), *count))
        .collect();
    let missing: Vec<&(String, String, String)> = measured
        .keys()
        .filter(|key| !ours.contains_key(*key))
        .collect();
    let stale: Vec<&(String, String, String)> = ours
        .keys()
        .filter(|key| !measured.contains_key(*key))
        .collect();
    let common = |counts: &Counts| -> u64 {
        counts
            .iter()
            .filter(|(key, _)| ours.contains_key(*key) && measured.contains_key(*key))
            .map(|(_, count)| count)
            .sum()
    };
    let (before, today) = (common(&ours), common(measured));
    let rise = percent(today, before);
    let failed = rise > RISE_PERCENT;
    let summary = format!(
        "corpus ({}): {} file-workload pairs, total {before} (base) -> {today} (head) ({rise:+.3}%, fails past +{RISE_PERCENT}%){}{}",
        meter.name(),
        measured.len() - missing.len(),
        if missing.is_empty() {
            String::new()
        } else {
            format!(
                "; {} measured on the head only (not compared)",
                missing.len()
            )
        },
        if stale.is_empty() {
            String::new()
        } else {
            format!("; {} measured on the base only (not compared)", stale.len())
        }
    );
    let mut report = format!(
        "## Corpus gate ({})\n\n{} The total {}.\n\n| Workload | Base | Head | Change |\n|---|---:|---:|---:|\n",
        meter.name(),
        summary,
        if failed {
            "**rose past the threshold: fails**"
        } else {
            "holds"
        }
    );
    let mut by_workload: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let mut by_file: Vec<(i128, String, u64, u64)> = Vec::new();
    for (key, count) in measured {
        let Some(&old) = ours.get(key) else { continue };
        let entry = by_workload.entry(key.1.as_str()).or_default();
        entry.0 += old;
        entry.1 += count;
        by_file.push((
            i128::from(*count) - i128::from(old),
            format!("{} {}", key.1, key.2),
            old,
            *count,
        ));
    }
    for workload in Workload::ALL {
        if let Some((old, new)) = by_workload.get(workload.name()) {
            let _ = writeln!(
                report,
                "| {} | {old} | {new} | {:+.3}% |",
                workload.name(),
                percent(*new, *old)
            );
        }
    }
    by_file.sort_by_key(|(moved, name, _, _)| (std::cmp::Reverse(moved.abs()), name.clone()));
    report += "\n| Workload and file (the largest moves) | Base | Head | Change |\n|---|---:|---:|---:|\n";
    for (_, name, old, new) in by_file.iter().take(20) {
        let _ = writeln!(
            report,
            "| {name} | {old} | {new} | {:+.3}% |",
            percent(*new, *old)
        );
    }
    for key in missing.iter().take(20) {
        let _ = writeln!(report, "| {} {} | | head only | |", key.1, key.2);
    }
    for key in stale.iter().take(20) {
        let _ = writeln!(report, "| {} {} | base only | | |", key.1, key.2);
    }
    Judgement {
        failed,
        summary,
        report,
    }
}

/// Today's counts by the exact counters (the counter meter's build): each workload on each file,
/// once unmeasured (what runs once per process is no file's cost), then counted.
pub fn count_exact(files: &[Loaded]) -> Counts {
    let mut counts = Counts::new();
    for workload in Workload::ALL {
        for file in files {
            std::hint::black_box(workload.run(&file.code));
            let (measured, _) =
                crate::meter::counted(|| std::hint::black_box(workload.run(&file.code)));
            counts.insert(
                (
                    Meter::Counters.name().to_owned(),
                    workload.name().to_owned(),
                    file.file.label(),
                ),
                measured.counters,
            );
        }
    }
    counts
}
