//! [`Packages`]: loading the files a resolver names but the project does not hold.

use std::path::Path;
use std::sync::Arc;

use oxc_allocator::Allocator;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_project::{FileId, ImportKind, ImportRecord, Project, Resolver, Summary, Update};

use crate::resolver::in_node_modules;

/// What a host wants done with a file the resolver named outside `node_modules`.
pub enum Source {
    /// A project file: add it with this text (it is checked like the others).
    Project(String),
    /// Summarize it like a package's file (no checks): a workspace file outside the checked
    /// directory, an ignored one.
    Library,
    /// Leave the import unresolved.
    Skip,
}

/// A package's module as the project holds it: the specifiers its summary forwards from and
/// its summary (`None` for a `.d.ts`, which stays opaque).
struct Library {
    imports: Vec<ImportRecord>,
    summary: Option<Summary>,
}

/// The package files (and not-yet-loaded workspace files) a [`Project`]'s imports resolve to,
/// loaded lazily and kept bounded.
///
/// [`Packages::load`] follows, from the given files, every import whose resolver answered a
/// path the project does not hold (`ModuleGraph::unloaded`):
///
/// - a file under `node_modules` is a *library*: read, summarized with
///   `solid_summary::summarize` (D8: its exports and their kinds, read from what the package
///   publishes; no analysis, no checks, no diagnostics) and added with
///   [`Project::set_module`] with only the specifiers its summary forwards from, so its
///   re-exports and stars resolve and nothing else is followed. A `.d.ts` is added without a
///   summary (queries answer `Opaque`).
/// - any other file goes to the host's `classify`: a project file to check, a library, or
///   nothing.
///
/// Only what project files import (type-only imports excepted) is loaded, then transitively
/// what loaded libraries re-export. Summaries are cached by (path, package version), so a
/// library dropped by [`Packages::prune`] and needed again, or loaded again after an
/// invalidation, is not read or summarized twice.
#[derive(Default)]
pub struct Packages {
    /// Libraries in the project, by path.
    loaded: FxHashMap<String, FileId>,
    cache: FxHashMap<(String, String), Arc<Library>>,
    /// Per directory: the version of the package it belongs to.
    versions: FxHashMap<String, String>,
}

impl Packages {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `path` is a library this loader added (not a project file to check or report).
    pub fn is_library(&self, path: &str) -> bool {
        self.loaded.contains_key(path)
    }

    /// How many libraries the project holds.
    pub fn len(&self) -> usize {
        self.loaded.len()
    }

    pub fn is_empty(&self) -> bool {
        self.loaded.is_empty()
    }

