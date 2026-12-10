//! [`NodeResolver`]: `solid_project`'s [`Resolver`] over `oxc_resolver`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use oxc_resolver::{
    FileMetadata, FileSystem, FileSystemOs, ResolveContext, ResolveError, ResolverGeneric,
    TsConfig, TsconfigDiscovery,
};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_project::{
    InferredProject, JsPrograms, Lookup, RelativeResolver, Resolution, Resolver, RuntimeExport,
    RuntimeModule, RuntimeUnknown, normalize_path,
};

use solid_semantic::calls::{Redirected, SolidPackage};

use crate::js_config;
use crate::manifest::rewrite_manifest;
use crate::programs::Programs;

/// What the project runs on: decides the default `exports` conditions here, and with the
/// listed conditions the build that runs the project's modules
/// (`solid_semantic::host::Build::of_resolution`), where the type is defined.
pub use solid_semantic::host::Platform;

/// How [`NodeResolver`] resolves.
///
/// The condition set: `exports`/`imports` entries are matched in the package's key order, and
/// the first key in the set wins. The default prefers `solid` (Solid packages publish their JSX
/// sources under it, which is what a summary reads best), then the platform's (`browser` or
/// `node`), then ESM (`import`, `module`) and `default`. Never `require` (an ESM project), never
/// `types` (a `.d.ts` tells a summary nothing), never `development`/`production` (they pick a
/// build of the same code).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolveOptions {
    /// `false`: relative and absolute specifiers only, everything else
    /// [`Resolution::External`] (the project host's behavior without this crate).
    pub enabled: bool,
    pub platform: Platform,
    /// Replaces the platform's conditions when set.
    pub conditions: Option<Vec<String>>,
    /// Answer files of packages under `node_modules` (for [`crate::Packages`] to load);
    /// `false` answers [`Resolution::External`] for them.
    pub packages: bool,
    /// Read workspace packages' manifests with build outputs mapped to their sources
    /// ([`rewrite_manifest`]).
    pub workspace_sources: bool,
    /// Resolve a project file's non-relative specifiers (packages, `paths` aliases,
    /// workspace packages, `#imports`) only when a question needs the answer: they are
    /// [`Resolution::Deferred`] until `ModuleGraph::resolve_deferred` (which
    /// `Project::take_demand` and `crate::Packages` call for the imports a cross-module rule
    /// or a hover steps through). Relative imports are answered as always (from the project's
    /// files, cheaply). A file's own results never read another file, and its cross-module
    /// results read only the imports its questions step through, so every diagnostic and
    /// every answer is the same; what is left out are the graph's edges no question needs,
    /// and their resolution. Off by default (every import resolved up front); `solid-check`
    /// and `solid-lsp` turn it on.
    pub lazy: bool,
}

impl Default for ResolveOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            platform: Platform::Browser,
            conditions: None,
            packages: true,
            workspace_sources: true,
            lazy: false,
        }
    }
}

impl ResolveOptions {
    /// The relative-only behavior.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::default()
        }
    }

    /// The options `solid-check.json`'s `resolve` section sets (its absent fields keep the
    /// defaults).
    pub fn from_config(config: &solid_project::config::ResolveConfig) -> ResolveOptions {
        let defaults = ResolveOptions::default();
        ResolveOptions {
            enabled: config.enabled.unwrap_or(defaults.enabled),
            platform: config
                .platform
                .as_deref()
                .and_then(Platform::parse)
                .unwrap_or(defaults.platform),
            conditions: config.conditions.clone(),
            packages: config.packages.unwrap_or(defaults.packages),
            workspace_sources: config
                .workspace_sources
                .unwrap_or(defaults.workspace_sources),
            lazy: defaults.lazy,
        }
    }

    /// The `exports`/`imports` conditions in effect.
    pub fn conditions(&self) -> Vec<String> {
        if let Some(conditions) = &self.conditions {
            return conditions.clone();
        }
        let platform = match self.platform {
            Platform::Browser => "browser",
            Platform::Node => "node",
        };
        ["solid", platform, "import", "module", "default"]
            .map(String::from)
            .to_vec()
    }
}

/// Whether `path`'s segments are as [`normalize_path`] leaves them, as far as a name test can
/// tell: no backslash, no `.` or `..` segment, no trailing `/` (a path the graph hands over
/// always is; a hidden directory, `.cache/`, is plain). By `memchr`: it runs on every loaded
/// file.
fn plain_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let ends_segment = |at: usize| bytes.get(at).is_none_or(|&byte| byte == b'/');
    memchr::memchr(b'\\', bytes).is_none()
        && !bytes.ends_with(b"/")
        && memchr::memchr_iter(b'.', bytes).all(|at| {
            let starts_segment = at == 0 || bytes[at - 1] == b'/';
            !starts_segment
                || !(ends_segment(at + 1)
                    || (bytes.get(at + 1) == Some(&b'.') && ends_segment(at + 2)))
        })
}

/// Whether a path has a `node_modules` segment.
pub fn in_node_modules(path: &str) -> bool {
    // One pass over the bytes (no iterator of segments: called for every import of a load).
    let bytes = path.as_bytes();
    let mut start = 0;
    for at in 0..=bytes.len() {
        if at == bytes.len() || matches!(bytes[at], b'/' | b'\\') {
            if &bytes[start..at] == b"node_modules" {
                return true;
            }
            start = at + 1;
        }
    }
    false
}

/// `solid_project`'s [`Resolver`] for real projects.
///
/// Relative and absolute specifiers in project files go through [`RelativeResolver`] against
/// the project's files, then (when none matches) through `oxc_resolver` on disk; every other
/// specifier (and every specifier in a package's file) goes through `oxc_resolver` with
/// [`ResolveOptions`]. An answer is
///
/// - [`Resolution::File`] of a project file, or of a JS/TS file the project does not hold yet:
///   a package's file under `node_modules` (when [`ResolveOptions::packages`]), or a workspace
///   file the host has not loaded (an editor's import closure, a file outside the checked
///   directory). The graph lists those in `ModuleGraph::unloaded`; [`crate::Packages`] loads
///   them.
/// - [`Resolution::External`] for builtins, non-module files on disk (CSS, JSON, assets), a
///   package that resolves to nothing, and URLs or virtual ids.
/// - [`Resolution::Unresolved`] when resolution failed after probing paths outside
///   `node_modules` (a `paths` alias or `#import` whose file does not exist yet), or for a
///   relative or absolute path that names no file on disk.
///
/// # Invalidation
///
/// Each resolution reports to the graph, through [`Lookup::exists`], every path outside
/// `node_modules` that `oxc_resolver` probed (the candidates it tried, the `package.json` files
/// it read on a cache miss), the importer's `tsconfig.json`/`jsconfig.json` and every config it
/// `extends` by a relative path, and the `package.json` of the package the answer lies in. The
/// graph watches them per import, so:
///
/// - a project file added or removed re-resolves the imports that probed its path (the graph
///   calls [`Resolver::invalidate`] first, and the cache is dropped when the file's existence
///   differs from what `oxc_resolver` saw);
/// - a config edit is the host's `Project::invalidate(&[path])`: the caches are dropped and the
///   imports that read it resolve again;
/// - a config created or deleted, or packages installed, are `Project::resolve_all()` (no
///   import watched a config that did not exist; `node_modules` is not watched).
///
/// `oxc_resolver` caches every stat and parse until [`Resolver::invalidate`] drops it all (it
/// has no per-path eviction), so an invalidation costs a cold cache for the next resolutions,
/// not a wrong answer.
pub struct NodeResolver {
    options: ResolveOptions,
    relative: RelativeResolver,
    oxc: Option<ResolverGeneric<WorkspaceFs>>,
    /// Paths outside `node_modules` that `oxc_resolver` reported, with whether each was a file.
    seen: Mutex<FxHashMap<String, bool>>,
    /// Resolutions by (directory, config, specifier): most imports repeat one written in
    /// another file of the same directory (`solid-js`).
    memo: Mutex<FxHashMap<MemoKey, Arc<Memo>>>,
    /// Per config file: it and the configs it extends by relative path.
    chains: Mutex<FxHashMap<PathBuf, Arc<[String]>>>,
    /// Per config file: the directories of the packages its chain extends ([`chain_packages`]),
    /// for the coverage alone.
    chain_packages: Mutex<FxHashMap<PathBuf, Arc<[String]>>>,
    /// The events [`Resolver::reads_config`] judged to change the coverage (normalized), until
    /// [`Resolver::invalidate`] drops it: the host asks first (looking at the disk), then
    /// invalidates, and a directory named like a source file (`chart.js/`) is not looked at
    /// twice.
    heard: Mutex<FxHashSet<String>>,
    /// Per directory: whether a `tsconfig.json` or `jsconfig.json` in it or an ancestor has an
    /// `extends` chain deeper than `oxc_resolver` is let read ([`NodeResolver::config_of`]).
    deep: Mutex<FxHashMap<PathBuf, bool>>,
    /// Per config: whether a file of its `extends` chain names `noCheck`.
    no_checks: Mutex<FxHashMap<PathBuf, bool>>,
    /// Per directory: the nearest `jsconfig.json`, for files no `tsconfig.json` includes.
    jsconfigs: Mutex<FxHashMap<PathBuf, Option<PathBuf>>>,
    /// Per directory: whether it holds a `tsconfig.json` (a JavaScript file's lookup,
    /// [`crate::js_config::owner`]).
    tsconfigs: Mutex<FxHashMap<PathBuf, bool>>,
    /// Per importer: the config that applies to it ([`NodeResolver::config_of`]).
    configs: Mutex<FxHashMap<String, Option<Arc<TsConfig>>>>,
    /// The workspace's roots ([`NodeResolver::set_workspace`]): empty when the host gave none,
    /// and then the configs of the workspace are not known.
    workspace: Mutex<Workspace>,
    /// What the host attests of the editor's inferred project
    /// ([`NodeResolver::with_inferred_project`]); absent by default.
    inferred: Mutex<InferredProject>,
    /// Per JavaScript file: [`Resolver::js_programs`]'s answer, until the configs may change.
    coverage: Mutex<FxHashMap<String, JsPrograms>>,
    /// The configs (and the files they extend) the nearest-config answers of
    /// [`Resolver::js_programs`] were read from, until the configs may change; a package's
    /// directory one extends, with a trailing `/` (every file under it).
    coverage_inputs: Mutex<FxHashSet<String>>,
    /// Per file: [`Resolver::program_root`]'s answer, until the configs may change.
    roots: Mutex<FxHashMap<String, bool>>,
    /// The workspace's programs that check JavaScript, read on the first JavaScript file's
    /// question that the nearest config does not answer ([`crate::programs::discover`]), and
    /// kept until the configs may have changed. Never read before: a host whose rules ask no
    /// JavaScript file's coverage pays nothing for it.
    programs: Arc<Mutex<Option<Arc<Programs>>>>,
    /// Held by the thread reading the programs (the first to ask; another thread asking
    /// meanwhile is answered [`JsPrograms::Pending`]).
    reading: Arc<Mutex<()>>,
    /// The type layer's universe ([`Resolver::program_configs`]): the programs read with every
    /// file of the search ([`crate::programs::discover`]'s `everything`), on the first call,
    /// and kept, dropped and refreshed as `programs` are. Never read unless the type layer
    /// asks a file's `Ask::Checked`.
    universe: Arc<Mutex<Option<Arc<Programs>>>>,
    /// Held by the thread reading the universe.
    universe_reading: Arc<Mutex<()>>,
    /// The host's persistent store ([`Resolver::set_store`]): the universe's walk takes a
    /// declaration file's digest from it when its metadata is unchanged (#164 S2).
    store: Mutex<Option<Arc<dyn solid_project::cache::Store>>>,
    /// Bumped whenever the programs may have changed (a new workspace, the configs dropped):
    /// a read started before it does not store its answer.
    programs_generation: Arc<std::sync::atomic::AtomicU64>,
    /// For a live host: how long [`Resolver::refresh_programs`] trusts its last comparison of
    /// what lies outside the observed directories ([`REFRESH_WINDOW`]).
    refresh_window: std::time::Duration,
    /// The runtime link fact's memo ([`Resolver::runtime_export`], [`crate::runtime`]): what
    /// was read from `node_modules`, until the caches are dropped.
    runtime: Mutex<crate::runtime::Linker>,
    /// Per directory: the configs whose path mapping may apply to its files
    /// ([`NodeResolver::configs_above`]), a directory with no config of its own sharing its
    /// parent's.
    above: Mutex<FxHashMap<PathBuf, Arc<Above>>>,
    /// Per (config, specifier): whether the config's `paths` or `baseUrl` may redirect the
    /// specifier ([`NodeResolver::path_mapped`]).
    mapped: Mutex<FxHashMap<(PathBuf, String), bool>>,
    /// Per directory: [`Resolver::solid_redirects`]'s answer for its files, until the caches
    /// are dropped.
    solid: Mutex<FxHashMap<String, Redirected>>,
    /// Per directory: the Solid specifiers this resolver does not find in that package's
    /// installed copy ([`NodeResolver::solid_elsewhere`]), a directory with no `node_modules`
    /// and no `package.json` sharing its parent's.
    solid_installs: Mutex<FxHashMap<PathBuf, Redirected>>,
    /// [`Resolver::alias_targets`]'s answers by (importer's directory, its config, specifier),
    /// until the caches are dropped.
    aliases: Mutex<FxHashMap<MemoKey, Option<Arc<[String]>>>>,
    /// Per directory: the `package.json` whose scope its files are in (the nearest one), until
    /// the caches are dropped.
    scopes: Mutex<FxHashMap<PathBuf, Option<PathBuf>>>,
    /// Per scope `package.json`: its `name` and `imports`, read and parsed once until the
    /// caches are dropped ([`NodeResolver::manifest`]).
    manifests: Mutex<FxHashMap<PathBuf, Arc<ScopeManifest>>>,
    /// Per (directory, package name): whether a `node_modules/<name>` lies at or above it
    /// ([`NodeResolver::installed_above`]), until the caches are dropped.
    installed: Mutex<FxHashMap<PathBuf, FxHashMap<String, bool>>>,
}

