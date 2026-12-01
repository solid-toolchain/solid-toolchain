//! The project store over the module graph: each file's text, its module summary (D8) and, when
//! the project checks, its analysis (D4) and diagnostics (D6 and the cross-module rules), kept
//! current one edit at a time, with the summary-hash cutoff on the dirty set.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use rustc_hash::FxHashSet;
use solid_compile::facts::Analysis;
use solid_kernel::Diagnostic;
use solid_summary::{Imported, Summary};

use crate::cache::{self, Cache, Digest, Store};
use crate::dirty::DirtySet;
use crate::graph::{Change, FileId, ModuleGraph, Target};
use crate::query::{self, Resolved, Summaries};
use crate::resolve::{Resolver, normalize_path};
use crate::rules::{ImportUse, check_uses};
use crate::scan::ImportRecord;
use crate::store::{Checks, FileChecks, Parsed, parallel_map, process};

/// What [`Project::take_demand`] found the project's questions need.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Demanded {
    /// The modules to load, each with the importer whose import named it: paths the resolver
    /// answered that the project does not hold.
    pub modules: Vec<(FileId, String)>,
    /// The updates of the deferred imports worked out on the way (their importers rechecked).
    pub updates: Vec<Update>,
}

/// A file's contents as a host hands them to a batch load ([`Project::update_many_contents`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    /// The text, read.
    Text(String),
    /// Not read: the digest of the text the host last read at this path, which it can tell is
    /// still the file's (`solid_cache::DiskCache::contents`: the file's metadata unchanged since
    /// that read). The load takes the file's results from the store by that digest; it reads
    /// the text through the project's [`Reader`] only on a miss, and [`Project::text`] reads it
    /// on first request, checked against the digest.
    Unread(Digest),
}

/// How a project reads a file's text from where the host keeps it (the disk), for a file a
/// batch load was handed as [`Contents::Unread`]. `None`: unreadable.
pub type Reader = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What an edit did: the graph's [`Change`] and the files to recheck, after the cutoff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub change: Change,
    pub dirty: DirtySet,
}

impl Update {
    /// This update followed by `next`, as one: the roots, edge changes and dirty files of
    /// both (each once, in order).
    fn then(mut self, next: Update) -> Update {
        for root in next.change.roots {
            if !self.change.roots.contains(&root) {
                self.change.roots.push(root);
            }
        }
        self.change.edges.extend(next.change.edges);
        self.change.removed = self.change.removed.or(next.change.removed);
        for file in next.dirty.files {
            if !self.dirty.files.contains(&file) {
                self.dirty.files.push(file);
            }
        }
        for file in next.dirty.cut {
            if !self.dirty.cut.contains(&file) {
                self.dirty.cut.push(file);
            }
        }
        self
    }
}

enum Pending {
    /// The summary is current.
    None,
    /// The text changed (or the path did): this parse's summary and checks replace the file's.
    Parsed(Result<Summary, Diagnostic>),
    /// Another frontend supplied the summary (or none).
    Given(Option<Summary>),
}

/// A file's text as the store holds it.
enum Text {
    /// A file another frontend supplies ([`Project::set_module`]).
    None,
    Read(String),
    /// Handed to a batch load by its digest ([`Contents::Unread`]): read through the project's
    /// [`Reader`] on first request, and kept only if it still has that digest.
    Unread {
        digest: Digest,
        read: OnceLock<Option<String>>,
    },
}

impl Text {
    fn unread(digest: Digest) -> Text {
        Text::Unread {
            digest,
            read: OnceLock::new(),
        }
    }

    /// Whether this is `text` (an unread text by its digest).
    fn is(&self, text: &str) -> bool {
        match self {
            Text::None => false,
            Text::Read(read) => read == text,
            Text::Unread { digest, .. } => *digest == Digest::of(text),
        }
    }

    /// Whether this is the text with `digest`.
    fn has_digest(&self, digest: Digest) -> bool {
        match self {
            Text::None => false,
            Text::Read(read) => Digest::of(read) == digest,
            Text::Unread { digest: own, .. } => *own == digest,
        }
    }
}

struct FileState {
    text: Text,
    summary: Option<Summary>,
    /// The last summarize error; the summary is then the last one that succeeded.
    error: Option<Diagnostic>,
    pending: Pending,
    /// With checks: the analysis and diagnostics of the current text.
    checks: Option<FileChecks>,
}

