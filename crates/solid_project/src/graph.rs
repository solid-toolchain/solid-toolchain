//! The module graph: each file's specifiers and what they resolve to, the reverse graph, and
//! the edits that change them.

use std::sync::OnceLock;

use oxc_allocator::Allocator;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Diagnostic;

use crate::dirty::Order;
use crate::resolve::{Lookup, Resolution, Resolver, is_normalized, normalize_path};
use crate::scan::{ImportRecord, same_edges, scan_imports};

/// A file of the project. Ids are never reused: a removed file's id stays dead, and a renamed
/// file keeps its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(pub u32);

impl FileId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What one specifier resolved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    File(FileId),
    External,
    Unresolved,
}

struct FileRecord {
    path: String,
    imports: Vec<ImportRecord>,
    /// Parallel to `imports`.
    targets: Vec<Target>,
    /// The files `imports` resolve to, sorted, without repeats: the graph's edges.
    dependencies: Vec<FileId>,
    /// Parallel to `imports`: every path the resolver asked about for it, without repeats.
    probed: Vec<Vec<String>>,
    /// Parallel to `imports`: the path the resolver named when the project holds no file
    /// there (yet): what a host loads to complete the graph ([`ModuleGraph::unloaded`]).
    answers: Vec<Option<Box<str>>>,
    /// Parallel to `imports`: the resolver deferred it ([`Resolution::Deferred`]).
    deferred: Vec<bool>,
    /// Parallel to `imports`: worked out by [`ModuleGraph::resolve_deferred`], so every later
    /// resolution of it (a watched path changed) asks [`Resolver::resolve_now`].
    worked_out: Vec<bool>,
    /// The last scan's error; the edges are the last ones that scanned.
    error: Option<Diagnostic>,
}

/// The edges of one importer that an edit changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeDiff {
    pub importer: FileId,
    /// Sorted.
    pub added: Vec<FileId>,
    /// Sorted.
    pub removed: Vec<FileId>,
}

/// What an edit did to the graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The files to recheck before their importers: the edited file first (unless removed),
    /// then every importer whose edges the edit changed. Pass them to
    /// [`ModuleGraph::dirty`].
    pub roots: Vec<FileId>,
    /// Edge changes, one per importer whose dependencies changed, sorted by importer.
    pub edges: Vec<EdgeDiff>,
    /// The file the edit removed.
    pub removed: Option<FileId>,
}

/// The project's import graph, kept current one edit at a time (ARCHITECTURE.md D10).
pub struct ModuleGraph<R> {
    resolver: R,
    files: Vec<Option<FileRecord>>,
    by_path: FxHashMap<String, FileId>,
    /// By target: its importers, sorted.
    importers: Vec<Vec<FileId>>,
    /// By path: the imports (file, index in its `imports`) whose resolution asked about it.
    watchers: FxHashMap<String, FxHashSet<(FileId, u32)>>,
    allocator: Allocator,
    /// The import cycles and a dependencies-first order of the whole graph, what the dirty
    /// walk visits files in: built on the first walk that needs it, kept by the edits that
    /// leave it valid, dropped by the others ([`Order::keeps`]).
    order: OnceLock<Order>,
    /// How many times a held file's specifiers changed ([`ModuleGraph::specifier_edits`]).
    specifier_edits: u64,
    /// Bumped by every edit ([`ModuleGraph::revision`]).
    revision: u64,
}

impl<R: Resolver> ModuleGraph<R> {
    pub fn new(resolver: R) -> Self {
        Self {
            resolver,
            files: Vec::new(),
            by_path: FxHashMap::default(),
            importers: Vec::new(),
            watchers: FxHashMap::default(),
            allocator: Allocator::default(),
            order: OnceLock::new(),
            specifier_edits: 0,
            revision: 0,
        }
    }

    pub fn resolver(&self) -> &R {
        &self.resolver
    }

