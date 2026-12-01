//! The persistent cache's contract (`solid_project::cache`): a project loaded from a warm
//! store holds exactly what a project that parsed every file holds (summaries and their errors,
//! import records and their resolution, single-file and cross-module diagnostics with their
//! suggestions, uses), over every repository and corpus input, under other checks, and after
//! edits between the runs; a store that answers garbage or another file's bytes is a miss.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use solid_project::cache::{MemoryStore, Store};
use solid_project::config::Config;
use solid_project::{Checks, FileId, Project, RelativeResolver};

/// A store that counts its hits and misses.
#[derive(Default)]
struct Counting {
    inner: MemoryStore,
    hits: AtomicUsize,
    misses: AtomicUsize,
}

impl Store for Counting {
    fn get(&self, key: u128) -> Option<Vec<u8>> {
        let found = self.inner.get(key);
        let counter = if found.is_some() {
            &self.hits
        } else {
            &self.misses
        };
        counter.fetch_add(1, Ordering::Relaxed);
        found
    }

    fn put(&self, key: u128, value: Vec<u8>) {
        self.inner.put(key, value);
    }
}

fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "node_modules") {
                continue;
            }
            collect(&path, out);
        } else if path.extension().is_some_and(|ext| {
            ["jsx", "tsx", "js", "ts"].iter().any(|e| ext == *e)
                || (cfg!(feature = "tsrx") && ext == "tsrx")
        }) && !path.to_string_lossy().ends_with(".d.ts")
        {
            out.push(path);
        }
    }
}

/// Every JSX/TSX/JS/TS input of the repository (and the fetched corpus when present).
fn inputs() -> Vec<(String, String)> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut paths = Vec::new();
    for dir in [
        "crates/solid_diff/probes",
        "conformance",
        "packages/compiler/__tests__",
        "packages/compiler/corpus/.cache",
    ] {
        collect(&std::path::Path::new(root).join(dir), &mut paths);
    }
    let files: Vec<(String, String)> = paths
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            Some((path.to_string_lossy().into_owned(), text))
        })
        .collect();
    assert!(files.len() > 500, "{} inputs", files.len());
    files
}

fn load(
    files: &[(String, String)],
    checks: Option<Checks>,
    store: Option<Arc<dyn Store>>,
) -> Project<RelativeResolver> {
    let mut project = match checks {
        Some(checks) => Project::with_checks(RelativeResolver::default(), checks),
        None => Project::new(RelativeResolver::default()),
    };
    project.set_store(store);
    project.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    project
}

/// Everything the project holds of a file, printed.
fn state(project: &Project<RelativeResolver>, file: FileId) -> String {
    let graph = project.graph();
    let imports: Vec<String> = graph
        .imports(file)
        .map(|(record, target)| {
            let target = match target {
                solid_project::Target::File(to) => graph.path(to).unwrap_or("?").to_owned(),
                other => format!("{other:?}"),
            };
            format!("{record:?} -> {target}")
        })
        .collect();
    format!(
        "imports {imports:?}\nerror {:?}\nsummary {:?}\nsummary error {:?}\nlocal {:?}\ncross {:?}\nuses {:?}\ngenerated {:?}\nanalyzed {}",
        graph.error(file),
        project.summary(file).map(|summary| summary.encode()),
        project.summary_error(file),
        project.local_diagnostics(file),
        project.cross_diagnostics(file),
        project.uses(file),
        project.generated_spans(file),
        project.analysis(file).is_some(),
    )
}

fn assert_same(cold: &Project<RelativeResolver>, warm: &Project<RelativeResolver>) -> usize {
    let mut compared = 0;
    for file in cold.graph().files() {
        let path = cold.graph().path(file).unwrap();
        let other = warm.graph().file(path).expect("the same files");
        assert_eq!(state(cold, file), state(warm, other), "{path}");
        compared += 1;
    }
    assert_eq!(cold.graph().len(), warm.graph().len());
    compared
}

#[test]
fn a_warm_store_gives_what_parsing_gives() {
    let files = inputs();
    for checks in [
        Some(Checks::default()),
        Some({
            let mut config = Config::default();
            config.set_rule_flag("solid/reactivity=error").unwrap();
            config.set_rule_flag("solid/prefer-for=off").unwrap();
            config.checks()
        }),
        None,
    ] {
        let store = Arc::new(Counting::default());
        let cold = load(&files, checks.clone(), Some(store.clone()));
        assert_eq!(store.hits.load(Ordering::Relaxed), 0);
        let stored = store.inner.len();
        assert_eq!(stored, files.len());
        let warm = load(&files, checks.clone(), Some(store.clone()));
        assert_eq!(
            store.hits.load(Ordering::Relaxed),
            files.len(),
            "every file hit"
        );
        assert_eq!(store.inner.len(), stored, "nothing new stored");
        let plain = load(&files, checks.clone(), None);
        let compared = assert_same(&plain, &cold);
        assert_same(&plain, &warm);
        eprintln!("{compared} files compared");
    }
}

