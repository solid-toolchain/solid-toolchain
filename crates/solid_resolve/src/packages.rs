//! [`Packages`]: loading the files a resolver names but the project does not hold.

use std::path::Path;
use std::sync::Arc;

use oxc_allocator::Allocator;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_project::cache::Store;
use solid_project::{
    FileId, ImportKind, ImportRecord, Imported, Project, Resolved, Resolver, Summary, Update,
};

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
    /// Files that did not read (a dangling link): not asked for again on every demand until
    /// [`Packages::forget_versions`].
    unreadable: FxHashSet<String>,
    /// Where summaries are kept across processes ([`Packages::set_store`]).
    store: Option<Arc<dyn Store>>,
}

impl Packages {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps the summaries of the modules it reads in `store` (a persistent cache:
    /// `solid_cache::DiskCache`), keyed by the module's path, its package's version and its
    /// text ([`solid_project::cache::module_key`]), and takes them from there instead of
    /// summarizing a module again. `None` turns it off.
    pub fn set_store(&mut self, store: Option<Arc<dyn Store>>) {
        self.store = store;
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

    /// The demand-driven load: [`Packages::load`] for what the files' imports name outside
    /// `node_modules` (project files to check, through `classify`, level by level as there),
    /// then only what a question needs ([`Packages::load_demanded`]). The cross-module rules
    /// then answer exactly as with [`Packages::load`] (every import resolved, every module the
    /// resolver names loaded), and a package module no rule's resolution steps through is
    /// never read. With a lazy resolver (`ResolveOptions::lazy`), the files' non-relative
    /// imports are worked out only when a question steps through them as well.
    pub fn load_lazy<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        from: impl IntoIterator<Item = FileId>,
        mut classify: impl FnMut(&str) -> Source,
    ) -> Vec<Update> {
        let mut deferred = Vec::new();
        let mut updates = self.load_inner(project, from, &mut classify, Some(&mut deferred));
        updates.extend(self.load_demanded(project, classify));
        updates
    }

    /// Loads what the project's questions stepped through and found unresolved
    /// ([`Project::take_demand`], which works out the deferred imports among them): a module
    /// under `node_modules` or one a library re-exports from as a library (what
    /// [`Packages::load`] would load), any other file through `classify` (a project file, with
    /// what its relative imports name, as [`Packages::load`] loads it). Adding them dirties
    /// their importers, whose cross-module rules run again and may need the next module of a
    /// re-export chain, so this repeats until nothing more is wanted.
    pub fn load_demanded<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        mut classify: impl FnMut(&str) -> Source,
    ) -> Vec<Update> {
        let mut updates = Vec::new();
        let mut tried: FxHashSet<String> = FxHashSet::default();
        loop {
            let demand = project.take_demand();
            updates.extend(demand.updates);
            let graph = project.graph();
            let mut libraries: Vec<String> = Vec::new();
            let mut files: Vec<(String, String)> = Vec::new();
            for (importer, answer) in demand.modules {
                if !tried.insert(answer.clone()) {
                    continue;
                }
                let library = graph
                    .path(importer)
                    .is_some_and(|path| self.loaded.contains_key(path));
                if library || in_node_modules(&answer) {
                    if !self.unreadable.contains(&answer) {
                        libraries.push(answer);
                    }
                    continue;
                }
                match classify(&answer) {
                    Source::Project(text) => files.push((answer, text)),
                    Source::Library => libraries.push(answer),
                    Source::Skip => {}
                }
            }
            let mut progressed = false;
            if !files.is_empty() {
                updates.push(
                    project.update_many(
                        files
                            .iter()
                            .map(|(path, text)| (path.as_str(), text.as_str())),
                    ),
                );
                let added: Vec<FileId> = files
                    .iter()
                    .filter_map(|(path, _)| project.graph().file(path))
                    .collect();
                progressed |= !added.is_empty();
                // What their relative imports name, as a load follows it.
                let mut deferred = Vec::new();
                updates.extend(self.load_inner(project, added, &mut classify, Some(&mut deferred)));
            }
            if !libraries.is_empty() {
                libraries.sort_unstable();
                libraries.dedup();
                let (update, added) = self.add_libraries(project, libraries);
                if !added.is_empty() {
                    progressed = true;
                    updates.push(update);
                }
            }
            if !progressed {
                // Nothing new: asking again would want the same files.
                return updates;
            }
        }
    }

