//! Module resolution, pluggable: the graph asks a [`Resolver`] for each specifier and records
//! every path the resolver looked at, so a file appearing or disappearing re-resolves exactly
//! the imports whose answer it can change.

use std::cell::RefCell;

use rustc_hash::FxHashMap;

use crate::FileId;

/// What a specifier names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// A file of the project, by its normalized path.
    File(String),
    /// Outside the project (a package, a `node:` builtin, a virtual module), or, for a
    /// relative or absolute path, a file on disk that is no module (a stylesheet, an asset,
    /// JSON): no edge, never re-resolved when files change. Never a path that names no file
    /// (that is [`Resolution::Unresolved`]): the import closure of a module
    /// (`query::ConstantQuery::acyclic`) takes this answer for one that loads no module.
    External,
    /// Looks like a project file but none matches yet (a relative path naming no file
    /// included): re-resolved when a file it probed appears.
    Unresolved,
    /// Not worked out yet: the resolver can tell, cheaply, that the specifier names no project
    /// file (a package installed under `node_modules`), and resolves it only when a question
    /// needs the answer ([`Resolver::resolve_now`], through
    /// [`ModuleGraph::resolve_deferred`](crate::ModuleGraph::resolve_deferred)). The import is
    /// [`Target::Unresolved`](crate::Target::Unresolved) until then, listed by
    /// [`ModuleGraph::deferred`](crate::ModuleGraph::deferred); its probes are watched as any
    /// answer's, so what could make it a project file re-resolves it.
    Deferred,
}

/// The project's files as a resolver sees them. Every path asked is recorded: the graph
/// re-resolves an import when one of the paths its resolution asked about is added or removed.
pub struct Lookup<'g> {
    files: &'g FxHashMap<String, FileId>,
    probed: RefCell<Vec<String>>,
}

impl<'g> Lookup<'g> {
    pub(crate) fn new(files: &'g FxHashMap<String, FileId>) -> Self {
        Self {
            files,
            probed: RefCell::new(Vec::new()),
        }
    }

    /// Whether the project has a file at `path` (normalized, as [`normalize_path`] spells it).
    pub fn exists(&self, path: &str) -> bool {
        self.probed.borrow_mut().push(path.to_owned());
        self.files.contains_key(path)
    }

    pub(crate) fn watch(&self, path: String) {
        self.probed.borrow_mut().push(path);
    }

    pub(crate) fn into_probed(self) -> Vec<String> {
        self.probed.into_inner()
    }
}

/// Resolves a specifier written in `importer` (a normalized path). A resolver must ask about
/// files only through `files.exists`: the graph's invalidation is exact only for what it saw.
///
/// `Sync`: a load's threads ask it a JavaScript file's coverage ([`Resolver::js_programs`])
/// when a rule needs it.
pub trait Resolver: Sync {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution;

    /// The paths' existence or contents may have changed: a file added to or removed from the
    /// project, or a path [`ModuleGraph::invalidate`](crate::ModuleGraph::invalidate) names (a
    /// `package.json`, a `tsconfig.json`). Called before the imports that asked about them are
    /// resolved again; a resolver that caches what it read from disk drops it here. Nothing by
    /// default.
    fn invalidate(&self, paths: &[&str]) {
        let _ = paths;
    }

    /// Everything the resolver read from disk may have changed (a config created or deleted,
    /// packages installed): [`ModuleGraph::resolve_all`](crate::ModuleGraph::resolve_all)
    /// calls it before resolving every import again. Nothing by default.
    fn invalidate_all(&self) {}

    /// The (importer, specifier) pairs a batch is about to resolve (a project load's): a
    /// resolver may work them out ahead, in parallel, so the calls that follow hit its cache.
    /// Answers must not change by it. Nothing by default.
    fn prepare(&self, requests: &[(&str, &str)]) {
        let _ = requests;
    }

    /// The answer for an import [`Resolver::resolve`] answered [`Resolution::Deferred`], worked
    /// out now; never `Deferred`. [`Resolver::resolve`] by default (a resolver that never
    /// defers needs nothing else).
    fn resolve_now(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self.resolve(importer, specifier, files)
    }
    /// What the resolver's configuration says of the TypeScript programs that may check the
    /// JavaScript file at `path` (a normalized path ending in `.js`, `.jsx`, `.mjs` or `.cjs`)
    /// when it has no pragma ([`JsPrograms`]). The coverage fact (`crate::rules::TypeScope`,
    /// D12) reads it. [`JsPrograms::Unknown`] by default: a resolver that reads no
    /// configuration cannot tell.
    fn js_programs(&self, path: &str) -> JsPrograms {
        let _ = path;
        JsPrograms::Unknown
    }

    /// For a live host, before an update: whether what the coverage was read from outside the
    /// files the host observes changed (a config in an ancestor directory, a package's base),
    /// in which case its answers are dropped, to be decided again. A resolver may answer from
    /// a recent comparison (`solid_resolve::REFRESH_WINDOW`) rather than compare on every call.
    /// `false` by default.
    fn refresh_programs(&self) -> bool {
        false
    }

    /// Waits for the configs a [`JsPrograms::Pending`] answer waited on: after it,
    /// [`Resolver::js_programs`] never answers `Pending`. Nothing by default.
    fn settle_programs(&self) {}