#[test]
fn edits_between_runs_and_other_checks_miss() {
    let files = inputs();
    let store = Arc::new(Counting::default());
    load(&files, Some(Checks::default()), Some(store.clone()));
    // Every tenth file edited (a body change, an export, a broken text) before the next run.
    let edited: Vec<(String, String)> = files
        .iter()
        .enumerate()
        .map(|(index, (path, text))| {
            let text = match index % 30 {
                0 => format!("{text}\n// edited\n"),
                10 => format!("{text}\nexport const addedByTheTest = 1;\n"),
                20 => format!("{text}\n)(\n"),
                _ => text.clone(),
            };
            (path.clone(), text)
        })
        .collect();
    let changed = files
        .iter()
        .zip(&edited)
        .filter(|(a, b)| a.1 != b.1)
        .count();
    let before = store.misses.load(Ordering::Relaxed);
    let warm = load(&edited, Some(Checks::default()), Some(store.clone()));
    assert_eq!(store.misses.load(Ordering::Relaxed) - before, changed);
    let plain = load(&edited, Some(Checks::default()), None);
    assert_same(&plain, &warm);

    // Other checks: nothing of the first run's entries is reused.
    let mut config = Config::default();
    config.set_rule_flag("solid/no-destructure=off").unwrap();
    let before = store.hits.load(Ordering::Relaxed);
    let other = load(&edited, Some(config.checks()), Some(store.clone()));
    assert_eq!(store.hits.load(Ordering::Relaxed), before);
    assert_same(&load(&edited, Some(config.checks()), None), &other);

    // `set_checks` back to the defaults: every file from the store.
    let mut project = other;
    let before = store.hits.load(Ordering::Relaxed);
    project.set_checks(Some(Checks::default()));
    assert_eq!(store.hits.load(Ordering::Relaxed) - before, edited.len());
    assert_same(&plain, &project);
}

/// A store that answers every key with the same bytes: another file's entry, then garbage.
struct Wrong(Vec<u8>);

impl Store for Wrong {
    fn get(&self, _: u128) -> Option<Vec<u8>> {
        Some(self.0.clone())
    }

    fn put(&self, _: u128, _: Vec<u8>) {}
}

#[test]
fn another_files_entry_or_garbage_is_a_miss() {
    let files = vec![
        (
            "/p/a.tsx".to_owned(),
            "import { createSignal } from \"solid-js\";\nexport const [a] = createSignal(0);\nexport function A(props) { const { x } = props; return <p>{x}</p>; }\n".to_owned(),
        ),
        (
            "/p/b.tsx".to_owned(),
            "import { a } from \"./a\";\nexport const B = () => <div class={a} />;\n".to_owned(),
        ),
    ];
    // `a.tsx`'s entry, captured.
    let capture = Arc::new(Capture::default());
    load(&files[..1], Some(Checks::default()), Some(capture.clone()));
    let entry = capture.0.lock().unwrap().pop().unwrap();
    let plain = load(&files, Some(Checks::default()), None);
    // Answered for every key: right for `a.tsx`, refused for `b.tsx` (another path).
    assert_same(
        &plain,
        &load(
            &files,
            Some(Checks::default()),
            Some(Arc::new(Wrong(entry.clone()))),
        ),
    );
    // The same path with another text: refused (the text's length and hash differ).
    let edited = vec![(files[0].0.clone(), files[0].1.replace("A(props)", "A(p)"))];
    assert_same(
        &load(&edited, Some(Checks::default()), None),
        &load(
            &edited,
            Some(Checks::default()),
            Some(Arc::new(Wrong(entry.clone()))),
        ),
    );
    // Truncated, extended, one byte flipped anywhere, garbage: misses, never other results.
    let mut damaged = vec![
        entry[..entry.len() - 1].to_vec(),
        [entry.clone(), vec![0]].concat(),
        vec![1, 2, 3, 255, 255, 255],
        Vec::new(),
    ];
    for at in 0..entry.len() {
        let mut flipped = entry.clone();
        flipped[at] ^= 0x41;
        damaged.push(flipped);
    }
    let single = load(&files[..1], Some(Checks::default()), None);
    for bytes in damaged {
        let warm = load(
            &files[..1],
            Some(Checks::default()),
            Some(Arc::new(Wrong(bytes))),
        );
        // A flipped byte inside a string can still decode to other text: the entry's own
        // checks (path, length, hash, every tag, the exact end) must refuse it or give the
        // same results.
        assert_same(&single, &warm);
    }
}

#[derive(Default)]
struct Capture(std::sync::Mutex<Vec<Vec<u8>>>);

impl Store for Capture {
    fn get(&self, _: u128) -> Option<Vec<u8>> {
        None
    }

    fn put(&self, _: u128, value: Vec<u8>) {
        self.0.lock().unwrap().push(value);
    }
}