/// A project: the module graph, each file's text and summary, and the queries cross-module
/// checks read (ARCHITECTURE.md D10 with D8's summaries); with [`Checks`], each file's D4
/// analysis and its diagnostics too.
///
/// Every edit returns the dirty set with the summary cutoff: a dirty file is summarized again
/// when its text changed, and its importers are rechecked only if what they can read of it
/// changed, which is
///
/// - its summary (compared by hash, then by value), or
/// - what one of its re-exports or stars resolves to: the edit changed the file's edges and it
///   forwards anything, or a file it forwards from (directly or through other forwarding
///   files) changed in this walk.
///
/// A body edit that keeps every export and its kind stops at the edited file.
///
/// # Checks
///
/// A file's results are split by what they depend on:
///
/// - **Single-file** (keyed by its text and the [`Checks`]): the parse, the import scan, the
///   summary, D4's [`Analysis`], the single-file rules' diagnostics (D6) and the file's side of
///   the cross-module rules ([`ImportUse`]). They are computed from one parse when the text
///   changes ([`Project::update`]) or the checks do ([`Project::set_checks`]), and never because
///   a dependency changed.
/// - **Cross-module** (keyed by the file's uses and the summaries they resolve through): the
///   cross-module rules' diagnostics, recomputed for every file of an edit's dirty set from the
///   stored uses, with no parse. A file whose text is unchanged is dirty only when a summary it
///   reads changed (the cutoff) or its imports resolve elsewhere, which is exactly when these
///   can change.
pub struct Project<R> {
    graph: ModuleGraph<R>,
    files: Vec<Option<FileState>>,
    checks: Option<Checks>,
    /// Bumped by every [`Project::set_checks`]: a file's checks are current at this generation.
    generation: u64,
    /// Whether the checks' analysis is the summary's (one analysis per file serves both).
    shared: bool,
    /// The (importer, specifier) imports, deferred or naming an unloaded module, that the
    /// cross-module rules' resolutions (and [`Project::demand_import`]) stepped through since
    /// the last [`Project::take_demand`].
    demand: FxHashSet<(FileId, String)>,
    /// Where batch loads keep and find each file's results across processes.
    cache: Option<Cache>,
    /// How the text of a file loaded [`Contents::Unread`] is read when needed.
    reader: Option<Reader>,
}

impl<R: Resolver> Project<R> {
    /// A project that keeps summaries only (no analysis, no diagnostics).
    pub fn new(resolver: R) -> Self {
        Self {
            graph: ModuleGraph::new(resolver),
            files: Vec::new(),
            checks: None,
            generation: 0,
            shared: false,
            demand: FxHashSet::default(),
            cache: None,
            reader: None,
        }
    }

    /// A project that checks every file it holds with `checks`.
    pub fn with_checks(resolver: R, checks: Checks) -> Self {
        let mut project = Self::new(resolver);
        project.shared = checks.shares_summary_analysis();
        project.checks = Some(checks);
        project
    }

    /// Keeps each file's results (its import records, summary, single-file diagnostics and
    /// uses: what one parse gives the store) in `store`, keyed by the file's path and text,
    /// the checks and the toolchain's build ([`crate::cache`]), and takes them from there
    /// instead of parsing when a batch load ([`Project::update_many`],
    /// [`Project::set_checks`]) meets the same file again: a warm cache skips the analyses of
    /// an unchanged project. A single [`Project::update`] (an editor's keystroke) neither reads
    /// nor writes it. `None` turns it off. Results are the same either way.
    pub fn set_store(&mut self, store: Option<Arc<dyn Store>>) {
        self.cache = store.map(|store| Cache {
            store,
            context: cache::context(self.checks.as_ref()),
        });
    }

    /// How the project reads the text of a file a batch load was handed unread
    /// ([`Contents::Unread`]): on a store miss, and on the first [`Project::text`] or
    /// [`Project::analysis`] of the file. Without one, an unread file the store misses is
    /// skipped and its text is `None`.
    pub fn set_reader(&mut self, reader: Option<Reader>) {
        self.reader = reader;
    }

    pub fn graph(&self) -> &ModuleGraph<R> {
        &self.graph
    }

    pub fn checks(&self) -> Option<&Checks> {
        self.checks.as_ref()
    }

    /// Adds a file or replaces its text.
    pub fn update(&mut self, path: &str, text: &str) -> Update {
        let path = normalize_path(path);
        if let Some(file) = self.graph.file(&path)
            && self.current(file, text)
        {
            // Same text, same results; still a root of the edit (its edges as they are).
            let change = self.graph.update_scanned(&path, self.scanned(file));
            return self.propagate(change);
        }
        let parsed = process(&path, text, self.check_args());
        let change = self.graph.update_scanned(&path, parsed.imports.clone());
        let file = self.graph.file(&path).expect("just updated");
        self.set_parsed(file, Text::Read(text.to_owned()), parsed);
        self.propagate(change)
    }