    /// Adds a file or replaces its text, scanning its specifiers with `solid_syntax`. A source
    /// that does not parse keeps the file's previous edges (an editor's half-typed line does
    /// not drop them) and reports the error in [`ModuleGraph::error`].
    pub fn update(&mut self, path: &str, source: &str) -> Change {
        let path = normalize_path(path);
        let scanned = scan_imports(&self.allocator, &path, source);
        self.allocator.reset();
        self.update_scanned(&path, scanned)
    }

    /// [`ModuleGraph::update`] with the scan done by the caller ([`crate::scan_program`] on its
    /// own parse, or the parse error): an error keeps the file's previous edges.
    pub fn update_scanned(
        &mut self,
        path: &str,
        scanned: Result<Vec<ImportRecord>, Diagnostic>,
    ) -> Change {
        self.revision += 1;
        let path = normalize_path(path);
        match scanned {
            Ok(imports) => self.set(path, imports, None),
            Err(error) => {
                let imports = self
                    .by_path
                    .get(&path)
                    .and_then(|id| self.record(*id))
                    .map(|record| record.imports.clone())
                    .unwrap_or_default();
                self.set(path, imports, Some(error))
            }
        }
    }

    /// Adds or replaces many files at once, as a host loading a project does: every new file
    /// is in the project before any import resolves, so an import of a file later in the
    /// list resolves on the first try instead of waiting for it.
    pub fn update_many<'s>(
        &mut self,
        files: impl IntoIterator<Item = (&'s str, &'s str)>,
    ) -> Change {
        let scanned: Vec<(String, Result<Vec<ImportRecord>, Diagnostic>)> = files
            .into_iter()
            .map(|(path, source)| {
                let path = normalize_path(path);
                let scanned = scan_imports(&self.allocator, &path, source);
                self.allocator.reset();
                (path, scanned)
            })
            .collect();
        self.update_many_scanned(scanned)
    }

    /// [`ModuleGraph::update_many`] with each file's scan done by the caller (a host that
    /// parses files in parallel, once each).
    pub fn update_many_scanned(
        &mut self,
        files: impl IntoIterator<Item = (String, Result<Vec<ImportRecord>, Diagnostic>)>,
    ) -> Change {
        self.revision += 1;
        let mut change = Change::default();
        let mut added = Vec::new();
        for (path, scanned) in files {
            let path = normalize_path(&path);
            if self.by_path.contains_key(&path) {
                let one = self.update_scanned(&path, scanned);
                change.roots.extend(one.roots);
                change.edges.extend(one.edges);
                continue;
            }
            let (imports, error) = match scanned {
                Ok(imports) => (imports, None),
                Err(error) => (Vec::new(), Some(error)),
            };
            added.push(self.insert(path, imports, error));
        }
        if !added.is_empty() {
            let paths: Vec<&str> = added
                .iter()
                .map(|&id| {
                    self.files[id.index()]
                        .as_ref()
                        .expect("live file")
                        .path
                        .as_str()
                })
                .collect();
            self.resolver.invalidate(&paths);
            let requests: Vec<(&str, &str)> = added
                .iter()
                .flat_map(|&id| {
                    let record = self.files[id.index()].as_ref().expect("live file");
                    record
                        .imports
                        .iter()
                        .map(|import| (record.path.as_str(), import.specifier.as_str()))
                })
                .collect();
            self.resolver.prepare(&requests);
        }
        // Files already in the project that were waiting for the new ones, then the new ones.
        for &id in &added {
            let path = self.files[id.index()]
                .as_ref()
                .expect("live file")
                .path
                .clone();
            self.resolve_watchers(&path, &mut change);
        }
        for &id in &added {
            change.edges.extend(self.resolve_all_imports(id));
        }
        let mut roots = added;
        roots.append(&mut change.roots);
        change.roots = roots;
        finish(change)
    }

    /// Adds a file or replaces its specifiers, for a file another frontend scans (`.tsrx`,
    /// a CSS module, a virtual module).
    pub fn set_imports(&mut self, path: &str, imports: Vec<ImportRecord>) -> Change {
        self.set(normalize_path(path), imports, None)
    }

    fn set(
        &mut self,
        path: String,
        imports: Vec<ImportRecord>,
        error: Option<Diagnostic>,
    ) -> Change {
        self.revision += 1;
        let mut change = Change::default();
        let id = match self.by_path.get(&path) {
            Some(&id) => {
                let record = self.files[id.index()].as_mut().expect("live file");
                record.error = error;
                if same_edges(&record.imports, &imports) {
                    // A body edit: same specifiers, same resolutions.
                    record.imports = imports;
                } else {
                    self.specifier_edits += 1;
                    self.unwatch_all(id);
                    let record = self.files[id.index()].as_mut().expect("live file");
                    record.targets = vec![Target::Unresolved; imports.len()];
                    record.probed = vec![Vec::new(); imports.len()];
                    record.answers = vec![None; imports.len()];
                    record.deferred = vec![false; imports.len()];
                    record.worked_out = vec![false; imports.len()];
                    record.imports = imports;
                    change.edges.extend(self.resolve_all_imports(id));
                }
                id
            }
            None => {
                let id = self.insert(path.clone(), imports, error);
                self.resolver.invalidate(&[path.as_str()]);
                change.edges.extend(self.resolve_all_imports(id));
                // Imports that asked about this path may resolve to it now.
                self.resolve_watchers(&path, &mut change);
                id
            }
        };
        change.roots.insert(0, id);
        finish(change)
    }

    /// A new file, its imports not resolved yet.
    fn insert(
        &mut self,
        path: String,
        imports: Vec<ImportRecord>,
        error: Option<Diagnostic>,
    ) -> FileId {
        let id = FileId(u32::try_from(self.files.len()).expect("fewer than 2^32 files"));
        self.files.push(Some(FileRecord {
            path: path.clone(),
            targets: vec![Target::Unresolved; imports.len()],
            probed: vec![Vec::new(); imports.len()],
            answers: vec![None; imports.len()],
            deferred: vec![false; imports.len()],
            worked_out: vec![false; imports.len()],
            imports,
            dependencies: Vec::new(),
            error,
        }));
        self.importers.push(Vec::new());
        if let Some(order) = self.order.get_mut() {
            order.insert(id);
        }
        self.by_path.insert(path, id);
        id
    }

    /// Removes a file. Its importers re-resolve (to another file the path now falls through
    /// to, or to nothing) and are the change's roots.
    pub fn remove(&mut self, path: &str) -> Option<Change> {
        self.revision += 1;
        let path = normalize_path(path);
        let id = *self.by_path.get(&path)?;
        self.unwatch_all(id);
        self.by_path.remove(&path);
        let record = self.files[id.index()].take().expect("live file");
        let mut change = Change {
            removed: Some(id),
            ..Change::default()
        };
        if !record.dependencies.is_empty() {
            for &dependency in &record.dependencies {
                remove_sorted(&mut self.importers[dependency.index()], id);
            }
            change.edges.push(EdgeDiff {
                importer: id,
                added: Vec::new(),
                removed: record.dependencies,
            });
        }
        self.resolver.invalidate(&[path.as_str()]);
        self.resolve_watchers(&path, &mut change);
        debug_assert!(self.importers[id.index()].is_empty());
        Some(finish(change))
    }

    /// Moves a file to a new path, keeping its id and specifiers: its own relative imports
    /// re-resolve from the new directory, importers of the old path re-resolve, and imports
    /// that asked about the new path may now find it. A file already at `to` is replaced, as a
    /// filesystem rename replaces it.
    pub fn rename(&mut self, from: &str, to: &str) -> Option<Change> {
        self.revision += 1;
        let from = normalize_path(from);
        let to = normalize_path(to);
        let &id = self.by_path.get(&from)?;
        if from == to {
            return Some(Change {
                roots: vec![id],
                ..Change::default()
            });
        }
        let mut change = self.remove(&to).unwrap_or_default();
        self.by_path.remove(&from);
        self.by_path.insert(to.clone(), id);
        self.files[id.index()].as_mut().expect("live file").path = to.clone();
        self.resolver.invalidate(&[from.as_str(), to.as_str()]);
        change.edges.extend(self.resolve_all_imports(id));
        self.resolve_watchers(&from, &mut change);
        self.resolve_watchers(&to, &mut change);
        change.roots.insert(0, id);
        Some(finish(change))
    }

    /// Replaces the resolver (a new configuration) and re-resolves every file.
    pub fn set_resolver(&mut self, resolver: R) -> Change {
        self.revision += 1;
        self.resolver = resolver;
        self.resolve_all()
    }

    /// Re-resolves every file, after the resolver's configuration changed or what it read
    /// from disk did (a config created or deleted): the resolver drops its caches first
    /// ([`Resolver::invalidate_all`]). A file whose imports answer differently is a root.
    pub fn resolve_all(&mut self) -> Change {
        self.revision += 1;
        self.resolver.invalidate_all();
        let mut change = Change::default();
        for index in 0..self.files.len() {
            if self.files[index].is_some() {
                let id = FileId(index as u32);
                let (diff, moved) = self.resolve_all_imports_moved(id);
                if let Some(diff) = diff {
                    change.edges.push(diff);
                }
                if moved {
                    change.roots.push(id);
                }
            }
        }
        finish(change)
    }

    /// Paths outside the project's files changed on disk (a `package.json`, a `tsconfig.json`,
    /// a file in `node_modules`, a file the host does not load): the resolver drops what it
    /// cached about them ([`Resolver::invalidate`]) and exactly the imports whose resolution
    /// asked about one of them are resolved again. A project file's own edits go through
    /// [`ModuleGraph::update`] and friends instead.
    pub fn invalidate(&mut self, paths: &[&str]) -> Change {
        self.revision += 1;
        let paths: Vec<String> = paths.iter().map(|path| normalize_path(path)).collect();
        let borrowed: Vec<&str> = paths.iter().map(String::as_str).collect();
        self.resolver.invalidate(&borrowed);
        let mut change = Change::default();
        for path in &paths {
            self.resolve_watchers(path, &mut change);
        }
        finish(change)
    }

    /// Re-resolves the imports whose resolution asked about `path`.
    fn resolve_watchers(&mut self, path: &str, change: &mut Change) {
        let Some(watchers) = self.watchers.get(path) else {
            return;
        };
        let mut watchers: Vec<(FileId, u32)> = watchers.iter().copied().collect();
        watchers.sort_unstable();
        for group in watchers.chunk_by(|a, b| a.0 == b.0) {
            let file = group[0].0;
            let imports: Vec<u32> = group.iter().map(|(_, import)| *import).collect();
            let (diff, moved) = self.resolve_imports(file, &imports, false);
            if let Some(diff) = diff {
                change.edges.push(diff);
            }
            if moved {
                // Its imports answer differently (another file, unloaded path, external or
                // deferred), even without an edge change: its cross-module results may differ.
                change.roots.push(file);
            }
        }
    }

    fn resolve_all_imports(&mut self, id: FileId) -> Option<EdgeDiff> {
        self.resolve_all_imports_moved(id).0
    }

    /// [`ModuleGraph::resolve_all_imports`], and whether any import answers differently.
    fn resolve_all_imports_moved(&mut self, id: FileId) -> (Option<EdgeDiff>, bool) {
        let count = self.files[id.index()]
            .as_ref()
            .expect("live file")
            .imports
            .len();
        let all: Vec<u32> = (0..count as u32).collect();
        self.resolve_imports(id, &all, false)
    }

    /// The file's imports the resolver deferred ([`Resolution::Deferred`]): unresolved until
    /// [`ModuleGraph::resolve_deferred`].
    pub fn deferred(&self, id: FileId) -> impl Iterator<Item = &ImportRecord> + '_ {
        self.record(id).into_iter().flat_map(|record| {
            record
                .imports
                .iter()
                .zip(&record.deferred)
                .filter_map(|(import, &deferred)| deferred.then_some(import))
        })
    }

    /// Works out now ([`Resolver::resolve_now`]) the imports of `id` written `specifier` that
    /// the resolver deferred: a question needs their answer. The file is the change's root
    /// (its imports answer differently) unless none was deferred.
    pub fn resolve_deferred(&mut self, id: FileId, specifier: &str) -> Change {
        self.revision += 1;
        let Some(record) = self.record(id) else {
            return Change::default();
        };
        let which: Vec<u32> = (0..record.imports.len() as u32)
            .filter(|&import| {
                record.deferred[import as usize]
                    && record.imports[import as usize].specifier == specifier
            })
            .collect();
        if which.is_empty() {
            return Change::default();
        }
        let (diff, _) = self.resolve_imports(id, &which, true);
        finish(Change {
            roots: vec![id],
            edges: diff.into_iter().collect(),
            removed: None,
        })
    }

    /// [`ModuleGraph::resolve_deferred`] for many imports at once: the resolver works them out
    /// ahead ([`Resolver::prepare`], in parallel), and one change holds every file whose imports
    /// answer differently.
    pub fn resolve_deferred_many(&mut self, requests: &[(FileId, String)]) -> Change {
        self.revision += 1;
        let mut by_file: rustc_hash::FxHashMap<FileId, Vec<u32>> = Default::default();
        let mut prepared: Vec<(String, String)> = Vec::new();
        for (id, specifier) in requests {
            let Some(record) = self.record(*id) else {
                continue;
            };
            for import in 0..record.imports.len() as u32 {
                if record.deferred[import as usize]
                    && record.imports[import as usize].specifier == *specifier
                {
                    by_file.entry(*id).or_default().push(import);
                    prepared.push((record.path.to_string(), specifier.clone()));
                }
            }
        }
        if by_file.is_empty() {
            return Change::default();
        }
        let pairs: Vec<(&str, &str)> = prepared
            .iter()
            .map(|(importer, specifier)| (importer.as_str(), specifier.as_str()))
            .collect();
        self.resolver.prepare(&pairs);
        let mut files: Vec<(FileId, Vec<u32>)> = by_file.into_iter().collect();
        files.sort_unstable_by_key(|(id, _)| *id);
        let mut change = Change::default();
        for (id, mut which) in files {
            which.sort_unstable();
            which.dedup();
            let (diff, _) = self.resolve_imports(id, &which, true);
            change.roots.push(id);
            change.edges.extend(diff);
        }
        finish(change)
    }

    /// Resolves the given imports of `id` again (`now`: through [`Resolver::resolve_now`]),
    /// moving their watches, then the file's dependencies and the reverse edges; and whether
    /// any of them answers differently than before (target, unloaded path or deferral).
    fn resolve_imports(
        &mut self,
        id: FileId,
        which: &[u32],
        now: bool,
    ) -> (Option<EdgeDiff>, bool) {
        let record = self.files[id.index()].as_ref().expect("live file");
        let resolved: Vec<Resolved> = which
            .iter()
            .map(|&import| {
                let lookup = Lookup::new(&self.by_path);
                let specifier = &record.imports[import as usize].specifier;
                let mut answer = None;
                let mut deferred = false;
                let resolution = if now || record.worked_out[import as usize] {
                    self.resolver.resolve_now(&record.path, specifier, &lookup)
                } else {
                    self.resolver.resolve(&record.path, specifier, &lookup)
                };
                let target = match resolution {
                    Resolution::File(path) => {
                        // Watched even if the resolver did not ask: removing it must reach
                        // this importer.
                        let path = if is_normalized(&path) {
                            path
                        } else {
                            normalize_path(&path)
                        };
                        let target = self.by_path.get(&path).copied();
                        if target.is_none() {
                            answer = Some(path.clone().into_boxed_str());
                        }
                        lookup.watch(path);
                        target.map_or(Target::Unresolved, Target::File)
                    }
                    Resolution::External => Target::External,
                    Resolution::Unresolved => Target::Unresolved,
                    Resolution::Deferred => {
                        deferred = true;
                        Target::Unresolved
                    }
                };
                let mut probed = lookup.into_probed();
                probed.sort_unstable();
                probed.dedup();
                (target, probed, answer, deferred)
            })
            .collect();
        let mut moved = false;
        for (&import, (target, probed, answer, deferred)) in which.iter().zip(resolved) {
            let record = self.files[id.index()].as_mut().expect("live file");
            let at = import as usize;
            moved |= record.targets[at] != target
                || record.answers[at] != answer
                || record.deferred[at] != deferred;
            record.targets[at] = target;
            record.answers[at] = answer;
            record.deferred[at] = deferred;
            record.worked_out[at] |= now;
            let old = std::mem::replace(&mut record.probed[import as usize], probed);
            for path in &old {
                self.unwatch(path, (id, import));
            }
            let record = self.files[id.index()].as_ref().expect("live file");
            for path in &record.probed[import as usize] {
                // Most paths are watched already (every importer of a module probes it).
                match self.watchers.get_mut(path.as_str()) {
                    Some(watchers) => {
                        watchers.insert((id, import));
                    }
                    None => {
                        self.watchers
                            .entry(path.clone())
                            .or_default()
                            .insert((id, import));
                    }
                }
            }
        }
        let record = self.files[id.index()].as_mut().expect("live file");
        let mut dependencies: Vec<FileId> = record
            .targets
            .iter()
            .filter_map(|target| match target {
                Target::File(file) => Some(*file),
                _ => None,
            })
            .collect();
        dependencies.sort_unstable();
        dependencies.dedup();
        let old = std::mem::replace(&mut record.dependencies, dependencies);
        let (added, removed) = sorted_difference(&record.dependencies, &old);
        for &target in &added {
            insert_sorted(&mut self.importers[target.index()], id);
        }
        for &target in &removed {
            remove_sorted(&mut self.importers[target.index()], id);
        }
        if self
            .order
            .get_mut()
            .is_some_and(|order| !order.keeps(id, &added, &removed))
        {
            self.order = OnceLock::new();
        }
        let diff = (!added.is_empty() || !removed.is_empty()).then_some(EdgeDiff {
            importer: id,
            added,
            removed,
        });
        (diff, moved)
    }

    fn unwatch_all(&mut self, id: FileId) {
        let probed =
            std::mem::take(&mut self.files[id.index()].as_mut().expect("live file").probed);
        for (import, paths) in probed.iter().enumerate() {
            for path in paths {
                self.unwatch(path, (id, import as u32));
            }
        }
        let record = self.files[id.index()].as_mut().expect("live file");
        record.probed = vec![Vec::new(); record.imports.len()];
    }

    fn unwatch(&mut self, path: &str, watch: (FileId, u32)) {
        if let Some(watchers) = self.watchers.get_mut(path) {
            watchers.remove(&watch);
            if watchers.is_empty() {
                self.watchers.remove(path);
            }
        }
    }

    fn record(&self, id: FileId) -> Option<&FileRecord> {
        self.files.get(id.index())?.as_ref()
    }

    /// The live file at `path`.
    pub fn file(&self, path: &str) -> Option<FileId> {
        self.by_path.get(&normalize_path(path)).copied()
    }

    pub fn path(&self, id: FileId) -> Option<&str> {
        self.record(id).map(|record| record.path.as_str())
    }

    /// Live files, by id.
    /// How many times a held file's specifiers changed (an import added, removed or rewritten,
    /// resolved or not; a body edit keeps them): the type layer's program membership follows
    /// it (`crate::types`, *Program membership*).
    pub fn specifier_edits(&self) -> u64 {
        self.specifier_edits
    }

    pub fn files(&self) -> impl Iterator<Item = FileId> + '_ {
        self.files
            .iter()
            .enumerate()
            .filter(|(_, record)| record.is_some())
            .map(|(index, _)| FileId(index as u32))
    }

    pub fn len(&self) -> usize {
        self.by_path.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// One past the highest id given out (removed files included).
    pub(crate) fn id_bound(&self) -> usize {
        self.files.len()
    }

    /// The graph's order, built now if no edit kept it.
    pub(crate) fn order(&self) -> &Order {
        self.order.get_or_init(|| Order::build(self))
    }

    /// The graph's order, when an earlier walk built it and every edit since kept it.
    pub(crate) fn built_order(&self) -> Option<&Order> {
        self.order.get()
    }

    /// The file's specifiers with what each resolved to, in source order.
    pub fn imports(&self, id: FileId) -> impl Iterator<Item = (&ImportRecord, Target)> + '_ {
        self.record(id)
            .into_iter()
            .flat_map(|record| record.imports.iter().zip(record.targets.iter().copied()))
    }

    /// The file's imports whose resolver named a path the project holds no file at (a
    /// package's file, a file the host has not loaded yet), with that path, in source order.
    /// Such an import is [`Target::Unresolved`] until a file is added at the path. A host
    /// completes the graph by loading these.
    pub fn unloaded(&self, id: FileId) -> impl Iterator<Item = (&ImportRecord, &str)> + '_ {
        self.record(id).into_iter().flat_map(|record| {
            record
                .imports
                .iter()
                .zip(&record.answers)
                .filter_map(|(import, answer)| Some((import, answer.as_deref()?)))
        })
    }

    /// The files `id` imports, sorted.
    pub fn dependencies(&self, id: FileId) -> &[FileId] {
        self.record(id).map_or(&[], |record| &record.dependencies)
    }

    /// The files that import `id`, sorted.
    /// A count every edit of the graph bumps (a file set, scanned again, removed or renamed,
    /// the resolver replaced, imports resolved again): what was computed from the graph at one
    /// revision holds at the same one.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn importers(&self, id: FileId) -> &[FileId] {
        self.importers.get(id.index()).map_or(&[], Vec::as_slice)
    }

    /// The last scan error of the file, whose edges are then the last ones that scanned.
    pub fn error(&self, id: FileId) -> Option<&Diagnostic> {
        self.record(id)?.error.as_ref()
    }

    /// The number of (path, import) watches the resolver's probes left (for tests and memory
    /// estimates).
    pub fn watch_count(&self) -> usize {
        self.watchers.values().map(FxHashSet::len).sum()
    }
}