    /// How many programs check JavaScript ([`JsPrograms::Imported`]: the project follows the
    /// imports from their files). `0` by default.
    fn checking_programs(&self) -> usize {
        0
    }

    /// Whether the file at `path` is one the resolver read its programs' configuration from (a
    /// file a config `extends`, whatever its name, or one it names that does not exist yet):
    /// a host that watches files passes its edits, creation and removal to
    /// [`Resolver::invalidate`] as a config's. `false` by default.
    fn reads_config(&self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// The configs a TypeScript program that checks JavaScript can be opened from, for the type
    /// layer's [`solid_check::types::Ask::Checked`] (D12): read on the first call (a search of
    /// every JSON file of the workspace), kept until the configs may change (as
    /// [`Resolver::js_programs`]'s answers are). `None` by default, and without a workspace.
    fn program_configs(&self) -> Option<std::sync::Arc<ProgramConfigs>> {
        None
    }

    /// The host's persistent store ([`crate::Project::set_store`]), for what the resolver reads
    /// from disk and can take unread from it ([`crate::cache::Store::disk`]: the universe's
    /// declaration files). Ignored by default.
    fn set_store(&self, store: Option<std::sync::Arc<dyn crate::cache::Store>>) {
        let _ = store;
    }

    /// Whether a checking program (one of [`Resolver::checking_programs`]) includes the file at
    /// `path` itself (its `files`, or its `include` less its `exclude`): a root the programs'
    /// imports are followed from. `false` by default.
    fn program_root(&self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// The Solid specifiers (`solid_semantic::calls::SolidPackage`) that, written in the file
    /// at `importer`, this resolver does not send to that package's installed copy
    /// (`node_modules/<name>`, the package's own manifest): the host's premise, Solid 2, is
    /// then no proof of what the import names (`solid_semantic::host::Host::redirects`, which
    /// `solid_check`'s `CheckCx::solid_host` reads, once per file). A specifier that resolves
    /// to nothing is not one (not installed: the premise stands). None by default (a resolver
    /// that reads no package).
    fn solid_redirects(&self, importer: &str) -> solid_semantic::calls::Redirected {
        let _ = importer;
        solid_semantic::calls::Redirected::NONE
    }

    /// Whether `import { name } from "specifier"`, written in the file at `importer`, links
    /// when the module runs ([`RuntimeExport`]): the runtime link fact `solid/imports` reports
    /// on. The graph's own edges do not answer it: they are resolved for analysis (one
    /// condition set, TypeScript's `paths` and extension mapping, workspace packages read as
    /// their sources), and a module loader or a bundler may load another file. A resolver that
    /// reads the installed packages answers for every file any of them can load; unknown by
    /// default ([`RuntimeUnknown::NotAttested`]).
    fn runtime_export(&self, importer: &str, specifier: &str, name: &str) -> RuntimeExport {
        let _ = (importer, specifier, name);
        RuntimeExport::Unknown(RuntimeUnknown::NotAttested)
    }

    /// Whether every file `specifier` can load for the file at `importer`, from any installed
    /// copy and under any `exports` condition set, exports `name` ([`RuntimeExport::Exported`]),
    /// whatever compiles the importer: which package copies it loads, not whether its import
    /// survives a compile ([`Resolver::runtime_export`] asks that too). `solid/removed-api`
    /// reads it to prove the installed `solid-js` is Solid 2 (it exports `isEqual`). Unknown
    /// by default.
    fn installed_export(&self, importer: &str, specifier: &str, name: &str) -> RuntimeExport {
        let _ = (importer, specifier, name);
        RuntimeExport::Unknown(RuntimeUnknown::NotAttested)
    }

    /// Whether `import … from "specifier"`, written in the file at `importer`, loads a module
    /// when the module runs ([`RuntimeModule`]): the module half of
    /// [`Resolver::runtime_export`], under the same conditions (a JavaScript importer that runs
    /// as written, no path mapping, every installed copy). `solid/removed-api` reports a Solid
    /// 1.x subpath (`solid-js/web`) only where it is [`RuntimeModule::NotExported`]. Unknown by
    /// default ([`RuntimeUnknown::NotAttested`]).
    fn runtime_module(&self, importer: &str, specifier: &str) -> RuntimeModule {
        let _ = (importer, specifier);
        RuntimeModule::Unknown(RuntimeUnknown::NotAttested)
    }

    /// Whether a file or directory exists at `path` (normalized) that the project may not
    /// hold: one on disk the host does not load (a `.mjs`, a gitignored emit beside its source,
    /// a `package.json`). An exported constant is read through a relative import only when no
    /// such file could make another host pick another module ([`names_one_file`]). `false` by
    /// default: a host with no disk of its own (an editor's buffers, a test) holds every file
    /// in the project.
    fn exists_beyond_project(&self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// The text of the file at `path` (normalized) on disk, for a file the project may not hold
    /// (a `package.json`, an `index.html`, a Vite config): what the build fact
    /// (`crate::builds`) reads the builds' entries from. `None` by default (a host with no disk
    /// of its own: no entry is then proven, and nothing is known to load), and for a file that
    /// cannot be read.
    fn read_beyond_project(&self, path: &str) -> Option<String> {
        let _ = path;
        None
    }

    /// What the scripts of the `package.json` in `directory` (normalized) say of the runs of
    /// Vite ([`ViteRuns`]), for the build fact's app roots (`crate::builds`): Vite's root is the
    /// directory it runs in. [`ViteRuns::Unknown`] by default (a resolver that reads no script).
    fn vite_runs(&self, directory: &str) -> ViteRuns {
        let _ = directory;
        ViteRuns::Unknown
    }

    /// For a specifier that is not relative (`#c`, `@/c`), written in the file at `importer`:
    /// where every host that may build the importer looks for it, when that is proven, as the
    /// paths it names before any extension is tried (normalized, absolute, sorted, without
    /// repeats: `[".../src/c.js"]`). An exported constant is read through such an import only
    /// where each of these names one file ([`one_file`]) and the graph's target is one of them
    /// (`crate::query::ConstantQuery`). More than one path: the hosts' conditions may pick
    /// either (`browser` and `node`). `None` when not proven: a bare package, a specifier no
    /// alias maps, or an alias a host may read otherwise. `None` by default.
    fn alias_targets(&self, importer: &str, specifier: &str) -> Option<Vec<String>> {
        let _ = (importer, specifier);
        None
    }
}

/// What a package's scripts say of the runs of Vite ([`Resolver::vite_runs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViteRuns {
    /// Some script runs `vite`, and every script that does runs it in the package's directory
    /// with Vite's own root and config (no `cd` before it, no runner option that moves it, no
    /// positional root, `--root` or `--config`). `ssr`: some such command passes `--ssr`, which
    /// replaces the config's `build.ssr`.
    Here { ssr: bool },
    /// No script runs `vite`, or one may run it elsewhere, with another root or config, or in a
    /// way the reader cannot tell (a word that may expand, a quoted command line it does not
    /// read); or there is no `package.json` to read.
    Unknown,
}

/// Whether a specifier loads a module at run time ([`Resolver::runtime_module`]), read from the
/// installed packages' manifests under every `exports` condition set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeModule {
    /// Every installed copy's `exports` selects an existing file for the subpath under every
    /// condition set.
    Loads,
    /// Every installed copy has an `exports` field that names no such subpath, with no pattern
    /// (`./*`) or directory mapping (`./`) that could: Node throws
    /// `ERR_PACKAGE_PATH_NOT_EXPORTED`, a bundler fails to resolve it (`Missing "./web"
    /// specifier in "solid-js" package`).
    NotExported,
    /// Not proven either way (the copies disagree: [`RuntimeUnknown::Conditions`]).
    Unknown(RuntimeUnknown),
}

/// Whether a named import links at run time ([`Resolver::runtime_export`]): the answer for the
/// module as it runs (the file as written, loaded by Node, by Vite for the browser, or by its
/// server build), under every set of `exports` conditions and from every installed copy of the
/// package the importer can reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeExport {
    /// Every module the specifier can load exports the name (declared there, or re-exported
    /// to a declaration): the import links.
    Exported,
    /// No module the specifier can load exports the name: the import fails to link (a
    /// `SyntaxError` in a module loader, a build error in a bundler).
    Missing,
    /// Not proven either way.
    Unknown(RuntimeUnknown),
}

