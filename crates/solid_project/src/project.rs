//! The project store over the module graph: each file's text, its module summary (D8) and, when
//! the project checks, its analysis (D4) and diagnostics (D6 and the cross-module rules), kept
//! current one edit at a time, with the summary-hash cutoff on the dirty set.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use rustc_hash::{FxHashMap, FxHashSet};
use solid_compile::facts::Analysis;
use solid_kernel::{Diagnostic, Suggestion};
use solid_summary::{Fact, Imported, Summary};

use crate::cache::{self, Cache, Digest, Store};
use crate::dirty::DirtySet;
use crate::graph::{Change, FileId, ModuleGraph, Target};
use crate::query::{self, Resolved, Summaries};
use crate::resolve::{JsPrograms, Resolver, normalize_path};
use crate::rules::{ImportUse, check_uses, settle_imported};
use crate::scan::ImportRecord;
use crate::store::{
    CheckArgs, Checks, Coverage, FileChecks, Observer, Parsed, parallel_map, process,
};
use crate::types::{self as type_layer, FileTypes, TypeBatch, TypeReply, TypeRequest, TypeState};
use solid_check::types::{Answer, Ask, Question, TypeScope};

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

    /// The text, when it is read (an unread text only once a request read it).
    fn read(&self) -> Option<&str> {
        match self {
            Text::Read(text) => Some(text),
            Text::Unread { read, .. } => read.get().and_then(Option::as_deref),
            Text::None => None,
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
    /// Whether the current text may be a classic script (`Parsed::script`).
    script: bool,
    /// The type layer's answers to the checks' questions (D12).
    types: FileTypes,
    /// Bumped by every text change: a type answer is for one revision.
    revision: u64,
    /// The text's hash, for the type layer's cache keys (computed on first use).
    text_digest: std::sync::OnceLock<Digest>,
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
    /// The type layer's state (D12, [`crate::types`]).
    types: TypeState,
    /// Whether a generating front end's fixes are checked to load again only when asked for
    /// ([`Project::set_fix_checks_on_request`]).
    fixes_on_request: bool,
    /// How many fixes [`Project::fixes_of`] loaded again since the project was made.
    fix_loads: std::sync::atomic::AtomicU64,
    /// Which JavaScript files only an import can bring into a checking program one does
    /// ([`Project::reach_programs`]): computed after a graph change that can move one
    /// ([`Project::moves_programs`]), while some program checks JavaScript.
    reached: OnceLock<ProgramReach>,
    /// Some file was processed with a provisional coverage (`JsPrograms::Pending`): the next
    /// propagation asks every JavaScript file again.
    provisional: std::sync::atomic::AtomicBool,
    /// The names a constant can be read under ([`query::constant_names`]), until a summary
    /// changes: a non-relative import of another name is answered with no alias work.
    constant_names: OnceLock<Arc<FxHashSet<String>>>,
    /// By name: the files whose checks read it through a non-relative specifier
    /// ([`FileChecks::constants`], registered by [`Project::reconstant`], which every file
    /// with new checks passes through). Such a file may have no edge to the module that
    /// answers it (a condition's other target; an alias the name filter never resolved), so a
    /// summary that gains, changes or loses the name asks them again ([`Project::propagate`]).
    /// A superset: an entry no longer read costs a lookup.
    alias_readers: FxHashMap<String, FxHashSet<FileId>>,
    /// The files whose checks asked whether an import's binding is initialized
    /// (`query::ConstantQuery::initialized`, registered by [`Project::reconstant`]): the
    /// answer rests on the graph past the importer, so a change asks again every one it may
    /// move: after an edit of one file's text, those reaching what it moved
    /// ([`Project::moved_reach`]); after any other change, every one. A superset: an entry no
    /// longer asking is dropped when processed again, or on a pass that asks every one.
    init_readers: FxHashSet<FileId>,
    /// `query::ConstantQuery::acyclic`'s walk, kept across asks and edits
    /// (`query::Closures`): an initial ask reads what earlier ones closed, and an edit drops the
    /// marks of the files that reach what it changed alone ([`Project::propagate`]).
    closures: std::sync::Mutex<query::Closures>,
    /// The graph's revision before the edit [`Project::update`] (or
    /// [`Project::update_observed`]) is making, which changes one file's text alone: its
    /// [`Project::propagate`] then asks again only the init readers that reach what the edit
    /// moved. Any other change asks every one again.
    edit_from: Option<u64>,
    /// By stem (the path a relative specifier or an alias target names, its module extension
    /// stripped): the files reading a constant through it. A file created or removed there
    /// (`c.js` beside `c.ts`, a `c/index.ts`, a `c/package.json`) may make the specifier name
    /// one file or two ([`crate::resolve::one_file`]): they are asked again
    /// ([`Project::disk_changed`], [`Project::propagate`]'s roots, [`Project::remove`]).
    stem_readers: FxHashMap<String, FxHashSet<FileId>>,
    /// The bundler's aliases the host applies beyond the checks' render
    /// ([`Project::set_bundler_aliases`]), for Solid's identity alone.
    bundler_aliases: Option<Vec<solid_semantic::host::Alias>>,
    /// What the resolver said of each module's Solid specifiers when a cross-module report's
    /// identity was last read there ([`Project::solid_identity`]): a configuration change that
    /// moves one makes the files whose reports rest on it dirty ([`Project::rescope_js`]).
    identity_read: std::sync::Mutex<FxHashMap<FileId, solid_semantic::calls::Redirected>>,
    /// Whether the bundler's aliases (the checks' render's, then [`Project::set_bundler_aliases`]')
    /// may redirect a Solid specifier ([`solid_semantic::calls::Host::of_bundler`]): read once
    /// per configuration ([`Project::refresh_aliased`]).
    aliased: bool,
    /// Per file: the modules declaring the imported signals its cross-module diagnostics name,
    /// by the use's span, as [`crate::rules::check_uses`] resolved them (no resolution again:
    /// [`Project::rests_on`]).
    signal_origins: FxHashMap<FileId, Vec<(solid_kernel::Span, FileId)>>,
    /// The reverse of `signal_origins`: per declaring module, the files whose reports rest on
    /// it ([`Project::identity_moved`]). A superset: an entry no longer true costs a check.
    resting: FxHashMap<FileId, FxHashSet<FileId>>,
    /// Which builds load each module ([`crate::builds`]): computed when a file's checks ask
    /// (`solid_check`'s `Ask::Loaded`, settled by [`Project::recheck_cross`]), dropped by every
    /// propagation (any edit may move an entry, an edge or a kept import), and computed again
    /// then only if some file still asks.
    builds: OnceLock<crate::builds::Builds>,
    /// What the build fact's per-request walk read of each module, by text, kept across its
    /// computations (`crate::builds::RenderCache`): an edit re-reads only the modules it
    /// changed.
    render_cache: std::sync::Mutex<crate::builds::RenderCache>,
    /// The files whose checks ask which builds load them (`Ask::Loaded`, in the cases left to
    /// the summaries and the graph) or the importers' props (`Ask::PropsConstant`,
    /// `Ask::PropsThisFree`: any file may open the world or add a site), kept by [`Project::recheck_cross`], which every file
    /// whose checks change passes through: a propagation settles them again without a look at
    /// any other file. A superset: a removed file costs a lookup.
    build_readers: FxHashSet<FileId>,
    /// The answers to `solid_check`'s `Ask::PropsConstant` ([`crate::foreign_props`]), dropped
    /// with `builds` and on every disk change.
    foreign_props: crate::foreign_props::Cache,
}

/// What [`Project::reach_programs`] found.
#[derive(Default)]
struct ProgramReach {
    /// The project files a checking program's root imports, transitively (roots included),
    /// among the files that lead to a waiting file (the only ones whose reach matters).
    reached: FxHashSet<FileId>,
    /// The files not reached whose imports lead to a JavaScript file that waits
    /// (`JsPrograms::Imported`) not reached, and those files: an import added from a reached
    /// file to one of them can bring it in.
    ancestors: FxHashSet<FileId>,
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
            types: TypeState::default(),
            fixes_on_request: false,
            fix_loads: std::sync::atomic::AtomicU64::new(0),
            reached: OnceLock::new(),
            constant_names: OnceLock::new(),
            alias_readers: FxHashMap::default(),
            init_readers: FxHashSet::default(),
            closures: std::sync::Mutex::default(),
            edit_from: None,
            stem_readers: FxHashMap::default(),
            provisional: std::sync::atomic::AtomicBool::new(false),
            bundler_aliases: None,
            identity_read: std::sync::Mutex::default(),
            aliased: false,
            signal_origins: FxHashMap::default(),
            resting: FxHashMap::default(),
            builds: OnceLock::new(),
            render_cache: Default::default(),
            build_readers: FxHashSet::default(),
            foreign_props: Default::default(),
        }
    }

    /// A project that checks every file it holds with `checks`.
    pub fn with_checks(resolver: R, checks: Checks) -> Self {
        let mut project = Self::new(resolver);
        project.shared = checks.shares_summary_analysis();
        project.checks = Some(checks);
        project.refresh_aliased();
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
        self.graph.resolver().set_store(store.clone());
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

    /// Whether a front end that generates code (TSRX) has each fix of a file checked to load
    /// again (the edited text lowered: ARCHITECTURE.md D11) only when a tool asks for the file's
    /// fixes ([`Project::fixes`], [`Project::fixes_of`]) rather than whenever the file is
    /// processed (the default). Checking costs a load per fix, so an editor, which shows a
    /// file's fixes only in a code action, keeps keystrokes from paying for every fix of the
    /// file. What a tool is offered is the same either way; [`Project::diagnostics`] then
    /// holds the fixes not checked yet, which a tool reads through [`Project::fixes`]. Files
    /// already processed keep their results.
    pub fn set_fix_checks_on_request(&mut self, on_request: bool) {
        self.fixes_on_request = on_request;
    }

    /// Whether the fixes a rule marks [`solid_kernel::Suggestion::verified`] are typed
    /// (`Ask::Verify`, the default) or withheld unasked: a host whose output never shows a
    /// suggestion (the human CLI) saves an overlay and a check of the file per fix. Answer
    /// sets holding an untyped `Ask::Verify` are not kept in the disk cache, so a host that
    /// shows suggestions never reads one.
    pub fn set_typed_fixes(&mut self, typed: bool) {
        self.types.untyped_fixes = !typed;
    }

    /// How many fixes [`Project::fixes`] and [`Project::fixes_of`] checked by loading the
    /// edited text again since the project was made (a host's measurement, and what a test
    /// reads to see that nothing was checked before a fix was asked for).
    pub fn fix_loads(&self) -> u64 {
        self.fix_loads.load(std::sync::atomic::Ordering::Relaxed)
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
        self.edit_from = Some(self.graph.revision());
        if let Some(file) = self.graph.file(&path)
            && self.current(file, text)
        {
            // Same text, same results; still a root of the edit (its edges as they are).
            let change = self.graph.update_scanned(&path, self.scanned(file));
            return self.propagate(change);
        }
        let ask = || self.asked_programs(&path);
        let resolve = || self.graph.resolver().solid_redirects(&path);
        let id = self.graph.file(&path);
        let asker = self.constant_asker();
        let constants = |specifier: &str, name: &str| asker.constant(id, specifier, name);
        let parsed = process(
            &path,
            text,
            self.check_args(),
            &Coverage::ask(&ask, &resolve).with_constants(&constants, true),
        );
        let change = self.graph.update_scanned(&path, parsed.imports.clone());
        let file = self.graph.file(&path).expect("just updated");
        self.set_parsed(file, Text::Read(text.to_owned()), parsed);
        self.propagate(change)
    }

    /// A recorder of the file at `path` for a compile to fill from its own session
    /// ([`Observer`], ARCHITECTURE.md D10: the Vite dev server parses a module once for its
    /// compile and the store); `None` without checks. Hand it to [`Project::update_observed`]
    /// with the text the compile read.
    pub fn observer(&self, path: &str) -> Option<Observer> {
        let checks = self.checks.as_ref()?;
        let path = normalize_path(path);
        let programs = self.programs(&path);
        Some(Observer::new(
            path,
            checks.clone(),
            self.generation,
            self.shared,
            programs,
        ))
    }

    /// [`Project::update`] with the record a compile made of `text` ([`Project::observer`]):
    /// the store loads the file itself only when the compile could not record it (or the
    /// checks changed since the observer was made). Whether the compile's record was used.
    pub fn update_observed(&mut self, observer: Observer, text: &str) -> (Update, bool) {
        let path = observer.path;
        self.edit_from = Some(self.graph.revision());
        if let Some(file) = self.graph.file(&path)
            && self.current(file, text)
        {
            let change = self.graph.update_scanned(&path, self.scanned(file));
            return (self.propagate(change), false);
        }
        let current = self.checks.is_some()
            && observer.generation == self.generation
            && self.programs(&path) == observer.programs;
        let (parsed, used) = match observer.parsed {
            Some(parsed) if current => (parsed, true),
            _ => {
                let ask = || self.asked_programs(&path);
                let resolve = || self.graph.resolver().solid_redirects(&path);
                let id = self.graph.file(&path);
                let asker = self.constant_asker();
                let constants = |specifier: &str, name: &str| asker.constant(id, specifier, name);
                (
                    process(
                        &path,
                        text,
                        self.check_args(),
                        &Coverage::ask(&ask, &resolve).with_constants(&constants, true),
                    ),
                    false,
                )
            }
        };
        let change = self.graph.update_scanned(&path, parsed.imports.clone());
        let file = self.graph.file(&path).expect("just updated");
        self.set_parsed(file, Text::Read(text.to_owned()), parsed);
        (self.propagate(change), used)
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
        let stale: Vec<(&str, &Given<'_>, bool, Option<FileId>)> = files
            .iter()
            .map(|(path, given)| {
                let id = self.graph.file(path);
                let current = id.is_some_and(|file| match given {
                    Given::Text(text) => self.current(file, text),
                    Given::Unread(digest) => self.current_digest(file, *digest),
                });
                (path.as_str(), given, !current, id)
            })
            .collect();
        let args = self.check_args();
        let cache = self.cache.as_ref();
        let reader = self.reader.as_ref();
        let asker = self.coverage_asker();
        let loaded = parallel_map(&stale, |&(path, given, stale, id)| {
            if !stale {
                return Loaded::Current;
            }
            // The coverage, asked only when a rule needs it.
            let ask = || asker.programs(path, id);
            let resolve = || asker.resolver.solid_redirects(path);
            // Not answered on the load's threads (the graph is the main thread's): every import
            // the constants read is recorded, and [`Project::reconstant`] answers them once the
            // load applied every summary, processing again the files that read a constant.
            let js = &Coverage::ask(&ask, &resolve).with_constants(&unanswered, false);
            match given {
                Given::Text(text) => {
                    Loaded::Parsed(cached_process(cache, path, text, args, js), None)
                }
                Given::Unread(digest) => {
                    if let Some(parsed) =
                        cache.and_then(|cache| lookup(cache, path, *digest, args, js))
                    {
                        return Loaded::Unread(parsed);
                    }
                    match reader.and_then(|read| read(path)) {
                        Some(text) => {
                            Loaded::Parsed(cached_process(cache, path, &text, args, js), Some(text))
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
        self.refresh_aliased();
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
                let path = self.graph.path(file)?;
                Some((file, path, given))
            })
            .collect();
        let args = self.check_args();
        let cache = self.cache.as_ref();
        let reader = self.reader.as_ref();
        let asker = self.coverage_asker();
        let parsed = parallel_map(&files, |&(file, path, ref given)| {
            args?;
            let ask = || asker.programs(path, Some(file));
            let resolve = || asker.resolver.solid_redirects(path);
            // Answered by [`Project::reconstant`] below, as for a load.
            let js = &Coverage::ask(&ask, &resolve).with_constants(&unanswered, false);
            Some(match given {
                Given::Text(text) => (cached_process(cache, path, text, args, js).checks, None),
                Given::Unread(digest) => {
                    if let Some(parsed) =
                        cache.and_then(|cache| lookup(cache, path, *digest, args, js))
                    {
                        (parsed.checks, None)
                    } else {
                        match reader.and_then(|read| read(path)) {
                            Some(text) if Digest::of(&text) == *digest => (
                                cached_process(cache, path, &text, args, js).checks,
                                Some(text),
                            ),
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
            self.types.candidates.insert(file);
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
            // Answers are by question: those the new checks ask again still hold.
            let answers = &state.types.answers;
            if let Some(checks) = &mut state.checks {
                checks.resolve(Some(answers));
            }
        }
        let all: Vec<FileId> = self.graph.files().collect();
        // The kept imports are the checks' (computed when a rule may ask the build fact).
        self.builds = OnceLock::new();
        self.foreign_props.reset();
        self.reconstant(&all, Reask::All);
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
        // A script's globals go with it, whoever read them.
        self.types.script_removed |= self
            .graph
            .file(path)
            .is_some_and(|file| self.is_script(file));
        let change = self.graph.remove(path)?;
        let mut update = self.propagate(change);
        // A candidate gone: the specifiers that named it beside another may name one file now.
        let gone = self.disk_changed(&[path]);
        for file in gone.dirty.files {
            if !update.dirty.files.contains(&file) {
                update.dirty.files.push(file);
            }
        }
        Some(update)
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
            let ask = || self.asked_programs(&path);
            let resolve = || self.graph.resolver().solid_redirects(&path);
            let asker = self.constant_asker();
            let constants =
                |specifier: &str, name: &str| asker.constant(Some(file), specifier, name);
            let parsed = process(
                &path,
                &text,
                self.check_args(),
                &Coverage::ask(&ask, &resolve).with_constants(&constants, true),
            );
            let state = self.state_mut(file);
            state.pending = Pending::Parsed(parsed.summary);
            state.checks = parsed.checks;
            state.script = parsed.script;
            self.types.candidates.insert(file);
        }
        let mut renamed = self.propagate(change);
        // The old path's stems: a candidate gone ([`Project::remove`]).
        let gone = self.disk_changed(&[from]);
        for file in gone.dirty.files {
            if !renamed.dirty.files.contains(&file) {
                renamed.dirty.files.push(file);
            }
        }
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
        // The type layer reads them too (a config's `include`, `strict`, `noCheck`): the next
        // batch has it read them again.
        for path in paths {
            self.types_changed(path);
        }
        let change = self.graph.invalidate(paths);
        let mut update = self.propagate(change);
        self.reask_aliased(&mut update);
        self.rescope_js(update)
    }

    /// Replaces the resolver (a new configuration) and re-resolves every import.
    pub fn set_resolver(&mut self, resolver: R) -> Update {
        let change = self.graph.set_resolver(resolver);
        let mut update = self.propagate(change);
        self.reask_aliased(&mut update);
        self.rescope_js(update)
    }

    /// Works out the imports of `file` written `specifier` that the resolver deferred
    /// ([`ModuleGraph::resolve_deferred`]).
    pub fn resolve_deferred(&mut self, file: FileId, specifier: &str) -> Update {
        let change = self.graph.resolve_deferred(file, specifier);
        self.propagate(change)
    }

    /// [`Project::resolve_deferred`] for many imports at once: one resolution round and one
    /// propagation (each propagation asks the cross-module facts again).
    pub fn resolve_deferred_many(&mut self, requests: &[(FileId, String)]) -> Update {
        let change = self.graph.resolve_deferred_many(requests);
        self.propagate(change)
    }

    /// Re-resolves every import after the resolver's configuration changed.
    pub fn resolve_all(&mut self) -> Update {
        let change = self.graph.resolve_all();
        let mut update = self.propagate(change);
        self.reask_aliased(&mut update);
        self.rescope_js(update)
    }

    /// The live files [`Project::alias_readers`] lists under one of `names`, and
    /// [`Project::stem_readers`] under one of `stems`; sorted.
    fn readers(&self, names: &FxHashSet<String>, stems: &[String]) -> Vec<FileId> {
        let mut found: Vec<FileId> = names
            .iter()
            .filter_map(|name| self.alias_readers.get(name))
            .chain(stems.iter().filter_map(|stem| self.stem_readers.get(stem)))
            .flatten()
            .copied()
            .filter(|file| self.graph.path(*file).is_some())
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Files created, edited or removed on disk that the project may not hold (a `.mjs`, a
    /// gitignored emit, a `package.json`, a file outside the walk): one beside the file a
    /// constant is read through can make its specifier name one file or two
    /// ([`crate::resolve::one_file`]), so the files reading a constant through its stem
    /// ([`Project::stem_readers`]) are asked again. The update's dirty files are those
    /// processed again.
    pub fn disk_changed(&mut self, paths: &[&str]) -> Update {
        // What the cross-module prop fact's walk holds of the disk (`crate::foreign_props`):
        // the files changed are read again, an add, a removal or a link change walks again.
        // Whether it dropped anything the walk read.
        let moved = {
            let normalized: Vec<String> = paths.iter().map(|path| normalize_path(path)).collect();
            let normalized: Vec<&str> = normalized.iter().map(String::as_str).collect();
            self.foreign_props.disk_changed(&normalized)
        };
        let stems: Vec<String> = paths
            .iter()
            .map(|path| normalize_path(path))
            .flat_map(|path| {
                crate::resolve::stems_of(&path)
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();
        let readers = self.readers(&FxHashSet::default(), &stems);
        let mut files = self.reconstant(&readers, Reask::All);
        self.recheck_cross(&files);
        // A `package.json`, an `index.html`, a config the build fact reads its entries from, or a
        // file of an app's public directory (one may now shadow a page's script): the fact is
        // computed again and the files asking it are settled again.
        let normalized: Vec<String> = paths.iter().map(|path| normalize_path(path)).collect();
        if self
            .builds
            .get()
            .is_some_and(|builds| normalized.iter().any(|path| builds.reads(path)))
        {
            self.builds = OnceLock::new();
            self.foreign_props.reset();
            let readers: Vec<FileId> = self
                .build_readers()
                .into_iter()
                .filter(|file| !files.contains(file))
                .collect();
            // Those whose results moved are in the update, for the hosts to publish.
            let moved = self.recheck_cross(&readers);
            files.extend(moved);
        }
        // A file on disk the walk read may open the world the cross-module prop fact closes
        // (`crate::foreign_props`), or add a way to the component: its answers are computed again
        // and the files asking them settled again. A change at nothing it read (an unrelated
        // JSON file, an edit of a file it never reads) moves no answer.
        if !moved {
            let mut update = Update {
                change: Change::default(),
                dirty: Default::default(),
            };
            update.dirty.files = files;
            return update;
        }
        self.foreign_props.reset();
        let readers: Vec<FileId> = self
            .build_readers()
            .into_iter()
            .filter(|&file| {
                !files.contains(&file)
                    && self
                        .state(file)
                        .and_then(|state| state.checks.as_ref())
                        .is_some_and(asks_props)
            })
            .collect();
        let moved = self.recheck_cross(&readers);
        files.extend(moved);
        let mut update = Update {
            change: Change::default(),
            dirty: Default::default(),
        };
        update.dirty.files = files;
        update
    }

    /// After the resolver's configs may have changed ([`Project::invalidate`],
    /// [`Project::resolve_all`], [`Project::set_resolver`]): a config an alias reads (a
    /// `package.json`'s `imports`, a `tsconfig.json`'s `paths`) may move what a constant read
    /// through one is without moving the graph's target (a `node` condition added beside it),
    /// so the files that read one are asked again ([`Project::reconstant`]); those processed
    /// again join the update's dirty files.
    fn reask_aliased(&mut self, update: &mut Update) {
        let names: FxHashSet<String> = self.alias_readers.keys().cloned().collect();
        let aliased = self.readers(&names, &[]);
        if aliased.is_empty() {
            return;
        }
        for file in self.reconstant(&aliased, Reask::All) {
            if !update.dirty.files.contains(&file) {
                update.dirty.files.push(file);
            }
        }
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

    /// What the module summaries prove of `import { name } from "specifier"` written in `file`,
    /// as the file's checks read it (D8: an exported constant, or the props a component inserts
    /// in place, #134), under the summaries the project holds now: the answer the store hands
    /// its checks through `Host::ask_import` and `Host::ask_component`. A host that runs a
    /// file's checks itself (a compile beside the project) passes it there to get the same
    /// results.
    pub fn imported(
        &self,
        file: FileId,
        specifier: &str,
        name: &str,
    ) -> Option<solid_semantic::values::Exported> {
        self.constant_asker()
            .constant(Some(file), specifier, name)
            .and_then(|fact| crate::store::exported(&fact))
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
            // The deferred imports the cross-module props fact's walk found left
            // (`crate::foreign_props`): a bare specifier may name a project file (`paths`,
            // `baseUrl`, a self-reference), so they are worked out before its answer stands.
            // Only worked out: what they name is loaded only if a question steps through it.
            let mut props: Vec<(FileId, String)> = self
                .foreign_props
                .take_wanted()
                .into_iter()
                .filter(|(importer, specifier)| {
                    self.graph.path(*importer).is_some()
                        && self
                            .graph
                            .deferred(*importer)
                            .any(|record| record.specifier == *specifier)
                })
                .collect();
            if deferred.is_empty() && props.is_empty() {
                break;
            }
            deferred.sort_unstable();
            deferred.dedup();
            props.extend(deferred.iter().cloned());
            props.sort_unstable();
            props.dedup();
            // One change for the round (the resolver works them out ahead, in parallel), so one
            // dirty walk: n imports a question needs cost n resolutions, not n walks.
            let change = self.graph.resolve_deferred_many(&props);
            updates.push(self.propagate(change));
            // Their answers may now name modules to load.
            waiting.extend(deferred);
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

    /// What the single-file rules left unchecked in the file for a static marker or built-ins
    /// the project does not attest (`solid_check::Unattested`, W4): `No` without checks.
    pub fn unattested(&self, file: FileId) -> solid_check::Unattested {
        self.state(file)
            .and_then(|state| state.checks.as_ref())
            .map_or(solid_check::Unattested::No, |checks| checks.unattested)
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
    /// cross-module rule decides from the file alone (`solid/no-accessor-as-prop` on a signal the
    /// file declares), or the compile error. They depend on its text and the checks only.
    pub fn local_diagnostics(&self, file: FileId) -> &[Diagnostic] {
        self.state(file)
            .and_then(|state| state.checks.as_ref())
            .map_or(&[], |checks| &checks.local)
    }

    /// What the file's single-file rules leave to the project host's props questions (PR2 X1:
    /// an exported component's props proven constant by its importers' sites), as each case
    /// reports with no answer: settled with the cross-module diagnostics
    /// ([`Project::cross_diagnostics`]), not among [`Project::local_diagnostics`].
    pub fn props_deferred(&self, file: FileId) -> Vec<Diagnostic> {
        self.state(file)
            .and_then(|state| state.checks.as_ref())
            .map_or_else(Vec::new, |checks| {
                let asked: Vec<_> = checks
                    .import_pending
                    .iter()
                    .filter(|case| {
                        case.questions
                            .iter()
                            .any(|question| crate::foreign_props::Want::of(question.ask).is_some())
                    })
                    .cloned()
                    .collect();
                crate::store::resolved(&[], &asked, None, checks.generated.is_some())
            })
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

    /// Every diagnostic of the file, single-file and cross-module, in source order. A tool that
    /// offers their fixes reads them through [`Project::fixes`] (or [`Project::fixes_of`]):
    /// a file a front end generates code for may hold fixes not yet checked to load again
    /// (its cross-module diagnostics', and with [`Project::set_fix_checks_on_request`] its own).
    /// A cross-module rule's diagnostic is left out where Solid's identity is unproven for a
    /// module it rests on ([`Project::identity_holds`]), as the single-file checks are silent
    /// there.
    pub fn diagnostics(&self, file: FileId) -> Vec<&Diagnostic> {
        let mut all: Vec<&Diagnostic> = self
            .local_diagnostics(file)
            .iter()
            .chain(self.cross_diagnostics(file))
            .filter(|diagnostic| self.identity_holds(file, diagnostic))
            .collect();
        all.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
        all
    }

    /// The bundler's aliases the host applies, in order, when the checks' render does not say
    /// them (`Checks::render`'s `aliases`, which the single-file checks read): a host whose
    /// single-file checks run elsewhere (the Vite plugin's compiles) gives them here, so the
    /// cross-module rules read Solid's identity as those checks do
    /// ([`Project::identity_holds`]). Read for that alone; `None` (the default): only the
    /// render's.
    pub fn set_bundler_aliases(&mut self, aliases: Option<Vec<solid_semantic::host::Alias>>) {
        self.bundler_aliases = aliases;
        self.refresh_aliased();
    }

    /// Reads [`Project::aliased`] again from the aliases now configured.
    fn refresh_aliased(&mut self) {
        use solid_semantic::calls::Host;
        let render = self
            .checks
            .as_ref()
            .and_then(|checks| checks.render.aliases.known());
        let aliased = |aliases: Option<&Vec<solid_semantic::host::Alias>>| {
            aliases.is_some_and(|aliases| !Host::of_bundler(Some(aliases)).redirected.is_empty())
        };
        self.aliased = aliased(render) || aliased(self.bundler_aliases.as_ref());
    }

    /// Whether Solid's identity is proven for the module `file` as its single-file checks read
    /// it (`solid_check`'s `CheckCx::solid_host`): the bundler's aliases (the render's, then
    /// [`Project::set_bundler_aliases`]') touch no Solid specifier
    /// ([`solid_semantic::calls::Host::of_bundler`]), and the resolver sends the module's
    /// Solid specifiers to the installed packages ([`Resolver::solid_redirects`]: a
    /// `tsconfig.json` `paths` mapping of `solid-js`, ...).
    pub fn solid_identity(&self, file: FileId) -> bool {
        let Some(path) = self.graph.path(file) else {
            return false;
        };
        if self.aliased {
            return false;
        }
        let redirects = self.graph.resolver().solid_redirects(path);
        self.identity_read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(file, redirects);
        redirects.is_empty()
    }

    /// The files whose cross-module reports rest on a module whose Solid specifiers the
    /// resolver now sends elsewhere than when [`Project::solid_identity`] last read them (a
    /// `tsconfig.json` edit): their reported diagnostics may have changed.
    fn identity_moved(&self) -> Vec<FileId> {
        let resolver = self.graph.resolver();
        let moved: FxHashSet<FileId> = {
            let mut read = self
                .identity_read
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            read.retain(|file, _| self.graph.path(*file).is_some());
            read.iter()
                .filter(|(file, asked)| {
                    self.graph
                        .path(**file)
                        .is_some_and(|path| resolver.solid_redirects(path) != **asked)
                })
                .map(|(file, _)| *file)
                .collect()
        };
        // A moved module's own reports, and the reports resting on it (the reverse index).
        let rule =
            |diagnostic: &Diagnostic| crate::rules::ProjectRule::from_id(diagnostic.code).is_some();
        let mut dependents: Vec<FileId> = moved
            .iter()
            .flat_map(|module| {
                std::iter::once(*module)
                    .chain(self.resting.get(module).into_iter().flatten().copied())
            })
            .filter(|&file| {
                self.local_diagnostics(file)
                    .iter()
                    .chain(self.cross_diagnostics(file))
                    .any(|diagnostic| {
                        rule(diagnostic)
                            && self
                                .rests_on(file, diagnostic)
                                .is_some_and(|on| on.iter().any(|module| moved.contains(module)))
                    })
            })
            .collect();
        dependents.sort_unstable();
        dependents.dedup();
        dependents
    }

    /// The modules whose Solid identity `diagnostic`, one of `file`'s, rests on, when a
    /// cross-module rule reported it (`None` for another rule's): the file itself, first (its
    /// own Solid imports, and the `@solidjs/web` its JSX output imports: the attribute is
    /// written once there), and, for a use of an imported signal, the module declaring it
    /// (D8's summary made the export a signal from that module's own Solid primitives:
    /// `solid_summary` reads no other module), followed through re-exports.
    pub fn rests_on(&self, file: FileId, diagnostic: &Diagnostic) -> Option<Vec<FileId>> {
        crate::rules::ProjectRule::from_id(diagnostic.code)?;
        let mut on = vec![file];
        let origin = self.signal_origins.get(&file).and_then(|origins| {
            origins
                .iter()
                .find(|(span, _)| *span == diagnostic.span)
                .map(|(_, origin)| *origin)
        });
        on.extend(origin);
        Some(on)
    }

    /// Whether `diagnostic`, one of `file`'s, holds under Solid's identity: always for a
    /// single-file rule's (its checks read the identity themselves); for a cross-module rule's
    /// (whose facts read Solid's specifiers alone), when it is proven for every module the
    /// diagnostic rests on ([`Project::rests_on`], [`Project::solid_identity`]).
    pub fn identity_holds(&self, file: FileId, diagnostic: &Diagnostic) -> bool {
        self.rests_on(file, diagnostic)
            .is_none_or(|on| on.into_iter().all(|module| self.solid_identity(module)))
    }

    /// The suggestions of `diagnostic`, one of the file's ([`Project::diagnostics`]), that a
    /// tool may offer: all of them for a script; for a file a front end generates code for,
    /// those whose edited text loads again in the file's language (ARCHITECTURE.md D11,
    /// `solid_frontend::suggestions_load`), checked now for any not checked yet and kept for
    /// the file's text. None when the file's text cannot be read.
    pub fn fixes<'d>(&self, file: FileId, diagnostic: &'d Diagnostic) -> Vec<&'d Suggestion> {
        self.fixes_of(file, &[diagnostic]).pop().unwrap_or_default()
    }

    /// [`Project::fixes`] of each of `diagnostics` (the file's), the fixes not checked yet
    /// checked together: a file's "fix all".
    pub fn fixes_of<'d>(
        &self,
        file: FileId,
        diagnostics: &[&'d Diagnostic],
    ) -> Vec<Vec<&'d Suggestion>> {
        let all = || {
            diagnostics
                .iter()
                .map(|diagnostic| diagnostic.suggestions.iter().collect())
                .collect()
        };
        let Some(checks) = self.state(file).and_then(|state| state.checks.as_ref()) else {
            return all();
        };
        if checks.generated.is_none() {
            return all();
        }
        let language = self
            .graph
            .path(file)
            .and_then(|path| solid_frontend::Language::of(path).ok());
        let (Some(language), Some(text)) = (language, self.text(file)) else {
            return diagnostics.iter().map(|_| Vec::new()).collect();
        };
        // Checked when the file was processed: its single-file diagnostics' fixes (the same
        // edits on the same text load the same way, whichever diagnostic offers them).
        let on_load: std::collections::HashSet<&Suggestion> = if checks.fixes_verified {
            checks
                .local
                .iter()
                .flat_map(|local| &local.suggestions)
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        let checked_on_load = |suggestion: &Suggestion| on_load.contains(suggestion);
        let mut verdicts = checks.verdicts.lock().unwrap_or_else(|e| e.into_inner());
        let mut unchecked: Vec<&Suggestion> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for suggestion in diagnostics.iter().flat_map(|d| &d.suggestions) {
            if !verdicts.contains_key(&suggestion.edits)
                && !checked_on_load(suggestion)
                && seen.insert(&suggestion.edits)
            {
                unchecked.push(suggestion);
            }
        }
        self.fix_loads
            .fetch_add(unchecked.len() as u64, std::sync::atomic::Ordering::Relaxed);
        // Checked together: a load per group of fixes that keep clear of one another, not a
        // load per fix (`solid_frontend::suggestions_load`).
        let loads = solid_frontend::suggestions_load(language, text, &unchecked);
        for (suggestion, loads) in unchecked.into_iter().zip(loads) {
            verdicts.insert(suggestion.edits.clone(), loads);
        }
        diagnostics
            .iter()
            .map(|diagnostic| {
                diagnostic
                    .suggestions
                    .iter()
                    .filter(|suggestion| {
                        verdicts
                            .get(&suggestion.edits)
                            .copied()
                            .unwrap_or_else(|| checked_on_load(suggestion))
                    })
                    .collect()
            })
            .collect()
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
            script: false,
            types: FileTypes::default(),
            revision: 0,
            text_digest: std::sync::OnceLock::new(),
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

    /// What the host knows of the TypeScript programs that hold the file at `path`, for a
    /// JavaScript file with no pragma (the coverage fact, `crate::rules::TypeScope`; D12): the
    /// resolver's configuration answers ([`Resolver::js_programs`]), and where only an import
    /// from a checking program's files can bring the file in, the import graph does
    /// ([`Project::reach_programs`], once per graph change). Unknown for any other file, and
    /// without checks. What the rules then read with the file's pragmas and dialect
    /// (`TypeScope::of`).
    ///
    /// A rule asks it only when it needs it ([`crate::store::Coverage`]), so a load may have
    /// computed no closure: asked here, it is computed now.
    pub fn programs(&self, path: &str) -> TypeScope {
        let file = self.graph.file(path);
        let asker = self.coverage_asker();
        let scope = asker.programs(path, file);
        if scope == TypeScope::Unknown
            && self.reached.get().is_none()
            && file.is_some()
            && self.checks.is_some()
            && crate::resolve::is_javascript(path)
            && self.graph.resolver().js_programs(path) == JsPrograms::Imported
        {
            self.graph.resolver().settle_programs();
            self.reached.get_or_init(|| self.reach_programs());
            return asker.programs(path, file);
        }
        scope
    }

    /// [`Project::programs`] as a rule asks it while the file is processed: the closure is
    /// never computed here (a load's propagation computes it when a file that asked waits for
    /// it: [`Project::rescope_js`]).
    fn asked_programs(&self, path: &str) -> TypeScope {
        self.coverage_asker().programs(path, self.graph.file(path))
    }

    /// What [`Project::programs`] reads, to ask from a load's threads.
    fn coverage_asker(&self) -> CoverageAsker<'_, R> {
        CoverageAsker {
            checks: self.checks.is_some(),
            resolver: self.graph.resolver(),
            reached: &self.reached,
            provisional: &self.provisional,
        }
    }

    /// The module summaries' answers for one file's processing ([`ConstantAsker`]).
    fn constant_asker(&self) -> ConstantAsker<'_, R, Stored<'_>> {
        ConstantAsker {
            graph: &self.graph,
            summaries: Stored(&self.files),
            names: &self.constant_names,
            closures: &self.closures,
        }
    }

    /// Which project files a checking program holds through imports (for the JavaScript files
    /// only an import can bring into one, `JsPrograms::Imported`): TypeScript builds a program
    /// from the files its config includes ([`Resolver::program_root`]) and every file their
    /// imports reach (a checking program allows JavaScript, so it follows imports into it).
    /// One backward walk from every waiting file at once (the files that lead to one), then one
    /// forward walk from the program roots among them, within them: linear in the graph,
    /// whatever the fan-in of a shared module, and only those files are matched against the
    /// programs' globs. Skipped while no file waits. Deferred imports name no project file ([`Resolution::Deferred`]), and files under
    /// `node_modules` are no program's and are not followed (TypeScript reads no JavaScript
    /// there by default): what they would bring in stays unknown.
    fn reach_programs(&self) -> ProgramReach {
        let resolver = self.graph.resolver();
        let mut reach = ProgramReach::default();
        let project_path = |file: FileId| {
            self.graph
                .path(file)
                .filter(|path| !path.split('/').any(|segment| segment == "node_modules"))
        };
        let waits = |file: FileId| {
            self.state(file).is_some_and(|state| state.checks.is_some())
                && project_path(file).is_some_and(|path| {
                    crate::resolve::is_javascript(path)
                        && resolver.js_programs(path) == JsPrograms::Imported
                })
        };
        let waiting: Vec<FileId> = self
            .graph
            .files()
            .inspect(|_| solid_kernel::work::tick())
            .filter(|&file| waits(file))
            .collect();
        if waiting.is_empty() {
            return reach;
        }
        // Backward from every waiting file at once: the files whose imports lead to one.
        let mut leading: FxHashSet<FileId> = waiting.iter().copied().collect();
        let mut stack = waiting;
        while let Some(file) = stack.pop() {
            for &importer in self.graph.importers(file) {
                solid_kernel::work::tick();
                if project_path(importer).is_some() && leading.insert(importer) {
                    stack.push(importer);
                }
            }
        }
        // Forward from the program roots among them, within them: what a program holds of them.
        let mut stack: Vec<FileId> = leading
            .iter()
            .copied()
            .filter(|&file| project_path(file).is_some_and(|path| resolver.program_root(path)))
            .collect();
        reach.reached.extend(stack.iter().copied());
        while let Some(file) = stack.pop() {
            for &dependency in self.graph.dependencies(file) {
                solid_kernel::work::tick();
                if leading.contains(&dependency) && reach.reached.insert(dependency) {
                    stack.push(dependency);
                }
            }
        }
        leading.retain(|file| !reach.reached.contains(file));
        reach.ancestors = leading;
        reach
    }

    /// After the resolver's configuration may have changed: the JavaScript files whose
    /// `checkJs` changed get their checks computed again (their summaries do not depend on
    /// it); they are added to `update`'s dirty files.
    fn rescope_js(&mut self, mut update: Update) -> Update {
        if self.checks.is_none() {
            return update;
        }
        // What a TypeScript program is opened from may have changed too.
        self.drop_checked();
        // The closure, when some JavaScript file's coverage waits for it (asking reads the
        // configs, so a project with no JavaScript never does).
        self.graph.resolver().settle_programs();
        self.reached = OnceLock::new();
        let reach = self.reach_programs();
        let _ = self.reached.set(reach);
        let resolver = self.graph.resolver();
        let changed: Vec<(FileId, String, TypeScope)> = self
            .graph
            .files()
            .filter_map(|file| {
                let path = self.graph.path(file)?;
                // Only a file whose results read the coverage (a rule asked it) or where the
                // resolver sends its Solid specifiers (a fact asked it) depends on them.
                let checks = self.state(file)?.checks.as_ref()?;
                let rescoped = checks.programs.is_some_and(|asked| {
                    crate::resolve::is_javascript(path) && self.programs(path) != asked
                });
                let redirected = checks
                    .redirects
                    .is_some_and(|asked| resolver.solid_redirects(path) != asked);
                (rescoped || redirected).then(|| (file, path.to_owned(), self.programs(path)))
            })
            .collect();
        for file in self.identity_moved() {
            if !update.dirty.files.contains(&file) {
                update.dirty.files.push(file);
            }
        }
        if changed.is_empty() {
            return update;
        }
        let mut rechecked = Vec::new();
        // Processed again on every core (a load's JavaScript files the closure decided).
        let inputs: Vec<(FileId, String, String, TypeScope)> = changed
            .into_iter()
            .filter_map(|(file, path, js)| Some((file, path, self.text(file)?.to_owned(), js)))
            .collect();
        let args = self.check_args();
        let cache = self.cache.as_ref();
        let processed = parallel_map(&inputs, |(_, path, text, js)| {
            let known = || *js;
            let resolve = || resolver.solid_redirects(path);
            // Answered by [`Project::reconstant`] below, as for a load.
            let coverage = Coverage::ask(&known, &resolve).with_constants(&unanswered, false);
            cached_process(cache, path, text, args, &coverage)
        });
        for ((file, ..), parsed) in inputs.iter().zip(processed) {
            let file = *file;
            self.types.candidates.insert(file);
            let state = self.state_mut(file);
            state.checks = parsed.checks;
            let answers = &state.types.answers;
            if let Some(checks) = &mut state.checks {
                checks.resolve(Some(answers));
            }
            rechecked.push(file);
            if !update.dirty.files.contains(&file) {
                update.dirty.files.push(file);
            }
        }
        self.reconstant(&rechecked, Reask::All);
        self.recheck_cross(&rechecked);
        update
    }

    /// After the summaries `files` read may have changed (a dependency's edit, a load that
    /// applied new summaries): each file whose checks read an exported constant
    /// ([`FileChecks::constants`]) that the summaries now prove otherwise (one appeared,
    /// changed or went away) is processed again, on every core, under the current answers.
    /// A summary depends on its text alone, so one round settles every file. The D8 cutoff
    /// makes the importers of a module whose `const` line changed dirty (its summary's hash
    /// changed), and the files forwarding it; and an edit of a config an alias reads (a
    /// `package.json`'s `imports`, a `tsconfig.json`'s `paths`) reaches the files whose imports
    /// read it ([`Project::invalidate`]). The files processed again.
    fn reconstant(&mut self, files: &[FileId], init: Reask<'_>) -> Vec<FileId> {
        if self.checks.is_none() {
            return Vec::new();
        }
        // Whether an import's binding is initialized (`query::ConstantQuery::initialized`)
        // rests on the graph past the importer, not on its imports' summaries alone: an edit
        // anywhere may close an import cycle through it, or hide an import of a module it
        // reaches. The files whose checks asked one ([`Project::init_readers`], registered here:
        // every file with new checks passes through) are asked again wherever the change was,
        // those it may move (`init`).
        let asks_initialized = |files: &[Option<FileState>], file: FileId| {
            files
                .get(file.index())
                .and_then(|state| state.as_ref()?.checks.as_ref()?.constants.as_ref())
                .is_some_and(|asked| {
                    asked
                        .iter()
                        .any(|constant| constant.name.starts_with(query::INITIALIZED))
                })
        };
        // After an edit of one file's text, the readers that reach what it moved
        // ([`Project::propagate`]); after any other change, every one, the walk forgotten (a
        // file on disk outside the project may make a specifier name two files).
        let mut files = files.to_vec();
        let listed: FxHashSet<FileId> = files.iter().copied().collect();
        for &file in &files {
            if asks_initialized(&self.files, file) {
                self.init_readers.insert(file);
            } else {
                self.init_readers.remove(&file);
            }
        }
        if matches!(init, Reask::All) {
            self.closures
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
            let state = &self.files;
            self.init_readers.retain(|&file| {
                solid_kernel::work::tick();
                asks_initialized(state, file)
            });
        }
        let mut others: Vec<FileId> = match init {
            Reask::All => self.init_readers.iter().copied().collect(),
            Reask::These(reach) => reach
                .iter()
                .copied()
                .filter(|file| self.init_readers.contains(file))
                .collect(),
            Reask::None => Vec::new(),
        };
        others.retain(|file| !listed.contains(file));
        others.sort_unstable_by_key(|file| file.index());
        files.extend(others);
        let files = &files[..];
        // The files whose recorded answers moved, with the current ones: the same text asks
        // the same imports again, so they are answered here, on this thread (the graph is not
        // shared with a batch's threads).
        type Answers = FxHashMap<String, FxHashMap<String, Option<Fact>>>;
        // (alias name or stem, the key, the reader).
        let mut registered: Vec<(bool, String, FileId)> = Vec::new();
        let (stale, wanted) = {
            // A deferred alias a constant is read through is wanted worked out
            // ([`Project::take_demand`]): its importer is then a root, asked again here.
            let stored = query::Demand::new(Stored(&self.files));
            // One query for the pass: each (module, name) resolved once. The names a constant
            // can be read under are built on its first non-relative ask, if any.
            let mut query =
                query::ConstantQuery::with_names(&self.graph, &stored, &self.constant_names)
                    .sharing_closures(&self.closures);
            // A component tag's imports (#134), answered alike, but each step that names a
            // module the project does not hold is wanted loaded, relative ones included: a file
            // the host's walk skips (a hidden or ignored directory's) that a component is
            // imported from, loaded summaries only (`solid_resolve::Packages::load_demanded`).
            // Built on the first such ask.
            let components = query::Demand::new(Stored(&self.files));
            let mut component_query = None;
            let mut path = String::new();
            let stale: Vec<(FileId, String, Answers)> = files
                .iter()
                .filter_map(|&file| {
                    let asked = self.state(file)?.checks.as_ref()?.constants.as_ref()?;
                    let now: Vec<Option<Fact>> = asked
                        .iter()
                        .map(|constant| {
                            let query = if constant.component {
                                component_query.get_or_insert_with(|| {
                                    query::ConstantQuery::with_names(
                                        &self.graph,
                                        &components,
                                        &self.constant_names,
                                    )
                                    .sharing_closures(&self.closures)
                                })
                            } else {
                                &mut query
                            };
                            query.fact(file, &constant.specifier, &constant.name)
                        })
                        .collect();
                    // What can move these answers with no edge to the importer (the indexes'
                    // entries): an alias read's name; the stems of what a constant is read
                    // through (a file created or removed there).
                    for constant in asked {
                        if query::relative_specifier(&constant.specifier) {
                            if let Some(importer) = self.graph.path(file) {
                                let directory =
                                    importer.rsplit_once('/').map_or("", |(dir, _)| dir);
                                crate::resolve::normalize_into(
                                    &mut path,
                                    &[directory, &constant.specifier],
                                );
                                let base = path.trim_end_matches('/');
                                registered.push((
                                    false,
                                    crate::resolve::stem(base).to_owned(),
                                    file,
                                ));
                            }
                        } else {
                            registered.push((true, constant.name.clone(), file));
                            let asked_by = if constant.component {
                                component_query.as_ref()
                            } else {
                                Some(&query)
                            };
                            for target in asked_by
                                .and_then(|query| query.asked_targets(file, &constant.specifier))
                                .unwrap_or_default()
                            {
                                registered.push((
                                    false,
                                    crate::resolve::stem(target).to_owned(),
                                    file,
                                ));
                            }
                        }
                    }
                    let moved = asked
                        .iter()
                        .zip(&now)
                        .any(|(constant, answer)| constant.answer != *answer);
                    // Kept by name only for a file processed again.
                    let mut answers = Answers::default();
                    if moved {
                        for (constant, answer) in asked.iter().zip(now) {
                            answers
                                .entry(constant.specifier.clone())
                                .or_default()
                                .insert(constant.name.clone(), answer);
                        }
                    }
                    moved.then(|| Some((file, self.graph.path(file)?.to_owned(), answers)))?
                })
                .collect();
            drop(query);
            drop(component_query);
            // Only a deferred alias: a constant never loads a file the graph does not hold, and
            // a relative specifier is never deferred. Each importer's deferred imports are
            // listed once (a file with n unresolved imports costs n, not n²).
            let mut wanted: Vec<(FileId, String)> = stored
                .into_wanted()
                .into_iter()
                .filter(|(_, specifier)| !query::relative_specifier(specifier))
                .collect();
            wanted.sort_unstable();
            wanted.dedup();
            let mut deferred: FxHashMap<FileId, FxHashSet<&str>> = FxHashMap::default();
            wanted.retain(|(importer, specifier)| {
                deferred
                    .entry(*importer)
                    .or_insert_with(|| {
                        self.graph
                            .deferred(*importer)
                            .filter(|record| {
                                !matches!(
                                    record.kind,
                                    crate::scan::ImportKind::TypeOnly
                                        | crate::scan::ImportKind::Dynamic
                                )
                            })
                            .map(|record| record.specifier.as_str())
                            .collect()
                    })
                    .contains(specifier.as_str())
            });
            // A component's steps: also a relative one that names a module the graph does not
            // hold (`query::needs_loading`).
            let mut loads: Vec<(FileId, String)> = components
                .into_wanted()
                .into_iter()
                .filter(|(importer, specifier)| {
                    query::needs_loading(&self.graph, *importer, specifier)
                })
                .collect();
            loads.sort_unstable();
            loads.dedup();
            wanted.extend(loads);
            (stale, wanted)
        };
        self.demand.extend(wanted);
        for (alias, key, file) in registered {
            let index = if alias {
                &mut self.alias_readers
            } else {
                &mut self.stem_readers
            };
            index.entry(key).or_default().insert(file);
        }
        if stale.is_empty() {
            return Vec::new();
        }
        let inputs: Vec<(FileId, String, String, Answers)> = stale
            .into_iter()
            .filter_map(|(file, path, answers)| {
                Some((file, path, self.text(file)?.to_owned(), answers))
            })
            .collect();
        let args = self.check_args();
        let cache = self.cache.as_ref();
        let asker = self.coverage_asker();
        let processed = parallel_map(&inputs, |(file, path, text, answers)| {
            let file = Some(*file);
            let ask = || asker.programs(path, file);
            let resolve = || asker.resolver.solid_redirects(path);
            let constants = |specifier: &str, name: &str| {
                answers
                    .get(specifier)
                    .and_then(|names| names.get(name))
                    .cloned()
                    .flatten()
            };
            let coverage = Coverage::ask(&ask, &resolve).with_constants(&constants, true);
            // The store's entry for this text, if any, was recorded under the answers that just
            // moved (often by this very load): not asked, only replaced, so a load's hits and
            // misses count its files once.
            let parsed = process(path, text, args, &coverage);
            if let Some(cache) = cache {
                let digest = Digest::of(text);
                cache.store.put(
                    cache::key(&cache.context, path, digest),
                    cache::encode(path, digest, &parsed),
                );
            }
            parsed
        });
        let mut reprocessed = Vec::with_capacity(inputs.len());
        for ((file, ..), parsed) in inputs.iter().zip(processed) {
            let file = *file;
            reprocessed.push(file);
            self.types.candidates.insert(file);
            let state = self.state_mut(file);
            // The text and its summary are unchanged: only the checks read the answers.
            state.checks = parsed.checks;
            let answers = &state.types.answers;
            if let Some(checks) = &mut state.checks {
                checks.resolve(Some(answers));
            }
        }
        reprocessed
    }

    fn check_args(&self) -> Option<CheckArgs<'_>> {
        self.checks.as_ref().map(|checks| CheckArgs {
            checks,
            generation: self.generation,
            shared: self.shared,
            verify_fixes: !self.fixes_on_request,
        })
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
        let membership_asked = self.types.checked_asked;
        let state = self.state_mut(file);
        // The spans moved: the answers are for another text; those of the code the edit did
        // not touch are carried, provisionally, until the file asks again (both texts read).
        let carried = match (state.text.read(), &text) {
            (Some(old), Text::Read(new)) => type_layer::carry(old, new, &state.types.answers),
            _ => Default::default(),
        };
        // An edit that may add or remove a reference the import graph does not record moves
        // files into or out of programs unseen (`crate::types`, *Program membership*).
        // An old text loaded unread (a warm run's) cannot be searched: it may have referred.
        let unseen = membership_asked
            && (state.text.read().map_or(
                matches!(state.text, Text::Unread { .. }),
                type_layer::may_refer_unseen,
            ) || matches!(&text, Text::Read(new) if type_layer::may_refer_unseen(new)));
        // A file the store held before (not its first load): the oracle may have read
        // another text.
        let known = !matches!(state.text, Text::None);
        // What it was counts as much as what it is: a script that becomes a module takes its
        // globals away from every other file.
        let was_script = known && state.script;
        // An edit of what `Ask::Declared` reads beyond the signature (its leading comments, a
        // `declare`; an old text not read may have differed).
        let coverage = known
            && match (state.text.read(), &text) {
                (Some(old), Text::Read(new)) => {
                    type_layer::coverage_token(old) != type_layer::coverage_token(new)
                }
                _ => true,
            };
        state.text = text;
        state.pending = Pending::Parsed(parsed.summary);
        state.checks = parsed.checks;
        state.script = parsed.script;
        state.types = FileTypes {
            provisional: !carried.is_empty(),
            answers: carried,
            ..FileTypes::default()
        };
        let answers = &state.types.answers;
        if let Some(checks) = &mut state.checks
            && !answers.is_empty()
        {
            checks.resolve(Some(answers));
        }
        state.revision += 1;
        state.text_digest = std::sync::OnceLock::new();
        self.types.unseen_references |= unseen;
        self.types.edited.push(file);
        if !known {
            self.types.first_loads.insert(file);
        }
        if was_script {
            self.types.were_scripts.insert(file);
        }
        if coverage {
            self.types.coverage_edited.insert(file);
        }
        self.types.candidates.insert(file);
        if known && let Some(path) = self.graph.path(file) {
            self.types.changed.insert(path.to_owned());
        }
    }

    /// Which builds load each module ([`crate::builds`]), computed on first use since the last
    /// propagation.
    pub fn builds(&self) -> &crate::builds::Builds {
        self.builds.get_or_init(|| self.compute_builds())
    }

    /// [`Project::builds`], computed now (not kept).
    pub fn compute_builds(&self) -> crate::builds::Builds {
        crate::builds::compute(
            &self.graph,
            |file| {
                let state = self.state(file);
                crate::builds::FileFacts {
                    summary: state.and_then(|state| state.summary.as_ref()),
                    live_imports: state
                        .and_then(|state| state.checks.as_ref())
                        .map_or(&[][..], |checks| checks.live_imports.as_slice()),
                    // Only what is in memory: a warm load reads no file for this (the few configs
                    // and entries the fact reads come from disk then, through the resolver).
                    text: state.and_then(|state| match &state.text {
                        Text::Read(text) => Some(text.as_str()),
                        Text::Unread { read, .. } => read.get().and_then(Option::as_deref),
                        Text::None => None,
                    }),
                }
            },
            &self.render_cache,
        )
    }

    /// The files whose checks ask which builds load them or the importers' props
    /// ([`Project::build_readers`]), sorted.
    fn build_readers(&self) -> Vec<FileId> {
        let mut readers: Vec<FileId> = self
            .build_readers
            .iter()
            .copied()
            .filter(|&file| {
                solid_kernel::work::tick();
                self.state(file)
                    .and_then(|state| state.checks.as_ref())
                    .is_some_and(|checks| asks_loaded(checks) || asks_props(checks))
            })
            .collect();
        readers.sort_unstable();
        readers
    }

    /// Recomputes the cross-module diagnostics of `files` from their stored uses; the files whose
    /// cross-module results moved.
    fn recheck_cross(&mut self, files: &[FileId]) -> Vec<FileId> {
        let Some(checks) = &self.checks else {
            return Vec::new();
        };
        let rules = &checks.project_rules;
        let demand = query::Demand::new(&*self);
        type Origins = Vec<(solid_kernel::Span, FileId)>;
        let results: Vec<(FileId, crate::rules::Checked, Origins)> = files
            .iter()
            .filter_map(|&file| {
                let checks = self.state(file)?.checks.as_ref()?;
                let mut origins = Vec::new();
                let (mut cross, mut pending) = check_uses(
                    &self.graph,
                    &demand,
                    file,
                    &checks.uses,
                    rules,
                    &mut origins,
                );
                if !checks.import_pending.is_empty() {
                    // Asked only by a case that asks it: the graph's walk is computed then.
                    let loaded = |question: solid_check::types::Question| {
                        if let Some(want) = crate::foreign_props::Want::of(question.ask) {
                            return self.foreign_props.answer(
                                &self.graph,
                                // Each graph file's facts, as its checks stored them.
                                &|file| {
                                    self.state(file)
                                        .and_then(|state| state.checks.as_ref())
                                        .and_then(|checks| checks.foreign.clone())
                                },
                                // The text it holds at a path, edits not saved included.
                                &|path| {
                                    self.graph
                                        .file(path)
                                        .and_then(|held| self.text(held))
                                        .map(str::to_owned)
                                },
                                file,
                                question.span,
                                want,
                            );
                        }
                        match question.ask {
                            solid_check::types::Ask::Loaded(build) => {
                                self.builds().answer(file, build)
                            }
                            _ => self.builds().rendered(file, question.span),
                        }
                    };
                    let (settled, left) = settle_imported(
                        &self.graph,
                        &demand,
                        file,
                        &checks.import_pending,
                        &checks.imported,
                        &loaded,
                    );
                    cross.extend(settled);
                    cross.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
                    pending.extend(left);
                }
                Some((file, (cross, pending), origins))
            })
            .collect();
        let needed = demand.into_needed(&self.graph);
        self.demand.extend(needed);
        for &file in files {
            let asks = self
                .state(file)
                .and_then(|state| state.checks.as_ref())
                .is_some_and(|checks| asks_loaded(checks) || asks_props(checks));
            if asks {
                self.build_readers.insert(file);
            } else {
                self.build_readers.remove(&file);
            }
        }
        let mut moved = Vec::new();
        for (file, (cross, pending), origins) in results {
            self.set_signal_origins(file, origins);
            if !pending.is_empty() {
                self.types.candidates.insert(file);
            }
            if let Some(Some(FileState {
                checks: Some(checks),
                types,
                ..
            })) = self.files.get_mut(file.index())
            {
                // The same cases as before (an importer of an edited file, mostly): nothing to
                // resolve again.
                if checks.cross_definite == cross && checks.cross_pending == pending {
                    continue;
                }
                checks.cross_definite = cross;
                checks.cross_pending = pending;
                checks.resolve(Some(&types.answers));
                moved.push(file);
            }
        }
        moved
    }

    /// Records the modules declaring the imported signals `file`'s cross-module diagnostics
    /// name ([`Project::signal_origins`]), keeping the reverse index ([`Project::resting`]).
    fn set_signal_origins(&mut self, file: FileId, origins: Vec<(solid_kernel::Span, FileId)>) {
        let before = if origins.is_empty() {
            self.signal_origins.remove(&file)
        } else {
            self.signal_origins.insert(file, origins)
        };
        for (_, origin) in before.iter().flatten() {
            if let Some(files) = self.resting.get_mut(origin) {
                files.remove(&file);
                if files.is_empty() {
                    self.resting.remove(origin);
                }
            }
        }
        for (_, origin) in self.signal_origins.get(&file).into_iter().flatten() {
            self.resting.entry(*origin).or_default().insert(file);
        }
    }

    fn propagate(&mut self, change: Change) -> Update {
        // The files whose import closure the change may move: those reaching a file it changed
        // ([`Project::moved_reach`]), after an edit of one file's text; every one otherwise
        // (every change asks the readers it may move again, so those it cannot move hold).
        // With no init reader and no walk kept (a project none of whose checks asked yet: every
        // file of a first load), the reach would select nothing: not walked.
        let reach = self.edit_from.take().map(|before| {
            let kept = !self.init_readers.is_empty()
                || !self
                    .closures
                    .get_mut()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .is_empty();
            let reach = if kept {
                self.moved_reach(&change)
            } else {
                FxHashSet::default()
            };
            let after = self.graph.revision();
            self.closures
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .forget(before, after, reach.iter().copied());
            reach
        });
        let init = match &reach {
            Some(reach) => Reask::These(reach),
            None => Reask::All,
        };
        // The export names of the summaries this change replaces or drops, old and new: what
        // the files reading one through an alias may have read ([`Project::alias_readers`]).
        let tracking = !self.alias_readers.is_empty();
        let mut moved_names: FxHashSet<String> = FxHashSet::default();
        // Whether the names a constant can be read under may have moved (only asked while the
        // project holds them built: [`query::constant_names`]).
        let names_built = self.constant_names.get().is_some();
        let mut summaries_moved = false;
        if let Some(removed) = change.removed {
            self.set_signal_origins(removed, Vec::new());
        }
        if let Some(removed) = change.removed
            && let Some(slot) = self.files.get_mut(removed.index())
        {
            if let Some(summary) = slot.as_ref().and_then(|state| state.summary.as_ref()) {
                summaries_moved |= names_built && !query::name_keys(summary).is_empty();
                if tracking {
                    moved_names.extend(summary.exports().iter().map(|e| e.name.clone()));
                }
            }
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
            let pending = !matches!(state.pending, Pending::None);
            let before: Vec<String> = match &state.summary {
                Some(summary) if pending && tracking => {
                    summary.exports().iter().map(|e| e.name.clone()).collect()
                }
                _ => Vec::new(),
            };
            let keys_before = match &state.summary {
                Some(summary) if pending && names_built => query::name_keys(summary),
                _ => Vec::new(),
            };
            let own = refresh(state);
            if own {
                if names_built {
                    let keys_after = state.summary.as_ref().map(query::name_keys);
                    summaries_moved |= keys_after.unwrap_or_default() != keys_before;
                }
                if tracking {
                    moved_names.extend(before);
                    if let Some(summary) = &state.summary {
                        moved_names.extend(summary.exports().iter().map(|e| e.name.clone()));
                    }
                }
            }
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
        let mut dirty = dirty;
        if summaries_moved {
            self.constant_names = OnceLock::new();
        }
        // The files that read a moved name through an alias, or a constant through a stem a
        // root's file lies at, which may have no edge to it: asked again too.
        let stems: Vec<String> = change
            .roots
            .iter()
            .filter_map(|&root| self.graph.path(root))
            .flat_map(crate::resolve::stems_of)
            .map(str::to_owned)
            .collect();
        let mut extra = self.readers(&moved_names, &stems);
        if !extra.is_empty() {
            let walked: FxHashSet<FileId> = dirty.files.iter().copied().collect();
            extra.retain(|file| !walked.contains(file));
        }
        // Any edit may move which builds load a module, for files the dirty walk does not reach
        // (an entry added, an import kept or dropped far away): computed again on first use.
        self.builds = OnceLock::new();
        // A config the project holds, edited: the walk reads its text again
        // (`crate::foreign_props`).
        let configs: Vec<&str> = change
            .roots
            .iter()
            .filter_map(|&root| self.graph.path(root))
            .filter(|path| crate::foreign_props::reads_as_text(path))
            .collect();
        // Any held file's text the walk read (a config's import, a driver): read again.
        {
            let roots: Vec<&str> = change
                .roots
                .iter()
                .filter_map(|&root| self.graph.path(root))
                .collect();
            let roots: Vec<String> = roots.into_iter().map(str::to_owned).collect();
            let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
            self.foreign_props.texts_changed(&roots);
        }
        // An edit of a held file always settles the answers again (its facts moved).
        if !configs.is_empty() {
            let configs: Vec<String> = configs.into_iter().map(str::to_owned).collect();
            let configs: Vec<&str> = configs.iter().map(String::as_str).collect();
            self.foreign_props.disk_changed(&configs);
        }
        self.foreign_props.reset();
        self.reconstant(&dirty.files, init);
        for file in self.reconstant(&extra, Reask::None) {
            if !dirty.files.contains(&file) {
                dirty.files.push(file);
            }
        }
        self.recheck_cross(&dirty.files);
        // The files asking which builds load them, outside the dirty walk: settled again under
        // the new graph (a file whose cases settle as before changes nothing).
        let readers: Vec<FileId> = {
            let walked: FxHashSet<FileId> = dirty.files.iter().copied().collect();
            self.build_readers()
                .into_iter()
                .filter(|file| !walked.contains(file))
                .collect()
        };
        // A reader whose results moved is in the update, as a dirty file is: a host republishes
        // those (the language server, `--watch`).
        if !readers.is_empty() {
            for file in self.recheck_cross(&readers) {
                if !dirty.files.contains(&file) {
                    dirty.files.push(file);
                }
            }
        }
        // A file whose verified fix an edit withdrew (`drop_verified`) is in the update too.
        for file in self.stale_types(&change) {
            if !dirty.files.contains(&file) {
                dirty.files.push(file);
            }
        }
        let update = Update { change, dirty };
        // A JavaScript file's coverage may follow the imports of a checking program's files:
        // a change to the edges between project files, or to the file set, may move it.
        let provisional = self
            .provisional
            .swap(false, std::sync::atomic::Ordering::Relaxed);
        // A live host's configs outside what it observes, edited: decided again.
        if self.checks.is_some()
            && (provisional
                || self.graph.resolver().refresh_programs()
                || (self.graph.resolver().checking_programs() > 0
                    && self.moves_programs(&update.change)))
        {
            return self.rescope_js(update);
        }
        update
    }

    /// The files whose import closure `change` (an edit of one file's text) may move
    /// (`query::Closures::forget`): every file reaching, through the graph's edges as they are
    /// now, one of the change's roots (the edited file, each importer whose imports answer
    /// otherwise) or an importer of a file the edited one may share a specifier with
    /// ([`crate::resolve::sharing_candidates`]: a file created beside `c.ts` makes `./c` name two
    /// files). A file reaching none of them reaches the same files as before through the
    /// same edges, each with the same summary, so its answer holds.
    fn moved_reach(&self, change: &Change) -> FxHashSet<FileId> {
        let mut stack: Vec<FileId> = change.roots.clone();
        stack.extend(change.edges.iter().map(|diff| diff.importer));
        for &root in &change.roots {
            solid_kernel::work::tick();
            let Some(path) = self.graph.path(root) else {
                continue;
            };
            for candidate in crate::resolve::sharing_candidates(path) {
                if let Some(other) = self.graph.file(&candidate) {
                    stack.extend_from_slice(self.graph.importers(other));
                }
            }
        }
        let mut reach: FxHashSet<FileId> = FxHashSet::default();
        while let Some(file) = stack.pop() {
            solid_kernel::work::tick();
            if reach.insert(file) {
                stack.extend_from_slice(self.graph.importers(file));
            }
        }
        reach
    }

    /// Whether `change` can move a JavaScript file into or out of a checking program
    /// ([`Project::reach_programs`]): a reached or leading file removed; an import from a
    /// reached file (or a program root) to a reached file removed; an import added from a held
    /// file towards a file that leads to a waiting one ([`ProgramReach::ancestors`]) or to a
    /// JavaScript file not asked yet, or from another file whose importers reach a held one.
    /// An added import that only makes more files lead to a waiting one extends the ancestors
    /// in place (a walk up from its importer, stopping at known ones), so a load's later
    /// batches and an ordinary import edit cost O(the edit's edges).
    fn moves_programs(&mut self, change: &Change) -> bool {
        let Some(reach) = self.reached.get_mut() else {
            return true;
        };
        if change
            .removed
            .is_some_and(|file| reach.reached.contains(&file) || reach.ancestors.contains(&file))
        {
            return true;
        }
        let graph = &self.graph;
        let resolver = graph.resolver();
        let project_path = |file: FileId| {
            graph
                .path(file)
                .filter(|path| !path.split('/').any(|segment| segment == "node_modules"))
        };
        let held = |file: FileId, reach: &ProgramReach| {
            reach.reached.contains(&file)
                || project_path(file).is_some_and(|path| resolver.program_root(path))
        };
        for diff in &change.edges {
            if project_path(diff.importer).is_none() {
                continue;
            }
            if diff
                .removed
                .iter()
                .any(|target| reach.reached.contains(target))
                && held(diff.importer, reach)
            {
                return true;
            }
            // Added imports towards a file that leads to a waiting one (or is a JavaScript file
            // not asked yet).
            let leading: Vec<FileId> = diff
                .added
                .iter()
                .copied()
                .filter(|&target| {
                    !reach.reached.contains(&target)
                        && (reach.ancestors.contains(&target)
                            || project_path(target).is_some_and(|path| {
                                crate::resolve::is_javascript(path)
                                    && resolver.js_programs(path) == JsPrograms::Imported
                            }))
                })
                .collect();
            if leading.is_empty() {
                continue;
            }
            if held(diff.importer, reach) {
                return true;
            }
            reach.ancestors.extend(leading);
            if reach.ancestors.contains(&diff.importer) {
                continue;
            }
            // The importer now leads to a waiting file: so do its importers. A held one among
            // them brings the file in; otherwise they join the ancestors and nothing moves.
            let mut found = vec![diff.importer];
            let mut stack = vec![diff.importer];
            let mut seen: FxHashSet<FileId> = FxHashSet::from_iter([diff.importer]);
            while let Some(file) = stack.pop() {
                for &importer in graph.importers(file) {
                    if project_path(importer).is_none()
                        || reach.ancestors.contains(&importer)
                        || !seen.insert(importer)
                    {
                        continue;
                    }
                    if held(importer, reach) {
                        return true;
                    }
                    found.push(importer);
                    stack.push(importer);
                }
            }
            reach.ancestors.extend(found);
        }
        false
    }

    /// Marks the answers an edit can change stale (see [`crate::types`]): those whose recorded
    /// closure holds an edited file wait for its declaration signature; a file whose imports
    /// resolve elsewhere drops its own answers and makes those of its dependents stale.
    /// The files whose results changed: those whose verified fixes it withdrew.
    fn stale_types(&mut self, change: &Change) -> Vec<FileId> {
        let edited: FxHashSet<FileId> = self.types.edited.drain(..).collect();
        let first_loads = std::mem::take(&mut self.types.first_loads);
        let were_scripts = std::mem::take(&mut self.types.were_scripts);
        let script_removed = std::mem::take(&mut self.types.script_removed);
        let specifier_edits = self.graph.specifier_edits();
        let specifiers_moved = specifier_edits != self.types.specifier_edits;
        self.types.specifier_edits = specifier_edits;
        let unseen = std::mem::take(&mut self.types.unseen_references);
        if self.types.resolving {
            return Vec::new();
        }
        let mut withdrawn = Vec::new();
        // A verified fix (`Ask::Verify`) was typed in the programs as they were: any edit of a
        // file they may hold can make it break (opus-23 B5: a `declare global` in a module is
        // neither an import nor a script, so the closure does not see it). First loads aside:
        // the oracle read the same disk.
        if edited.iter().any(|file| !first_loads.contains(file))
            || !change.edges.is_empty()
            || change.removed.is_some()
            || script_removed
        {
            withdrawn = self.drop_verified();
        }
        // Program membership (`crate::types`): any import added, removed or resolved
        // elsewhere, or a reference the graph does not see, can move a file into or out of a
        // program.
        if specifiers_moved || unseen || !change.edges.is_empty() || change.removed.is_some() {
            self.drop_checked();
        }
        let moved: Vec<FileId> = change
            .edges
            .iter()
            .map(|diff| diff.importer)
            .filter(|file| !edited.contains(file))
            .collect();
        for &file in &moved {
            if let Some(Some(state)) = self.files.get_mut(file.index()) {
                state.types = FileTypes::default();
                state.revision += 1;
                self.types.candidates.insert(file);
            }
        }
        // A removed script leaves no file to wait for: every file that holds answers asks again.
        if script_removed {
            for file in self.graph.files().collect::<Vec<_>>() {
                if let Some(Some(state)) = self.files.get_mut(file.index())
                    && !state.types.answers.is_empty()
                {
                    state.types = FileTypes::default();
                    state.revision += 1;
                    self.types.candidates.insert(file);
                }
            }
        }
        // A script's top-level declarations are global: its edit can change any answer, and so
        // can the edit that makes it a module (it was one: its globals are gone). Its first
        // load does not: the oracle read it from the disk already.
        let scripts: Vec<bool> = edited
            .iter()
            .chain(&moved)
            .map(|&file| {
                !first_loads.contains(&file)
                    && self.graph.path(file).is_some()
                    && (self.is_script(file) || were_scripts.contains(&file))
            })
            .collect();
        // No closure recorded yet and no script edited: no other file's answers can depend on
        // these.
        if self.types.dependents.is_empty() && !scripts.contains(&true) {
            return withdrawn;
        }
        for (&file, script) in edited.iter().chain(&moved).zip(scripts) {
            let reached = if script {
                self.graph.files().collect()
            } else {
                self.types.dependents.remove(&file).unwrap_or_default()
            };
            for &dependent in &reached {
                let Some(Some(state)) = self.files.get_mut(dependent.index()) else {
                    continue;
                };
                if dependent != file
                    && !state.types.stale.contains(&file)
                    && !state.types.answers.is_empty()
                    && (script || state.types.closure.binary_search(&file).is_ok())
                {
                    state.types.stale.push(file);
                    self.types.candidates.insert(dependent);
                }
            }
            if !script {
                self.types.dependents.insert(file, reached);
            }
        }
        withdrawn
    }

    /// Drops every [`Ask::Verify`] answer (see `stale_types`): its fix is withheld at once and
    /// its file asks again (a reply planned before this drops its verdicts too). The files
    /// whose results changed.
    fn drop_verified(&mut self) -> Vec<FileId> {
        self.types.verify_epoch += 1;
        let mut changed = Vec::new();
        for file in std::mem::take(&mut self.types.verify_files) {
            solid_kernel::work::tick();
            let Some(Some(state)) = self.files.get_mut(file.index()) else {
                continue;
            };
            let before = state.types.answers.len();
            state
                .types
                .answers
                .retain(|question, _| !matches!(question.ask, Ask::Verify(_)));
            if state.types.answers.len() == before {
                continue;
            }
            self.types.candidates.insert(file);
            let answers = &state.types.answers;
            if let Some(checks) = &mut state.checks
                && checks.resolve(Some(answers))
            {
                changed.push(file);
            }
        }
        changed
    }

    /// Makes every [`Ask::Checked`] answer provisional: shown until its file asks again (see
    /// `crate::types`, *Program membership*). A reply planned before this is provisional too.
    fn drop_checked(&mut self) {
        // A reply in flight is provisional too, whether or not a file holds an answer yet.
        self.types.checked_epoch += 1;
        if self.types.checked_files.is_empty() {
            return;
        }
        for file in std::mem::take(&mut self.types.checked_files) {
            solid_kernel::work::tick();
            let Some(Some(state)) = self.files.get_mut(file.index()) else {
                continue;
            };
            if state
                .types
                .answers
                .keys()
                .any(|question| type_layer::reads_programs(question.ask))
            {
                state.types.provisional = true;
                self.types.candidates.insert(file);
            }
        }
    }

    /// The disk cache key's membership part for a file that asks [`Ask::Checked`] (see
    /// `crate::types`, *Program membership*): the configs' digest and every project file's path
    /// and text. `None` (not cached) when the resolver reads no configs, when the digest may
    /// miss a file a program can take ([`crate::ProgramConfigs::listed`]), and for a live host
    /// (not [`crate::ProgramConfigs::one_shot`]), whose walk is not read again as modules it
    /// does not track come and go (#158).
    fn checked_key(&self) -> Option<u128> {
        let configs = self
            .graph
            .resolver()
            .program_configs()
            .filter(|configs| configs.listed && configs.one_shot)?;
        let mut files: Vec<(u64, u128)> = self
            .graph
            .files()
            .filter_map(|file| {
                Some((
                    type_layer::path_hash(self.graph.path(file)?),
                    self.digest(file)?.hash,
                ))
            })
            .collect();
        // One unit per file keyed (the sort is n log n).
        solid_kernel::work::add(files.len());
        files.sort_unstable();
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(&configs.digest.to_le_bytes());
        hasher.update(&u64::from(configs.complete).to_le_bytes());
        for (path, text) in files {
            hasher.update(&path.to_le_bytes());
            hasher.update(&text.to_le_bytes());
        }
        // Never 0, the key of a file that does not ask.
        Some(hasher.digest128() | 1)
    }

    /// Whether the file may be a classic script, its top-level declarations global: the one
    /// definition (`solid_semantic::script::is_script`), computed when its text was processed
    /// (`Parsed::script`).
    fn is_script(&self, file: FileId) -> bool {
        matches!(self.files.get(file.index()), Some(Some(state)) if state.script)
    }

    /// Sets the type layer's environment (D12): the host's hash of what every answer depends
    /// on besides the project's files (the configuration files, the lockfile, the `.d.ts`
    /// files, the oracle's identity). A change makes every answer stale; the files whose
    /// diagnostics that changes (their results back to the facts alone until answered again),
    /// which a host publishes as it does [`Project::apply_types`]'s: the answer that follows
    /// may equal the facts' result and change nothing more (fable-pr50 E1).
    pub fn set_type_env(&mut self, env: u128) -> Vec<FileId> {
        let mut changed = Vec::new();
        if self.types.env == env {
            return changed;
        }
        self.types.env = env;
        self.types.candidates.extend(self.graph.files());
        for (index, state) in self.files.iter_mut().enumerate() {
            let Some(state) = state else {
                continue;
            };
            state.types = FileTypes::default();
            state.revision += 1;
            if let Some(checks) = &mut state.checks
                && checks.resolve(None)
            {
                changed.push(FileId(index as u32));
            }
        }
        changed
    }

    /// Whether a file's type questions wait for answers ([`Project::type_plan`] would ask or
    /// look them up).
    pub fn wants_types(&self) -> bool {
        self.types
            .candidates
            .iter()
            .any(|&file| self.needs_types(file))
    }

    /// Whether `file`'s type questions wait for answers.
    pub fn needs_types(&self, file: FileId) -> bool {
        let Some(state) = self.state(file) else {
            return false;
        };
        let Some(checks) = &state.checks else {
            return false;
        };
        let mut questions = checks
            .pending
            .iter()
            .chain(&checks.cross_pending)
            .flat_map(|case| &case.questions);
        if !state.types.stale.is_empty() || state.types.provisional {
            questions.next().is_some()
        } else {
            questions.any(|question| !state.types.answers.contains_key(question))
        }
    }

    /// The type questions that wait for answers, as one batch for the oracle (D12): every file
    /// whose checks ask something not answered for its text, or whose answers an edit made
    /// stale. Answers the disk cache holds are taken from it here (not asked). Before a file's
    /// questions are first asked, the imports its transitive closure deferred are worked out,
    /// so later edits in the closure reach it.
    pub fn type_plan(&mut self) -> TypeBatch {
        let wanted = self.types_wanted();
        self.type_plan_files(wanted)
    }

    /// The files whose type questions wait for answers ([`Project::wants_types`]), sorted; the
    /// set the project tracks is emptied: a host that asks for some now and others later
    /// ([`Project::type_plan_files`], an editor's open documents first) keeps the rest, and
    /// they are checked again ([`Project::needs_types`]) when planned.
    pub fn types_wanted(&mut self) -> Vec<FileId> {
        let mut wanted: Vec<FileId> = std::mem::take(&mut self.types.candidates)
            .into_iter()
            .filter(|&file| self.needs_types(file))
            .collect();
        wanted.sort_unstable();
        wanted
    }

    /// [`Project::type_plan`] for `wanted` only (a file that no longer waits is skipped). The
    /// stale answers of a file left out lose the declaration cutoff for the files whose
    /// changes this batch carries (see [`Project::unanchor_deferred`]).
    pub fn type_plan_files(&mut self, wanted: Vec<FileId>) -> TypeBatch {
        let wanted: Vec<FileId> = wanted
            .into_iter()
            .filter(|&file| self.needs_types(file))
            .collect();
        let mut batch = TypeBatch::default();
        // The disk cache first: a hit needs no resolution (its closure is recorded).
        let mut missed = Vec::new();
        let mut by_path: Option<FxHashMap<u64, FileId>> = None;
        // The membership key, computed once for the files that ask [`Ask::Checked`].
        let mut checked_key: Option<Option<u128>> = None;
        for file in wanted {
            if !self.take_cached(file, &mut batch, &mut by_path, &mut checked_key) {
                missed.push(file);
            }
        }
        self.resolve_type_closures(&missed);
        for file in missed {
            if !self.needs_types(file) {
                continue;
            }
            let Some(path) = self.graph.path(file).map(str::to_owned) else {
                continue;
            };
            // The text the questions' spans are in (a file loaded unread is read now: it is
            // asked).
            let Some(text) = self.text(file) else {
                continue;
            };
            let Some(state) = self.state(file) else {
                continue;
            };
            let Some(checks) = state.checks.as_ref() else {
                continue;
            };
            let questions = checks.questions();
            let because_ids = state.types.stale.clone();
            let because: Vec<String> = because_ids
                .iter()
                .filter_map(|&id| self.graph.path(id).map(str::to_owned))
                .collect();
            // Answers missing for some question, or not the oracle's own: the file asks
            // whatever its edit history.
            // Or answers that read what an edit changed of a file beyond its signature.
            let coverage_edited = because_ids
                .iter()
                .any(|id| self.types.coverage_edited.contains(id));
            let missing = !state.types.live
                || state.types.provisional
                || questions.iter().any(|question| {
                    !state.types.answers.contains_key(question)
                        || (coverage_edited && type_layer::reads_texts(question.ask))
                });
            let checked = type_layer::asks_checked(&questions).then_some(self.types.checked_epoch);
            let verify = if self.types.untyped_fixes {
                Vec::new()
            } else {
                type_layer::verify_list(checks.pending.iter().chain(&checks.cross_pending))
            };
            batch.requests.push(TypeRequest {
                file,
                path,
                text: Arc::from(text),
                questions,
                verify,
                because: if missing { Vec::new() } else { because },
                revision: state.revision,
                because_ids,
                checked: checked.map(|epoch| (epoch, None)),
                verify_epoch: self.types.verify_epoch,
            });
        }
        if batch
            .requests
            .iter()
            .any(|request| request.checked.is_some())
        {
            self.types.checked_asked = true;
            let key = *checked_key.get_or_insert_with(|| self.checked_key());
            for request in &mut batch.requests {
                if let Some((_, slot)) = &mut request.checked {
                    *slot = key;
                }
            }
            batch.programs = self.graph.resolver().program_configs();
            batch.tracked = Some(Arc::new(
                self.graph
                    .files()
                    .filter_map(|file| self.graph.path(file).map(str::to_owned))
                    .collect(),
            ));
        }
        let mut signatures: Vec<String> = batch
            .requests
            .iter()
            .flat_map(|request| request.because.iter().cloned())
            .collect();
        signatures.sort_unstable();
        signatures.dedup();
        batch.signatures = signatures;
        // The changes go out with the first batch that asks something: a host does not send an
        // empty batch, so its changes wait (else the oracle would answer later batches from
        // the texts it read before them).
        if batch.requests.is_empty() {
            return batch;
        }
        let mut changed: Vec<String> = self.types.changed.drain().collect();
        changed.sort_unstable();
        if !changed.is_empty() {
            self.unanchor_deferred(&batch, &changed);
        }
        batch.changed = changed;
        batch
    }

    /// The oracle compares an edited file's declarations before and after the update that
    /// carries its change; a file whose answers that edit made stale and that `batch` leaves
    /// out (a host asking for some files first) is asked after that update, when nothing can
    /// compare them any more. Its answers are no longer live: it asks again, whatever the
    /// declarations.
    fn unanchor_deferred(&mut self, batch: &TypeBatch, changed: &[String]) {
        let changed: FxHashSet<FileId> = changed
            .iter()
            .filter_map(|path| self.graph.file(path))
            .collect();
        let planned: FxHashSet<FileId> =
            batch.requests.iter().map(|request| request.file).collect();
        for (index, state) in self.files.iter_mut().enumerate() {
            let Some(state) = state else {
                continue;
            };
            if state.types.live
                && state.types.stale.iter().any(|file| changed.contains(file))
                && !planned.contains(&FileId(index as u32))
            {
                state.types.live = false;
            }
        }
    }

    /// Tells the type layer that `path`'s text may differ from what it read before (a watched
    /// change on disk): the next batch has the oracle read it again. An edit through the
    /// store does this itself; a file's first load does not (it is read from the same disk
    /// the oracle reads, or is an editor's document, sent as an overlay).
    pub fn types_changed(&mut self, path: &str) {
        self.types.changed.insert(normalize_path(path));
    }

    /// Takes the oracle's reply to `batch` ([`Project::type_plan`]); the files whose
    /// diagnostics changed. A reply for a file whose text changed since is dropped (its next
    /// batch asks again); an error answers every question of the batch unknown (the
    /// fast-facts results), which is kept until the file or its closure changes.
    pub fn apply_types(
        &mut self,
        batch: &TypeBatch,
        reply: Result<TypeReply, String>,
    ) -> Vec<FileId> {
        // The files the disk cache's answers changed while planning, then the oracle's.
        let mut changed = batch.cached_changed.clone();
        let reply = reply.ok();
        // What the answers read outside the project, recorded before any is kept under it.
        let outside = match &reply {
            Some(reply) if reply.answers.iter().any(Option::is_some) => self.record_outside(reply),
            _ => None,
        };
        for (index, request) in batch.requests.iter().enumerate() {
            let answered: Option<Option<&Vec<Answer>>> = match &reply {
                Some(reply) => match reply.answers.get(index) {
                    Some(answers) => Some(answers.as_ref()),
                    None => continue,
                },
                None => None,
            };
            let Some(Some(state)) = self.files.get_mut(request.file.index()) else {
                continue;
            };
            if state.revision != request.revision {
                continue;
            }
            state
                .types
                .stale
                .retain(|because| !request.because_ids.contains(because));
            match answered {
                // Skipped: no file it depends on changed its declarations.
                Some(None) => {}
                Some(Some(answers)) => {
                    state.types.live = true;
                    // Planned before an edit that can move files into or out of programs: its
                    // membership answer is provisional (asked again).
                    state.types.provisional = request
                        .checked
                        .is_some_and(|(epoch, _)| epoch != self.types.checked_epoch);
                    state.types.answers = request
                        .questions
                        .iter()
                        .copied()
                        .zip(answers.iter().copied())
                        .collect();
                }
                None => {
                    state.types.provisional = false;
                    for question in &request.questions {
                        state
                            .types
                            .answers
                            .entry(*question)
                            .or_insert(Answer::Unknown);
                    }
                }
            }
            // `Ask::Verify` answers typed against texts an edit changed since the plan (any
            // file's: see `drop_verified`) are dropped and asked again; so is the whole set
            // kept out of the disk cache, as are untyped ones.
            let verifies = request
                .questions
                .iter()
                .any(|question| matches!(question.ask, Ask::Verify(_)));
            let outdated = verifies && request.verify_epoch != self.types.verify_epoch;
            if outdated {
                state
                    .types
                    .answers
                    .retain(|question, _| !matches!(question.ask, Ask::Verify(_)));
            }
            let provisional = state.types.provisional;
            let answers = &state.types.answers;
            if let Some(checks) = &mut state.checks
                && checks.resolve(Some(answers))
            {
                changed.push(request.file);
            }
            if verifies {
                self.types.verify_files.insert(request.file);
                if outdated {
                    self.types.candidates.insert(request.file);
                }
            }
            if request.checked.is_some() {
                self.types.checked_files.insert(request.file);
                if provisional {
                    self.types.candidates.insert(request.file);
                }
            }
            let volatile = reply
                .as_ref()
                .is_some_and(|reply| reply.volatile.contains(&index));
            let keep = matches!(answered, Some(Some(_)))
                && state.types.stale.is_empty()
                && !provisional
                && !volatile
                && !(verifies && (outdated || self.types.untyped_fixes));
            if matches!(answered, Some(Some(_))) {
                // The closure the oracle answered in (resolved when the batch was planned).
                let closure = type_layer::closure(&self.graph, request.file);
                self.record_closure(request.file, &closure);
                if let Some(Some(state)) = self.files.get_mut(request.file.index()) {
                    state.types.closure = closure;
                }
            }
            if keep {
                let membership = match request.checked {
                    None => Some(0),
                    Some((_, key)) => key,
                };
                if let (Some(outside), Some(membership)) = (outside, membership) {
                    self.store_types(
                        request.file,
                        &request.path,
                        &request.questions,
                        outside,
                        membership,
                    );
                }
            }
        }
        changed
    }

    /// The generations of the outside inputs' manifest (see `crate::types`, *Outside inputs*)
    /// the disk cache's answers are taken under, the latest last: the cache's manifest for the
    /// environment, read and checked once (each input's state on disk, [`Store::disk`]), while
    /// each of its inputs is as it recorded. Empty: no such manifest (none kept, or an input
    /// changed since).
    fn outside_generations(&mut self) -> &[u128] {
        let env = self.types.env;
        if self.types.outside.env != Some(env) {
            self.types.outside = type_layer::Outside {
                env: Some(env),
                ..type_layer::Outside::default()
            };
            if let Some((generations, entries)) = self.read_manifest(env) {
                let outside = &mut self.types.outside;
                outside.recorded = entries.iter().map(|(path, _)| path.clone()).collect();
                outside.entries = entries;
                outside.generations = generations;
            }
        }
        &self.types.outside.generations
    }

    /// The cache's manifest for `env` when every entry is as it recorded.
    #[allow(clippy::type_complexity)]
    fn read_manifest(&self, env: u128) -> Option<(Vec<u128>, Vec<(String, cache::OnDisk)>)> {
        let store = &self.cache.as_ref()?.store;
        let (generations, entries) =
            crate::outside::decode_manifest(&store.get(crate::outside::manifest_key(env))?)?;
        let same = entries_unchanged(&**store, &entries, None);
        same.then_some((generations, entries))
    }

    /// Records in the manifest what `reply`'s answers read outside the project
    /// ([`crate::outside::outside_paths`]) that it does not hold yet, each as it is on disk
    /// (settled before the oracle may have read it: [`TypeReply::read_since`]), after checking
    /// that every entry it holds still is what it recorded, settled the same way; the
    /// generation to keep them under (grown when something was added). `None`: none is kept
    /// (no cache, an input changed while the oracle may have been reading it, or could not be
    /// read).
    fn record_outside(&mut self, reply: &TypeReply) -> Option<u128> {
        let store = self.cache.as_ref()?.store.clone();
        let current = self.outside_generations().last().copied();
        let env = self.types.env;
        let paths = crate::outside::outside_paths(&reply.inputs, |path| {
            self.graph
                .file(path)
                .is_some_and(|file| self.digest(file).is_some())
        });
        let outside = &self.types.outside;
        let added: Vec<String> = paths
            .into_iter()
            .filter(|path| !outside.recorded.contains(path))
            .collect();
        // Every entry already recorded is still what it was when the oracle began (one changed
        // since may have been read either way, in a long session): else nothing is kept.
        let since = if added.is_empty() && outside.entries.is_empty() {
            None
        } else {
            Some(reply.read_since?)
        };
        if !entries_unchanged(&*store, &outside.entries, since) {
            return None;
        }
        if added.is_empty()
            && let Some(current) = current
        {
            return Some(current);
        }
        let inputs: FxHashSet<&str> = reply.inputs.iter().map(String::as_str).collect();
        // Each path's state, read on every core (tens of thousands of paths for a workspace of
        // many programs), judged in order.
        let read = crate::store::parallel_map(&added, |path| {
            solid_kernel::work::tick();
            store.disk(path, since)
        });
        let mut states = Vec::with_capacity(added.len());
        for (path, state) in added.into_iter().zip(read) {
            let state = state?;
            // A file the programs read, gone since. (Nothing at a directory to record is a
            // state: a `node_modules` directory a program took a package from holds an input.)
            if state == crate::cache::OnDisk::Absent && inputs.contains(path.as_str()) {
                return None;
            }
            states.push((path, state));
        }
        let generation = crate::outside::generation(env, current, &states);
        let outside = &mut self.types.outside;
        outside
            .recorded
            .extend(states.iter().map(|(path, _)| path.clone()));
        outside.entries.extend(states);
        outside.entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        // The earlier generations stay: their answers read a part of these entries.
        outside.generations.push(generation);
        let excess = outside
            .generations
            .len()
            .saturating_sub(crate::outside::GENERATIONS);
        outside.generations.drain(..excess);
        store.put(
            crate::outside::manifest_key(env),
            crate::outside::encode_manifest(&outside.generations, &outside.entries),
        );
        Some(generation)
    }

    /// Takes `file`'s answers from the disk cache when it holds them for its text and
    /// questions, under a closure whose every file has the recorded text; whether it did.
    fn take_cached(
        &mut self,
        file: FileId,
        batch: &mut TypeBatch,
        by_path: &mut Option<FxHashMap<u64, FileId>>,
        checked_key: &mut Option<Option<u128>>,
    ) -> bool {
        if self.cache.is_none() {
            return false;
        }
        // No manifest whose every input is as it recorded: nothing is taken.
        let generations = self.outside_generations().to_vec();
        if generations.is_empty() {
            return false;
        }
        let (Some(cache), Some(path)) = (&self.cache, self.graph.path(file)) else {
            return false;
        };
        let Some(digest) = self.digest(file) else {
            return false;
        };
        let Some(checks) = self.state(file).and_then(|state| state.checks.as_ref()) else {
            return false;
        };
        let questions = checks.questions();
        let asks_checked = type_layer::asks_checked(&questions);
        let membership = if asks_checked {
            let key = match *checked_key {
                Some(key) => key,
                None => {
                    let key = self.checked_key();
                    *checked_key = Some(key);
                    key
                }
            };
            let Some(key) = key else {
                return false;
            };
            key
        } else {
            0
        };
        // The latest generation first; an earlier one's answers read a part of its entries.
        let Some((answers, recorded, digest)) = generations.iter().rev().find_map(|&outside| {
            let bytes = cache.store.get(type_layer::key(
                self.types.env,
                outside,
                path,
                digest,
                membership,
            ))?;
            type_layer::decode(&bytes, &questions)
        }) else {
            return false;
        };
        let by_path = by_path.get_or_insert_with(|| {
            self.graph
                .files()
                .filter_map(|id| Some((type_layer::path_hash(self.graph.path(id)?), id)))
                .collect()
        });
        let mut closure = Vec::with_capacity(recorded.len());
        let mut hashes = Vec::with_capacity(recorded.len());
        for path in recorded {
            let Some((&id, Some(text))) = by_path
                .get(&path)
                .map(|id| (id, self.digest(*id).map(|digest| digest.hash)))
            else {
                return false;
            };
            closure.push(id);
            hashes.push((path, text));
        }
        if type_layer::digest(hashes.into_iter()) != digest {
            return false;
        }
        closure.sort_unstable();
        self.record_closure(file, &closure);
        batch.from_cache += questions.len();
        if asks_checked {
            self.types.checked_files.insert(file);
            self.types.checked_asked = true;
        }
        // A verdict taken from the disk cache is dropped by a later edit as an answered one
        // is (`drop_verified`).
        if questions
            .iter()
            .any(|question| matches!(question.ask, Ask::Verify(_)))
        {
            self.types.verify_files.insert(file);
        }
        let state = self.state_mut(file);
        state.types = FileTypes {
            answers,
            closure,
            ..FileTypes::default()
        };
        let answers = &state.types.answers;
        if let Some(checks) = &mut state.checks
            && checks.resolve(Some(answers))
        {
            batch.cached_changed.push(file);
        }
        true
    }

    /// Indexes `file` as a dependent of each file of its `closure`.
    fn record_closure(&mut self, file: FileId, closure: &[FileId]) {
        for &member in closure {
            let dependents = self.types.dependents.entry(member).or_default();
            if !dependents.contains(&file) {
                dependents.push(file);
            }
        }
    }

    /// Keeps `file`'s current answers to `questions` in the disk cache, with their closure.
    fn store_types(
        &self,
        file: FileId,
        path: &str,
        questions: &[Question],
        outside: u128,
        membership: u128,
    ) {
        let (Some(cache), Some(state)) = (&self.cache, self.state(file)) else {
            return;
        };
        let Some(digest) = self.digest(file) else {
            return;
        };
        let closure: Option<Vec<(u64, u128)>> = state
            .types
            .closure
            .iter()
            .map(|&id| {
                Some((
                    type_layer::path_hash(self.graph.path(id)?),
                    self.digest(id)?.hash,
                ))
            })
            .collect();
        // A closure file with no text (another loader's module): not kept.
        let Some(closure) = closure else {
            return;
        };
        cache.store.put(
            type_layer::key(self.types.env, outside, path, digest, membership),
            type_layer::encode(questions, &state.types.answers, &closure),
        );
    }

    /// The digest of `file`'s text: an unread file's own, a read text's computed once per
    /// text. Never reads a file.
    fn digest(&self, file: FileId) -> Option<Digest> {
        let state = self.state(file)?;
        match &state.text {
            Text::None => None,
            Text::Unread { digest, .. } => Some(*digest),
            Text::Read(text) => Some(*state.text_digest.get_or_init(|| Digest::of(text))),
        }
    }

    /// Completes the import closures of `files` as their first type batch will record them
    /// (ahead of [`Project::type_plan_files`], which does it too): the imports the closures
    /// deferred under lazy resolution are worked out, level by level. The updates, whose
    /// importers may now name files the store does not hold ([`Project::closure_unloaded`]): a
    /// host that loads those and repeats until nothing changes has the closures whole without
    /// loading the rest of the project (an editor's open documents, asked during the background
    /// load).
    pub fn resolve_type_closures(&mut self, files: &[FileId]) -> Vec<Update> {
        self.types.resolving = true;
        let updates = self.resolve_closures(files);
        self.types.resolving = false;
        updates
    }

    /// The files of the import closures of `files` (themselves included) that import a file
    /// the store does not hold ([`ModuleGraph::unloaded`]), sorted.
    pub fn closure_unloaded(&self, files: &[FileId]) -> Vec<FileId> {
        let mut seen: FxHashSet<FileId> = FxHashSet::default();
        let mut stack: Vec<FileId> = files.to_vec();
        let mut found = Vec::new();
        while let Some(file) = stack.pop() {
            if !seen.insert(file) {
                continue;
            }
            if self.graph.unloaded(file).next().is_some() {
                found.push(file);
            }
            stack.extend(self.graph.dependencies(file).iter().copied());
        }
        found.sort_unstable();
        found
    }

    /// Works out the deferred imports of the transitive closures of `files`, a level of the
    /// import graph at a time (each level resolved in parallel, one dirty walk); the updates.
    fn resolve_closures(&mut self, files: &[FileId]) -> Vec<Update> {
        let mut updates = Vec::new();
        let mut seen: FxHashSet<FileId> = FxHashSet::default();
        let mut frontier: Vec<FileId> = files.to_vec();
        while !frontier.is_empty() {
            let mut level: Vec<FileId> = Vec::new();
            let mut stack = std::mem::take(&mut frontier);
            while let Some(file) = stack.pop() {
                if !seen.insert(file) {
                    continue;
                }
                level.push(file);
                stack.extend(self.graph.dependencies(file).iter().copied());
            }
            let deferred: Vec<(FileId, String)> = level
                .iter()
                .flat_map(|&id| {
                    self.graph
                        .deferred(id)
                        .map(move |record| (id, record.specifier.clone()))
                })
                .collect();
            if deferred.is_empty() {
                return updates;
            }
            let change = self.graph.resolve_deferred_many(&deferred);
            // What the resolved imports reach now: walked again, past what was seen.
            frontier = deferred
                .iter()
                .flat_map(|(id, _)| self.graph.dependencies(*id).to_vec())
                .filter(|dependency| !seen.contains(dependency))
                .collect();
            updates.push(self.propagate(change));
        }
        updates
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

/// [`Project::programs`]'s inputs, borrowed: what a load's threads ask a file's coverage of when
/// a rule needs it (`store::Coverage`).
struct CoverageAsker<'p, R> {
    checks: bool,
    resolver: &'p R,
    reached: &'p OnceLock<ProgramReach>,
    provisional: &'p std::sync::atomic::AtomicBool,
}

/// Which of the files whose checks asked whether an import's binding is initialized
/// ([`Project::init_readers`]) [`Project::reconstant`] asks again, besides the ones it is
/// given.
enum Reask<'r> {
    /// Every one: the change may have moved anything their answers rest on.
    All,
    /// Those among these (the files reaching what an edit moved).
    These(&'r FxHashSet<FileId>),
    /// None (another call of the same pass asks them).
    None,
}

/// The summaries the store holds (the last ones applied).
struct Stored<'p>(&'p [Option<FileState>]);

impl Summaries for Stored<'_> {
    fn summary(&self, file: FileId) -> Option<&Summary> {
        self.0.get(file.index())?.as_ref()?.summary.as_ref()
    }
}

/// What the module summaries a store holds prove of a file's imports ([`query::ConstantQuery`]).
struct ConstantAsker<'p, R, S> {
    graph: &'p ModuleGraph<R>,
    summaries: S,
    names: &'p OnceLock<Arc<FxHashSet<String>>>,
    /// [`Project::closures`]: each ask reads what the earlier ones closed (an importer per
    /// ask, each walking its whole closure afresh, was quadratic over a chain of modules).
    closures: &'p std::sync::Mutex<query::Closures>,
}

impl<R: Resolver, S: Summaries> ConstantAsker<'_, R, S> {
    /// What `import { name } from "specifier"`, written in `file`, reads: `None` for a file
    /// the graph does not hold yet (a load's new file: [`Project::reconstant`] asks again once
    /// the load applied every summary).
    fn constant(&self, file: Option<FileId>, specifier: &str, name: &str) -> Option<Fact> {
        let file = file?;
        if !query::relative_specifier(specifier) {
            return query::ConstantQuery::with_names(self.graph, &self.summaries, self.names)
                .sharing_closures(self.closures)
                .fact(file, specifier, name);
        }
        query::ConstantQuery::new(self.graph, &self.summaries)
            .sharing_closures(self.closures)
            .fact(file, specifier, name)
    }
}

impl<R: Resolver> CoverageAsker<'_, R> {
    /// See [`Project::programs`]; `file`: the file at `path` in the graph.
    fn programs(&self, path: &str, file: Option<FileId>) -> TypeScope {
        if !self.checks || !crate::resolve::is_javascript(path) {
            return TypeScope::Unknown;
        }
        match self.resolver.js_programs(path) {
            JsPrograms::Checked => TypeScope::Checked,
            JsPrograms::Unchecked => TypeScope::Unchecked,
            JsPrograms::Unknown => TypeScope::Unknown,
            // Another thread of this load reads the configs: unknown for now (never a provisional
            // proof), asked again when the load propagates (`provisional`).
            JsPrograms::Pending => {
                self.provisional
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                TypeScope::Unknown
            }
            // Proven checked once the graph holds the file and its importers' edges
            // ([`Project::rescope_js`] computes the closure after a change that can move it);
            // never proven unchecked, since an import the graph does not hold (an unloaded
            // `.mts` or `.d.ts` importer, a JSDoc `@import`, `require`, a `paths` alias or a
            // workspace package left deferred, a hidden or ignored importer) may bring it in.
            // Before the first closure (the load that discovers the programs), unknown too:
            // the same load's propagation computes it and moves the files it reaches.
            JsPrograms::Imported => match (self.reached.get(), file) {
                (Some(reach), Some(file)) if reach.reached.contains(&file) => TypeScope::Checked,
                _ => TypeScope::Unknown,
            },
        }
    }
}

/// The cache's entry for the text with `digest` at `path`, decoded.
fn lookup(
    cache: &Cache,
    path: &str,
    digest: Digest,
    args: Option<CheckArgs<'_>>,
    coverage: &Coverage<'_>,
) -> Option<Parsed> {
    let bytes = cache.store.get(cache::key(&cache.context, path, digest))?;
    let parsed = cache::decode(&bytes, path, digest, args.map(|args| args.generation))?;
    // Computed under a coverage a rule asked, or under the resolver's answer for the file's
    // Solid specifiers a fact asked: a hit only under the same ones now.
    let checks = parsed.checks.as_ref();
    if checks
        .and_then(|checks| checks.programs)
        .is_some_and(|programs| programs != coverage.get())
        || checks
            .and_then(|checks| checks.redirects)
            .is_some_and(|redirects| redirects != coverage.redirects())
        || checks
            .and_then(|checks| checks.constants.as_ref())
            .is_some_and(|asked| !coverage.constants_hold(asked))
    {
        return None;
    }
    Some(parsed)
}

/// [`process`], through the cache when there is one: a hit decodes the entry for this text,
/// a miss processes it and stores the result.
fn cached_process(
    cache: Option<&Cache>,
    path: &str,
    text: &str,
    args: Option<CheckArgs<'_>>,
    coverage: &Coverage<'_>,
) -> Parsed {
    let Some(cache) = cache else {
        return process(path, text, args, coverage);
    };
    let digest = Digest::of(text);
    if let Some(parsed) = lookup(cache, path, digest, args, coverage) {
        return parsed;
    }
    let parsed = process(path, text, args, coverage);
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

/// The module summaries' answer on a batch's threads: none yet ([`Project::reconstant`]
/// answers what was asked once the batch applied every summary).
fn unanswered(_: &str, _: &str) -> Option<Fact> {
    None
}

/// Whether a file's checks hold a case asking which builds load it, or render one of its
/// exports (`Ask::Loaded`, `Ask::Rendered`).
/// Whether `checks` ask the cross-module prop fact (`crate::foreign_props`).
fn asks_props(checks: &FileChecks) -> bool {
    checks.import_pending.iter().any(|case| {
        case.questions.iter().any(|question| {
            matches!(
                question.ask,
                solid_check::types::Ask::PropsConstant(_)
                    | solid_check::types::Ask::PropsThisFree(_)
            )
        })
    })
}

fn asks_loaded(checks: &FileChecks) -> bool {
    checks.import_pending.iter().any(|case| {
        case.questions
            .iter()
            .any(|question| question.ask.reads_builds())
    })
}

/// Whether every one of `entries` is still on disk as recorded ([`cache::Store::disk`], with
/// `since`): read on every core, as the manifest of a workspace of many programs holds tens of
/// thousands of paths.
fn entries_unchanged(
    store: &dyn cache::Store,
    entries: &[(String, cache::OnDisk)],
    since: Option<std::time::SystemTime>,
) -> bool {
    crate::store::parallel_map(entries, |(path, state)| {
        solid_kernel::work::tick();
        store.disk(path, since).as_ref() == Some(state)
    })
    .into_iter()
    .all(|same| same)
}