/// What [`Resolver::alias_targets`] reads of a scope's `package.json`.
#[derive(Default)]
struct ScopeManifest {
    name: Option<String>,
    imports: Option<serde_json::Map<String, serde_json::Value>>,
}

/// The configs whose path mapping may apply to a directory's files
/// ([`NodeResolver::configs_above`]).
#[derive(Default)]
struct Above {
    /// Every `tsconfig.json` and `jsconfig.json` at or above the directory and every config
    /// one of them references, each once.
    configs: Vec<Arc<TsConfig>>,
    /// One of them does not load, or there are more than are read: any specifier may be
    /// mapped.
    unknown: bool,
}

/// How long a live host's answers trust the last check of what it cannot hear (configs in
/// ancestor directories, `extends` packages): a burst of questions (a dev server's page load,
/// a language server's keystrokes, a watch tick's files) pays for one check, and an edit there,
/// which sends no event, is seen by the first update or question after it.
pub const REFRESH_WINDOW: std::time::Duration = std::time::Duration::from_millis(250);

impl Default for NodeResolver {
    fn default() -> Self {
        Self::new(ResolveOptions::default())
    }
}

impl std::fmt::Debug for NodeResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeResolver")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl NodeResolver {
    pub fn new(options: ResolveOptions) -> Self {
        let oxc = options.enabled.then(|| {
            let browser = options.platform == Platform::Browser;
            let strings = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
            let oxc_options = oxc_resolver::ResolveOptions {
                tsconfig: Some(TsconfigDiscovery::Auto),
                condition_names: options.conditions(),
                extensions: strings(&[
                    ".tsx", ".tsrx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs", ".d.ts",
                ]),
                extension_alias: vec![
                    (".js".to_owned(), strings(&[".ts", ".tsx", ".js"])),
                    (".jsx".to_owned(), strings(&[".tsx", ".jsx"])),
                    (".mjs".to_owned(), strings(&[".mts", ".mjs"])),
                    (".cjs".to_owned(), strings(&[".cts", ".cjs"])),
                ],
                main_fields: strings(&["module", "main"]),
                alias_fields: if browser {
                    vec![vec!["browser".to_owned()]]
                } else {
                    Vec::new()
                },
                symlinks: true,
                builtin_modules: true,
                node_path: false,
                ..oxc_resolver::ResolveOptions::default()
            };
            ResolverGeneric::new_with_file_system(
                WorkspaceFs {
                    os: FileSystemOs::new(),
                    sources: options.workspace_sources,
                },
                oxc_options,
            )
        });
        Self {
            options,
            relative: RelativeResolver::default(),
            oxc,
            seen: Mutex::default(),
            memo: Mutex::default(),
            chains: Mutex::default(),
            chain_packages: Mutex::default(),
            heard: Mutex::default(),
            deep: Mutex::default(),
            no_checks: Mutex::default(),
            jsconfigs: Mutex::default(),
            tsconfigs: Mutex::default(),
            configs: Mutex::default(),
            workspace: Mutex::default(),
            inferred: Mutex::default(),
            coverage: Mutex::default(),
            coverage_inputs: Mutex::default(),
            roots: Mutex::default(),
            programs: Arc::default(),
            reading: Arc::default(),
            universe: Arc::default(),
            universe_reading: Arc::default(),
            store: Mutex::default(),
            programs_generation: Arc::default(),
            refresh_window: REFRESH_WINDOW,
            runtime: Mutex::default(),
            above: Mutex::default(),
            mapped: Mutex::default(),
            solid: Mutex::default(),
            solid_installs: Mutex::default(),
            aliases: Mutex::default(),
            scopes: Mutex::default(),
            manifests: Mutex::default(),
            installed: Mutex::default(),
        }
    }

    /// Sets the directories the host holds every project file of (`solid-check`'s root, the
    /// language server's workspace folders, a Vite workspace): the coverage of a JavaScript
    /// file then reads every config of the repository holding them ([`crate::programs`]), so it
    /// can be known unchecked. Without them a JavaScript file no checking config includes is of
    /// unknown coverage. The configs are read on the first question that needs them, by the
    /// thread that asks.
    pub fn with_workspace(self, roots: Vec<PathBuf>) -> Self {
        self.set_workspace(roots);
        self
    }

    /// [`NodeResolver::with_workspace`] for a live host that hears every file event under
    /// `observed` (`solid-check --watch`'s root, the language server's folders) and passes the
    /// ones that can change the coverage to [`Resolver::invalidate`] ([`Resolver::reads_config`]):
    /// JavaScript is known unchecked only when the configs' search lies under `observed`, and
    /// what was read outside it is checked for edits at most once per [`REFRESH_WINDOW`]
    /// ([`Resolver::refresh_programs`]).
    pub fn with_observed_workspace(self, roots: Vec<PathBuf>, observed: Vec<PathBuf>) -> Self {
        self.set_observed_workspace(roots, Some(observed));
        self
    }

    /// What the host attests of the editor's inferred project ([`InferredProject`]): a host
    /// whose results an editor shows beside its own TypeScript diagnostics (the language
    /// server) passes what the editor said, [`InferredProject::Unattested`] when it said
    /// nothing. The coverage of a JavaScript file no config holds then follows it
    /// ([`Resolver::js_programs`]), and so do the type layer's answers
    /// ([`solid_project::ProgramConfigs::inferred`]).
    pub fn with_inferred_project(self, inferred: InferredProject) -> Self {
        *lock(&self.inferred) = inferred;
        lock(&self.coverage).clear();
        self
    }

    /// [`REFRESH_WINDOW`] replaced (`Duration::ZERO`: [`Resolver::refresh_programs`] compares on
    /// every call, as a test that edits and asks at once needs).
    pub fn with_refresh_window(mut self, window: std::time::Duration) -> Self {
        self.refresh_window = window;
        self
    }

    /// [`NodeResolver::with_workspace`] (or with `observed`, [`NodeResolver::with_observed_workspace`])
    /// for a host that walked its root already ([`crate::WalkedJson`]): only the rest of the
    /// search is walked again.
    pub fn with_walked_workspace(
        self,
        walked: crate::WalkedJson,
        observed: Option<Vec<PathBuf>>,
    ) -> Self {
        *lock(&self.workspace) = Workspace {
            roots: vec![walked.root.clone()],
            observed,
            walked: Some(Arc::new(walked)),
            standalone: false,
        };
        self.drop_programs();
        self
    }

    /// [`NodeResolver::with_workspace`], read on the first question.
    pub fn set_workspace(&self, roots: Vec<PathBuf>) {
        self.set_observed_workspace(roots, None);
    }

    /// [`NodeResolver::with_observed_workspace`] (`None`: not live), read on the first question.
    pub fn set_observed_workspace(&self, roots: Vec<PathBuf>, observed: Option<Vec<PathBuf>>) {
        *lock(&self.workspace) = Workspace {
            roots,
            observed,
            walked: None,
            standalone: false,
        };
        self.drop_programs();
    }

    /// [`NodeResolver::set_workspace`] for a host that attests each root's repository stands
    /// alone: no config above it includes its files. The search of a repository nested in
    /// another one or in a package manager's workspace (a submodule, a worktree checked out
    /// inside another checkout) is then complete, as it is for the same repository checked out
    /// elsewhere. `tsc` stops at no repository's root, so a host only passes this when it knows
    /// (a test harness whose answers must not depend on where its checkout lies). The nearest
    /// config above a file is still found past the repository's root, as `tsc` finds it; only
    /// the search for a sibling's config that may include it stops there.
    pub fn set_standalone_workspace(&self, roots: Vec<PathBuf>) {
        *lock(&self.workspace) = Workspace {
            roots,
            observed: None,
            walked: None,
            standalone: true,
        };
        self.drop_programs();
    }

    /// For a live host, at its batch's start (`--watch`'s first event): starts the check
    /// [`Resolver::refresh_programs`] makes on a thread of its own, so the update after the
    /// batch waits only for what is left of it, and answers as of the batch's start (unless that
    /// start is older than the refresh window: then the update compares again). Nothing
    /// before the programs are read, within the refresh window, or for a host that is not live.
    pub fn begin_refresh(&self) {
        if let Some(programs) = lock(&self.programs).clone() {
            programs.begin_check(self.refresh_window);
        }
        if let Some(universe) = lock(&self.universe).clone() {
            universe.begin_check(self.refresh_window);
        }
    }

    /// Reads the workspace's programs now, on the calling thread (a host's own, ahead of its
    /// first question): a question meanwhile waits for them as for any read under way
    /// ([`Resolver::settle_programs`]). Nothing without a workspace or once they are read.
    pub fn prefetch_programs(&self) {
        if let Some(oxc) = &self.oxc {
            let _ = self.programs(oxc);
        }
    }

    /// Drops the programs read (and any read under way's answer) and every answer read from
    /// them: the next question decides from scratch.
    fn drop_programs(&self) {
        self.programs_generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *lock(&self.programs) = None;
        *lock(&self.universe) = None;
        lock(&self.coverage).clear();
        lock(&self.coverage_inputs).clear();
        lock(&self.roots).clear();
    }

    /// [`Resolver::invalidate`]: drops what file events at `paths` may have changed; whether
    /// anything was.
    pub fn invalidate_changed(&self, paths: &[&str]) -> bool {
        if self.oxc.is_none() || paths.is_empty() {
            return false;
        }
        // A config, a file the coverage was read from or that can change it ([`Resolver::
        // reads_config`]: a TypeScript config of any name, a package's base reached through a
        // workspace symlink, whose parsed form `oxc_resolver` caches, a marker, a directory):
        // everything read from them is dropped, and the coverage is decided again from scratch
        // on the next question. A JSON file that says nothing (a build's) changes nothing.
        let programs = lock(&self.programs).clone();
        let universe = lock(&self.universe).clone();
        // A universe read under way: whatever the events, it may have read before them.
        if universe.is_none() && self.universe_reading.try_lock().is_err() {
            self.programs_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        // Before the programs are read, only a read under way or the host's walk can be stale
        // ([`NodeResolver::unread_programs_stale`]): asked once per call, not per path.
        let reading = programs.is_none() && self.reading.try_lock().is_err();
        let walked = programs.is_none() && lock(&self.workspace).walked.is_some();
        let mut unread_stale = false;
        // Nothing read from the configs yet and nothing heard (a one-shot load, which hands
        // every loaded file here): only the per-path test main does and the unread name test
        // can answer, so no normalization or lock per path beyond `seen`'s.
        let idle = programs.is_none()
            && universe.is_none()
            && lock(&self.coverage_inputs).is_empty()
            && lock(&self.heard).is_empty();
        let stale = paths.iter().any(|path| {
            if is_config(path)
                || lock(&self.seen)
                    .get(*path)
                    .is_some_and(|&was_file| Path::new(path).is_file() != was_file)
            {
                return true;
            }
            if idle {
                if !unread_stale && (reading || walked) {
                    unread_stale = if reading {
                        crate::is_program_input(&normalize_path(path))
                    } else if plain_path(path) {
                        crate::programs::is_program_input_name(path)
                    } else {
                        crate::programs::is_program_input_name(&normalize_path(path))
                    };
                }
                return false;
            }
            let normalized = normalize_path(path);
            if self.coverage_input(&normalized)
                || lock(&self.heard).remove(&normalized)
                || programs
                    .as_ref()
                    .is_some_and(|programs| programs.changed_by(&normalized, false))
                || universe
                    .as_ref()
                    .is_some_and(|universe| universe.changed_by(&normalized, false))
            {
                return true;
            }
            if !unread_stale && (reading || walked) {
                unread_stale = if reading {
                    crate::is_program_input(&normalized)
                } else {
                    crate::programs::is_program_input_name(&normalized)
                };
            }
            false
        });
        if stale {
            self.clear();
            true
        } else if unread_stale {
            // Not read yet: only the host's walk (which may no longer list every file) and a
            // read under way are stale; nothing else was read from these files.
            lock(&self.workspace).walked = None;
            self.drop_programs();
            true
        } else {
            false
        }
    }

    /// Whether the nearest-config answers were read from `path` (normalized): a config of a
    /// chain, or a file in a package directory one extends.
    fn coverage_input(&self, path: &str) -> bool {
        let inputs = lock(&self.coverage_inputs);
        inputs.contains(path)
            || inputs
                .iter()
                .any(|input| input.ends_with('/') && path.starts_with(input.as_str()))
    }

    /// Before the programs are read: whether an event at `path` (normalized) can change what
    /// their read will start from: a read under way (any input, a directory included), or the
    /// host's walk ([`NodeResolver::with_walked_workspace`]), by the name alone. A directory
    /// the host's walk missed is found by the read's own walk of everything before anything is
    /// proven unchecked, so the graph's loads (every file, passed here) cost no `stat` each.
    fn unread_programs_stale(&self, path: &str) -> bool {
        if self.reading.try_lock().is_err() {
            return crate::is_program_input(path);
        }
        lock(&self.workspace).walked.is_some() && crate::programs::is_program_input_name(path)
    }

    /// [`Resolver::js_programs`], from the configs (see there).
    fn js_programs_on_disk(&self, path: &str) -> JsPrograms {
        let Some(oxc) = &self.oxc else {
            return JsPrograms::Unknown;
        };
        // TypeScript reads no JavaScript under `node_modules` by default, but a `files` entry
        // or `maxNodeModuleJsDepth` can bring it in: never known checked, unchecked only as any
        // file is.
        let modules = in_node_modules(path);
        // `oxc_resolver` reads an `extends` chain recursively: under a config whose chain is
        // deeper than the bound the nearest config is not read for coverage (rather than
        // overflowing the stack of the thread that asks; rev2-pr38's 800-config chain).
        let deep = Path::new(path)
            .parent()
            .is_some_and(|directory| self.too_deep(directory));
        let mut configured = false;
        if !modules
            && !deep
            && let Some(config) = self.config_of_file(oxc, path)
        {
            configured = true;
            // What the answer was read from: an edit of a file it extends under another name
            // (`base.json`) must reach [`NodeResolver::invalidate`] ([`Resolver::reads_config`]).
            let chain = self.chain(config.path());
            let packages = {
                let known = lock(&self.chain_packages).get(config.path()).cloned();
                known.unwrap_or_else(|| {
                    let packages: Arc<[String]> = chain_packages(&chain).into();
                    lock(&self.chain_packages)
                        .insert(config.path().to_owned(), Arc::clone(&packages));
                    packages
                })
            };
            let mut inputs = lock(&self.coverage_inputs);
            inputs.extend(chain.iter().cloned());
            inputs.extend(packages.iter().cloned());
            drop(inputs);
            if config.compiler_options.check_js == Some(true) {
                // `noCheck` in its chain (or in any config, once read) checks nothing.
                let no_check = self.names_no_check(config.path(), &chain)
                    || lock(&self.programs)
                        .as_ref()
                        .is_some_and(|programs| programs.no_check);
                return if no_check {
                    JsPrograms::Unknown
                } else {
                    JsPrograms::Checked
                };
            }
        }
        // Another thread reading the configs: not waited for ([`JsPrograms::Pending`]).
        let Ok(programs) = self.programs(oxc) else {
            return JsPrograms::Pending;
        };
        let Some(programs) = programs else {
            return JsPrograms::Unknown;
        };
        if programs.none_check && !programs.in_cache(path) {
            // No config of a completely searched workspace sets `checkJs` (a cache directory's
            // aside: its configs are not read, so its files are not answered here). An
            // editor's inferred project is one more program, with options no file holds: it
            // takes a file no config holds (the nearest config that includes it, read above,
            // is the configured project an editor opens for it).
            let inferred = *lock(&self.inferred);
            if !inferred.may_check_js() || (!modules && !deep && configured) {
                JsPrograms::Unchecked
            } else if inferred == InferredProject::CheckJs(true) && !modules {
                JsPrograms::Checked
            } else {
                JsPrograms::Unknown
            }
        } else if modules || programs.no_check {
            JsPrograms::Unknown
        } else if programs.includes(Path::new(path)) {
            JsPrograms::Checked
        } else if !programs.checking.is_empty() && programs.held {
            JsPrograms::Imported
        } else {
            JsPrograms::Unknown
        }
    }

    /// The workspace's programs, read once: `Ok(None)` without a workspace, `Err(())` while
    /// another thread reads them (not waited for: [`JsPrograms::Pending`]).
    fn programs(&self, oxc: &ResolverGeneric<WorkspaceFs>) -> Result<Option<Arc<Programs>>, ()> {
        if let Some(programs) = lock(&self.programs).clone() {
            return Ok(Some(programs));
        }
        let _reading = match self.reading.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(()),
        };
        if let Some(programs) = lock(&self.programs).clone() {
            return Ok(Some(programs));
        }
        let workspace = lock(&self.workspace).clone();
        if workspace.roots.is_empty() {
            return Ok(None);
        }
        let started = self
            .programs_generation
            .load(std::sync::atomic::Ordering::SeqCst);
        let programs = Arc::new(crate::programs::discover(
            oxc,
            &workspace.roots,
            &workspace.observed,
            workspace.walked.as_deref(),
            false,
            workspace.standalone,
            None,
        ));
        let mut slot = lock(&self.programs);
        if self
            .programs_generation
            .load(std::sync::atomic::Ordering::SeqCst)
            == started
        {
            *slot = Some(Arc::clone(&programs));
        }
        Ok(Some(programs))
    }

    /// The type layer's universe ([`NodeResolver::universe`]'s field): read once, on the
    /// calling thread (a second caller waits for the first); `None` without a workspace.
    fn universe(&self, oxc: &ResolverGeneric<WorkspaceFs>) -> Option<Arc<Programs>> {
        if let Some(universe) = lock(&self.universe).clone() {
            return Some(universe);
        }
        let _reading = lock(&self.universe_reading);
        if let Some(universe) = lock(&self.universe).clone() {
            return Some(universe);
        }
        let workspace = lock(&self.workspace).clone();
        if workspace.roots.is_empty() {
            return None;
        }
        let started = self
            .programs_generation
            .load(std::sync::atomic::Ordering::SeqCst);
        // The host's walk lists what the ignore rules leave; the rest is walked here.
        let store = lock(&self.store).clone();
        let universe = Arc::new(crate::programs::discover(
            oxc,
            &workspace.roots,
            &workspace.observed,
            workspace.walked.as_deref(),
            true,
            workspace.standalone,
            store.as_deref(),
        ));
        let mut slot = lock(&self.universe);
        if self
            .programs_generation
            .load(std::sync::atomic::Ordering::SeqCst)
            == started
        {
            *slot = Some(Arc::clone(&universe));
        }
        Some(universe)
    }

    pub fn options(&self) -> &ResolveOptions {
        &self.options
    }

    /// Why the workspace's TypeScript programs, once read, cannot all be known for want of a
    /// boundary ([`crate::programs::search_root`]): no repository (`.git`) holds the workspace,
    /// the repository lies inside another one, or the root is reached through a symbolic link;
    /// with what lifts it. Then no JavaScript file is proven unchecked and no span unreported, so the
    /// rules that report only where TypeScript does not check the file, or accepts the code,
    /// stay silent there: a host says so once. `None` before the programs are read (no rule
    /// asked), or when the search had its boundary.
    pub fn coverage_notice(&self) -> Option<crate::Unbounded> {
        let programs = lock(&self.programs).clone();
        let universe = lock(&self.universe).clone();
        programs
            .into_iter()
            .chain(universe)
            .find_map(|programs| programs.unbounded.clone())
    }

    /// How many steps the runtime link fact's answers took so far (`crate::runtime`): exact,
    /// for a test of its cost.
    pub fn runtime_work(&self) -> u64 {
        lock(&self.runtime).work()
    }

    /// The importer of a runtime link question ([`Resolver::runtime_export`],
    /// [`Resolver::runtime_module`]) as a path, or why its imports may not be the ones that run:
    /// no packages read, a TypeScript dialect (compiled first: unused and type-only imports are
    /// erased), a file a TypeScript program may emit, a specifier a path mapping may redirect.
    fn runtime_importer<'p>(
        &self,
        importer: &'p str,
        specifier: &str,
        as_written: bool,
    ) -> Result<(&'p Path, Arc<[PathBuf]>), RuntimeUnknown> {
        let Some(oxc) = self.oxc.as_ref().filter(|_| self.options.packages) else {
            return Err(RuntimeUnknown::NotAttested);
        };
        if in_node_modules(importer) {
            return Err(RuntimeUnknown::Transformed);
        }
        // A TypeScript dialect (`.ts`, `.tsx`, `.tsrx`, ...) is compiled before it runs, and
        // every compiler erases the imports it finds unused or used as types only: asked only
        // where the import must survive as written (not where only the copies loaded matter,
        // [`NodeResolver::installed_export`]).
        if as_written && !(importer.ends_with(".js") || importer.ends_with(".jsx")) {
            return Err(RuntimeUnknown::Transformed);
        }
        let Some(modules) = self.runs_as_written(oxc, importer, as_written) else {
            return Err(RuntimeUnknown::TypeScriptEmit);
        };
        let path = Path::new(importer);
        let directory = path.parent().ok_or(RuntimeUnknown::Specifier)?;
        if self.path_mapped(oxc, directory, specifier) {
            return Err(RuntimeUnknown::PathMapping);
        }
        // One view of where a Solid specifier goes from this file
        // ([`Resolver::solid_redirects`]: a workspace package or a linked directory of that
        // name, another package under it, a `browser` field): where this resolver does not
        // send it to the package's installed copy, nothing is proven of what loads.
        if let Some((package, _)) = crate::runtime::package_name(specifier)
            && self.solid_redirects(importer).contains(package)
        {
            return Err(RuntimeUnknown::Redirected);
        }
        Ok((path, modules))
    }

    /// Whether the JavaScript file at `importer` runs as written: no TypeScript program of the
    /// workspace can hold a JavaScript file (none sets `checkJs`, none names `allowJs` or turns
    /// `noEmit` off, and the search of the configs was complete), so none emits it as CommonJS
    /// or with its imports erased (sol-pr34 4). Without a workspace nothing is known. With the
    /// proof comes its walk of everything: every `node_modules` directory of the workspace
    /// ([`Programs::modules`]), which the link fact reads.
    /// With `as_written` false, only the walk: every `node_modules` directory is known (no
    /// config sets `checkJs`, [`Programs::modules`]), whatever emits the importer.
    fn runs_as_written(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        importer: &str,
        as_written: bool,
    ) -> Option<Arc<[PathBuf]>> {
        let programs = loop {
            match self.programs(oxc) {
                Ok(programs) => break programs,
                // Another thread is reading them: waited for (a link is a proof).
                Err(()) => drop(lock(&self.reading)),
            }
        };
        programs
            .filter(|programs| {
                programs.none_check
                    && !(as_written && programs.may_emit_js)
                    && !programs.in_cache(importer)
            })
            .map(|programs| Arc::clone(&programs.modules))
    }

    /// Whether a build that applies TypeScript's path mapping may load another module for
    /// `specifier` written in a file of `directory`: a `paths` pattern that matches it, or a
    /// `baseUrl` it names something under, in any `tsconfig.json` or `jsconfig.json` at or above
    /// the directory or in a config one of those references (which config a plugin reads is
    /// its own rule). A config that does not load counts.
    ///
    /// Cost: the configs are listed once per directory ([`NodeResolver::configs_above`]) and
    /// each (config, specifier) is decided once; a question is then a lookup per config.
    fn path_mapped(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        directory: &Path,
        specifier: &str,
    ) -> bool {
        if self.too_deep(directory) {
            return true;
        }
        let above = self.configs_above(oxc, directory);
        above.unknown
            || above
                .configs
                .iter()
                .any(|config| self.config_maps(config, specifier))
    }

    /// Whether `config`'s own `paths` or `baseUrl` (what it extends included, as loaded) may
    /// redirect `specifier`: decided once per config and specifier.
    fn config_maps(&self, config: &TsConfig, specifier: &str) -> bool {
        // A config that maps nothing at all is the common one: no key, no lookup.
        if config.compiler_options.paths.is_none() && config.compiler_options.base_url.is_none() {
            return false;
        }
        let key = (config.path().to_owned(), specifier.to_owned());
        if let Some(&known) = lock(&self.mapped).get(&key) {
            return known;
        }
        let mapped = matches_paths(config, specifier)
            || config
                .compiler_options
                .base_url
                .as_ref()
                .is_some_and(|base| {
                    let target = base.join(specifier);
                    target.exists()
                        || self.relative.extensions.iter().any(|extension| {
                            let mut file = target.clone().into_os_string();
                            file.push(extension);
                            Path::new(&file).is_file()
                        })
                });
        lock(&self.mapped).insert(key, mapped);
        mapped
    }

    /// The `package.json` whose scope the files of `directory` are in: the nearest one, as Node
    /// and the bundlers find it for `imports`. Memoized per directory.
    fn scope(&self, directory: &Path) -> Option<PathBuf> {
        if let Some(known) = lock(&self.scopes).get(directory) {
            return known.clone();
        }
        let candidate = directory.join("package.json");
        let found = if candidate.is_file() {
            Some(candidate)
        } else {
            directory.parent().and_then(|parent| self.scope(parent))
        };
        lock(&self.scopes).insert(directory.to_owned(), found.clone());
        found
    }

    /// The scope `package.json` at `path`, read and parsed once (a missing or invalid one is
    /// empty).
    fn manifest(&self, path: &Path) -> Arc<ScopeManifest> {
        if let Some(known) = lock(&self.manifests).get(path) {
            return Arc::clone(known);
        }
        let manifest = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .map(|value| ScopeManifest {
                name: value
                    .get("name")
                    .and_then(|name| name.as_str())
                    .map(str::to_owned),
                imports: value
                    .get("imports")
                    .and_then(|imports| imports.as_object())
                    .cloned(),
            })
            .unwrap_or_default();
        let manifest = Arc::new(manifest);
        lock(&self.manifests).insert(path.to_owned(), Arc::clone(&manifest));
        manifest
    }

    /// Whether `node_modules/<name>` lies in `directory` or an ancestor: memoized per
    /// (directory, name), an ancestor's answer shared by every directory under it.
    fn installed_above(&self, directory: &Path, name: &str) -> bool {
        if let Some(&known) = lock(&self.installed)
            .get(directory)
            .and_then(|names| names.get(name))
        {
            return known;
        }
        let found = directory.join("node_modules").join(name).exists()
            || directory
                .parent()
                .is_some_and(|parent| self.installed_above(parent, name));
        lock(&self.installed)
            .entry(directory.to_owned())
            .or_default()
            .insert(name.to_owned(), found);
        found
    }

    /// Where `specifier`, written in a file of `directory` under `config`, is looked for by
    /// every host that applies TypeScript's `paths` (tsc, esbuild, `vite-tsconfig-paths`, and
    /// Vite 8 itself, whose rolldown reads the tsconfig with `oxc_resolver`'s rules), when the
    /// hosts agree and a host that does not apply them finds no other module to load:
    ///
    /// - one pattern of `config` maps it (an exact key, or a single `*` pattern that no other
    ///   matches), to one target (no fallbacks);
    /// - every other config at or above the directory, or one of those references, that may
    ///   map it ([`NodeResolver::config_maps`]: `oxc_resolver` tries a referenced project's
    ///   `paths` first, and a plugin's choice of config is its own) maps it to the same target;
    /// - no package of that name is installed in a `node_modules` at or above the directory,
    ///   it is no Node builtin, and it is not the package's own name (a self-reference): a
    ///   host without the mapping finds nothing to load rather than that;
    /// - the target lies outside `node_modules`.
    fn paths_targets(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        config: &TsConfig,
        directory: &Path,
        specifier: &str,
    ) -> Option<Box<[String]>> {
        let target = paths_target(config, specifier)?;
        let above = self.configs_above(oxc, directory);
        if above.unknown
            || above.configs.iter().any(|other| {
                other.path() != config.path()
                    && self.config_maps(other, specifier)
                    && paths_target(other, specifier).as_deref() != Some(target.as_str())
            })
        {
            return None;
        }
        let name = package_name(specifier)?;
        if nodejs_built_in_modules::is_nodejs_builtin_module(name)
            || self.installed_above(directory, name)
            || self
                .scope(directory)
                .is_some_and(|scope| self.manifest(&scope).name.as_deref() == Some(name))
        {
            return None;
        }
        (!in_node_modules(&target)).then(|| vec![target].into_boxed_slice())
    }

    /// The configs whose path mapping may apply to the files of `directory`
    /// ([`NodeResolver::path_mapped`]): its own `tsconfig.json` and `jsconfig.json` with what
    /// they reference, then its parent's list. Listed once per directory, walked up
    /// iteratively to the nearest one known; a directory with no config of its own shares its
    /// parent's list, so a tree of n directories costs two probes each.
    fn configs_above(&self, oxc: &ResolverGeneric<WorkspaceFs>, directory: &Path) -> Arc<Above> {
        /// How many configs are read before the answer is "may".
        const MAX_CONFIGS: usize = 256;
        let mut unknown: Vec<&Path> = Vec::new();
        let mut above: Arc<Above> = Arc::default();
        for ancestor in directory.ancestors() {
            if let Some(known) = lock(&self.above).get(ancestor) {
                above = Arc::clone(known);
                break;
            }
            unknown.push(ancestor);
        }
        for ancestor in unknown.into_iter().rev() {
            let mut queue: Vec<PathBuf> = ["tsconfig.json", "jsconfig.json"]
                .iter()
                .map(|name| ancestor.join(name))
                .filter(|config| config.is_file())
                .collect();
            if !queue.is_empty() {
                let mut own = Above {
                    configs: above.configs.clone(),
                    unknown: above.unknown,
                };
                let mut seen: FxHashSet<PathBuf> = own
                    .configs
                    .iter()
                    .map(|config| config.path().to_owned())
                    .collect();
                while let Some(path) = queue.pop() {
                    if own.unknown {
                        break;
                    }
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    if seen.len() > MAX_CONFIGS {
                        own.unknown = true;
                        break;
                    }
                    match oxc.resolve_tsconfig(&path) {
                        Ok(config) => {
                            for reference in &config.references {
                                // As written: relative to the config that names it.
                                let target = path.parent().map_or_else(
                                    || reference.path.clone(),
                                    |at| at.join(&reference.path),
                                );
                                queue.push(if target.is_dir() {
                                    target.join("tsconfig.json")
                                } else {
                                    target
                                });
                            }
                            own.configs.push(config);
                        }
                        Err(_) => own.unknown = true,
                    }
                }
                above = Arc::new(own);
            }
            lock(&self.above).insert(ancestor.to_owned(), Arc::clone(&above));
        }
        above
    }

    /// The Solid specifiers that, written in a file of `directory`, this resolver finds
    /// somewhere else than that package's installed copy ([`installed_as`], under a manifest
    /// of that name): a workspace package's sources, a linked directory's real path, another
    /// package installed under the name, a `browser` field's replacement. A specifier that
    /// resolves to nothing is not one. Node's lookup from a directory with no `node_modules`
    /// and no `package.json` of its own is its parent's, so only the others are resolved:
    /// walked up iteratively to the nearest directory known, two probes per directory.
    fn solid_elsewhere(&self, oxc: &ResolverGeneric<WorkspaceFs>, directory: &Path) -> Redirected {
        let mut unknown: Vec<&Path> = Vec::new();
        let mut elsewhere = Redirected::NONE;
        for ancestor in directory.ancestors() {
            if let Some(&known) = lock(&self.solid_installs).get(ancestor) {
                elsewhere = known;
                break;
            }
            unknown.push(ancestor);
        }
        for ancestor in unknown.into_iter().rev() {
            if ancestor.join("node_modules").is_dir() || ancestor.join("package.json").is_file() {
                elsewhere = Redirected::NONE;
                for package in SolidPackage::ALL {
                    let specifier = package.specifier();
                    let found = self.resolve_on_disk(oxc, ancestor, specifier, None);
                    let moved = match &found.outcome {
                        Outcome::Found(path) => {
                            !(installed_as(path, specifier)
                                && found.package.as_deref() == Some(specifier))
                        }
                        // Not installed, or nothing a module loader reads: the premise stands.
                        Outcome::External => false,
                        Outcome::Unresolved => true,
                    };
                    if moved {
                        elsewhere = elsewhere.with(package);
                    }
                }
            }
            lock(&self.solid_installs).insert(ancestor.to_owned(), elsewhere);
        }
        elsewhere
    }

    /// The first file on disk `RelativeResolver` would accept for a relative or absolute
    /// `specifier`, in its order.
    fn relative_on_disk(&self, importer: &str, specifier: &str) -> Option<String> {
        if !is_path_specifier(specifier) {
            return None;
        }
        let base = if specifier.starts_with('/') {
            normalize_path(specifier)
        } else {
            let directory = importer
                .rsplit_once('/')
                .map_or("", |(directory, _)| directory);
            normalize_path(&format!("{directory}/{specifier}"))
        };
        let base = base.trim_end_matches('/');
        let mut candidates = vec![base.to_owned()];
        for (js, ts) in [
            (".js", [".ts", ".tsx"].as_slice()),
            (".jsx", &[".tsx"]),
            (".mjs", &[".mts"]),
            (".cjs", &[".cts"]),
        ] {
            if let Some(stem) = base.strip_suffix(js) {
                candidates.extend(ts.iter().map(|ts| format!("{stem}{ts}")));
            }
        }
        let extensions = &self.relative.extensions;
        candidates.extend(
            extensions
                .iter()
                .map(|extension| format!("{base}{extension}")),
        );
        candidates.extend(
            extensions
                .iter()
                .map(|extension| format!("{base}/index{extension}")),
        );
        candidates
            .into_iter()
            .find(|candidate| is_module_file(candidate) && Path::new(candidate).is_file())
    }

    /// The `tsconfig.json` (or `jsconfig.json`) that applies to `importer`, its chain watched.
    fn config_for(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        importer: &str,
        files: &Lookup<'_>,
    ) -> Option<Arc<TsConfig>> {
        let config = self.config_of_file(oxc, importer)?;
        for path in self.chain(config.path()).iter() {
            files.exists(path);
        }
        Some(config)
    }

    /// [`NodeResolver::config_of`], memoized per importer (a file's imports all ask it).
    fn config_of_file(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        importer: &str,
    ) -> Option<Arc<TsConfig>> {
        if let Some(found) = lock(&self.configs).get(importer) {
            return found.clone();
        }
        let found = self.config_of(oxc, Path::new(importer));
        lock(&self.configs).insert(importer.to_owned(), found.clone());
        found
    }

    /// The `tsconfig.json` (or `jsconfig.json`) that applies to `importer`. A JavaScript file's
    /// is the one that includes it with TypeScript's `allowJs` default (`allowJs ?? checkJs`,
    /// [`crate::js_config`]); `oxc_resolver` finds every other file's.
    fn config_of(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        importer: &Path,
    ) -> Option<Arc<TsConfig>> {
        let js = js_config::is_js_file(importer);
        let found = if js {
            js_config::owner(oxc, importer, |directory| self.has_tsconfig(directory))
        } else {
            oxc.find_tsconfig(importer)
        };
        match found {
            Ok(Some(config)) => Some(config),
            Ok(None) => importer
                .parent()
                .and_then(|directory| self.jsconfig(directory))
                .and_then(|path| oxc.resolve_tsconfig(path).ok())
                .filter(|config| !js || js_config::includes(config, importer)),
            Err(_) => None,
        }
    }

    /// The memo key, and whether `specifier` in `importer` goes to `oxc_resolver` at all
    /// (`None`: answered without it).
    fn memo_key(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        importer: &str,
        specifier: &str,
        config: Option<&TsConfig>,
    ) -> Option<MemoKey> {
        let directory = Path::new(importer).parent()?;
        let _ = oxc;
        Some((
            directory.to_string_lossy().into_owned(),
            config
                .map(|config| config.path().to_string_lossy().into_owned())
                .unwrap_or_default(),
            specifier.to_owned(),
        ))
    }

    /// `oxc_resolver`'s answer for `specifier` written in `importer` (a file of `directory`,
    /// under `config`), resolved once per memo key: same directory, same config, same
    /// specifier, the same answer and the same probes.
    fn memo(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        importer: &str,
        directory: &Path,
        specifier: &str,
        config: Option<&TsConfig>,
    ) -> Option<Arc<Memo>> {
        let key = self.memo_key(oxc, importer, specifier, config)?;
        let memo = lock(&self.memo).get(&key).cloned();
        Some(memo.unwrap_or_else(|| {
            let memo = Arc::new(self.resolve_on_disk(oxc, directory, specifier, config));
            lock(&self.memo).insert(key, Arc::clone(&memo));
            memo
        }))
    }

    /// Whether `specifier`, written in `importer`, is deferred ([`ResolveOptions::lazy`]).
    fn deferred(&self, importer: &str, specifier: &str) -> bool {
        self.options.lazy
            && !in_node_modules(importer)
            && !is_path_specifier(specifier)
            && !answered_without_oxc(specifier)
    }

    fn has_tsconfig(&self, directory: &Path) -> bool {
        if let Some(&found) = lock(&self.tsconfigs).get(directory) {
            return found;
        }
        let found = directory.join("tsconfig.json").is_file();
        lock(&self.tsconfigs).insert(directory.to_owned(), found);
        found
    }

    fn jsconfig(&self, directory: &Path) -> Option<PathBuf> {
        if let Some(found) = lock(&self.jsconfigs).get(directory) {
            return found.clone();
        }
        let found = {
            let candidate = directory.join("jsconfig.json");
            if candidate.is_file() {
                Some(candidate)
            } else if directory.join("tsconfig.json").is_file() {
                // A tsconfig.json that does not include the file still hides any jsconfig.json
                // above it, as TypeScript's lookup stops at the first config.
                None
            } else {
                directory.parent().and_then(|parent| self.jsconfig(parent))
            }
        };
        lock(&self.jsconfigs).insert(directory.to_owned(), found.clone());
        found
    }

    /// `config` and the configs it extends by a relative or absolute path, recursively.
    fn chain(&self, config: &Path) -> Arc<[String]> {
        if let Some(chain) = lock(&self.chains).get(config) {
            return Arc::clone(chain);
        }
        let mut chain = Vec::new();
        let mut seen = FxHashSet::default();
        extends_chain(config, &mut chain, &mut seen);
        let chain: Arc<[String]> = chain.into();
        lock(&self.chains).insert(config.to_owned(), Arc::clone(&chain));
        chain
    }

    /// Whether `directory` or an ancestor holds a `tsconfig.json` or `jsconfig.json` whose
    /// `extends` chain is deeper than [`crate::programs::MAX_DEPTH`]: memoized per directory,
    /// walked up iteratively to the nearest one known.
    fn too_deep(&self, directory: &Path) -> bool {
        let mut unknown: Vec<&Path> = Vec::new();
        let mut deep = false;
        for ancestor in directory.ancestors() {
            if let Some(&known) = lock(&self.deep).get(ancestor) {
                deep = known;
                break;
            }
            unknown.push(ancestor);
        }
        for ancestor in unknown.into_iter().rev() {
            deep = deep
                || ["tsconfig.json", "jsconfig.json"].iter().any(|name| {
                    self.chain(&ancestor.join(name)).len() > crate::programs::MAX_DEPTH
                });
            lock(&self.deep).insert(ancestor.to_owned(), deep);
        }
        deep
    }

    /// Whether a file of `config`'s `extends` chain names `noCheck` ([`chain_names_no_check`]),
    /// memoized.
    fn names_no_check(&self, config: &Path, chain: &[String]) -> bool {
        if let Some(&known) = lock(&self.no_checks).get(config) {
            return known;
        }
        let known = chain_names_no_check(chain);
        lock(&self.no_checks).insert(config.to_owned(), known);
        known
    }

    /// One resolution by `oxc_resolver`: what it found and every path outside `node_modules`
    /// the answer depends on.
    fn resolve_on_disk(
        &self,
        oxc: &ResolverGeneric<WorkspaceFs>,
        directory: &Path,
        specifier: &str,
        config: Option<&TsConfig>,
    ) -> Memo {
        let mut context = ResolveContext::default();
        let result = oxc.resolve_with_context(directory, specifier, config, &mut context);
        let mut probes = Vec::new();
        let mut probed_project = false;
        {
            let mut seen = lock(&self.seen);
            for (paths, exists) in [
                (&context.file_dependencies, true),
                (&context.missing_dependencies, false),
            ] {
                for path in paths {
                    let path = normalize_path(&path.to_string_lossy());
                    if in_node_modules(&path) {
                        continue;
                    }
                    probed_project |= !exists;
                    seen.insert(path.clone(), exists);
                    probes.push(path);
                }
            }
        }
        let mut package = None;
        let outcome = match result {
            Ok(resolution) => {
                if let Some(manifest) = resolution.package_json() {
                    for path in [manifest.path(), manifest.realpath()] {
                        let path = normalize_path(&path.to_string_lossy());
                        if !in_node_modules(&path) {
                            probes.push(path);
                        }
                    }
                }
                package = resolution
                    .package_json()
                    .and_then(|manifest| manifest.name().map(str::to_owned));
                Outcome::Found(normalize_path(&resolution.path().to_string_lossy()))
            }
            Err(ResolveError::Builtin { .. } | ResolveError::Ignored(_)) => Outcome::External,
            // Meant to be a project file: an `#import`, or a `paths` alias whose file does not
            // exist (yet). A package that is not installed stays external.
            Err(_)
                if probed_project
                    && (specifier.starts_with('#')
                        || config.is_some_and(|config| matches_paths(config, specifier))) =>
            {
                Outcome::Unresolved
            }
            // A relative or absolute path that names no file on disk: nothing a host loads
            // (no module, and no asset or stylesheet either), not a package's. A file there may
            // appear (its probes are watched).
            Err(_) if is_path_specifier(specifier) => Outcome::Unresolved,
            Err(_) => Outcome::External,
        };
        probes.sort_unstable();
        probes.dedup();
        Memo {
            probes,
            outcome,
            package,
        }
    }

    fn clear(&self) {
        if let Some(oxc) = &self.oxc {
            oxc.clear_cache();
        }
        lock(&self.seen).clear();
        lock(&self.memo).clear();
        lock(&self.chains).clear();
        lock(&self.chain_packages).clear();
        lock(&self.heard).clear();
        lock(&self.deep).clear();
        lock(&self.no_checks).clear();
        lock(&self.jsconfigs).clear();
        lock(&self.tsconfigs).clear();
        lock(&self.configs).clear();
        *lock(&self.runtime) = crate::runtime::Linker::default();
        lock(&self.above).clear();
        lock(&self.mapped).clear();
        lock(&self.solid).clear();
        lock(&self.solid_installs).clear();
        lock(&self.aliases).clear();
        lock(&self.scopes).clear();
        lock(&self.manifests).clear();
        lock(&self.installed).clear();
        // A JSON file edited, created or removed: the host's walk may no longer list them all.
        lock(&self.workspace).walked = None;
        self.drop_programs();
    }

    /// [`Resolver::resolve`], or with `defer: false` [`Resolver::resolve_now`].
    fn resolve_with(
        &self,
        importer: &str,
        specifier: &str,
        files: &Lookup<'_>,
        defer: bool,
    ) -> Resolution {
        let Some(oxc) = &self.oxc else {
            // Relative imports only; a miss still names the file on disk the host can load
            // (a language server's import closure), as `RelativeResolver` would find it.
            let found = self.relative.resolve(importer, specifier, files);
            if found == Resolution::Unresolved
                && let Some(path) = self.relative_on_disk(importer, specifier)
            {
                return Resolution::File(path);
            }
            return found;
        };
        let from_package = in_node_modules(importer);
        if !from_package && is_path_specifier(specifier) {
            // Against the project's files first (an editor's unsaved ones included); only a
            // miss asks the disk, for a file the host has not loaded.
            let found = self.relative.resolve(importer, specifier, files);
            if found != Resolution::Unresolved {
                return found;
            }
        }
        if answered_without_oxc(specifier) {
            return Resolution::External;
        }
        if defer && self.deferred(importer, specifier) {
            return Resolution::Deferred;
        }
        let importer_path = Path::new(importer);
        let Some(directory) = importer_path.parent() else {
            return Resolution::External;
        };
        let config = if from_package {
            None
        } else {
            self.config_for(oxc, importer, files)
        };
        if !from_package
            && specifier.starts_with('#')
            && let Some(scope) = self.scope(directory)
        {
            // What its `imports` say ([`Resolver::alias_targets`]), whatever `oxc_resolver`
            // read from its cache.
            files.exists(&normalize_path(&scope.to_string_lossy()));
        }
        let Some(memo) = self.memo(oxc, importer, directory, specifier, config.as_deref()) else {
            return Resolution::External;
        };
        for path in &memo.probes {
            files.exists(path);
        }
        match &memo.outcome {
            Outcome::Found(path) => {
                if files.exists(path) {
                    Resolution::File(path.clone())
                } else if !is_module_file(path) || (in_node_modules(path) && !self.options.packages)
                {
                    // CSS, JSON, assets; or a package's file when packages are off.
                    Resolution::External
                } else {
                    Resolution::File(path.clone())
                }
            }
            Outcome::External => Resolution::External,
            Outcome::Unresolved => Resolution::Unresolved,
        }
    }
}