/// Why a runtime link is not proven ([`RuntimeExport::Unknown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeUnknown {
    /// The resolver reads no installed package (no resolver, packages off).
    NotAttested,
    /// The importer is not JavaScript that runs as written (`.js`, `.jsx`): a TypeScript
    /// dialect is transformed first, and its unused and type-position imports are erased.
    Transformed,
    /// A TypeScript program of the workspace may emit the JavaScript file (`allowJs`, a
    /// config that sets `noEmit` off), as CommonJS for one, where a missing name is
    /// `undefined` instead of a link error; or the workspace's configs are not all known.
    TypeScriptEmit,
    /// A `tsconfig`/`jsconfig` `paths` pattern or `baseUrl` may redirect the specifier in a
    /// build that applies them.
    PathMapping,
    /// The resolver does not send the Solid specifier, written in the importer, to that
    /// package's installed copy ([`Resolver::solid_redirects`]).
    Redirected,
    /// The specifier names no package entry or file by a rule every loader shares (`#imports`,
    /// `node:`, a URL, an absolute path, a package importing itself).
    Specifier,
    /// No installed copy of the package is reachable from the importer.
    NotInstalled,
    /// The package's files lie outside `node_modules` (a workspace package): its sources, which
    /// a build compiles and an editor changes.
    WorkspacePackage,
    /// The package's `package.json` does not decide the file for every condition set: no
    /// `exports`, a pattern or an array, a `null` target, or a set that matches nothing.
    Manifest,
    /// A `browser` field object may replace the module in a browser build.
    BrowserField,
    /// A re-export names a file that is not one as written (no extension search at run time).
    File,
    /// A module on the way is not provably an ES module (`.cjs`, `.js` outside a `"type":
    /// "module"` package): its names come by CommonJS interop, which no summary reads.
    Format,
    /// A module on the way could not be read or parsed, or is too large to summarize.
    Unreadable,
    /// The installed copies or the condition sets disagree: some export the name, some do not.
    Conditions,
    /// Two `export *` provide the name: an error unless both lead to one binding, which is not
    /// tracked.
    AmbiguousStar,
    /// The re-exports lead back to themselves.
    Cycle,
}