    /// Loads what the imports of `from` (and, transitively, of what it loads) name and the
    /// project does not hold; returns each edit's update, in order.
    pub fn load<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        from: impl IntoIterator<Item = FileId>,
        classify: impl FnMut(&str) -> Source,
    ) -> Vec<Update> {
        self.load_inner(project, from, classify, None)
    }

    /// [`Packages::load`] for project files only: the files whose imports name libraries are
    /// returned instead, for a later [`Packages::load`] (a language server publishing an open
    /// document's first diagnostics before reading its packages).
    pub fn load_deferring<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        from: impl IntoIterator<Item = FileId>,
        classify: impl FnMut(&str) -> Source,
    ) -> (Vec<Update>, Vec<FileId>) {
        let mut deferred = Vec::new();
        let updates = self.load_inner(project, from, classify, Some(&mut deferred));
        deferred.sort_unstable();
        deferred.dedup();
        (updates, deferred)
    }

    fn load_inner<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        from: impl IntoIterator<Item = FileId>,
        mut classify: impl FnMut(&str) -> Source,
        mut deferred: Option<&mut Vec<FileId>>,
    ) -> Vec<Update> {
        let mut updates = Vec::new();
        let mut queue: Vec<FileId> = from.into_iter().collect();
        let mut tried: FxHashSet<String> = FxHashSet::default();
        while !queue.is_empty() {
            let mut project_files: Vec<(String, String)> = Vec::new();
            let mut libraries: Vec<String> = Vec::new();
            let graph = project.graph();
            for file in queue.drain(..) {
                let Some(path) = graph.path(file) else {
                    continue;
                };
                let library = self.loaded.contains_key(path);
                for (record, answer) in graph.unloaded(file) {
                    if record.kind == ImportKind::TypeOnly || graph.file(answer).is_some() {
                        continue;
                    }
                    if let Some(deferred) = deferred.as_deref_mut()
                        && (library || in_node_modules(answer))
                    {
                        deferred.push(file);
                        continue;
                    }
                    if !tried.insert(answer.to_owned()) {
                        continue;
                    }
                    if library || in_node_modules(answer) {
                        libraries.push(answer.to_owned());
                    } else {
                        match classify(answer) {
                            Source::Project(text) => project_files.push((answer.to_owned(), text)),
                            Source::Library => libraries.push(answer.to_owned()),
                            Source::Skip => {}
                        }
                    }
                }
            }
            if !project_files.is_empty() {
                let update = project.update_many(
                    project_files
                        .iter()
                        .map(|(path, text)| (path.as_str(), text.as_str())),
                );
                updates.push(update);
                queue.extend(
                    project_files
                        .iter()
                        .filter_map(|(path, _)| project.graph().file(path)),
                );
            }
            if !libraries.is_empty() {
                let modules: Vec<(String, Vec<ImportRecord>, Option<Summary>)> = self
                    .libraries(libraries)
                    .into_iter()
                    .map(|(path, library)| (path, library.imports.clone(), library.summary.clone()))
                    .collect();
                let paths: Vec<String> = modules.iter().map(|(path, ..)| path.clone()).collect();
                updates.push(project.set_modules(modules));
                for path in paths {
                    if let Some(file) = project.graph().file(&path) {
                        queue.push(file);
                        self.loaded.insert(path, file);
                    }
                }
            }
        }
        updates
    }

    /// Removes the libraries nothing imports any more (after edits removed their importers),
    /// repeatedly, so a chain of re-exports goes with its head.
    pub fn prune<R: Resolver>(&mut self, project: &mut Project<R>) -> Vec<Update> {
        let mut updates = Vec::new();
        loop {
            let graph = project.graph();
            let mut orphans: Vec<String> = self
                .loaded
                .iter()
                .filter(|&(path, &file)| {
                    graph.path(file) != Some(path.as_str()) || graph.importers(file).is_empty()
                })
                .map(|(path, _)| path.clone())
                .collect();
            if orphans.is_empty() {
                return updates;
            }
            orphans.sort_unstable();
            for path in orphans {
                self.loaded.remove(&path);
                if let Some(update) = project.remove(&path) {
                    updates.push(update);
                }
            }
        }
    }

    /// Forgets the packages' versions read so far (after packages were installed or updated):
    /// summaries stay cached by (path, version), so an updated package is read again.
    pub fn forget_versions(&mut self) {
        self.versions.clear();
    }

    /// The libraries at `paths`: from the cache by (path, version), the others read and
    /// summarized on every core. A file that does not read is left out.
    fn libraries(&mut self, paths: Vec<String>) -> Vec<(String, Arc<Library>)> {
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for path in paths {
            let key = (path.clone(), self.version(&path));
            match self.cache.get(&key) {
                Some(library) => found.push((path, Arc::clone(library))),
                None => missing.push(key),
            }
        }
        let read = parallel_map(&missing, |(path, _)| read_library(path));
        for (key, library) in missing.into_iter().zip(read) {
            if let Some(library) = library {
                let library = Arc::new(library);
                self.cache.insert(key.clone(), Arc::clone(&library));
                found.push((key.0, library));
            }
        }
        found
    }

    /// The `version` of the nearest `package.json` above `path` that has one (empty when none).
    fn version(&mut self, path: &str) -> String {
        let mut visited = Vec::new();
        let mut directory = Path::new(path).parent();
        let mut version = String::new();
        while let Some(current) = directory {
            let key = current.to_string_lossy().into_owned();
            if let Some(found) = self.versions.get(&key) {
                version = found.clone();
                break;
            }
            visited.push(key);
            if let Ok(text) = std::fs::read_to_string(current.join("package.json"))
                && let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text)
                && let Some(found) = manifest.get("version").and_then(|v| v.as_str())
            {
                version = found.to_owned();
                break;
            }
            directory = current.parent();
        }
        for directory in visited {
            self.versions.insert(directory, version.clone());
        }
        version
    }
}

/// A package module larger than this is held without a summary (queries answer `Opaque`):
/// bundled tools (`typescript.js`, 9 MB; a bundler's chunk) hold no Solid facts, and parsing
/// them was most of a load's memory.
pub const MAX_LIBRARY_BYTES: u64 = 1024 * 1024;

/// `f` over `items` on every core (`SOLID_PROJECT_THREADS` sets the count, as for the store),
/// results in order.
fn parallel_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let threads = std::env::var("SOLID_PROJECT_THREADS")
        .ok()
        .and_then(|threads| threads.parse::<usize>().ok())
        .filter(|&threads| threads > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |threads| threads.get()))
        .min(items.len());
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<(usize, U)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(index) else {
                            break;
                        };
                        done.push((index, f(item)));
                    }
                    done
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a worker panicked"))
            .collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn read_library(path: &str) -> Option<Library> {
    if [".d.ts", ".d.mts", ".d.cts"]
        .iter()
        .any(|extension| path.ends_with(extension))
    {
        return Some(Library {
            imports: Vec::new(),
            summary: None,
        });
    }
    let opaque = Library {
        imports: Vec::new(),
        summary: None,
    };
    if std::fs::metadata(path).ok()?.len() > MAX_LIBRARY_BYTES {
        return Some(opaque);
    }
    let text = std::fs::read_to_string(path).ok()?;
    let Ok(summary) = solid_summary::summarize(&text, path) else {
        return Some(Library {
            imports: Vec::new(),
            summary: None,
        });
    };
    let forwarded: FxHashSet<&str> = summary.forwarded_specifiers().into_iter().collect();
    let allocator = Allocator::default();
    let imports = solid_project::scan_imports(&allocator, path, &text)
        .unwrap_or_default()
        .into_iter()
        .filter(|record| {
            record.kind != ImportKind::Dynamic && forwarded.contains(record.specifier.as_str())
        })
        .collect();
    Some(Library {
        imports,
        summary: Some(summary),
    })
}