impl Resolver for NodeResolver {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self.resolve_with(importer, specifier, files, true)
    }

    fn resolve_now(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self.resolve_with(importer, specifier, files, false)
    }

    /// The disk's answer: a file the project does not hold (a `.mjs`, a gitignored emit beside
    /// its source, a `package.json`) may be what another host loads. Asked only for an import
    /// that reads an exported constant (`solid_project::query::ConstantQuery`).
    /// A directory is no candidate (`./flags` beside a `flags/` directory names
    /// `flags/index.*`, which is a candidate of its own).
    fn exists_beyond_project(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    /// Read from the `package.json`'s scripts as a shell splits them
    /// ([`crate::scripts::vite`]: unsure is never narrower).
    fn vite_runs(&self, directory: &str) -> solid_project::ViteRuns {
        let Some(text) = self.read_beyond_project(&format!("{directory}/package.json")) else {
            return solid_project::ViteRuns::Unknown;
        };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else {
            return solid_project::ViteRuns::Unknown;
        };
        let Some(scripts) = manifest
            .get("scripts")
            .and_then(serde_json::Value::as_object)
        else {
            return solid_project::ViteRuns::Unknown;
        };
        let mut runs = false;
        let mut ssr = false;
        for script in scripts.values() {
            let Some(script) = script.as_str() else {
                return solid_project::ViteRuns::Unknown;
            };
            let read = crate::scripts::vite(script);
            if read.unsure {
                return solid_project::ViteRuns::Unknown;
            }
            runs |= read.runs;
            ssr |= read.ssr;
        }
        if runs {
            solid_project::ViteRuns::Here { ssr }
        } else {
            solid_project::ViteRuns::Unknown
        }
    }

    /// Read from disk, up to 1 MiB (a config or an HTML page; anything larger is not read).
    fn read_beyond_project(&self, path: &str) -> Option<String> {
        const LIMIT: u64 = 1 << 20;
        let metadata = std::fs::metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() > LIMIT {
            return None;
        }
        std::fs::read_to_string(path).ok()
    }

    /// Proven for a project file's `#` specifier its package's `imports` map
    /// ([`package_imports`]), and for another one a `paths` pattern of the config that applies
    /// to the importer ([`NodeResolver::paths_targets`]). Memoized by (directory, config,
    /// specifier), as resolutions are.
    fn alias_targets(&self, importer: &str, specifier: &str) -> Option<Vec<String>> {
        let oxc = self.oxc.as_ref()?;
        if in_node_modules(importer)
            || is_path_specifier(specifier)
            || answered_without_oxc(specifier)
        {
            return None;
        }
        let directory = Path::new(importer).parent()?;
        let config = self.config_of_file(oxc, importer);
        let key = self.memo_key(oxc, importer, specifier, config.as_deref())?;
        if let Some(known) = lock(&self.aliases).get(&key) {
            return known.as_deref().map(<[String]>::to_vec);
        }
        let found: Option<Arc<[String]>> = if self.too_deep(directory) {
            None
        } else if specifier.starts_with('#') {
            // A `paths` pattern may map it too, for TypeScript and a plugin only.
            if self.path_mapped(oxc, directory, specifier) {
                None
            } else {
                self.scope(directory).and_then(|scope| {
                    package_imports(&scope, self.manifest(&scope).imports.as_ref()?, specifier)
                })
            }
        } else {
            config.and_then(|config| self.paths_targets(oxc, &config, directory, specifier))
        }
        .map(Into::into);
        lock(&self.aliases).insert(key, found.clone());
        found.as_deref().map(<[String]>::to_vec)
    }

    /// Resolves the batch's specifiers that go to `oxc_resolver` on every core into the memo
    /// (a project load: about 1,600 distinct resolutions for codeimage's 1,222 files).
    fn prepare(&self, requests: &[(&str, &str)]) {
        let Some(oxc) = &self.oxc else {
            return;
        };
        let asking: Vec<(&str, &str)> = requests
            .iter()
            .copied()
            .filter(|&(importer, specifier)| {
                !((!in_node_modules(importer) && is_path_specifier(specifier))
                    || answered_without_oxc(specifier)
                    || self.deferred(importer, specifier))
            })
            .collect();
        // On every core: each importer's config (once per file) and the memo key.
        let classified = crate::parallel_map(&asking, |&(importer, specifier)| {
            let from_package = in_node_modules(importer);
            let config = if from_package {
                None
            } else {
                self.config_of_file(oxc, importer)
            };
            let key = self.memo_key(oxc, importer, specifier, config.as_deref())?;
            Some((key, config))
        });
        let mut pending: Vec<(MemoKey, Option<Arc<TsConfig>>)> = Vec::new();
        let mut queued: FxHashSet<MemoKey> = FxHashSet::default();
        {
            let memo = lock(&self.memo);
            for (key, config) in classified.into_iter().flatten() {
                if !memo.contains_key(&key) && queued.insert(key.clone()) {
                    pending.push((key, config));
                }
            }
        }
        crate::parallel_map(&pending, |(key, config)| {
            let memo = self.resolve_on_disk(oxc, Path::new(&key.0), &key.2, config.as_deref());
            lock(&self.memo).insert(key.clone(), Arc::new(memo));
        });
    }

    fn invalidate_all(&self) {
        self.clear();
    }

    /// Whether TypeScript checks the JavaScript file at `path` with no pragma, as the configs
    /// tell ([`JsPrograms`], [`crate::programs`]): checked when the config that includes it
    /// (the nearest, through its `extends`, with TypeScript's `allowJs` default) or any of the
    /// workspace's programs checks JavaScript and includes it (and no config of theirs sets
    /// `noCheck`); unchecked only when no JSON file of a completely searched workspace sets
    /// `checkJs`; else left to the import graph when those programs' files all lie in the
    /// workspace, unknown otherwise (and without a workspace, and under `node_modules`).
    fn js_programs(&self, path: &str) -> JsPrograms {
        if let Some(&answer) = lock(&self.coverage).get(path) {
            return answer;
        }
        let answer = self.js_programs_on_disk(path);
        if answer != JsPrograms::Pending {
            lock(&self.coverage).insert(path.to_owned(), answer);
        }
        answer
    }

    fn settle_programs(&self) {
        // The thread reading the programs holds `reading` until it stored its answer.
        drop(lock(&self.reading));
    }

    /// The workspace's checking programs, once read and when the import graph can decide
    /// ([`Programs::held`]); `0` before any JavaScript file asked.
    fn checking_programs(&self) -> usize {
        lock(&self.programs)
            .as_ref()
            .filter(|programs| programs.held)
            .map_or(0, |programs| programs.checking.len())
    }

    /// Whether a file event at `path` can change what the coverage was read from: a config's
    /// chain the nearest config was read through (`base.json`, existing or not), or, once the
    /// workspace's programs are read, an event that can change them
    /// ([`crate::programs::Programs::changed_by`]: not a write of a JSON file that says nothing,
    /// as a build's in a gitignored directory); before that, any file the search would read,
    /// marker or directory ([`crate::is_program_input`]).
    fn reads_config(&self, path: &str) -> bool {
        let path = normalize_path(path);
        if self.coverage_input(&path) {
            return true;
        }
        let programs = lock(&self.programs).clone();
        let universe = lock(&self.universe).clone();
        let changed = match (programs, universe) {
            (Some(programs), Some(universe)) => {
                programs.changed_by(&path, true) || universe.changed_by(&path, true)
            }
            (Some(programs), None) => programs.changed_by(&path, true),
            (None, Some(universe)) => universe.changed_by(&path, true),
            (None, None) => self.unread_programs_stale(&path),
        };
        if changed {
            lock(&self.heard).insert(path);
        }
        changed
    }

    /// The configs of the workspace whose chain may set `checkJs`, read with every JSON file of
    /// the search ([`crate::programs::discover`]'s `everything`): complete when the search was
    /// complete and certain.
    fn set_store(&self, store: Option<Arc<dyn solid_project::cache::Store>>) {
        *lock(&self.store) = store;
    }

    fn program_configs(&self) -> Option<Arc<solid_project::ProgramConfigs>> {
        let oxc = self.oxc.as_ref()?;
        let universe = self.universe(oxc)?;
        let inferred = *lock(&self.inferred);
        let normalized = |path: &Path| normalize_path(&path.to_string_lossy());
        let mut configs: Vec<String> = universe
            .checking_configs
            .iter()
            .map(|path| normalized(path))
            .collect();
        configs.sort_unstable();
        configs.dedup();
        let mut bases: Vec<String> = universe
            .base_configs
            .iter()
            .map(|path| normalized(path))
            .collect();
        bases.sort_unstable();
        let mut programs: Vec<String> = universe
            .program_configs
            .iter()
            .map(|path| normalized(path))
            .collect();
        programs.sort_unstable();
        programs.dedup();
        let complete = universe.everything && universe.complete && universe.certain;
        let run = universe.run_configs.as_ref().map(|run| {
            let mut run: Vec<String> = run.iter().map(|path| normalized(path)).collect();
            run.sort_unstable();
            run.dedup();
            run
        });
        Some(Arc::new(solid_project::ProgramConfigs {
            configs,
            bases,
            complete,
            programs,
            programs_complete: complete && !universe.reporting_option,
            run,
            caches: universe.caches().to_vec(),
            searched: universe.searched().to_vec(),
            listed: universe.everything && universe.listed,
            // The posture is part of what a membership answer was read from.
            digest: universe.digest ^ inferred_salt(inferred),
            inferred,
            one_shot: lock(&self.workspace).observed.is_none(),
        }))
    }

    /// The runtime link fact ([`crate::runtime`]), for a JavaScript file that runs as written
    /// ([`NodeResolver::runs_as_written`]) and a specifier no path mapping may redirect
    /// ([`NodeResolver::path_mapped`]); read from the installed packages, whatever the
    /// conditions and the platform this resolver resolves the graph with.
    fn runtime_export(&self, importer: &str, specifier: &str, name: &str) -> RuntimeExport {
        match self.runtime_importer(importer, specifier, true) {
            Ok((importer, modules)) => {
                lock(&self.runtime).export(importer, specifier, name, &modules)
            }
            Err(reason) => RuntimeExport::Unknown(reason),
        }
    }

    /// The copies half of the runtime link fact (`Resolver::installed_export`): every installed
    /// copy `specifier` can load exports `name`, under the same conditions as
    /// [`NodeResolver::runtime_export`] but for whatever compiles the importer.
    fn installed_export(&self, importer: &str, specifier: &str, name: &str) -> RuntimeExport {
        match self.runtime_importer(importer, specifier, false) {
            Ok((importer, modules)) => {
                lock(&self.runtime).export(importer, specifier, name, &modules)
            }
            Err(reason) => RuntimeExport::Unknown(reason),
        }
    }

    /// The module half of the runtime link fact ([`crate::runtime`]), under the same
    /// conditions as [`NodeResolver::runtime_export`].
    fn runtime_module(&self, importer: &str, specifier: &str) -> RuntimeModule {
        match self.runtime_importer(importer, specifier, true) {
            Ok((importer, modules)) => lock(&self.runtime).loads(importer, specifier, &modules),
            Err(reason) => RuntimeModule::Unknown(reason),
        }
    }

    /// Per Solid specifier written in `importer`: sent elsewhere when a path mapping may
    /// redirect it in a build that applies one ([`NodeResolver::path_mapped`]: a `paths`
    /// pattern or a `baseUrl` of any config at or above the file, whichever config this
    /// resolver reads for it), or when this resolver finds it somewhere else than that
    /// package's installed copy ([`NodeResolver::solid_elsewhere`]). One answer per directory,
    /// then a lookup per file; a new directory costs its own probes and its parent's answer.
    fn solid_redirects(&self, importer: &str) -> Redirected {
        let Some(oxc) = &self.oxc else {
            return Redirected::NONE;
        };
        let Some((directory, _)) = importer.rsplit_once('/').filter(|(directory, _)| {
            Path::new(directory).is_absolute() && !in_node_modules(importer)
        }) else {
            return Redirected::NONE;
        };
        if let Some(&known) = lock(&self.solid).get(directory) {
            return known;
        }
        let at = Path::new(directory);
        let mut redirected = self.solid_elsewhere(oxc, at);
        for package in SolidPackage::ALL {
            // A resolution asked (the cost tests count them, with the probes).
            solid_kernel::work::tick();
            if self.path_mapped(oxc, at, package.specifier()) {
                redirected = redirected.with(package);
            }
        }
        lock(&self.solid).insert(directory.to_owned(), redirected);
        redirected
    }

    fn program_root(&self, path: &str) -> bool {
        if let Some(&root) = lock(&self.roots).get(path) {
            return root;
        }
        let programs = lock(&self.programs).clone();
        let root = !in_node_modules(path)
            && programs
                .is_some_and(|programs| !programs.no_check && programs.includes(Path::new(path)));
        lock(&self.roots).insert(path.to_owned(), root);
        root
    }

    fn invalidate(&self, paths: &[&str]) {
        self.invalidate_changed(paths);
    }

    fn refresh_programs(&self) -> bool {
        let programs = lock(&self.programs).clone();
        let universe = lock(&self.universe).clone();
        let stale = programs.is_some_and(|programs| !programs.fresh(self.refresh_window))
            || universe.is_some_and(|universe| !universe.fresh(self.refresh_window));
        if stale {
            self.drop_programs();
        }
        stale
    }
}