impl RuntimeUnknown {
    /// A stable name (logs, tests).
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeUnknown::NotAttested => "not-attested",
            RuntimeUnknown::Transformed => "transformed",
            RuntimeUnknown::TypeScriptEmit => "typescript-emit",
            RuntimeUnknown::PathMapping => "path-mapping",
            RuntimeUnknown::Redirected => "redirected",
            RuntimeUnknown::Specifier => "specifier",
            RuntimeUnknown::NotInstalled => "not-installed",
            RuntimeUnknown::WorkspacePackage => "workspace-package",
            RuntimeUnknown::Manifest => "manifest",
            RuntimeUnknown::BrowserField => "browser-field",
            RuntimeUnknown::File => "file",
            RuntimeUnknown::Format => "format",
            RuntimeUnknown::Unreadable => "unreadable",
            RuntimeUnknown::Conditions => "conditions",
            RuntimeUnknown::AmbiguousStar => "ambiguous-star",
            RuntimeUnknown::Cycle => "cycle",
        }
    }
}

/// What the host attests of TypeScript's **inferred project**: the program an editor's language
/// service gives a file no config holds, with options that are the editor's own (VS Code's
/// `js/ts.implicitProjectConfig.checkJs`) and written in no file of the workspace. Part of the
/// coverage fact ([`Resolver::js_programs`], [`ProgramConfigs::inferred`]): where one may check
/// JavaScript, a file no config holds is never proven unchecked (sol-pr32 3: an editor showed
/// TS2305 and TS2322 beside the rules' reports of the same tokens).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InferredProject {
    /// No editor reads the results (`solid-check`, a build): only a config's program reports,
    /// as `tsc -p` does.
    #[default]
    Absent,
    /// An editor reads them and did not say what its inferred project checks: unknown.
    Unattested,
    /// The editor's inferred project checks JavaScript (`true`) or does not (`false`).
    CheckJs(bool),
}

impl InferredProject {
    /// Whether an inferred project may report on a JavaScript file no config holds.
    pub fn may_check_js(self) -> bool {
        matches!(
            self,
            InferredProject::Unattested | InferredProject::CheckJs(true)
        )
    }

    /// A stable spelling (caches, logs).
    pub fn as_str(self) -> &'static str {
        match self {
            InferredProject::Absent => "absent",
            InferredProject::Unattested => "unattested",
            InferredProject::CheckJs(true) => "check-js",
            InferredProject::CheckJs(false) => "no-check-js",
        }
    }
}

/// What a resolver's configuration says of whether TypeScript checks a JavaScript file with no
/// pragma ([`Resolver::js_programs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JsPrograms {
    /// A program with an effective `checkJs` (and `allowJs`) includes it, or no config holds
    /// it and the editor's inferred project checks JavaScript ([`InferredProject::CheckJs`]).
    Checked,
    /// No program can check it, with no per-file reasoning: the resolver read every JSON file of
    /// the workspace's repository, whatever its name, ignored and hidden ones included, every
    /// `tsconfig*`/`jsconfig*` file of any extension, each with certainty (a file it cannot
    /// read so counts as setting `checkJs`) (and
    /// what their `extends` and `references` reach, and the configs of the repository's
    /// ancestors), and none sets `checkJs`; and the search was complete (a repository's root
    /// with no repository or package manager's workspace above it, not reached through a
    /// symbolic link, no symbolic link out of it,
    /// a live host observing all of it). A package's file under `node_modules` too. Where an
    /// editor's inferred project may check JavaScript ([`InferredProject::may_check_js`]), only
    /// for a file a config holds (its configured project is then the one that reports).
    Unchecked,
    /// Some programs check JavaScript and none includes the file: one checks it only when an
    /// import from its files reaches it. Those programs' files all lie in the workspace, so a
    /// host holding the workspace's files can prove it checked from the import graph
    /// ([`Resolver::program_root`]); never unchecked, since an import the graph does not hold
    /// (an unloaded `.mts` or `.d.ts` importer, a JSDoc `@import`, a `paths` alias) may bring
    /// it in.
    Imported,
    /// The configuration is not known (no workspace given, no configs read, a config that does
    /// not load), a checking program's files lie outside the workspace, or no config holds the
    /// file and the editor did not say what its inferred project checks
    /// ([`InferredProject::Unattested`]).
    Unknown,
    /// Another thread is reading the configs now: ask again once it is done. A project load
    /// that meets it takes a provisional answer and asks again when the load is complete, so
    /// its other threads never wait for the configs.
    Pending,
}