    /// What `importer` gets from `specifier` under `imported` ([`Project::resolve_import`]),
    /// after working out and loading what the answer steps through
    /// ([`Project::demand_import`], [`Packages::load_demanded`], `classify` as there): the
    /// answer with every import resolved and every module the resolver names loaded (a hover
    /// on an imported binding). The updates of the loads, whose dirty files a host rechecks as
    /// for any edit.
    pub fn resolve_import<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        importer: FileId,
        specifier: &str,
        imported: &Imported,
        mut classify: impl FnMut(&str) -> Source,
    ) -> (Resolved, Vec<Update>) {
        let mut updates = Vec::new();
        loop {
            let resolved = project.demand_import(importer, specifier, imported);
            let loaded = self.load_demanded(project, &mut classify);
            if loaded.is_empty() {
                return (resolved, updates);
            }
            updates.extend(loaded);
        }
    }

    /// Reads (or takes from the cache) and adds the libraries at `paths` in one batch; the
    /// update and the files added.
    fn add_libraries<R: Resolver>(
        &mut self,
        project: &mut Project<R>,
        paths: Vec<String>,
    ) -> (Update, Vec<FileId>) {
        let modules: Vec<(String, Vec<ImportRecord>, Option<Summary>)> = self
            .libraries(paths)
            .into_iter()
            .map(|(path, library)| (path, library.imports.clone(), library.summary.clone()))
            .collect();
        let paths: Vec<String> = modules.iter().map(|(path, ..)| path.clone()).collect();
        let update = project.set_modules(modules);
        let mut added = Vec::new();
        for path in paths {
            if let Some(file) = project.graph().file(&path) {
                added.push(file);
                self.loaded.insert(path, file);
            }
        }
        (update, added)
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
            if deferred.is_none() {
                // Everything: imports the resolver deferred are worked out first.
                for &file in &queue {
                    let specifiers: Vec<String> = project
                        .graph()
                        .deferred(file)
                        .filter(|record| {
                            !matches!(record.kind, ImportKind::TypeOnly | ImportKind::Dynamic)
                        })
                        .map(|record| record.specifier.clone())
                        .collect();
                    for specifier in specifiers {
                        updates.push(project.resolve_deferred(file, &specifier));
                    }
                }
            }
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
                let (update, added) = self.add_libraries(project, libraries);
                updates.push(update);
                // Follow what the new libraries forward from.
                queue.extend(added);
            }
        }
        updates
    }

    /// Removes the libraries no project file reaches any more (after edits removed their
    /// importers): a library stays while a file that is not a library imports it, directly or
    /// through other libraries' re-exports, so a chain of re-exports goes with its head and a
    /// cycle of libraries forwarding from each other goes when nothing outside it leads in.
    pub fn prune<R: Resolver>(&mut self, project: &mut Project<R>) -> Vec<Update> {
        let graph = project.graph();
        let mut reached: FxHashSet<FileId> = FxHashSet::default();
        let mut stack: Vec<FileId> = Vec::new();
        for (path, &file) in &self.loaded {
            if graph.path(file) != Some(path.as_str()) {
                continue;
            }
            let from_project = graph.importers(file).iter().any(|&importer| {
                graph
                    .path(importer)
                    .is_some_and(|importer| !self.loaded.contains_key(importer))
            });
            if from_project && reached.insert(file) {
                stack.push(file);
            }
        }
        while let Some(file) = stack.pop() {
            for &next in graph.dependencies(file) {
                if graph
                    .path(next)
                    .is_some_and(|path| self.loaded.contains_key(path))
                    && reached.insert(next)
                {
                    stack.push(next);
                }
            }
        }
        let mut orphans: Vec<String> = self
            .loaded
            .iter()
            .filter(|&(path, file)| {
                graph.path(*file) != Some(path.as_str()) || !reached.contains(file)
            })
            .map(|(path, _)| path.clone())
            .collect();
        orphans.sort_unstable();
        let mut updates = Vec::new();
        for path in orphans {
            self.loaded.remove(&path);
            if let Some(update) = project.remove(&path) {
                updates.push(update);
            }
        }
        updates
    }

    /// Forgets the packages' versions read so far (after packages were installed or updated):
    /// summaries stay cached by (path, version), so an updated package is read again.
    pub fn forget_versions(&mut self) {
        self.versions.clear();
        self.unreadable.clear();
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
        let store = self.store.as_deref();
        let read = parallel_map(&missing, |(path, version)| {
            read_library(path, version, store)
        });
        for (key, library) in missing.into_iter().zip(read) {
            if library.is_none() {
                self.unreadable.insert(key.0.clone());
            }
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

/// The stack of [`parallel_map`]'s workers, as the project store's (`solid_project`): the main
/// thread's on Linux and macOS (8 MiB), as a package module is parsed and summarized by
/// recursive walks of its tree. Reserved address space, committed only as used.
const WORKER_STACK: usize = 8 << 20;

/// `f` over `items` on every core (`SOLID_PROJECT_THREADS` sets the count, as for the store),
/// results in order, each on a [`WORKER_STACK`] stack.
pub(crate) fn parallel_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let threads = std::env::var("SOLID_PROJECT_THREADS")
        .ok()
        .and_then(|threads| threads.parse::<usize>().ok())
        .filter(|&threads| threads > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |threads| threads.get()))
        .min(items.len() / 32 + 1);
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<(usize, U)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(scope, || {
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
                    .expect("a worker thread")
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

fn read_library(path: &str, version: &str, store: Option<&dyn Store>) -> Option<Library> {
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
    let key =
        store.map(|_| solid_project::cache::module_key(&format!("library {version}"), path, &text));
    if let (Some(store), Some(key)) = (store, key)
        && let Some(bytes) = store.get(key)
        && let Some((imports, summary)) = solid_project::cache::decode_module(&bytes, path, &text)
    {
        return Some(Library { imports, summary });
    }
    let library = summarize_library(path, &text);
    if let (Some(store), Some(key)) = (store, key) {
        store.put(
            key,
            solid_project::cache::encode_module(
                path,
                &text,
                &library.imports,
                library.summary.as_ref(),
            ),
        );
    }
    Some(library)
}

/// A package module's summary and the records of what it forwards from.
fn summarize_library(path: &str, text: &str) -> Library {
    let Ok(summary) = solid_summary::summarize(text, path) else {
        return Library {
            imports: Vec::new(),
            summary: None,
        };
    };
    let forwarded: FxHashSet<&str> = summary.forwarded_specifiers().into_iter().collect();
    let allocator = Allocator::default();
    let imports = solid_project::scan_imports(&allocator, path, text)
        .unwrap_or_default()
        .into_iter()
        .filter(|record| {
            record.kind != ImportKind::Dynamic && forwarded.contains(record.specifier.as_str())
        })
        .collect();
    Library {
        imports,
        summary: Some(summary),
    }
}