/// The roots [`NodeResolver::set_workspace`] gave, and what a live host observes.
#[derive(Clone, Default)]
struct Workspace {
    roots: Vec<PathBuf>,
    observed: crate::programs::Observed,
    /// The host's walk of its root ([`NodeResolver::with_walked_workspace`]), until a file
    /// created or removed may have changed what it found.
    walked: Option<Arc<crate::WalkedJson>>,
    /// The host attests the roots' repositories stand alone
    /// ([`NodeResolver::set_standalone_workspace`]).
    standalone: bool,
}

/// (importer's directory, its config's path, specifier).
type MemoKey = (String, String, String);

/// What one resolution by `oxc_resolver` found.
struct Memo {
    /// The paths outside `node_modules` it depended on, reported to every import it answers.
    probes: Vec<String>,
    outcome: Outcome,
    /// The `name` of the `package.json` a found file lies under.
    package: Option<String>,
}

/// Whether `path` (normalized, real) is a file of the package `name` as installed: under a
/// `node_modules/<name>/` directory, with no `node_modules` below it (a dependency nested in
/// the package is another package).
fn installed_as(path: &str, name: &str) -> bool {
    path.rsplit_once("/node_modules/").is_some_and(|(_, rest)| {
        rest.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with('/'))
    })
}