/// The configs a TypeScript program that checks JavaScript can be opened from
/// ([`Resolver::program_configs`]): what the type layer opens to answer
/// [`solid_check::types::Ask::Checked`], and whether their programs are all the programs that
/// can check a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgramConfigs {
    /// Every file read whose `extends` chain may set `checkJs` (any name: `tsc -p` opens any),
    /// sorted.
    pub configs: Vec<String>,
    /// Of `configs`, the bases: configs another one `extends` and none references, other than
    /// a `tsconfig.json` or `jsconfig.json`, which TypeScript builds only when named on a command
    /// line. A base's program holding a file makes its answer unknown, never checked. Sorted.
    pub bases: Vec<String>,
    /// Whether no other program can check a file: the search of the workspace's JSON files was
    /// complete (the coverage fact's conditions, [`JsPrograms::Unchecked`]) and every file was
    /// read with certainty, sets `checkJs` only in its `compilerOptions` (no command line's
    /// `-checkJs`), with a chain shallow enough to read. Without it, the programs can prove a
    /// file checked, never unchecked.
    pub complete: bool,
    /// Every config of the workspace a program can be opened from, whatever it checks (any name
    /// naming `compilerOptions`, a `tsconfig*`/`jsconfig*`, or one a reference or a script
    /// names), sorted: the programs that can hold a file, for [`solid_check::types::Ask::Rejected`].
    pub programs: Vec<String>,
    /// Whether [`ProgramConfigs::programs`] are all the programs that can report on a file: the
    /// search was complete and certain ([`ProgramConfigs::complete`]'s conditions) and no command
    /// line runs a compiler with an option that changes what it reports.
    pub programs_complete: bool,
    /// Of [`ProgramConfigs::programs`], those the workspace's builds type-check: what its
    /// `package.json` scripts' compilers run (`tsc -p`, `tsc -b` with every config its
    /// references reach, a plain `tsc`'s nearest `tsconfig.json`), sorted. With the file's
    /// default project (the one an editor reports from), they are the programs that judge a
    /// file for [`solid_check::types::Ask::Rejected`]: another program holding it (a catch-all
    /// root config no build runs, with no `jsx`) cannot veto it. `None` when the scripts cannot
    /// tell (none runs a compiler, one runs it in another directory or with a path that may
    /// expand, a task runner's file names one): every program judges.
    pub run: Option<Vec<String>>,
    /// The cache directories the search skipped, normalized with a trailing `/`: their
    /// configs were not read, so a file there is never proven unchecked.
    pub caches: Vec<String>,
    /// The searched roots (normalized, with a trailing `/`): what the search's walk listed
    /// ([`ProgramConfigs::listed`]). A program's file outside them, or in one of
    /// [`ProgramConfigs::caches`], is not in [`ProgramConfigs::digest`].
    pub searched: Vec<String>,
    /// Whether [`ProgramConfigs::digest`] holds every file a program can read under the
    /// searched roots but the host's own files and `node_modules` (#158): the search's walk saw
    /// every file (no symbolic link out, every directory read), every program config lies in
    /// it, and so does every directory a config's path options name (`include`, `files`,
    /// `baseUrl`, `rootDir(s)`, `typeRoots`, `paths`), outside the cache directories. Without
    /// it, a module appearing where the walk does not look could change an answer under the
    /// same key: no membership answer is kept in the disk cache.
    pub listed: bool,
    /// A hash of every file the search read, of its completeness and of
    /// [`ProgramConfigs::inferred`], and of every other file under the searched roots (outside
    /// `node_modules`, `.git` and the cache directories): its path, and a declaration file's
    /// bytes ([`crate::is_declaration_name`]; their digest from the host's store while its
    /// metadata is unchanged, [`crate::cache::Store::disk`]). What a program reads under
    /// `node_modules` is not in it: every type answer's key holds that by its state on disk
    /// (`crate::types`, *Outside inputs*). Part of the disk cache's key of an
    /// [`solid_check::types::Ask::Checked`] or
    /// [`solid_check::types::Ask::Rejected`] answer: a module appearing or disappearing
    /// anywhere a program may take it (a gitignored importer, a `.mjs` the host does not load),
    /// or a declaration file's edit, changes it. A module's edit does not: an answer read
    /// through a program holding one the host does not track is never kept
    /// (`TypeReply::volatile`).
    pub digest: u128,
    /// What the host attests of the editor's inferred project ([`InferredProject`]): where it
    /// may check JavaScript, a JavaScript file no listed program holds is not proven
    /// unchecked, and what the type layer's own inferred project reports on one is no proof of
    /// what the editor's does.
    pub inferred: InferredProject,
    /// Whether the host reads the workspace once and hears no edit during its run (no observed
    /// directories: `solid-check` without `--watch`). A program's file the host does not track
    /// (`TypeBatch::tracked`: a gitignored module, an extension the host does not load) is then
    /// read by the type layer as it is on disk, and cannot change before the answers are used:
    /// it is no doubt on them (the answers it reaches stay out of the disk cache all the same,
    /// `TypeReply::volatile`). A live host (`false`, the default) never hears its edits, so
    /// nothing that may depend on it is proven.
    pub one_shot: bool,
}

impl ProgramConfigs {
    /// Whether the programs of [`ProgramConfigs::configs`] are all that can check the file at
    /// `path`: the search was complete, and the file lies in no skipped cache and not under
    /// `node_modules`.
    pub fn decides(&self, path: &str) -> bool {
        self.complete && self.covers(path)
    }

    /// Whether [`ProgramConfigs::programs`] are all the programs that can hold the file at
    /// `path` ([`ProgramConfigs::programs_complete`], and the file lies in no skipped cache and
    /// not under `node_modules`).
    pub fn decides_all(&self, path: &str) -> bool {
        self.programs_complete && self.covers(path)
    }