    /// Adds or replaces many files at once (a project load; see [`ModuleGraph::update_many`]):
    /// each file is parsed and analyzed once, on every core.
    pub fn update_many<'s>(
        &mut self,
        files: impl IntoIterator<Item = (&'s str, &'s str)> + Clone,
    ) -> Update {
        self.load(
            files
                .into_iter()
                .map(|(path, text)| (normalize_path(path), Given::Text(Cow::Borrowed(text))))
                .collect(),
        )
    }

    /// [`Project::update_many`] with texts the project takes: a loader that read them keeps no
    /// second copy.
    pub fn update_many_owned(
        &mut self,
        files: impl IntoIterator<Item = (String, String)>,
    ) -> Update {
        self.load(
            files
                .into_iter()
                .map(|(path, text)| (normalize_path(&path), Given::Text(Cow::Owned(text))))
                .collect(),
        )
    }

    /// [`Project::update_many_owned`] with files a host may not have read
    /// ([`Contents::Unread`]: their results come from the store by digest, and their text is
    /// read through the [`Reader`] only when needed). Results are those of loading every text.
    pub fn update_many_contents(
        &mut self,
        files: impl IntoIterator<Item = (String, Contents)>,
    ) -> Update {
        self.load(
            files
                .into_iter()
                .map(|(path, contents)| {
                    let given = match contents {
                        Contents::Text(text) => Given::Text(Cow::Owned(text)),
                        Contents::Unread(digest) => Given::Unread(digest),
                    };
                    (normalize_path(&path), given)
                })
                .collect(),
        )
    }

    fn load(&mut self, files: Vec<(String, Given<'_>)>) -> Update {
        let stale: Vec<(&str, &Given<'_>, bool)> = files
            .iter()
            .map(|(path, given)| {
                let current = self.graph.file(path).is_some_and(|file| match given {
                    Given::Text(text) => self.current(file, text),
                    Given::Unread(digest) => self.current_digest(file, *digest),
                });
                (path.as_str(), given, !current)
            })
            .collect();
        let args = self.check_args();
        let cache = self.cache.as_ref();
        let reader = self.reader.as_ref();
        let loaded = parallel_map(&stale, |&(path, given, stale)| {
            if !stale {
                return Loaded::Current;
            }
            match given {
                Given::Text(text) => Loaded::Parsed(cached_process(cache, path, text, args), None),
                Given::Unread(digest) => {
                    if let Some(parsed) = cache.and_then(|cache| lookup(cache, path, *digest, args))
                    {
                        return Loaded::Unread(parsed);
                    }
                    match reader.and_then(|read| read(path)) {
                        Some(text) => {
                            Loaded::Parsed(cached_process(cache, path, &text, args), Some(text))
                        }
                        None => Loaded::Unreadable,
                    }
                }
            }
        });
        let scanned: Vec<_> = files
            .iter()
            .zip(&loaded)
            .filter_map(|((path, _), loaded)| {
                let imports = match loaded {
                    Loaded::Parsed(parsed, _) | Loaded::Unread(parsed) => parsed.imports.clone(),
                    // A file that cannot be read now keeps what the store holds of it, or is
                    // not added.
                    Loaded::Current | Loaded::Unreadable => self.scanned(self.graph.file(path)?),
                };
                Some((path.clone(), imports))
            })
            .collect();
        let change = self.graph.update_many_scanned(scanned);
        for ((path, given), loaded) in files.into_iter().zip(loaded) {
            let (text, parsed) = match (loaded, given) {
                (Loaded::Parsed(parsed, Some(read)), _) => (Text::Read(read), parsed),
                (Loaded::Parsed(parsed, None), Given::Text(text)) => {
                    (Text::Read(text.into_owned()), parsed)
                }
                (Loaded::Unread(parsed), Given::Unread(digest)) => (Text::unread(digest), parsed),
                _ => continue,
            };
            let file = self.graph.file(&path).expect("just updated");
            self.set_parsed(file, text, parsed);
        }
        self.propagate(change)
    }

    /// Replaces the checks: every file's single-file results are computed again (its text is
    /// parsed once more, in parallel); summaries do not depend on the checks, so nothing is
    /// dirty beyond that, and every file's cross-module results are recomputed.
    pub fn set_checks(&mut self, checks: Option<Checks>) {
        self.shared = checks.as_ref().is_some_and(Checks::shares_summary_analysis);
        self.checks = checks;
        self.generation += 1;
        if let Some(cache) = &mut self.cache {
            cache.context = cache::context(self.checks.as_ref());
        }
        // The texts the store holds (borrowed), or their digests for files not read.
        let files: Vec<(FileId, &str, Given<'_>)> = self
            .graph
            .files()
            .filter_map(|file| {
                let given = match &self.state(file)?.text {
                    Text::None => return None,
                    Text::Read(text) => Given::Text(Cow::Borrowed(text)),
                    Text::Unread { digest, read } => match read.get() {
                        Some(Some(text)) => Given::Text(Cow::Borrowed(text)),
                        _ => Given::Unread(*digest),
                    },
                };
                Some((file, self.graph.path(file)?, given))
            })
            .collect();
        let args = self.check_args();
        let cache = self.cache.as_ref();
        let reader = self.reader.as_ref();
        let parsed = parallel_map(&files, |(_, path, given)| {
            args?;
            Some(match given {
                Given::Text(text) => (cached_process(cache, path, text, args).checks, None),
                Given::Unread(digest) => {
                    if let Some(parsed) = cache.and_then(|cache| lookup(cache, path, *digest, args))
                    {
                        (parsed.checks, None)
                    } else {
                        match reader.and_then(|read| read(path)) {
                            Some(text) if Digest::of(&text) == *digest => {
                                (cached_process(cache, path, &text, args).checks, Some(text))
                            }
                            // Changed on disk since it was loaded: an edit, below.
                            Some(text) => (None, Some(text)),
                            None => (None, None),
                        }
                    }
                }
            })
        });
        let ids: Vec<FileId> = files.iter().map(|(file, _, _)| *file).collect();
        let mut changed = Vec::new();
        for (file, parsed) in ids.into_iter().zip(parsed) {
            let Some(Some(state)) = self.files.get_mut(file.index()) else {
                continue;
            };
            let Some((checks, read)) = parsed else {
                state.checks = None;
                continue;
            };
            match read {
                Some(text) if checks.is_none() => changed.push((file, text)),
                Some(text) => state.text = Text::Read(text),
                None => {}
            }
            state.checks = checks;
        }
        let all: Vec<FileId> = self.graph.files().collect();
        self.recheck_cross(&all);
        for (file, text) in changed {
            if let Some(path) = self.graph.path(file).map(str::to_owned) {
                self.update(&path, &text);
            }
        }
    }

    /// Adds a file or replaces it with the specifiers and summary a loader outside the store
    /// computed (a package's module, a CSS module, a virtual module); `None` when it has no
    /// summary. Such a file has no checks. A `.tsrx` file is not one: [`Project::update`] loads
    /// it through its front end like any source.
    pub fn set_module(
        &mut self,
        path: &str,
        imports: Vec<ImportRecord>,
        summary: Option<Summary>,
    ) -> Update {
        let change = self.graph.set_imports(path, imports);
        let file = self.graph.file(path).expect("just set");
        let state = self.state_mut(file);
        state.text = Text::None;
        state.error = None;
        state.checks = None;
        state.pending = Pending::Given(summary);
        self.propagate(change)
    }

    /// [`Project::set_module`] for many files at once, as a loader adding a batch does: every
    /// file is in the project before any import resolves, and one dirty walk follows.
    pub fn set_modules(
        &mut self,
        modules: impl IntoIterator<Item = (String, Vec<ImportRecord>, Option<Summary>)>,
    ) -> Update {
        let mut summaries = Vec::new();
        let scanned: Vec<_> = modules
            .into_iter()
            .map(|(path, imports, summary)| {
                let path = normalize_path(&path);
                summaries.push((path.clone(), summary));
                (path, Ok(imports))
            })
            .collect();
        let change = self.graph.update_many_scanned(scanned);
        for (path, summary) in summaries {
            let file = self.graph.file(&path).expect("just set");
            let state = self.state_mut(file);
            state.text = Text::None;
            state.error = None;
            state.checks = None;
            state.pending = Pending::Given(summary);
        }
        self.propagate(change)
    }

    pub fn remove(&mut self, path: &str) -> Option<Update> {
        let change = self.graph.remove(path)?;
        Some(self.propagate(change))
    }

    /// Moves a file (see [`ModuleGraph::rename`]); its text is summarized and checked again
    /// under the new path, whose extension decides the dialect.
    pub fn rename(&mut self, from: &str, to: &str) -> Option<Update> {
        // A text not read yet is read where the file is now; if it changed, that is an edit.
        let unread = self
            .graph
            .file(from)
            .and_then(|file| match &self.state(file)?.text {
                Text::Unread { digest, read } if !matches!(read.get(), Some(Some(_))) => {
                    Some(*digest)
                }
                _ => None,
            });
        let change = self.graph.rename(from, to)?;
        let file = self.graph.file(to).expect("just renamed");
        let path = self.graph.path(file).expect("live").to_owned();
        let fresh = unread.and_then(|_| self.reader.as_ref().and_then(|read| read(&path)));
        let edited = match (unread, fresh) {
            (Some(digest), Some(text)) if Digest::of(&text) != digest => Some(text),
            (Some(_), Some(text)) => {
                self.state_mut(file).text = Text::Read(text);
                None
            }
            _ => None,
        };
        if edited.is_none()
            && let Some(text) = self.text(file).map(str::to_owned)
        {
            let parsed = process(&path, &text, self.check_args());
            let state = self.state_mut(file);
            state.pending = Pending::Parsed(parsed.summary);
            state.checks = parsed.checks;
        }
        let renamed = self.propagate(change);
        Some(match edited {
            Some(text) => renamed.then(self.update(&path, &text)),
            None => renamed,
        })
    }

    /// Reads the text of the given files that were loaded unread ([`Contents::Unread`]), as a
    /// host does before it reports positions in them: a file whose text on disk is no longer
    /// the one its results are for is updated with it (its results, and its importers', are
    /// then those of the new text). The updates of the files that changed.
    pub fn read_unread(&mut self, files: &[FileId]) -> Vec<Update> {
        let mut updates = Vec::new();
        for &file in files {
            let Some(Text::Unread { digest, read }) = self.state(file).map(|state| &state.text)
            else {
                continue;
            };
            if matches!(read.get(), Some(Some(_))) {
                // Read already, with its digest.
                continue;
            }
            let digest = *digest;
            let Some(path) = self.graph.path(file).map(str::to_owned) else {
                continue;
            };
            let Some(text) = self.reader.as_ref().and_then(|read| read(&path)) else {
                continue;
            };
            if Digest::of(&text) == digest {
                self.state_mut(file).text = Text::Read(text);
            } else {
                updates.push(self.update(&path, &text));
            }
        }
        updates
    }

    /// Paths outside the project's files changed on disk (see [`ModuleGraph::invalidate`]):
    /// the imports that asked about them resolve again.
    pub fn invalidate(&mut self, paths: &[&str]) -> Update {
        let change = self.graph.invalidate(paths);
        self.propagate(change)
    }

    /// Replaces the resolver (a new configuration) and re-resolves every import.
    pub fn set_resolver(&mut self, resolver: R) -> Update {
        let change = self.graph.set_resolver(resolver);
        self.propagate(change)
    }

    /// Works out the imports of `file` written `specifier` that the resolver deferred
    /// ([`ModuleGraph::resolve_deferred`]).
    pub fn resolve_deferred(&mut self, file: FileId, specifier: &str) -> Update {
        let change = self.graph.resolve_deferred(file, specifier);
        self.propagate(change)
    }

    /// Re-resolves every import after the resolver's configuration changed.
    pub fn resolve_all(&mut self) -> Update {
        let change = self.graph.resolve_all();
        self.propagate(change)
    }

    /// The file's text; for a file loaded unread ([`Contents::Unread`]), read through the
    /// project's [`Reader`] on first request, and `None` if it no longer has the digest its
    /// results are for ([`Project::read_unread`] takes the new text as an edit).
    pub fn text(&self, file: FileId) -> Option<&str> {
        let state = self.state(file)?;
        match &state.text {
            Text::None => None,
            Text::Read(text) => Some(text),
            Text::Unread { digest, read } => read
                .get_or_init(|| {
                    let text = self.reader.as_ref()?(self.graph.path(file)?)?;
                    (Digest::of(&text) == *digest).then_some(text)
                })
                .as_deref(),
        }
    }

    /// The file's summary: the last one that succeeded.
    pub fn summary(&self, file: FileId) -> Option<&Summary> {
        self.state(file)?.summary.as_ref()
    }

    /// Why the file's current text has no summary (it does not parse): its summary is then
    /// the last one that succeeded.
    pub fn summary_error(&self, file: FileId) -> Option<&Diagnostic> {
        self.state(file)?.error.as_ref()
    }

    /// See [`query::resolve_export`].
    pub fn resolve_export(&self, file: FileId, name: &str) -> Resolved {
        query::resolve_export(&self.graph, self, file, name)
    }

    /// See [`query::resolve_import`].
    pub fn resolve_import(
        &self,
        importer: FileId,
        specifier: &str,
        imported: &Imported,
    ) -> Resolved {
        query::resolve_import(&self.graph, self, importer, specifier, imported)
    }

    /// [`Project::resolve_import`], recording the unloaded modules the answer stepped through
    /// (see [`Project::take_demand`]): a host that loads them and asks again gets the answer it
    /// would get with every module the resolver named loaded.
    pub fn demand_import(
        &mut self,
        importer: FileId,
        specifier: &str,
        imported: &Imported,
    ) -> Resolved {
        let demand = query::Demand::new(&*self);
        let resolved = query::resolve_import(&self.graph, &demand, importer, specifier, imported);
        let needed = demand.into_needed(&self.graph);
        self.demand.extend(needed);
        resolved
    }

    /// What the questions since the last call need to be answered as if every import were
    /// resolved and every module the resolver names loaded: the cross-module rules'
    /// resolutions (after every edit's dirty walk) and [`Project::demand_import`] record each
    /// import they stepped through and found unresolved.
    ///
    /// Deferred imports among them ([`crate::Resolution::Deferred`]) are worked out here
    /// ([`ModuleGraph::resolve_deferred`]), each an update (their importers rechecked, which
    /// may step through more); what is left are the modules the resolver named but the project
    /// does not hold, each with the importer whose import named it, sorted. A host loading
    /// modules on demand (`solid_resolve::Packages::load_demanded`) loads those; adding them
    /// makes their importers dirty, so the rules run again and may want more (the next level
    /// of a re-export chain), until nothing is wanted.
    pub fn take_demand(&mut self) -> Demanded {
        let mut updates = Vec::new();
        let mut waiting: FxHashSet<(FileId, String)> = FxHashSet::default();
        loop {
            let demand = std::mem::take(&mut self.demand);
            let mut deferred: Vec<(FileId, String)> = Vec::new();
            for (importer, specifier) in demand {
                if self.graph.path(importer).is_none() {
                    continue;
                }
                if self
                    .graph
                    .deferred(importer)
                    .any(|record| record.specifier == specifier)
                {
                    deferred.push((importer, specifier));
                } else {
                    waiting.insert((importer, specifier));
                }
            }
            if deferred.is_empty() {
                break;
            }
            deferred.sort_unstable();
            for (importer, specifier) in deferred {
                let change = self.graph.resolve_deferred(importer, &specifier);
                updates.push(self.propagate(change));
                // Its answer may now name a module to load.
                waiting.insert((importer, specifier));
            }
        }
        let mut modules: Vec<(FileId, String)> = Vec::new();
        for (importer, specifier) in waiting {
            for (record, answer) in self.graph.unloaded(importer) {
                if record.specifier == specifier
                    && !matches!(
                        record.kind,
                        crate::scan::ImportKind::TypeOnly | crate::scan::ImportKind::Dynamic
                    )
                    && self.graph.file(answer).is_none()
                {
                    modules.push((importer, answer.to_owned()));
                }
            }
        }
        modules.sort_unstable();
        modules.dedup();
        Demanded { modules, updates }
    }

    /// See [`query::exports`].
    pub fn exports(&self, file: FileId) -> BTreeMap<String, Resolved> {
        query::exports(&self.graph, self, file)
    }

    /// D4's analysis of the file's current text, under the project's checks; `None` without
    /// checks, for a file another frontend supplies, or when the compiler refuses the module
    /// ([`Project::diagnostics`] then holds the error).
    ///
    /// The checks do not read it (the `store` module): it is computed on the first request
    /// for the file, from its stored text (one parse and D4's analysis), and kept until the
    /// text or the checks change.
    pub fn analysis(&self, file: FileId) -> Option<&Arc<Analysis>> {
        let state = self.state(file)?;
        let checks = state.checks.as_ref()?;
        if !checks.analyzed {
            return None;
        }
        checks
            .analysis
            .get_or_init(|| {
                crate::store::full_analysis(
                    self.checks.as_ref()?,
                    self.graph.path(file)?,
                    self.text(file)?,
                )
            })
            .as_ref()
    }

    /// The file's single-file diagnostics: the analysis's warnings, the D6 rules' and what a
    /// cross-module rule decides from the file alone (`solid/uncalled-signal` on a signal the
    /// file declares), or the compile error. They depend on its text and the checks only.
    pub fn local_diagnostics(&self, file: FileId) -> &[Diagnostic] {
        self.state(file)
            .and_then(|state| state.checks.as_ref())
            .map_or(&[], |checks| &checks.local)
    }

    /// The file's cross-module diagnostics, as of the last edit's dirty walk.
    pub fn cross_diagnostics(&self, file: FileId) -> &[Diagnostic] {
        self.state(file)
            .and_then(|state| state.checks.as_ref())
            .map_or(&[], |checks| &checks.cross)
    }

    /// What the file's origin table says of spans, kept with its single-file results: for a
    /// front end that generates code (TSRX), the spans only generated nodes carry, sorted
    /// (`solid_syntax::origin::Origin::generated_only`); `None` for a script (authored
    /// throughout) and without checks.
    pub fn generated_spans(&self, file: FileId) -> Option<&[solid_kernel::Span]> {
        self.state(file)?.checks.as_ref()?.generated.as_deref()
    }

    /// Whether `span` of the file points at code its front end generated (TSRX: an empty span,
    /// or one only generated nodes carry; ARCHITECTURE.md D11), so a tool shows nothing there:
    /// a hover on a `@switch` case's generated `===`. Never for a script, nor without checks.
    pub fn is_generated_span(&self, file: FileId, span: solid_kernel::Span) -> bool {
        self.generated_spans(file).is_some_and(|generated| {
            span.is_empty()
                || generated
                    .binary_search_by_key(&(span.start, span.end), |s| (s.start, s.end))
                    .is_ok()
        })
    }

    /// The file's side of the cross-module rules (what it does with its imports).
    pub fn uses(&self, file: FileId) -> &[ImportUse] {
        self.state(file)
            .and_then(|state| state.checks.as_ref())
            .map_or(&[], |checks| &checks.uses)
    }

    /// Every diagnostic of the file, single-file and cross-module, in source order.
    pub fn diagnostics(&self, file: FileId) -> Vec<&Diagnostic> {
        let mut all: Vec<&Diagnostic> = self
            .local_diagnostics(file)
            .iter()
            .chain(self.cross_diagnostics(file))
            .collect();
        all.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
        all
    }

    fn state(&self, file: FileId) -> Option<&FileState> {
        self.files.get(file.index())?.as_ref()
    }

    fn state_mut(&mut self, file: FileId) -> &mut FileState {
        if self.files.len() <= file.index() {
            self.files.resize_with(file.index() + 1, || None);
        }
        self.files[file.index()].get_or_insert(FileState {
            text: Text::None,
            summary: None,
            error: None,
            pending: Pending::None,
            checks: None,
        })
    }

    /// The file's scan as the graph holds it: its import records, or its parse error (which
    /// keeps them).
    fn scanned(&self, file: FileId) -> Result<Vec<ImportRecord>, Diagnostic> {
        match self.graph.error(file) {
            Some(error) => Err(error.clone()),
            None => Ok(self
                .graph
                .imports(file)
                .map(|(record, _)| record.clone())
                .collect()),
        }
    }

    fn check_args(&self) -> Option<(&Checks, u64, bool)> {
        self.checks
            .as_ref()
            .map(|checks| (checks, self.generation, self.shared))
    }

    /// Whether the file's results are those of `text` under the current checks.
    fn current(&self, file: FileId, text: &str) -> bool {
        self.state(file)
            .is_some_and(|state| state.text.is(text) && self.current_checks(state))
    }

    /// Whether the file's results are those of the text with `digest` under the current checks.
    fn current_digest(&self, file: FileId, digest: Digest) -> bool {
        self.state(file)
            .is_some_and(|state| state.text.has_digest(digest) && self.current_checks(state))
    }

    fn current_checks(&self, state: &FileState) -> bool {
        matches!(state.pending, Pending::None)
            && match (&self.checks, &state.checks) {
                (None, _) => true,
                (Some(_), Some(checks)) => checks.generation == self.generation,
                (Some(_), None) => false,
            }
    }

    fn set_parsed(&mut self, file: FileId, text: Text, parsed: Parsed) {
        let state = self.state_mut(file);
        state.text = text;
        state.pending = Pending::Parsed(parsed.summary);
        state.checks = parsed.checks;
    }

    /// Recomputes the cross-module diagnostics of `files` from their stored uses.
    fn recheck_cross(&mut self, files: &[FileId]) {
        let Some(checks) = &self.checks else {
            return;
        };
        let rules = &checks.project_rules;
        let demand = query::Demand::new(&*self);
        let results: Vec<(FileId, Vec<Diagnostic>)> = files
            .iter()
            .filter_map(|&file| {
                let uses = &self.state(file)?.checks.as_ref()?.uses;
                Some((file, check_uses(&self.graph, &demand, file, uses, rules)))
            })
            .collect();
        let needed = demand.into_needed(&self.graph);
        self.demand.extend(needed);
        for (file, cross) in results {
            if let Some(Some(FileState {
                checks: Some(checks),
                ..
            })) = self.files.get_mut(file.index())
            {
                checks.cross = cross;
            }
        }
    }

    fn propagate(&mut self, change: Change) -> Update {
        if let Some(removed) = change.removed
            && let Some(slot) = self.files.get_mut(removed.index())
        {
            *slot = None;
        }
        let edges_changed: FxHashSet<FileId> =
            change.edges.iter().map(|diff| diff.importer).collect();
        let Self { graph, files, .. } = self;
        let mut changed: FxHashSet<FileId> = FxHashSet::default();
        let dirty = graph.dirty(&change.roots, |file: FileId| {
            let Some(Some(state)) = files.get_mut(file.index()) else {
                return true;
            };
            let own = refresh(state);
            let forwarded = files[file.index()]
                .as_ref()
                .and_then(|state| state.summary.as_ref())
                .is_some_and(|summary| {
                    let specifiers = summary.forwarded_specifiers();
                    !specifiers.is_empty()
                        && (edges_changed.contains(&file)
                            || specifiers.iter().any(|specifier| {
                                let mut seen = FxHashSet::default();
                                match query::target(graph, file, specifier) {
                                    Target::File(next) => {
                                        reaches_changed(graph, files, next, &changed, &mut seen)
                                    }
                                    _ => false,
                                }
                            }))
                });
            let result = own || forwarded;
            if result {
                changed.insert(file);
            }
            result
        });
        debug_assert!(
            files
                .iter()
                .flatten()
                .all(|state| matches!(state.pending, Pending::None)),
            "every edited file is a root, so the walk summarized it"
        );
        self.recheck_cross(&dirty.files);
        Update { change, dirty }
    }
}

impl<R: Resolver> Summaries for Project<R> {
    fn summary(&self, file: FileId) -> Option<&Summary> {
        Project::summary(self, file)
    }
}

/// A file of a batch load as the host gave it.
enum Given<'t> {
    Text(Cow<'t, str>),
    Unread(Digest),
}

/// What a batch load found for a file.
enum Loaded {
    /// The store's results are those of its text already.
    Current,
    /// Processed (or from the cache) from its text: the given one, or the one read (`Some`).
    Parsed(Parsed, Option<String>),
    /// From the cache by its digest, the text not read.
    Unread(Parsed),
    /// Unread, missed by the cache, and the reader could not read it.
    Unreadable,
}

/// The cache's entry for the text with `digest` at `path`, decoded.
fn lookup(
    cache: &Cache,
    path: &str,
    digest: Digest,
    args: Option<(&Checks, u64, bool)>,
) -> Option<Parsed> {
    let bytes = cache.store.get(cache::key(&cache.context, path, digest))?;
    cache::decode(
        &bytes,
        path,
        digest,
        args.map(|(_, generation, _)| generation),
    )
}

/// [`process`], through the cache when there is one: a hit decodes the entry for this text,
/// a miss processes it and stores the result.
fn cached_process(
    cache: Option<&Cache>,
    path: &str,
    text: &str,
    args: Option<(&Checks, u64, bool)>,
) -> Parsed {
    let Some(cache) = cache else {
        return process(path, text, args);
    };
    let digest = Digest::of(text);
    if let Some(parsed) = lookup(cache, path, digest, args) {
        return parsed;
    }
    let parsed = process(path, text, args);
    cache.store.put(
        cache::key(&cache.context, path, digest),
        cache::encode(path, digest, &parsed),
    );
    parsed
}

/// Takes a changed file's new summary; whether it changed.
fn refresh(state: &mut FileState) -> bool {
    let next = match std::mem::replace(&mut state.pending, Pending::None) {
        Pending::None => return false,
        Pending::Parsed(summary) => match summary {
            Ok(summary) => {
                state.error = None;
                Some(summary)
            }
            Err(error) => {
                // An unparsable text keeps the last summary, as the graph keeps the last
                // edges: a half-typed line does not change what importers see.
                state.error = Some(error);
                return false;
            }
        },
        Pending::Given(summary) => summary,
    };
    let changed = match (&state.summary, &next) {
        (Some(old), Some(new)) => old.hash() != new.hash() || old != new,
        (None, None) => false,
        _ => true,
    };
    state.summary = next;
    changed
}

/// Whether `file`, or a file it forwards exports from (transitively), changed in this walk.
fn reaches_changed<R: Resolver>(
    graph: &ModuleGraph<R>,
    files: &[Option<FileState>],
    file: FileId,
    changed: &FxHashSet<FileId>,
    seen: &mut FxHashSet<FileId>,
) -> bool {
    if changed.contains(&file) {
        return true;
    }
    if !seen.insert(file) {
        return false;
    }
    let Some(Some(state)) = files.get(file.index()) else {
        return false;
    };
    let Some(summary) = &state.summary else {
        return false;
    };
    summary.forwarded_specifiers().into_iter().any(|specifier| {
        match query::target(graph, file, specifier) {
            Target::File(next) => reaches_changed(graph, files, next, changed, seen),
            _ => false,
        }
    })
}