enum Outcome {
    /// A file (normalized real path); whether it is a project file is the graph's to say.
    Found(String),
    External,
    Unresolved,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The one target `config`'s `paths` map `specifier` to (normalized, `*` substituted): an
/// exact key, or else the one single-`*` pattern that matches (TypeScript would take the
/// longest prefix of several; a plugin may not), with one target. `None` otherwise.
fn paths_target(config: &TsConfig, specifier: &str) -> Option<String> {
    let paths = config.compiler_options.paths.as_ref()?;
    let (targets, matched) = match paths.get(specifier) {
        Some(targets) if !specifier.contains('*') => (targets, None),
        _ => {
            let mut found = None;
            for (pattern, targets) in paths.iter() {
                let Some((prefix, suffix)) = pattern.split_once('*') else {
                    continue;
                };
                if suffix.contains('*') {
                    // TypeScript ignores it; another host may not.
                    if specifier.starts_with(prefix) {
                        return None;
                    }
                    continue;
                }
                if specifier.len() >= prefix.len() + suffix.len()
                    && specifier.starts_with(prefix)
                    && specifier.ends_with(suffix)
                {
                    if found.is_some() {
                        return None;
                    }
                    let matched = &specifier[prefix.len()..specifier.len() - suffix.len()];
                    found = Some((targets, Some(matched)));
                }
            }
            found?
        }
    };
    let [target] = targets.as_slice() else {
        return None;
    };
    let target = target.to_str()?;
    let target = match matched {
        Some(matched) => target.replacen('*', matched, 1),
        None => target.to_owned(),
    };
    if target.contains('*') || target.ends_with('/') || !Path::new(&target).is_absolute() {
        return None;
    }
    Some(normalize_path(&target))
}

/// The package a bare specifier names (`a` of `a/b`, `@s/a` of `@s/a/b`).
fn package_name(specifier: &str) -> Option<&str> {
    let end = if specifier.starts_with('@') {
        let slash = specifier.find('/')?;
        specifier[slash + 1..]
            .find('/')
            .map_or(specifier.len(), |at| slash + 1 + at)
    } else {
        specifier.find('/').unwrap_or(specifier.len())
    };
    let name = &specifier[..end];
    (!name.is_empty()).then_some(name)
}

/// The paths (normalized, sorted, without repeats) the `imports` field of the `package.json`
/// at `scope` may map `specifier` to, under any condition set some host may use (Node,
/// Vite, esbuild, tsc: `import`, `require`, `browser`, `node`, `development`, `production`,
/// `default` and custom ones alike): every target under every condition key but `types`
/// (no value of its own). `None` when the field does not map it to project files alone: no
/// `imports`, no key matching it, two patterns matching it (a host's order may differ), a
/// fallback array, a target that is a package or leaves the package, or an invalid one.
fn package_imports(
    scope: &Path,
    imports: &serde_json::Map<String, serde_json::Value>,
    specifier: &str,
) -> Option<Box<[String]>> {
    if specifier == "#" || specifier.starts_with("#/") {
        return None;
    }
    let (value, matched) = match imports.get(specifier) {
        Some(value) if !specifier.contains('*') => (value, None),
        _ => {
            let mut found = None;
            for (key, value) in imports {
                let Some((prefix, suffix)) = key.split_once('*') else {
                    continue;
                };
                if suffix.contains('*') {
                    continue;
                }
                if specifier.len() >= key.len() - 1
                    && specifier.starts_with(prefix)
                    && specifier.ends_with(suffix)
                    && specifier != prefix
                {
                    if found.is_some() {
                        return None;
                    }
                    let matched = &specifier[prefix.len()..specifier.len() - suffix.len()];
                    found = Some((value, Some(matched)));
                }
            }
            found?
        }
    };
    let mut leaves: Vec<&str> = Vec::new();
    if !import_leaves(value, &mut leaves) || leaves.is_empty() {
        return None;
    }
    let root = scope.parent()?.to_str()?;
    let root = normalize_path(root);
    let mut targets: Vec<String> = Vec::with_capacity(leaves.len());
    for leaf in leaves {
        let relative = leaf.strip_prefix("./")?;
        let relative = match matched {
            Some(matched) => relative.replace('*', matched),
            None => relative.to_owned(),
        };
        // Node rejects these segments in a target (`ERR_INVALID_PACKAGE_TARGET`).
        if relative.is_empty()
            || relative.ends_with('/')
            || relative.split(['/', '\\']).any(|segment| {
                segment.is_empty()
                    || segment == "."
                    || segment == ".."
                    || segment.eq_ignore_ascii_case("node_modules")
            })
        {
            return None;
        }
        targets.push(normalize_path(&format!("{root}/{relative}")));
    }
    targets.sort_unstable();
    targets.dedup();
    Some(targets.into_boxed_slice())
}

/// Every string target under `value` some condition set may select into `leaves` (`types`
/// keys left out; a `null` selects nothing, so it fails to resolve there); `false` for what
/// a host may resolve otherwise (a fallback array of more than one, a key that is no
/// condition, a value of another kind).
fn import_leaves<'v>(value: &'v serde_json::Value, leaves: &mut Vec<&'v str>) -> bool {
    match value {
        serde_json::Value::String(target) => {
            leaves.push(target);
            true
        }
        serde_json::Value::Null => true,
        serde_json::Value::Array(items) => match items.as_slice() {
            [one] => import_leaves(one, leaves),
            _ => false,
        },
        serde_json::Value::Object(conditions) => conditions.iter().all(|(key, value)| {
            if key.starts_with('.') {
                return false;
            }
            if key == "types" || key.starts_with("types@") {
                return true;
            }
            import_leaves(value, leaves)
        }),
        _ => false,
    }
}