    fn covers(&self, path: &str) -> bool {
        let path = normalize_path(path);
        !path.split('/').any(|segment| segment == "node_modules")
            && !self
                .caches
                .iter()
                .any(|cache| path.starts_with(cache.as_str()))
    }
}

/// The extensions some host tries for an extensionless relative specifier: the union of
/// Vite's (`.mjs .js .mts .ts .jsx .tsx .json`), TypeScript's and esbuild's (`.tsx .ts .jsx
/// .js`, `.mts .cts`), Node's CommonJS and this crate's (`.tsrx`, `.mjs`, `.cjs`).
const HOST_EXTENSIONS: [&str; 10] = [
    ".mjs", ".js", ".mts", ".ts", ".jsx", ".tsx", ".tsrx", ".cts", ".cjs", ".json",
];

/// Whether the relative `specifier`, written in `importer`, names `target` (normalized) under
/// every host's resolution: the hosts disagree on the order they try extensions in (Vite
/// takes `flags.js` before `flags.ts`, TypeScript and esbuild the reverse), on a directory's
/// `package.json` (Vite reads its `main`, TypeScript and this crate's resolver do not), and on
/// mapping `./a.js` to `a.ts`. So the answer is yes only where exactly one candidate exists
/// (`exists`: the project's files and the disk's) and it is `target` ([`one_file`]).
pub fn names_one_file(
    importer: &str,
    specifier: &str,
    target: &str,
    exists: impl Fn(&str) -> bool,
) -> bool {
    if specifier.ends_with('/') {
        return false;
    }
    let directory = importer
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let mut base = String::new();
    normalize_into(&mut base, &[directory, specifier]);
    let base = base.trim_end_matches('/');
    if module_extension(base).is_none() {
        let module = |stem: &str| {
            HOST_EXTENSIONS
                .iter()
                .any(|extension| target.strip_suffix(extension) == Some(stem))
        };
        if target != base && !module(base) && !module(&format!("{base}/index")) {
            // Another file than any candidate (a `package.json` `main`, an alias): no look at
            // the disk.
            return false;
        }
    }
    one_file(base, exists).is_some_and(|found| found == target)
}

/// A module extension written at the end of `base`, with the TypeScript siblings a host may
/// take for it (`./a.js` names `a.ts` in TypeScript and esbuild).
fn module_extension(base: &str) -> Option<(&str, &'static [&'static str])> {
    MODULE_EXTENSIONS
        .into_iter()
        .find_map(|(extension, siblings)| base.strip_suffix(extension).map(|stem| (stem, siblings)))
}

/// The module extensions [`one_file`] reads as written, with the TypeScript siblings it tries
/// for each.
const MODULE_EXTENSIONS: [(&str, &[&str]); 9] = [
    (".js", &[".ts", ".tsx"]),
    (".jsx", &[".tsx"]),
    (".mjs", &[".mts"]),
    (".cjs", &[".cts"]),
    (".ts", &[]),
    (".tsx", &[]),
    (".mts", &[]),
    (".cts", &[]),
    (".tsrx", &[]),
];

/// The one file `base` (a normalized path, as a relative specifier or an alias's target names
/// it before any extension is tried) names under every host, if exactly one candidate exists
/// (`exists`: the project's files and the disk's):
///
/// - with a module extension written (`flags.js`): the path as written, and its TypeScript
///   siblings (`flags.ts`, `flags.tsx` for `.js`; `.tsx` for `.jsx`; `.mts`, `.cts`);
/// - without (`flags`): the path as written, every host's extension after it
///   (`HOST_EXTENSIONS`), and `index` with each in it as a directory, and a `package.json`
///   there (whose `main` Vite would follow): `flags/index.ts` alone is the answer, beside a
///   `flags/package.json` or a `flags.js` none is.
pub fn one_file(base: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut candidate = String::with_capacity(base.len() + 16);
    let mut found: Option<String> = None;
    let mut count = 0usize;
    let mut probe = |stem: &str, suffix: &str| {
        candidate.clear();
        candidate.push_str(stem);
        candidate.push_str(suffix);
        if exists(&candidate) {
            count += 1;
            found.get_or_insert_with(|| candidate.clone());
        }
    };
    match module_extension(base) {
        Some((stem, siblings)) => {
            probe(base, "");
            for sibling in siblings {
                probe(stem, sibling);
            }
        }
        None => {
            probe(base, "");
            for extension in HOST_EXTENSIONS {
                probe(base, extension);
            }
            for extension in HOST_EXTENSIONS {
                probe(base, &format!("/index{extension}"));
            }
            probe(base, "/package.json");
        }
    }
    if count == 1 { found } else { None }
}

