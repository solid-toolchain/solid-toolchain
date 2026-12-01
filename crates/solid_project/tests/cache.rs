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

/// The entries of a store that checks a `.tsrx` file's fixes on load (`solid-check`) and of one
/// that checks them on request (`solid-lsp`) are shared: either reads the other's entries and
/// offers the fixes a store without a cache offers, and a fix checked on load is not checked
/// again.
#[cfg(feature = "tsrx")]
#[test]
fn fixes_checked_on_request_or_on_load_share_entries() {
    let files: Vec<(String, String)> = inputs()
        .into_iter()
        .filter(|(path, _)| path.ends_with(".tsrx"))
        .collect();
    assert!(files.len() >= 80, "{} .tsrx inputs", files.len());
    let project = |on_request: bool, store: Option<Arc<dyn Store>>| {
        let mut project = Project::with_checks(RelativeResolver::default(), Checks::default());
        project.set_fix_checks_on_request(on_request);
        project.set_store(store);
        project.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        project
    };
    let offered = |project: &Project<RelativeResolver>| -> Vec<String> {
        files
            .iter()
            .map(|(path, _)| {
                let file = project.graph().file(path).unwrap();
                let diagnostics = project.diagnostics(file);
                format!("{path} {:?}", project.fixes_of(file, &diagnostics))
            })
            .collect()
    };
    let plain = project(false, None);
    let expected = offered(&plain);
    for writer_on_request in [false, true] {
        let store = Arc::new(Counting::default());
        project(writer_on_request, Some(store.clone()));
        let reader = project(!writer_on_request, Some(store.clone()));
        assert_eq!(store.hits.load(Ordering::Relaxed), files.len());
        assert_eq!(offered(&reader), expected);
        if !writer_on_request {
            // Checked when the writer processed them: none is loaded again.
            assert_eq!(reader.fix_loads(), plain.fix_loads());
        }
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

/// A disk in memory, as a project's [`solid_project::Reader`] sees it.
#[derive(Default)]
struct Disk(std::sync::Mutex<std::collections::HashMap<String, String>>);

impl Disk {
    fn of(files: &[(String, String)]) -> Arc<Disk> {
        let disk = Disk::default();
        for (path, text) in files {
            disk.write(path, text);
        }
        Arc::new(disk)
    }

    fn write(&self, path: &str, text: &str) {
        self.0
            .lock()
            .unwrap()
            .insert(solid_project::normalize_path(path), text.to_owned());
    }

    fn reader(self: &Arc<Self>) -> solid_project::Reader {
        let disk = Arc::clone(self);
        Arc::new(move |path: &str| disk.0.lock().unwrap().get(path).cloned())
    }
}

/// `files` handed to a batch load by their digests (what a host whose files are unchanged since
/// they were last read gives), read through `disk` when needed.
fn load_unread(
    files: &[(String, String)],
    checks: Option<Checks>,
    store: Option<Arc<dyn Store>>,
    disk: &Arc<Disk>,
) -> Project<RelativeResolver> {
    let mut project = match checks {
        Some(checks) => Project::with_checks(RelativeResolver::default(), checks),
        None => Project::new(RelativeResolver::default()),
    };
    project.set_store(store);
    project.set_reader(Some(disk.reader()));
    project.update_many_contents(files.iter().map(|(path, text)| {
        (
            path.clone(),
            solid_project::Contents::Unread(solid_project::cache::Digest::of(text)),
        )
    }));
    project
}

/// Files loaded unread (by digest) hold what parsing every text gives: from a warm store without
/// reading a file, from a cold one (or another checks' store) by reading each through the
/// reader; their texts read on request equal the files'.
#[test]
fn files_loaded_unread_give_what_parsing_gives() {
    let files = inputs();
    let disk = Disk::of(&files);
    for checks in [Some(Checks::default()), None] {
        let store = Arc::new(Counting::default());
        let plain = load(&files, checks.clone(), None);
        // Cold: every file read (a miss), its results stored by digest.
        let reads = Arc::new(AtomicUsize::new(0));
        let counting: solid_project::Reader = {
            let (reader, reads) = (disk.reader(), Arc::clone(&reads));
            Arc::new(move |path: &str| {
                reads.fetch_add(1, Ordering::Relaxed);
                reader(path)
            })
        };
        let mut cold = load_unread(&files, checks.clone(), Some(store.clone()), &disk);
        assert_same(&plain, &cold);
        assert_eq!(store.inner.len(), files.len());
        // Warm: nothing read to load.
        let warm = {
            let mut project = match checks.clone() {
                Some(checks) => Project::with_checks(RelativeResolver::default(), checks),
                None => Project::new(RelativeResolver::default()),
            };
            project.set_store(Some(store.clone()));
            project.set_reader(Some(Arc::clone(&counting)));
            project.update_many_contents(files.iter().map(|(path, text)| {
                (
                    path.clone(),
                    solid_project::Contents::Unread(solid_project::cache::Digest::of(text)),
                )
            }));
            project
        };
        assert_eq!(
            reads.load(Ordering::Relaxed),
            0,
            "a warm load reads nothing"
        );
        // `analysis` reads the text (`assert_same` asks for it on every file).
        assert_same(&plain, &warm);
        for (path, text) in &files {
            let file = warm
                .graph()
                .file(&solid_project::normalize_path(path))
                .unwrap();
            assert_eq!(warm.text(file), Some(text.as_str()), "{path}");
        }
        // A load of the same digests again: current, nothing reprocessed or read.
        let before = (
            reads.load(Ordering::Relaxed),
            store.hits.load(Ordering::Relaxed),
        );
        let again = cold.update_many_contents(files.iter().map(|(path, text)| {
            (
                path.clone(),
                solid_project::Contents::Unread(solid_project::cache::Digest::of(text)),
            )
        }));
        assert!(again.dirty.files.len() <= files.len());
        assert_eq!(store.hits.load(Ordering::Relaxed), before.1);
        assert_same(&plain, &cold);
    }
}

/// A file loaded unread whose text on disk changed afterwards (a write after the host's stat):
/// its text is not taken for the one its results are for, `read_unread` takes it as an edit,
/// `set_checks` and `rename` too; without a reader, a miss is skipped. Every outcome equals a
/// project that parsed the texts it ends with.
#[test]
fn files_changed_after_an_unread_load_are_edits() {
    let state = (
        "/p/state.ts".to_owned(),
        "import { createSignal } from \"solid-js\";\nexport const [count] = createSignal(0);\n"
            .to_owned(),
    );
    let app = (
        "/p/app.tsx".to_owned(),
        "import { count } from \"./state\";\nexport function App(props) { const { a } = props; return <div class={count}>{a}</div>; }\n".to_owned(),
    );
    let files = vec![state.clone(), app.clone()];
    let value = "export const count = 1;\n";
    let edited = vec![(state.0.clone(), value.to_owned()), app.clone()];
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    // Stored by a first load.
    load(&files, Some(Checks::default()), Some(store.clone()));

    // From the store, then the file changes on disk.
    let disk = Disk::of(&files);
    let mut project = load_unread(&files, Some(Checks::default()), Some(store.clone()), &disk);
    disk.write(&state.0, value);
    let file = project.graph().file(&state.0).unwrap();
    assert_eq!(project.text(file), None, "not the text its results are for");
    let app_file = project.graph().file(&app.0).unwrap();
    let updates = project.read_unread(&[file, app_file]);
    assert_eq!(updates.len(), 1);
    assert!(
        updates[0].dirty.files.contains(&app_file),
        "its importer rechecked"
    );
    assert_eq!(project.text(file), Some(value));
    assert_same(&load(&edited, Some(Checks::default()), None), &project);

    // `set_checks` with a cold store for the new checks: the changed file is read and taken as
    // an edit, the others read and checked.
    let mut config = Config::default();
    config.set_rule_flag("solid/no-destructure=off").unwrap();
    let disk = Disk::of(&files);
    let mut project = load_unread(&files, Some(Checks::default()), Some(store.clone()), &disk);
    disk.write(&state.0, value);
    project.set_checks(Some(config.checks()));
    assert_same(&load(&edited, Some(config.checks()), None), &project);

    // `rename` of a file not read yet: read where it is now, an edit if it changed.
    let disk = Disk::of(&files);
    let mut project = load_unread(&files, Some(Checks::default()), Some(store.clone()), &disk);
    disk.write("/p/state2.ts", value);
    let update = project.rename(&state.0, "/p/state2.ts").unwrap();
    assert!(!update.dirty.files.is_empty());
    let renamed = vec![("/p/state2.ts".to_owned(), value.to_owned()), app.clone()];
    assert_same(&load(&renamed, Some(Checks::default()), None), &project);

    // An editor's text for a file loaded unread: an `update` with the same text is current, with
    // another text an edit.
    let disk = Disk::of(&files);
    let mut project = load_unread(&files, Some(Checks::default()), Some(store.clone()), &disk);
    let same = project.update(&app.0, &app.1);
    assert!(same.change.edges.is_empty());
    project.update(&state.0, value);
    assert_same(&load(&edited, Some(Checks::default()), None), &project);

    // A miss without a reader (or an unreadable file): not added.
    let empty: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let mut project = Project::with_checks(RelativeResolver::default(), Checks::default());
    project.set_store(Some(empty));
    project.update_many_contents(files.iter().map(|(path, text)| {
        (
            path.clone(),
            solid_project::Contents::Unread(solid_project::cache::Digest::of(text)),
        )
    }));
    assert_eq!(project.graph().len(), 0);
}