/// Whether a `compilerOptions.paths` pattern of `config` matches `specifier`.
fn matches_paths(config: &TsConfig, specifier: &str) -> bool {
    config.compiler_options.paths.as_ref().is_some_and(|paths| {
        paths.keys().any(|pattern| match pattern.split_once('*') {
            Some((prefix, suffix)) => {
                specifier.len() >= prefix.len() + suffix.len()
                    && specifier.starts_with(prefix)
                    && specifier.ends_with(suffix)
            }
            None => pattern == specifier,
        })
    })
}

/// Builtins by prefix, URLs and virtual ids: external without asking.
fn answered_without_oxc(specifier: &str) -> bool {
    specifier.is_empty()
        || specifier.starts_with('\0')
        || specifier.starts_with("node:")
        || specifier.starts_with("data:")
        || specifier.starts_with("virtual:")
        || specifier.contains("://")
}

/// `./a`, `../a`, `.`, `..`, `/a`: what [`RelativeResolver`] answers.
fn is_path_specifier(specifier: &str) -> bool {
    specifier.starts_with("./")
        || specifier.starts_with("../")
        || specifier == "."
        || specifier == ".."
        || specifier.starts_with('/')
}

/// A file the project host can hold (summarize, or keep as opaque): JS, TS, TSRX and their
/// declaration files.
fn is_module_file(path: &str) -> bool {
    [
        ".tsx", ".tsrx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs",
    ]
    .iter()
    .any(|extension| path.ends_with(extension))
}