/// Every other path that is a candidate [`one_file`] asks beside `path` for some base: a file
/// created or removed at `path` may make a specifier that names one of these name one file or
/// two. The bases `path` is a candidate of: itself; it with a host's extension, `index` and
/// an extension, or `package.json` stripped; it with a TypeScript sibling's extension for the
/// module extension written (`a.ts` for `./a.js`).
pub fn sharing_candidates(path: &str) -> Vec<String> {
    let mut bases: Vec<String> = vec![path.to_owned()];
    for extension in HOST_EXTENSIONS {
        if let Some(base) = path.strip_suffix(extension) {
            bases.push(base.to_owned());
            if let Some(directory) = base.strip_suffix("/index") {
                bases.push(directory.to_owned());
            }
        }
    }
    if let Some(directory) = path.strip_suffix("/package.json") {
        bases.push(directory.to_owned());
    }
    for (written, siblings) in MODULE_EXTENSIONS {
        for sibling in siblings {
            if let Some(stem) = path.strip_suffix(sibling) {
                bases.push(format!("{stem}{written}"));
            }
        }
    }
    let candidates: std::cell::RefCell<Vec<String>> = std::cell::RefCell::default();
    for base in &bases {
        let _ = one_file(base, |candidate| {
            let mut candidates = candidates.borrow_mut();
            if candidate != path && !candidates.iter().any(|known| known == candidate) {
                candidates.push(candidate.to_owned());
            }
            false
        });
    }
    candidates.into_inner()
}

/// The stem of a path a specifier names (`src/c` of `src/c.js`, `src/c.ts` or `src/c`): its
/// module extension, if any, stripped. Every candidate [`one_file`] asks for a base lies at
/// its stem plus an extension, or under the stem as a directory.
pub fn stem(path: &str) -> &str {
    // Longest first: `.cts` is not `.ts` after `c.c`.
    const EXTENSIONS: [&str; 10] = [
        ".tsrx", ".json", ".mjs", ".mts", ".jsx", ".tsx", ".cts", ".cjs", ".js", ".ts",
    ];
    EXTENSIONS
        .iter()
        .find_map(|extension| path.strip_suffix(extension))
        .unwrap_or(path)
}

/// The stems ([`stem`]) whose candidates a file created or removed at `path` (normalized) may
/// be: its own (`src/c` for `src/c.mjs`), and its directory's for an `index.*` or a
/// `package.json` (`src/c` for `src/c/index.ts`).
pub fn stems_of(path: &str) -> Vec<&str> {
    let mut stems = vec![stem(path)];
    if let Some((directory, name)) = path.rsplit_once('/')
        && (name == "package.json" || stem(name) == "index")
    {
        stems.push(directory);
    }
    stems
}