/// One import's resolution: its target, the paths it probed, the unloaded path it names, and
/// whether it was deferred.
type Resolved = (Target, Vec<String>, Option<Box<str>>, bool);

fn finish(mut change: Change) -> Change {
    let mut seen = FxHashSet::default();
    change.roots.retain(|root| seen.insert(*root));
    change.edges.sort_by_key(|diff| diff.importer);
    change
}

/// `(a \ b, b \ a)` of two sorted lists.
fn sorted_difference(a: &[FileId], b: &[FileId]) -> (Vec<FileId>, Vec<FileId>) {
    let (mut only_a, mut only_b) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => {
                i += 1;
                j += 1;
            }
            (Some(x), Some(y)) if x < y => {
                only_a.push(*x);
                i += 1;
            }
            (Some(_), Some(y)) => {
                only_b.push(*y);
                j += 1;
            }
            (Some(x), None) => {
                only_a.push(*x);
                i += 1;
            }
            (None, Some(y)) => {
                only_b.push(*y);
                j += 1;
            }
            (None, None) => unreachable!(),
        }
    }
    (only_a, only_b)
}

fn insert_sorted(list: &mut Vec<FileId>, id: FileId) {
    if let Err(index) = list.binary_search(&id) {
        list.insert(index, id);
    }
}

fn remove_sorted(list: &mut Vec<FileId>, id: FileId) {
    if let Ok(index) = list.binary_search(&id) {
        list.remove(index);
    }
}