/// A file whose edit changes resolutions: `package.json`, `tsconfig*.json`, `jsconfig*.json`.
fn is_config(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name == "package.json"
        || ((name.starts_with("tsconfig") || name.starts_with("jsconfig"))
            && name.ends_with(".json"))
}

/// The directories (real paths, with a trailing `/`) of the packages the configs of `chain`
/// extend: every file under one is an input of the coverage read through them (a workspace
/// package linked into `node_modules`, whose base an edit changes). Read for a coverage answer
/// alone, not for resolution.
fn chain_packages(chain: &[String]) -> Vec<String> {
    let mut packages = Vec::new();
    for config in chain {
        let Ok(mut text) = std::fs::read_to_string(config) else {
            continue;
        };
        if json_strip_comments::strip(&mut text).is_err() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let extends: Vec<&str> = match value.get("extends") {
            Some(serde_json::Value::String(one)) => vec![one.as_str()],
            Some(serde_json::Value::Array(many)) => {
                many.iter().filter_map(serde_json::Value::as_str).collect()
            }
            _ => Vec::new(),
        };
        let directory = Path::new(config).parent().unwrap_or(Path::new("/"));
        for specifier in extends {
            if !(specifier.starts_with('.') || specifier.starts_with('/')) {
                packages.extend(
                    crate::programs::package_directories(directory, specifier)
                        .iter()
                        .map(|package| format!("{}/", normalize_path(&package.to_string_lossy()))),
                );
            }
        }
    }
    packages
}