/// Whether `path` is a JavaScript module ([`Resolver::js_programs`] applies to it).
pub fn is_javascript(path: &str) -> bool {
    [".js", ".jsx", ".mjs", ".cjs"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

impl<F> Resolver for F
where
    F: Fn(&str, &str, &Lookup<'_>) -> Resolution + Sync,
{
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self(importer, specifier, files)
    }
}

/// Relative and absolute specifiers (`./a`, `../b/c.js`, `/src/d`) against the project's
/// files, trying the path as written, then each extension, then `index` with each extension.
/// A `.js`/`.jsx`/`.mjs`/`.cjs` specifier also tries its TypeScript sibling (`./a.js` finds
/// `a.ts`, as TypeScript resolves it). Everything else (bare specifiers, `node:`, URLs,
/// virtual `\0` ids) is [`Resolution::External`]. No `node_modules`, `package.json`
/// `exports` or `tsconfig` `paths`: those belong to a resolver the host plugs in.
#[derive(Clone, Debug)]
pub struct RelativeResolver {
    pub extensions: Vec<String>,
}

impl Default for RelativeResolver {
    fn default() -> Self {
        Self {
            extensions: [
                ".tsx", ".tsrx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

impl Resolver for RelativeResolver {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        // One buffer for the base and one for every candidate: a resolution allocates only
        // the paths it records (`Lookup::exists`) and its answer.
        let mut base = String::new();
        if specifier.starts_with("./")
            || specifier.starts_with("../")
            || specifier == "."
            || specifier == ".."
        {
            let directory = importer
                .rsplit_once('/')
                .map_or("", |(directory, _)| directory);
            normalize_into(&mut base, &[directory, specifier]);
        } else if specifier.starts_with('/') {
            normalize_into(&mut base, &[specifier]);
        } else {
            return Resolution::External;
        }
        let base = base.trim_end_matches('/');
        if files.exists(base) {
            return Resolution::File(base.to_owned());
        }
        let mut candidate = String::with_capacity(base.len() + 12);
        let mut found = |stem: &str, suffix: &str| {
            candidate.clear();
            candidate.push_str(stem);
            candidate.push_str(suffix);
            files.exists(&candidate)
        };
        for (js, ts) in [
            (".js", [".ts", ".tsx"].as_slice()),
            (".jsx", &[".tsx"]),
            (".mjs", &[".mts"]),
            (".cjs", &[".cts"]),
        ] {
            if let Some(stem) = base.strip_suffix(js) {
                for ts in ts {
                    if found(stem, ts) {
                        return Resolution::File(candidate);
                    }
                }
            }
        }
        for extension in &self.extensions {
            if found(base, extension) {
                return Resolution::File(candidate);
            }
        }
        for extension in &self.extensions {
            candidate.clear();
            candidate.push_str(base);
            candidate.push_str("/index");
            candidate.push_str(extension);
            if files.exists(&candidate) {
                return Resolution::File(candidate);
            }
        }
        Resolution::Unresolved
    }
}

/// `\` becomes `/`, `.` segments and empty segments go, `..` removes the segment before it
/// (kept at the start of a relative path). A leading `/` and a Windows drive stay.
pub fn normalize_path(path: &str) -> String {
    if is_normalized(path) {
        return path.to_owned();
    }
    let mut out = String::with_capacity(path.len());
    normalize_into(&mut out, &[path]);
    out
}

/// Whether [`normalize_path`] returns `path` as it is: no `\`, and no empty, `.` or `..`
/// segment (but the empty one before a leading `/`).
pub(crate) fn is_normalized(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && path
            .strip_prefix('/')
            .unwrap_or(path)
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."))
}

/// [`normalize_path`] of the pieces joined by `/`, written into `out` (cleared first): a
/// caller that normalizes many paths reuses one buffer.
pub(crate) fn normalize_into(out: &mut String, pieces: &[&str]) {
    out.clear();
    out.reserve(pieces.iter().map(|piece| piece.len() + 1).sum());
    // As in the joined string: it starts with a separator, or with the one joining an empty
    // first piece to the next.
    let absolute = match pieces {
        ["", _, ..] => true,
        [first, ..] => first.starts_with(['/', '\\']),
        [] => false,
    };
    if absolute {
        out.push('/');
    }
    for piece in pieces {
        for segment in piece.split(['/', '\\']) {
            match segment {
                "" | "." => {}
                ".." => {
                    let start = out.rfind('/').map_or(0, |slash| slash + 1);
                    if absolute {
                        if out.len() > 1 {
                            out.truncate(start.saturating_sub(1).max(1));
                        }
                    } else if out.is_empty() || &out[start..] == ".." {
                        if !out.is_empty() {
                            out.push('/');
                        }
                        out.push_str("..");
                    } else {
                        out.truncate(start.saturating_sub(1));
                    }
                }
                segment => {
                    if !(out.is_empty() || out == "/") {
                        out.push('/');
                    }
                    out.push_str(segment);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_normalized, normalize_into, normalize_path, sharing_candidates};

    #[test]
    fn candidates_beside_a_file() {
        let beside = sharing_candidates("/s/u.ts");
        // `./u.js` (TypeScript's sibling), `./u` (another extension, a directory's index).
        for path in [
            "/s/u.js",
            "/s/u.tsx",
            "/s/u.mjs",
            "/s/u/index.ts",
            "/s/u/package.json",
        ] {
            assert!(
                beside.iter().any(|known| known == path),
                "{path}: {beside:?}"
            );
        }
        assert!(!beside.iter().any(|known| known == "/s/u.ts"));
        // An index: `./u` names it beside `u.js`.
        assert!(
            sharing_candidates("/s/u/index.js")
                .iter()
                .any(|known| known == "/s/u.js")
        );
        assert!(
            sharing_candidates("/s/u/package.json")
                .iter()
                .any(|known| known == "/s/u.ts")
        );
    }

    #[test]
    fn normalizes() {
        assert_eq!(normalize_path("/a/./b/../c"), "/a/c");
        assert_eq!(normalize_path("a\\b\\..\\c"), "a/c");
        assert_eq!(normalize_path("../a/../../b"), "../../b");
        assert_eq!(normalize_path("/../a"), "/a");
        assert_eq!(normalize_path("C:\\src\\x.ts"), "C:/src/x.ts");
        assert_eq!(normalize_path("a//b/"), "a/b");
    }

    /// The path normalization before the single-buffer one, kept as the reference.
    fn reference(path: &str) -> String {
        let path = path.replace('\\', "/");
        let absolute = path.starts_with('/');
        let mut segments: Vec<&str> = Vec::new();
        for segment in path.split('/') {
            match segment {
                "" | "." => {}
                ".." => match segments.last() {
                    Some(&last) if last != ".." => {
                        segments.pop();
                    }
                    _ if absolute => {}
                    _ => segments.push(".."),
                },
                segment => segments.push(segment),
            }
        }
        let joined = segments.join("/");
        if absolute {
            format!("/{joined}")
        } else {
            joined
        }
    }

    #[test]
    fn normalizes_as_the_reference() {
        // Every path of up to five segments over these, joined by `/` or `\\`, as one piece
        // and split in two at every separator (a directory and a specifier).
        let atoms = ["", ".", "..", "a", "bc", "C:"];
        let mut buffer = String::new();
        let mut paths = vec![String::new()];
        for _ in 0..5 {
            let mut next = Vec::new();
            for path in &paths {
                for atom in atoms {
                    for separator in ["/", "\\"] {
                        next.push(format!("{path}{separator}{atom}"));
                        if path.is_empty() {
                            next.push(atom.to_owned());
                        }
                    }
                }
            }
            paths.extend(next);
            paths.sort();
            paths.dedup();
        }
        for path in &paths {
            let expected = reference(path);
            assert_eq!(normalize_path(path), expected, "{path:?}");
            // Never wrong, and right on every normalized path but the trivial ones and a
            // relative path's leading `..`.
            assert!(!is_normalized(path) || *path == expected, "{path:?}");
            assert!(
                is_normalized(&expected)
                    || expected.is_empty()
                    || expected == "/"
                    || expected.split('/').any(|segment| segment == ".."),
                "{expected:?}"
            );
            for (at, _) in path.match_indices('/') {
                let (directory, specifier) = (&path[..at], &path[at + 1..]);
                normalize_into(&mut buffer, &[directory, specifier]);
                assert_eq!(buffer, expected, "{directory:?} + {specifier:?}");
            }
        }
    }
}