/// `config` and the files it extends by relative paths, transitively (normalized, into `chain`),
/// walked iteratively: a chain of any depth costs no stack.
fn extends_chain(config: &Path, chain: &mut Vec<String>, seen: &mut FxHashSet<PathBuf>) {
    let mut stack = vec![config.to_owned()];
    while let Some(config) = stack.pop() {
        if !seen.insert(config.clone()) {
            continue;
        }
        chain.push(normalize_path(&config.to_string_lossy()));
        let Ok(mut text) = std::fs::read_to_string(&config) else {
            continue;
        };
        if json_strip_comments::strip(&mut text).is_err() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let extends: Vec<&str> = match value.get("extends") {
            Some(serde_json::Value::String(one)) => vec![one.as_str()],
            Some(serde_json::Value::Array(many)) => {
                many.iter().filter_map(serde_json::Value::as_str).collect()
            }
            _ => Vec::new(),
        };
        let directory = config.parent().unwrap_or(Path::new("/"));
        // Pushed in reverse, so the first `extends` is walked first.
        for specifier in extends.into_iter().rev() {
            if !(specifier.starts_with('.') || specifier.starts_with('/')) {
                // A package's config: under `node_modules`, not watched (the coverage reads its
                // directory: [`NodeResolver::chain_packages`]).
                continue;
            }
            let mut path = directory.join(specifier);
            if !path.is_file() && path.extension().is_none_or(|extension| extension != "json") {
                path = directory.join(format!("{specifier}.json"));
            }
            stack.push(path);
        }
    }
}

/// Whether a file of a config's `extends` chain (normalized paths) names `noCheck`, whatever
/// its case: a program under it may check nothing.
fn chain_names_no_check(chain: &[String]) -> bool {
    chain.iter().any(|path| {
        std::fs::read_to_string(path)
            .is_ok_and(|text| text.to_ascii_lowercase().contains("nocheck"))
    })
}

/// The operating system's file system, with workspace manifests read through
/// [`rewrite_manifest`].
pub(crate) struct WorkspaceFs {
    os: FileSystemOs,
    sources: bool,
}

impl WorkspaceFs {
    fn manifest(&self, path: &Path, bytes: &[u8]) -> Option<Vec<u8>> {
        if !self.sources || path.file_name().is_none_or(|name| name != "package.json") {
            return None;
        }
        let real = self.os.canonicalize(path).ok()?;
        if in_node_modules(&real.to_string_lossy()) {
            return None;
        }
        rewrite_manifest(&real, bytes).map(String::into_bytes)
    }
}

impl FileSystem for WorkspaceFs {
    fn new() -> Self {
        Self {
            os: FileSystemOs::new(),
            sources: true,
        }
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        // A probe of the file system: what the resolver's cost tests count.
        solid_kernel::work::tick();
        let bytes = self.os.read(path)?;
        Ok(self.manifest(path, &bytes).unwrap_or(bytes))
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        solid_kernel::work::tick();
        let text = self.os.read_to_string(path)?;
        Ok(self
            .manifest(path, text.as_bytes())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or(text))
    }

    fn metadata(&self, path: &Path) -> io::Result<FileMetadata> {
        solid_kernel::work::tick();
        self.os.metadata(path)
    }

    fn symlink_metadata(&self, path: &Path) -> io::Result<FileMetadata> {
        solid_kernel::work::tick();
        self.os.symlink_metadata(path)
    }

    fn read_link(&self, path: &Path) -> Result<PathBuf, ResolveError> {
        solid_kernel::work::tick();
        self.os.read_link(path)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        solid_kernel::work::tick();
        self.os.canonicalize(path)
    }
}

/// What [`InferredProject`] adds to a membership digest (`0` when absent: a batch host's digest
/// is the search's own).
fn inferred_salt(inferred: InferredProject) -> u128 {
    match inferred {
        InferredProject::Absent => 0,
        InferredProject::Unattested => 0x9e37_79b9_7f4a_7c15,
        InferredProject::CheckJs(true) => 0xc2b2_ae3d_27d4_eb4f,
        InferredProject::CheckJs(false) => 0x1656_67b1_9e37_79f9,
    }
}

#[cfg(test)]
mod tests {
    use super::{in_node_modules, normalize_path, plain_path};

    /// A path [`plain_path`] lets through is one [`normalize_path`] leaves as it is (the idle
    /// name test reads it unnormalized); hidden directories stay plain.
    #[test]
    fn plain_paths_are_normalized() {
        for path in [
            "/p/src/a.ts",
            "/p/.cache/x/a.ts",
            "/p/.git",
            "/p/a..b/c.ts",
            "/p/x./y.ts",
            "/p/...",
            "/p/.../a.ts",
            "/p/node_modules/.pnpm/a/tsconfig.json",
        ] {
            assert!(plain_path(path), "{path}");
            assert_eq!(normalize_path(path), path, "{path}");
        }
        for path in [
            "/p/./a.ts",
            "/p/../a.ts",
            "/p/src/..",
            "/p/src/.",
            "./a.ts",
            "../a.ts",
            ".",
            "..",
            "/p/src/",
            "C:\\p\\a.ts",
            "/p/node_modules/../tsconfig.json",
        ] {
            assert!(!plain_path(path), "{path}");
        }
    }

    #[test]
    fn node_modules_segments() {
        let reference = |path: &str| {
            path.split(['/', '\\'])
                .any(|segment| segment == "node_modules")
        };
        for path in [
            "",
            "node_modules",
            "/node_modules",
            "node_modules/",
            "/p/node_modules/a.js",
            "C:\\p\\node_modules\\a.js",
            "/p/node_modules_x/a.js",
            "/p/x_node_modules/a.js",
            "/p/xnode_modules/node_modules",
            "/p/node_modulesnode_modules/a",
            "/p/node_modules.js",
            "/é/node_modules/é",
            "/p/src/a.ts",
        ] {
            assert_eq!(in_node_modules(path), reference(path), "{path:?}");
        }
    }
}
