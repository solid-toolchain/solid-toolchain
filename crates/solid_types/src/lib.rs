//! The type layer of `solid-check` and `solid-lsp` (ARCHITECTURE.md D12): answers the rules'
//! type questions (`solid_check::types`) through TypeScript 7's API, the documented methods of
//! the `tsrs --api` protocol (`createSnapshot`, `getTypesAtPositions`, `getAliasSymbolOfType`,
//! `getSymbolsAtPositions`, `getParentOfSymbol`, `getDeclarationEmit`, ...).
//!
//! - [`ApiClient`] is the one boundary: a method name and its JSON parameters in, the JSON
//!   result out. The binary links what serves it ([`link`], a [`Backend`]): the typed builds
//!   (`tools/types`, a Cargo workspace of its own) link `solid_types_tsrs::InProcess`, tsrs's
//!   own `tsrs_api::Session` in process: no process, no IPC, the same handler `tsrs --api`
//!   serves. A sidecar (`tsrs --api` over stdio) would be another backend; nothing else
//!   changes. No internal checker API of tsrs is called. This crate never depends on tsrs.
//! - [`TsrsOracle`] is the `solid_project::TypeOracle`: it creates its client on the first
//!   batch that asks something (a run whose rules ask nothing never creates a session), keeps
//!   one snapshot updated with each batch's changed files and overlays, compares declaration
//!   signatures for the project's staleness cutoff, and classifies the answers.
//!
//! # The questions
//!
//! - [`Ask::Accessor`]: the type at the identifier's token carries an alias named `Accessor`,
//!   `SourceAccessor`, `Resource` or `InitializedResource` whose declaration is in Solid's
//!   packages (`solid-js`, `@solidjs/signals`; by the declaring file's path, never the name
//!   alone). No type, another alias or a structural `() => T`: no.
//! - [`Ask::ArrayMap`]: the symbol at the `map` token is the standard library's
//!   `Array.prototype.map` or `ReadonlyArray`'s (the method declared in tsrs's bundled
//!   `lib.*.d.ts`, its parent `Array`/`ReadonlyArray`). A typed array or any other `.map`: no.
//!
//! - [`Ask::AcceptsFunction`]: at a JSX attribute's name, the symbol (the attribute's own,
//!   declared by the `JsxAttribute` node) gives the attribute's node handle; its value
//!   expression is the node three places after it in the file's node index (the name, the
//!   `JsxExpression`, then the expression: the protocol's pre-order numbering, checked by
//!   asking the symbol at the name's node), and `getContextualType` there is what TypeScript
//!   checks the value against. None (an undeclared hyphenated name, no JSX types), `any`,
//!   `unknown`, or a type or union member with a call signature: yes. Anything else: no. A
//!   handle that does not check out: unknown (the gate then reports nothing).
//!
//! - [`Ask::Rejected`]: the file's semantic diagnostics (`getSemanticDiagnostics`, asked once per
//!   file and program whatever the number of such questions) in every program known to hold it
//!   that judges it (its default project, and each configured project of the snapshot whose
//!   source files hold it: the batch's universe, `TypeBatch::programs`, opens every config a
//!   program can be opened from; of those, only the ones the workspace's builds type-check,
//!   `ProgramConfigs::run`, when the scripts tell: a catch-all root config no build runs, with
//!   no `jsx`, does not veto what the file's own program accepts) hold one of the codes with
//!   its start (UTF-16, `pos`) in the question's span, in any of them: yes. None in any, and the programs asked are all that can hold the file
//!   (the universe complete for every program, `ProgramConfigs::decides_all`, each of its
//!   configs opened and listed): no (a file TypeScript does not check reports none). Any doubt
//!   (no universe, a config not opened, a failed request): unknown.
//!
//! - For both [`Ask::Rejected`] and [`Ask::Checked`], a program reading a module the host does
//!   not track (`TypeBatch::tracked`: a gitignored file, a `.mjs` script) is a doubt only for a
//!   live host, which never hears that module's edits; and only on what that program judges
//!   (one a build runs, or every one when the scripts cannot tell), the files it does not hold
//!   included, since such an edit can make it hold one. A single run
//!   (`ProgramConfigs::one_shot`) reads the module as it is, its answers kept out of the disk
//!   cache all the same (`TypeReply::volatile`). The live host is told once (`Stats::unseen`).
//!   A module is any source file but a declaration or JSON file, whatever its extension: those
//!   two are in the disk cache's key (`ProgramConfigs::digest`) by their text, as are the paths
//!   of every file under the searched roots (#158). An answer read through a program holding a
//!   file outside them, or in a cache directory the search skipped, is kept out of the cache
//!   too: the key does not hold it. What a program reads under `node_modules` is held by its
//!   state on disk instead: every reply lists the source files of the programs that answered
//!   (`TypeReply::inputs`, with the session's start, `TypeReply::read_since`), and the host
//!   records them before keeping an answer (`solid_project::types`, *Outside inputs*, #164).
//!
//! - [`Ask::Checked`]: the batch carries the configs a program checking JavaScript can be
//!   opened from (`TypeBatch::programs`, the resolver's search of the workspace); the snapshot
//!   opens their projects (`openProjects`; kept open, closed when no longer listed) and each
//!   project's parsed options and root files come back with it. Yes: the file's default
//!   project or one of those holds it (`getSourceFileMetadata`), not as an external library,
//!   with an effective `checkJs` for JavaScript, no `noCheck`, no config error (TS18003, no
//!   inputs, aside), and as its own file (a root, when the project has references: a file a
//!   referenced project owns is that project's to check). No: none of them holds it, every
//!   listed config opened, the search was complete (`ProgramConfigs::decides`), and the file is
//!   JavaScript. Anything else (a doubt on any project, a TypeScript file in no program): unknown.
//!
//! - [`Ask::Reported`] (research T2): [`Ask::Rejected`] with no code filter, answered the same
//!   way from the same diagnostics.
//!
//! - [`Ask::Declared`] (research T3's declaration form, #171): the symbol at the token
//!   (`getSymbolsAtPositions`, through `getAliasedSymbol` for an alias) has declarations,
//!   each named by its node handle's file: TypeScript's bundled library (yes), a declaration
//!   file (no), or a file [`Ask::Checked`] answers for, read from the same membership index
//!   (no: no), whose text (the batch's, an editor's overlay first, else the disk) holds no
//!   `declare` (an ambient declaration, the keyword in any spelling, else unknown). Every
//!   declaration yes: yes; any no: no; anything else unknown. One verdict per declaring file
//!   per memo.
//!
//! - [`Ask::Verify`] (research 2.3, T1): answered last, and only where one of the cases gating a
//!   suggestion on it reports that suggestion under the file's other answers
//!   (`TypeRequest::verify`, `Pending::offers`), at most [`MAX_VERIFIED`] per file; unknown
//!   otherwise, nothing typed. The file's text with the suggestion's edits applied is layered
//!   over the snapshot (`updateSnapshot` with a `layer` file system: the other overlays stay;
//!   released once read). In every program judging the file ([`Ask::Rejected`]'s), its
//!   syntactic and semantic diagnostics are compared with the original's as a multiset of
//!   (code, message with its chain, anchor): the anchor is the start outside the edits (the
//!   original's moved by them, in UTF-16); a diagnostic of the edited text starting inside an
//!   edit is always new. tsrs lists a file's diagnostics by position and merges only exact
//!   repeats, so one error the fix removes and another of the same text it makes elsewhere are
//!   two anchors: no. Other files are not checked: the file's declaration emit (what they read
//!   of it: exports, `declare global`, a script's globals) and the program's source files must
//!   be the original's, or unknown; so is a file whose emit drops a type others still read (a
//!   `private` member, an `@internal` declaration, an emit diagnostic). New in a program: no; none, the same declarations and files,
//!   in every program that can hold the file: yes; a failed request, a doubt about the programs,
//!   a `.tsrx` file: unknown.
//!
//! - [`Ask::NeverBlank`]: the type at the token (`getTypesAtPositions`); `any` or `unknown`: no.
//!   `isTypeAssignableTo` from `number`, `string` and `bigint` (the checker's intrinsic types)
//!   to it: any yes, no. Then each member (a union's, `getTypesOfType`): a literal by its
//!   `value` (`""`, `0`, `NaN`, `0n`: no), a boolean, nullish, `never` or symbol type (not `void`)
//!   yes, an object type yes (a primitive reaches one through its apparent type, decided by
//!   the assignability above), an instantiable type by `getBaseConstraintOfType` (once; none:
//!   no), anything else no. [`Ask::NeverBlankCalled`]: the same of the return type
//!   (`getReturnTypeOfSignature`) of each call signature (`getSignaturesOfType`) of the type
//!   at the token; none: no. A failed request: unknown.
//!
//! - [`Ask::NeverBlankMember`]: the type at the span's start (a parameter's binding: its declared
//!   type, never narrowed), then `getTypeOfPropertyOfType` with the identifier ending the span
//!   (none: no), as [`Ask::NeverBlank`]. The intrinsic types are asked once per snapshot and
//!   project.
//!
//! - [`Ask::PrimitiveItemsMember`]: the property as [`Ask::NeverBlankMember`] reads it; yes when
//!   it (or each member of its union) is an object type `isArrayType` accepts whose first type
//!   argument (`getTypeArguments`) is, or is a union only of, types whose flags are exactly one
//!   of `string`, `number`, `bigint`, `boolean`, `null`, `undefined` or such a literal
//!   (`primitive_type`); no otherwise (`any`, `unknown`, a tuple, a nullish member, an
//!   intersection, an enum's literal, a type parameter). A failed request: unknown.
//!
//! - [`Ask::KeyNames`] (R4b): the type at the token admits only keys that name nothing F4
//!   reads: each member (itself, a union's, `getTypesOfType`) is `undefined`, `null`, `number`,
//!   `bigint`, `boolean`, a number, bigint or boolean literal, an enum's number or string
//!   literal, or a string literal whose `value` `solid_check::types::inert_key_name` accepts:
//!   yes; anything else (`any`, `unknown`, `string`, a template literal, `symbol`, an
//!   intersection, an enum no union of literals, a type parameter or other instantiable type,
//!   an object) no. [`Ask::KeyNamesCalled`]: the same of each call signature's return type
//!   (none: no). [`Ask::KeyNamesMember`]: the member's declared type (its symbol's, not narrowed at the read; the callee's too). Each is a gate whose
//!   answer folds in the file's own: the batch asks [`Ask::Checked`], [`Ask::Unreported`] over
//!   the whole text and, for a member or a call, [`Ask::Declared`] at the token, and the key's
//!   answer is yes only where all are yes, no where one is no (`fold_key_names`).
//!
//! - [`Ask::Unreported`]: [`Ask::Reported`] negated (unknown stays unknown).
//!
//! - [`Ask::Any`]: the type at the token (a spread's identifier, or a member's name) has the
//!   `any` flag: yes; another type: no; no type: unknown.
//!
//! For the other questions, `any` (an untyped value, an import of a package that is not
//! installed) is unknown, not no: nothing is disproven, so the rule's fast-facts result stands.
//!
//! A file no program can type (the API refuses it) answers unknown throughout; positions are
//! converted from the store's UTF-8 offsets to the API's UTF-16 ones.
//!
//! A `.tsrx` file is in the program through its content mapper (`solid-tsrx-mapper`, which the
//! backend serves in process): the program holds the virtual TSX the mapper serves, so each
//! question's position is mapped from the `.tsrx` text into it first, through the mapper's own
//! verbatim runs (`solid_tsrx_mapper::virtual_starts`, with the `tsrx` feature). A token no run
//! copies whole (generated code) is not asked: unknown. Without a program that maps `.tsrx`
//! (no `contentMappers` in the `tsconfig`), the file answers unknown throughout, as before.

use std::time::{Duration, Instant};

use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{Value, json};
use solid_check::types::{Answer, Ask, Question};
use solid_project::{TypeBatch, TypeOracle, TypeReply};

/// One request of TypeScript 7's API: `method` with JSON `params` (`Null`: none), its JSON
/// result. The boundary between the oracle and whatever serves the API.
pub trait ApiClient: Send {
    fn request(&mut self, method: &str, params: &Value) -> Result<Value, String>;
}

/// Opens an [`ApiClient`] for a project directory, called once, on the first question.
pub type Connect = Box<dyn FnMut(&str) -> Result<Box<dyn ApiClient>, String> + Send>;

/// What serves the API in this binary: linked by the binary's `main` with [`link`] before
/// anything asks. This crate links none: tsrs (`solid_types_tsrs`, the types workspace under
/// `tools/types`, ARCHITECTURE.md D12) lives outside the main workspace so its pins never
/// reach the compiler's lockfile.
#[derive(Clone, Copy, Debug)]
pub struct Backend {
    /// What answered (`tsrs 7.1.0-rc.2`): part of every cached answer's key.
    pub identity: &'static str,
    /// Opens the client for a project directory.
    pub connect: fn(&str) -> Result<Box<dyn ApiClient>, String>,
}

static BACKEND: std::sync::OnceLock<Backend> = std::sync::OnceLock::new();

/// Links the type layer into this process (the first call wins).
pub fn link(backend: Backend) {
    let _ = BACKEND.set(backend);
}

/// The linked type layer, if this binary has one.
pub fn linked() -> Option<Backend> {
    BACKEND.get().copied()
}

/// What the oracle did, for `--timings` and the measurements.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// Whether the session was created (the first question).
    pub started: bool,
    /// Creating the session and its first snapshot.
    pub start: Duration,
    /// Batches answered, files and questions asked, requests skipped by the signature cutoff.
    pub batches: usize,
    pub files: usize,
    pub questions: usize,
    pub skipped: usize,
    /// Declaration signatures compared.
    pub signatures: usize,
    /// Semantic diagnostics asked ([`Ask::Rejected`]: one per file, whatever its questions).
    pub diagnostics: usize,
    /// Files whose program membership was asked ([`Ask::Checked`]).
    pub memberships: usize,
    /// [`Ask::Verify`]: edited texts typed (one snapshot each), the questions left unknown
    /// because no case reported their suggestion, the fixes that break, and the time typing
    /// the edited texts (within `busy`).
    pub verified: usize,
    pub verify_skipped: usize,
    pub breaks: usize,
    pub verify_time: Duration,
    /// [`Ask::Verify`]: the fixes left unknown past [`MAX_VERIFIED`] in a file, and those
    /// whose edited text changed the file's declarations or the program's files
    /// ([`Verdict::Surface`]).
    pub verify_over_budget: usize,
    pub surface: usize,
    /// Time in the API, all batches.
    pub busy: Duration,
    /// The answers given: proven, disproven, unknown.
    pub yes: usize,
    pub no: usize,
    pub unknown: usize,
    /// For a live host (not `solid_project::ProgramConfigs::one_shot`): a program's file the
    /// host does not track (a gitignored module, an extension it does not load), as (config,
    /// file), whose edits it never hears. While one is read, no file is proven unchecked and no
    /// span unreported by the programs that read it: what the host tells its user once.
    pub unseen: Option<(String, String)>,
}

/// The `solid_project::TypeOracle` over an [`ApiClient`] (see the crate documentation).
pub struct TsrsOracle {
    cwd: String,
    identity: String,
    connect: Connect,
    client: Option<Box<dyn ApiClient>>,
    /// Set when the client could not be opened or failed: every later batch is unknown.
    failed: Option<String>,
    snapshot: Option<u64>,
    /// The last declaration signature seen per path.
    signatures: FxHashMap<String, Option<u64>>,
    /// Files no project holds, never opened again (see [`TsrsOracle::update`]).
    unopened: FxHashSet<String>,
    /// The configs opened as projects for [`Ask::Checked`] (`openProjects`), as sent.
    opened: FxHashSet<String>,
    /// The configured projects the snapshots reported, by config path ([`config_key`]): each
    /// project's response (`id`, `parsedCommandLine`).
    projects: FxHashMap<String, Value>,
    /// The last update could not open the listed configs (it was made without them): the
    /// batch's [`Ask::Checked`] questions answer unknown.
    open_failed: bool,
    /// What TypeScript answered in this run, kept while nothing it depends on changed (no
    /// changed file, no editor text, the same universe): each file's diagnostics index and
    /// membership answer, and the membership index, so a run asks TypeScript at most once per
    /// file whatever the number of batches (the rsvelte rule: one computation per file per run,
    /// read by every consumer). Invisible to the answers: dropped by any change.
    memo: Memo,
    /// The projects read since the memo was last dropped (a file's default project, those the
    /// membership and holders indexes list), whatever batch read them: an answer the memo
    /// serves was read from them. Their source files are each batch's [`TypeReply::inputs`].
    consulted: FxHashSet<String>,
    /// When the session was created: the earliest any input may have been read
    /// ([`TypeReply::read_since`]).
    since: Option<std::time::SystemTime>,
    /// The texts the last batch carried (its editor overlays and its requests' files), by
    /// [`config_key`]: what the snapshot reads of them, for [`TsrsOracle::declaring`].
    texts: FxHashMap<String, std::sync::Arc<str>>,
    /// The intrinsic `number`, `string` and `bigint` type ids by snapshot and project
    /// ([`Ask::NeverBlank`]: asked once, not per question).
    intrinsics: FxHashMap<(u64, String), [u64; 3]>,
    /// Each project's handle (tsrs 7.1.0-rc.2, TypeScript 7.1's API): requests name a project
    /// by it, while this oracle keys projects by their `id` (a path, stable across sessions).
    /// [`ProjectHandles`] reads them from every response that lists projects.
    handles: ProjectHandles,
    pub stats: Stats,
}

/// How tsrs refuses a snapshot for a file no project holds, before the file's path.
const NO_PROJECT: &str = "no project found for opened file:";

/// The aliases that are Solid's accessors.
const ACCESSORS: [&str; 4] = [
    "Accessor",
    "SourceAccessor",
    "Resource",
    "InitializedResource",
];

/// Whether a declaration file is one of Solid's packages (`solid-js`, `@solidjs/signals`), as
/// installed by any package manager (`node_modules/solid-js/...`, pnpm's
/// `.pnpm/solid-js@2.0.4/node_modules/solid-js/...`), or a workspace link of their sources.
fn solid_declaration(path: &str) -> bool {
    let path = path.replace('\\', "/");
    ["/node_modules/solid-js/", "/node_modules/@solidjs/signals/"]
        .iter()
        .any(|package| path.contains(package))
}

impl TsrsOracle {
    /// An oracle for the project at `cwd` whose client `connect` opens on the first question;
    /// `identity` names what answers (part of the cached answers' key).
    pub fn new(cwd: impl Into<String>, identity: impl Into<String>, connect: Connect) -> Self {
        Self {
            cwd: cwd.into(),
            identity: identity.into(),
            connect,
            client: None,
            failed: None,
            snapshot: None,
            signatures: FxHashMap::default(),
            unopened: FxHashSet::default(),
            opened: FxHashSet::default(),
            projects: FxHashMap::default(),
            open_failed: false,
            memo: Memo::default(),
            consulted: FxHashSet::default(),
            since: None,
            texts: FxHashMap::default(),
            intrinsics: FxHashMap::default(),
            handles: ProjectHandles::default(),
            stats: Stats::default(),
        }
    }

    /// The oracle over the [`linked`] type layer, or `None` in a binary without one.
    pub fn linked(cwd: impl Into<String>) -> Option<Self> {
        let backend = linked()?;
        Some(Self::new(cwd, backend.identity, Box::new(backend.connect)))
    }

    /// Why the type layer gave up, if it did (the host reports it once).
    pub fn failure(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn client(&mut self) -> Result<&mut Box<dyn ApiClient>, String> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        if self.client.is_none() {
            let started = Instant::now();
            // Before anything is read.
            self.since = Some(std::time::SystemTime::now());
            let mut client = (self.connect)(&self.cwd)?;
            client.request("initialize", &Value::Null)?;
            self.client = Some(client);
            self.stats.started = true;
            self.stats.start += started.elapsed();
        }
        Ok(self.client.as_mut().expect("just opened"))
    }

    fn call(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        let snapshot = params.get("snapshot").and_then(Value::as_u64);
        if let Some(id) = params.get("project").and_then(Value::as_str) {
            let Some(handle) = self.handles.of(snapshot, id) else {
                return Err(format!("{method}: no handle for the project {id}"));
            };
            params["project"] = json!(handle);
        }
        let response = self.client()?.request(method, &params)?;
        match method {
            "createSnapshot" | "updateSnapshot" => self.handles.listed(&response),
            "getDefaultProjectForFile" => self.handles.read(snapshot, &response),
            "release" => self.handles.release(snapshot),
            _ => {}
        }
        Ok(response)
    }

    /// The default project of `path` in the current snapshot (`None`: no program types it).
    fn project(&mut self, path: &str) -> Option<Value> {
        let snapshot = self.snapshot?;
        let project = self
            .call(
                "getDefaultProjectForFile",
                json!({ "snapshot": snapshot, "file": path }),
            )
            .ok()?;
        let id = project.get("id").cloned().filter(|id| !id.is_null())?;
        if let Some(id) = id.as_str() {
            self.consulted.insert(id.to_owned());
        }
        Some(id)
    }

    /// A hash of `path`'s declaration emit in the current snapshot (`None`: no emit).
    fn signature(&mut self, path: &str) -> Option<u64> {
        let snapshot = self.snapshot?;
        let project = self.project(path)?;
        let emitted = self
            .call(
                "getDeclarationEmit",
                json!({ "snapshot": snapshot, "project": project, "files": [path] }),
            )
            .ok()?;
        self.stats.signatures += 1;
        let mut text = String::new();
        for output in emitted.get("outputFiles")?.as_array()? {
            solid_kernel::work::tick();
            text.push_str(output.get("text")?.as_str()?);
            text.push('\0');
        }
        Some(xxhash_rust::xxh3::xxh3_64(text.as_bytes()))
    }

    /// Opens or updates the snapshot with the batch's files. A file no project can hold (a
    /// `.tsrx` file no `tsconfig` maps: tsrs refuses the whole snapshot for it) is left out and
    /// the update made again; its questions then answer unknown.
    fn update(&mut self, batch: &TypeBatch) -> Result<(), String> {
        // The projects [`Ask::Checked`] reads: those listed opened (every time: tsrs rebuilds a
        // project's program on an update only when it is asked for, as an open file's default
        // project is), those no longer listed closed. A batch that asks none leaves them as
        // they are.
        let (open_projects, close_projects): (Vec<String>, Vec<String>) = match &batch.programs {
            Some(programs) => {
                // [`Ask::Rejected`] reads every program that can hold a file; [`Ask::Checked`]
                // those that may check JavaScript.
                let mut wanted = programs.configs.clone();
                if asks_rejected(batch) {
                    wanted.extend(programs.programs.iter().cloned());
                    wanted.sort_unstable();
                    wanted.dedup();
                }
                let listed: FxHashSet<&str> = wanted.iter().map(String::as_str).collect();
                (
                    wanted.clone(),
                    self.opened
                        .iter()
                        .filter(|config| !listed.contains(config.as_str()))
                        .cloned()
                        .collect(),
                )
            }
            None => (Vec::new(), Vec::new()),
        };
        self.open_failed = false;
        if !open_projects.is_empty() || !close_projects.is_empty() {
            match self.update_files(batch, &open_projects, &close_projects) {
                Ok(()) => {
                    for config in close_projects {
                        solid_kernel::work::tick();
                        self.opened.remove(&config);
                    }
                    self.opened.extend(open_projects);
                    return Ok(());
                }
                // A config tsrs cannot open as a project: the files alone, and the
                // membership questions unknown.
                Err(_) => self.open_failed = true,
            }
        }
        self.update_files(batch, &[], &[])
    }

    fn update_files(
        &mut self,
        batch: &TypeBatch,
        open_projects: &[String],
        close_projects: &[String],
    ) -> Result<(), String> {
        let mut open: Vec<&str> = batch
            .requests
            .iter()
            .map(|request| request.path.as_str())
            .chain(batch.overlays.iter().map(|(path, _)| path.as_str()))
            .filter(|path| !self.unopened.contains(*path))
            .collect();
        open.sort_unstable();
        open.dedup();
        loop {
            solid_kernel::work::tick();
            match self.update_with(batch, &open, open_projects, close_projects) {
                Err(error) => {
                    let refused = error
                        .split_once(NO_PROJECT)
                        .map(|(_, path)| path.trim())
                        .and_then(|path| open.iter().position(|open| *open == path));
                    let Some(index) = refused else {
                        return Err(error);
                    };
                    self.unopened.insert(open.remove(index).to_owned());
                }
                ok => return ok,
            }
        }
    }

    fn update_with(
        &mut self,
        batch: &TypeBatch,
        open: &[&str],
        open_projects: &[String],
        close_projects: &[String],
    ) -> Result<(), String> {
        let mut changes = json!({ "openFiles": open });
        if !open_projects.is_empty() {
            changes["openProjects"] = json!(open_projects);
        }
        if !close_projects.is_empty() {
            changes["closeProjects"] = json!(close_projects);
        }
        if !batch.overlays.is_empty() {
            let files: serde_json::Map<String, Value> = batch
                .overlays
                .iter()
                .map(|(path, text)| (path.clone(), Value::String(text.to_string())))
                .collect();
            changes["fileSystem"] = json!({ "kind": "layer", "files": files });
        }
        let created = self.snapshot.is_none();
        let next = match self.snapshot {
            None => self.call("createSnapshot", changes)?,
            Some(previous) => {
                if !batch.changed.is_empty() {
                    changes["fileNotifications"] = json!({ "changed": batch.changed });
                }
                let next = self.call(
                    "updateSnapshot",
                    json!({ "snapshot": previous, "changes": changes }),
                )?;
                if next.get("snapshot").and_then(Value::as_u64) != Some(previous) {
                    let _ = self.call("release", json!({ "snapshot": previous }));
                }
                next
            }
        };
        self.snapshot = Some(
            next.get("snapshot")
                .and_then(Value::as_u64)
                .ok_or("createSnapshot: no snapshot")?,
        );
        // The configured projects: every one at creation, the new and changed ones after.
        if created {
            self.projects.clear();
        }
        if let Some(Value::Array(removed)) = next.pointer("/changes/removedProjects") {
            let removed: FxHashSet<&str> = removed.iter().filter_map(Value::as_str).collect();
            self.projects.retain(|_, project| {
                !project
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| removed.contains(id))
            });
        }
        if let Some(Value::Array(projects)) = next.get("projects") {
            for project in projects {
                solid_kernel::work::tick();
                if let Some(config) = project.get("configFileName").and_then(Value::as_str) {
                    self.projects.insert(config_key(config), project.clone());
                }
            }
        }
        Ok(())
    }

    /// The membership index of a batch that asks [`Ask::Checked`]: each listed config's project
    /// (its options, errors, references and root files read once), and for those that check
    /// JavaScript, their source files (`getSourceFileNames`, once per project) inverted to the
    /// projects holding each path. Built once per batch: what each file then costs is a lookup
    /// and one request per project holding it.
    fn membership_index(
        &mut self,
        snapshot: u64,
        programs: Option<&solid_project::ProgramConfigs>,
        tracked: Option<&FxHashSet<String>>,
    ) -> Membership {
        let mut index = Membership {
            doubt: self.open_failed,
            live: programs.is_none_or(|programs| !programs.one_shot),
            ..Membership::default()
        };
        let Some(programs) = programs else {
            return index;
        };
        index.listed = programs
            .configs
            .iter()
            .map(|config| config_key(config))
            .collect();
        let bases: FxHashSet<String> = programs
            .bases
            .iter()
            .map(|config| config_key(config))
            .collect();
        let unkeyed = Unkeyed::of(programs);
        // The first program read through an untracked file, by id, with that file's key.
        let mut unseen: Option<(String, String)> = None;
        for config in &programs.configs {
            solid_kernel::work::tick();
            let key = config_key(config);
            let Some(project) = self.projects.get(&key) else {
                // Listed, not opened (it may not be a config tsrs reads): a program that may
                // check a file was not asked.
                index.doubt = true;
                continue;
            };
            let Some(mut info) = ProjectInfo::of(project) else {
                index.doubt = true;
                continue;
            };
            info.base = bases.contains(&key);
            if !info.checks_js {
                continue;
            }
            match self.source_files(snapshot, &info.id) {
                Some(names) => {
                    let at = index.projects.len();
                    for key in names.iter() {
                        solid_kernel::work::tick();
                        let key = key.clone();
                        if untracked(&key, tracked) {
                            info.untracked = true;
                            if index.live && unseen.is_none() {
                                unseen = Some((info.id.clone(), key.clone()));
                            }
                        }
                        index.unkeyed |= unkeyed.misses(&key);
                        index.held.entry(key).or_default().push(at);
                    }
                    // A program reading a file the host does not track: a file may be held,
                    // or not, through it unseen.
                    index.untracked |= info.untracked;
                }
                None => {
                    index.doubt = true;
                    continue;
                }
            }
            index.by_id.insert(info.id.clone(), index.projects.len());
            index.projects.push(info);
        }
        if let Some((id, file)) = unseen {
            self.note_unseen(snapshot, &id, &file);
        }
        index
    }

    /// Records [`Stats::unseen`] once: the program `id`'s config and its untracked source file
    /// `file` ([`config_key`]), spelled as the program spells them (keys fold case where paths
    /// compare without it: the host's notice prints the real paths).
    fn note_unseen(&mut self, snapshot: u64, id: &str, file: &str) {
        if self.stats.unseen.is_some() {
            return;
        }
        let config = self
            .projects
            .values()
            .find(|project| project.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|project| project.get("configFileName").and_then(Value::as_str))
            .map_or_else(|| id.to_owned(), solid_project::normalize_path);
        let spelled = match self.call(
            "getSourceFileNames",
            json!({ "snapshot": snapshot, "project": id }),
        ) {
            Ok(Value::Array(names)) => names
                .iter()
                .filter_map(Value::as_str)
                .find(|name| config_key(name) == file)
                .map(solid_project::normalize_path),
            _ => None,
        };
        self.stats.unseen = Some((config, spelled.unwrap_or_else(|| file.to_owned())));
    }

    /// [`Ask::Checked`] for the file at `path` (see the crate documentation), from the batch's
    /// [`Membership`] index.
    fn checked(
        &mut self,
        snapshot: u64,
        path: &str,
        text: &str,
        programs: Option<&solid_project::ProgramConfigs>,
        index: &Membership,
    ) -> Answer {
        self.stats.memberships += 1;
        let javascript = solid_project::is_javascript(path);
        // The file's own pragmas (#188, opus-23 B3): a canonical `// @ts-check` is an
        // effective `checkJs` for this file in any program holding it (`noCheck`, a config
        // error, the program's membership still decide); a `// @ts-nocheck`, or a spelling
        // TypeScript versions read apart: not proven either way.
        let pragma = Pragma::of(text);
        if pragma == Pragma::Doubt {
            return Answer::Unknown;
        }
        let checks_js = |info: &ProjectInfo| info.checks_js || pragma == Pragma::Check;
        let key = config_key(path);
        let mut doubt = index.doubt;
        // The file's default project, when it is a configured one the index does not hold.
        let mut extra: Option<ProjectInfo> = None;
        // Whether the file's default project is a config's: the project an editor shows it
        // in, so its inferred project does not report on it.
        let mut configured = false;
        if let Ok(project) = self.call(
            "getDefaultProjectForFile",
            json!({ "snapshot": snapshot, "file": path }),
        ) && project
            .get("configFileName")
            .and_then(Value::as_str)
            .is_some()
        {
            configured = true;
            match ProjectInfo::of(&project) {
                Some(info) if !index.by_id.contains_key(&info.id) => {
                    // A checking program the search did not list: it missed one.
                    if javascript && info.checks_js && !index.listed.contains(&info.config) {
                        doubt = true;
                    }
                    extra = Some(info);
                }
                Some(_) => {}
                None => doubt = true,
            }
        }
        let holding = index.held.get(&key).map_or(&[][..], Vec::as_slice);
        let candidates = holding
            .iter()
            .map(|&at| (&index.projects[at], true))
            .chain(extra.as_ref().map(|info| (info, false)));
        for (info, known_held) in candidates {
            solid_kernel::work::tick();
            if javascript && !checks_js(info) {
                continue;
            }
            let held = match self.call(
                "getSourceFileMetadata",
                json!({ "snapshot": snapshot, "project": info.id, "file": path }),
            ) {
                Ok(Value::Null) => false,
                Ok(meta) if meta.is_object() => {
                    if meta.get("isFromExternalLibrary").and_then(Value::as_bool) != Some(false) {
                        doubt = true;
                        continue;
                    }
                    true
                }
                _ => {
                    doubt = true;
                    continue;
                }
            };
            if !held {
                // Listed among its source files, not held: the two answers disagree.
                doubt |= known_held;
                continue;
            }
            // A base (`tsconfig.base.json`): a program only when named on a command line. Not
            // rebuilt since a change: what it holds is not current. `noCheck`, a config error,
            // or a file a referenced project owns: not proven.
            // Held through an untracked file's import, perhaps: not proven.
            if info.base
                || info.dirty
                || info.no_check
                || info.errors
                || (info.referenced && !info.roots.contains(&key))
                || (index.live && info.untracked && !info.roots.contains(&key))
            {
                doubt = true;
                continue;
            }
            return Answer::Yes;
        }
        match programs {
            // No config holds it: an editor's inferred project is then the program that
            // reports, by options no file holds (sol-pr32 3).
            // With its pragma, the file is checked by whatever program holds it, an editor's
            // inferred one included: never proven unchecked.
            Some(programs)
                if !doubt
                    && pragma == Pragma::None
                    && !(index.live && index.untracked)
                    && javascript
                    && programs.decides(path)
                    && (configured || !programs.inferred.may_check_js()) =>
            {
                Answer::No
            }
            _ => Answer::Unknown,
        }
    }

    /// The answers to one file's questions, or unknown throughout when no program types it.
    #[allow(clippy::too_many_arguments)]
    fn answer_file(
        &mut self,
        path: &str,
        text: &str,
        questions: &[Question],
        verify: &[solid_project::Verify],
        programs: Option<&solid_project::ProgramConfigs>,
        membership: Option<&Membership>,
        holders: Option<&Holders>,
    ) -> Vec<Answer> {
        let mut unknown = vec![Answer::Unknown; questions.len()];
        let Some(snapshot) = self.snapshot else {
            return unknown;
        };
        // Membership first: it needs no default project (a file no program holds is the
        // answer's very case).
        if let Some(membership) = membership
            && questions
                .iter()
                .any(|question| question.ask == Ask::Checked)
        {
            let answer = match self.memo.checked.get(path) {
                Some(answer) => *answer,
                None => {
                    let answer = self.checked(snapshot, path, text, programs, membership);
                    self.memo.checked.insert(path.to_owned(), answer);
                    answer
                }
            };
            for (question, slot) in questions.iter().zip(&mut unknown) {
                solid_kernel::work::tick();
                if question.ask == Ask::Checked {
                    *slot = answer;
                }
            }
        }
        if questions
            .iter()
            .all(|question| question.ask == Ask::Checked)
        {
            return unknown;
        }
        let Some(project) = self.project(path) else {
            return unknown;
        };
        let virtual_starts = mapped(path, text, questions);
        // Each question's position in the text the program holds, in UTF-16: the file's own,
        // or for a `.tsrx` file the virtual TSX its content mapper serves (`None`: a token no
        // verbatim run copies, which nothing can be asked about).
        // And its end (UTF-16): the token's length is the same where a run copies it whole.
        let (holder, starts): (&str, Vec<Option<u32>>) = match &virtual_starts {
            Some((virtual_text, starts)) => (virtual_text.as_str(), starts.clone()),
            None if is_mapped(path) => return unknown,
            None => (
                text,
                questions
                    .iter()
                    .map(|question| Some(question.span.start))
                    .collect(),
            ),
        };
        // One sweep of the text for all the starts and ends, whatever their number or overlap:
        // a verbatim run copies the token whole, so its end is its start plus its length.
        let starts: Vec<Option<u32>> = starts
            .into_iter()
            .zip(questions)
            .map(|(start, question)| {
                // A span inside a character asks nothing.
                text.get(question.span.start as usize..question.span.end as usize)?;
                start
            })
            .collect();
        let known: Vec<u32> = starts
            .iter()
            .zip(questions)
            .filter_map(|(start, question)| {
                let start = (*start)?;
                Some([start, start + (question.span.end - question.span.start)])
            })
            .flatten()
            .collect();
        let mut converted = utf16_offsets(holder, &known).into_iter();
        let ranges: Vec<Option<(u32, u32)>> = starts
            .iter()
            .map(|start| {
                start.as_ref()?;
                Some((converted.next()?, converted.next()?))
            })
            .collect();
        let positions: Vec<Option<u32>> = ranges
            .iter()
            .map(|range| range.map(|(start, _)| start))
            .collect();
        let mut answers = unknown;
        self.rejected(
            snapshot,
            &project,
            path,
            questions,
            &ranges,
            programs,
            holders,
            &mut answers,
        );
        for ask in [
            Ask::Accessor,
            Ask::ArrayMap,
            Ask::AcceptsFunction,
            Ask::Any,
            Ask::Declared,
            Ask::NeverBlank,
            Ask::NeverBlankCalled,
            Ask::NeverBlankMember,
            Ask::PrimitiveItemsMember,
            Ask::KeyNames,
            Ask::KeyNamesMember,
            Ask::KeyNamesCalled,
        ] {
            solid_kernel::work::tick();
            let indices: Vec<usize> = (0..questions.len())
                .filter(|&index| questions[index].ask == ask && positions[index].is_some())
                .collect();
            if indices.is_empty() {
                continue;
            }
            let positions: Vec<u32> = indices
                .iter()
                .filter_map(|&index| positions[index])
                .collect();
            let method = match ask {
                Ask::ArrayMap
                | Ask::AcceptsFunction
                | Ask::Declared
                | Ask::KeyNamesMember
                | Ask::KeyNamesCalled => "getSymbolsAtPositions",
                _ => "getTypesAtPositions",
            };
            let Ok(Value::Array(found)) = self.call(
                method,
                json!({ "snapshot": snapshot, "project": project, "file": path, "positions": positions }),
            ) else {
                continue;
            };
            for (&index, found) in indices.iter().zip(&found) {
                solid_kernel::work::tick();
                answers[index] = match ask {
                    Ask::ArrayMap => self.array_map(snapshot, &project, found),
                    Ask::AcceptsFunction => {
                        let span = questions[index].span;
                        let name = &text[span.start as usize..span.end as usize];
                        self.accepts_function(snapshot, &project, name, found)
                    }
                    Ask::Any => any(found),
                    Ask::Declared => match membership {
                        Some(index) => self.declared(snapshot, &project, found, programs, index),
                        None => Answer::Unknown,
                    },
                    Ask::NeverBlank => self.never_blank(snapshot, &project, found, false),
                    Ask::NeverBlankCalled => self.never_blank(snapshot, &project, found, true),
                    Ask::KeyNames => self.key_names(snapshot, &project, found, false),
                    // The member's or callee's declared type (its symbol's), not the type at
                    // the read, which an `===` or a discriminant narrows (and a callback or a
                    // getter may change between the test and the read).
                    Ask::KeyNamesMember | Ask::KeyNamesCalled => {
                        match self.declared_type(snapshot, &project, found) {
                            Some(declared) => self.key_names(
                                snapshot,
                                &project,
                                &declared,
                                ask == Ask::KeyNamesCalled,
                            ),
                            None => Answer::Unknown,
                        }
                    }
                    Ask::NeverBlankMember => {
                        let span = questions[index].span;
                        match member_name(text, span.end as usize) {
                            Some(name) => self.never_blank_member(snapshot, &project, found, name),
                            None => Answer::No,
                        }
                    }
                    Ask::PrimitiveItemsMember => {
                        let span = questions[index].span;
                        match member_name(text, span.end as usize) {
                            Some(name) => {
                                self.primitive_items_member(snapshot, &project, found, name)
                            }
                            None => Answer::No,
                        }
                    }
                    _ => self.accessor(snapshot, &project, found),
                };
            }
        }
        // Last: whether a fix is worth typing depends on the other answers.
        self.verify(
            snapshot,
            &project,
            path,
            text,
            questions,
            verify,
            programs,
            holders,
            &mut answers,
        );
        answers
    }

    /// The programs whose semantic diagnostics of `path` answer [`Ask::Rejected`],
    /// [`Ask::Reported`] and [`Ask::Verify`] (see the crate documentation): the default
    /// project, then every other one holding the file that judges it (one the builds
    /// type-check: a catch-all config no build runs cannot veto what the file's own program
    /// accepts); and whether they are proven all that can hold it.
    fn judging(
        &self,
        project: &Value,
        path: &str,
        programs: Option<&solid_project::ProgramConfigs>,
        holders: Option<&Holders>,
    ) -> (Vec<Value>, bool) {
        let mut projects: Vec<Value> = vec![project.clone()];
        if let Some(holders) = holders {
            for id in holders.held.get(&config_key(path)).into_iter().flatten() {
                solid_kernel::work::tick();
                if !holders.judges(id, project) {
                    continue;
                }
                let id = Value::String(id.clone());
                if !projects.contains(&id) {
                    projects.push(id);
                }
            }
        }
        // Proven all: the universe holds every program, each was opened and listed, and the
        // default project is one of them (or the inferred one: no config holds the file).
        // This inferred project is the type layer's own: where the editor's may check
        // JavaScript by options no file holds, what this one leaves unreported on a
        // JavaScript file is no proof of what the editor's reports (sol-pr32 3).
        let editor_may_differ = solid_project::is_javascript(path)
            && programs.is_some_and(|programs| programs.inferred.may_check_js());
        let all = programs.is_some_and(|programs| programs.decides_all(path))
            && holders.is_some_and(|holders| {
                !holders.doubt
                    && !(holders.live
                        && holders
                            .untracked
                            .iter()
                            .any(|id| holders.judges(id, project)))
                    && project.as_str().is_some_and(|id| {
                        (id == INFERRED_PROJECT && !editor_may_differ)
                            || holders.listed.contains(id)
                    })
            });
        (projects, all)
    }

    /// [`Ask::Rejected`], [`Ask::Reported`] and [`Ask::Unreported`] (negated) for the file's
    /// questions (see the crate
    /// documentation): the file's semantic diagnostics in every program known to hold it, each
    /// asked once, hold one (of the question's codes, for [`Ask::Rejected`]) starting in its
    /// range in any of them (yes), or in none of them and those are all the programs that can
    /// hold it (no). A failed request or any doubt about the programs holding it: unknown,
    /// unless another program already answered yes.
    #[allow(clippy::too_many_arguments)]
    fn rejected(
        &mut self,
        snapshot: u64,
        project: &Value,
        path: &str,
        questions: &[Question],
        ranges: &[Option<(u32, u32)>],
        programs: Option<&solid_project::ProgramConfigs>,
        holders: Option<&Holders>,
        answers: &mut [Answer],
    ) {
        // `None` codes: any ([`Ask::Reported`]).
        let asked: Vec<(usize, Option<solid_check::types::Codes>, (u32, u32))> = questions
            .iter()
            .zip(ranges)
            .enumerate()
            .filter_map(|(index, (question, range))| {
                let codes = match question.ask {
                    Ask::Rejected(codes) => Some(codes),
                    Ask::Reported | Ask::Unreported => None,
                    _ => return None,
                };
                Some((index, codes, (*range)?))
            })
            .collect();
        if asked.is_empty() {
            return;
        }
        let (projects, all) = self.judging(project, path, programs, holders);
        let mut failed = false;
        let mut found = vec![false; asked.len()];
        for project in &projects {
            solid_kernel::work::tick();
            let Some(reported) = self.diagnostics(snapshot, project, path) else {
                failed = true;
                continue;
            };
            for ((_, codes, (start, end)), found) in asked.iter().zip(&mut found) {
                solid_kernel::work::tick();
                // At the start, for an empty span.
                let (start, end) = (u64::from(*start), u64::from((*end).max(*start + 1)));
                let within = |starts: &[u64]| {
                    let at = starts.partition_point(|&pos| pos < start);
                    starts.get(at).is_some_and(|&pos| pos < end)
                };
                *found |= match codes {
                    Some(codes) => codes.iter().any(|code| {
                        reported
                            .by_code
                            .get(&u64::from(code))
                            .is_some_and(|starts| within(starts))
                    }),
                    None => within(&reported.starts),
                };
            }
        }
        for ((index, ..), found) in asked.iter().zip(found) {
            solid_kernel::work::tick();
            let answer = if found {
                Answer::Yes
            } else if all && !failed {
                Answer::No
            } else {
                Answer::Unknown
            };
            // [`Ask::Unreported`]: the same diagnostics, the answer negated.
            answers[*index] = match (questions[*index].ask, answer) {
                (Ask::Unreported, Answer::Yes) => Answer::No,
                (Ask::Unreported, Answer::No) => Answer::Yes,
                (_, answer) => answer,
            };
        }
    }

    /// [`Ask::Verify`] for the file's questions (research 2.3, T1): each asked only where one of
    /// the cases gating a suggestion on it reports that suggestion under the other `answers`
    /// ([`solid_check::types::Pending::offers`]; unknown otherwise, nothing typed), and at most
    /// [`MAX_VERIFIED`] per file (the rest unknown: each costs a snapshot and a check of the
    /// whole file). Each is judged by [`TsrsOracle::verify_one`]. A `.tsrx` file (typed through
    /// its mapper) is unknown.
    #[allow(clippy::too_many_arguments)]
    fn verify(
        &mut self,
        snapshot: u64,
        project: &Value,
        path: &str,
        text: &str,
        questions: &[Question],
        verify: &[solid_project::Verify],
        programs: Option<&solid_project::ProgramConfigs>,
        holders: Option<&Holders>,
        answers: &mut [Answer],
    ) {
        if is_mapped(path)
            || !questions
                .iter()
                .any(|question| matches!(question.ask, Ask::Verify(_)))
        {
            return;
        }
        let known: FxHashMap<Question, Answer> = questions
            .iter()
            .copied()
            .zip(answers.iter().copied())
            .collect();
        // The original's side, read once for the file's fixes (`None` inside: a request failed).
        let mut judged: Option<(Vec<Value>, bool, Option<Vec<Judged>>)> = None;
        let mut typed = 0usize;
        for (index, question) in questions.iter().enumerate() {
            solid_kernel::work::tick();
            if !matches!(question.ask, Ask::Verify(_)) {
                continue;
            }
            // `verify` is sorted by question ([`solid_project::Verify`]).
            let Ok(at) = verify.binary_search_by(|fix| fix.question.cmp(question)) else {
                continue;
            };
            let fix = &verify[at];
            let lookup = |asked: &Question| known.get(asked).copied().unwrap_or_default();
            if !fix.cases.iter().any(|case| case.offers(question, lookup)) {
                self.stats.verify_skipped += 1;
                continue;
            }
            if typed == MAX_VERIFIED {
                self.stats.verify_over_budget += 1;
                continue;
            }
            typed += 1;
            let started = Instant::now();
            if judged.is_none() {
                let (projects, all) = self.judging(project, path, programs, holders);
                let before = projects
                    .iter()
                    .map(|project| self.judged(snapshot, project, path))
                    .collect::<Option<Vec<Judged>>>();
                judged = Some((projects, all, before));
            }
            let verdict = match &judged {
                Some((projects, all, Some(before))) => {
                    self.verify_one(snapshot, projects, *all, before, path, text, &fix.edits)
                }
                _ => Verdict::Unknown,
            };
            self.stats.verify_time += started.elapsed();
            self.stats.verified += 1;
            if std::env::var_os("SOLID_TYPES_DEBUG").is_some() {
                eprintln!(
                    "solid-types: {path} {} -> {verdict:?}",
                    question.ask.as_str()
                );
            }
            answers[index] = match verdict {
                Verdict::Clean => Answer::Yes,
                Verdict::Breaks(_) => {
                    self.stats.breaks += 1;
                    Answer::No
                }
                Verdict::Surface => {
                    self.stats.surface += 1;
                    Answer::Unknown
                }
                Verdict::Unknown => Answer::Unknown,
            };
        }
    }

    /// What [`Ask::Verify`] compares of the file at `path` in `project`, in `snapshot`
    /// ([`Judged`]). `None`: a request failed, or the declaration emit is not there to compare.
    fn judged(&mut self, snapshot: u64, project: &Value, path: &str) -> Option<Judged> {
        let semantic = self.diagnostics(snapshot, project, path)?;
        let mut entries = semantic.all.clone();
        let Ok(Value::Array(syntactic)) = self.call(
            "getSyntacticDiagnostics",
            json!({ "snapshot": snapshot, "project": project, "files": [path] }),
        ) else {
            return None;
        };
        entries.extend(Diagnosed::of(&syntactic).all);
        let surface = self.surface(snapshot, project, path)?;
        let files = std::sync::Arc::clone(&self.listing(snapshot, project.as_str()?)?.keys);
        Some(Judged {
            entries,
            surface,
            files,
        })
    }

    /// A hash of `path`'s declaration emit in `project` (`getDeclarationEmit`: its output texts
    /// and the emit's own diagnostics, by code and text), what every other file of the program
    /// sees of it: its exports, its `declare global` and `declare module` blocks, a script's
    /// globals, its `/// <reference`s. `None`: the request failed, the emit was skipped or
    /// wrote nothing. `Some(None)`: the emit does not stand for what other files see
    /// ([`lossy_emit`]: a `private` member, whose type the emit drops but `new A()["x"]`
    /// reads, or any diagnostic of the emit's own, where it could not print a type as the
    /// checker has it).
    fn surface(&mut self, snapshot: u64, project: &Value, path: &str) -> Option<Option<u64>> {
        let emitted = self
            .call(
                "getDeclarationEmit",
                json!({ "snapshot": snapshot, "project": project, "files": [path] }),
            )
            .ok()?;
        if emitted.get("emitSkipped").and_then(Value::as_bool) != Some(false) {
            return None;
        }
        let outputs = emitted.get("outputFiles")?.as_array()?;
        if outputs.is_empty() {
            return None;
        }
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        let mut lossy = emitted
            .get("diagnostics")
            .and_then(Value::as_array)
            .is_some_and(|diagnostics| !diagnostics.is_empty());
        for output in outputs {
            solid_kernel::work::tick();
            let text = output.get("text")?.as_str()?;
            lossy |= lossy_emit(text);
            hasher.update(&(text.len() as u64).to_le_bytes());
            hasher.update(text.as_bytes());
        }
        if lossy {
            return Some(None);
        }
        // Positions aside (the edits move them): what was reported, as a sorted list.
        let mut reported: Vec<(u64, String)> = emitted
            .get("diagnostics")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|diagnostic| {
                let mut message = String::new();
                message_of(diagnostic, &mut message);
                (
                    diagnostic.get("code").and_then(Value::as_u64).unwrap_or(0),
                    message,
                )
            })
            .collect();
        reported.sort_unstable();
        for (code, message) in reported {
            solid_kernel::work::tick();
            hasher.update(&code.to_le_bytes());
            hasher.update(&(message.len() as u64).to_le_bytes());
            hasher.update(message.as_bytes());
        }
        Some(Some(hasher.digest()))
    }

    /// One [`Ask::Verify`]: the verdict on `edits` applied to `text`, in the judging `projects`
    /// (`all`: they are every program that can hold the file), whose original side is
    /// `before`. The edited text is layered over the snapshot (`updateSnapshot` with a `layer`
    /// file system; released once read), and in each program:
    ///
    /// - its syntactic and semantic diagnostics are compared with the original's
    ///   ([`verdict`]): a new one is [`Verdict::Breaks`];
    /// - its declaration surface ([`TsrsOracle::surface`]) and the program's source files must
    ///   be the original's, or [`Verdict::Surface`] (unknown). Another file of the program
    ///   reads the edited file through its declarations (an importer's types, a clashing
    ///   `declare global`), which the emit prints, except where the emit drops a type another
    ///   file still reads: a `private` member (`new A()["x"]`), an `@internal` declaration under
    ///   `stripInternal`, a type the emit cannot print (any diagnostic of its own). Those
    ///   answer [`Verdict::Surface`] outright ([`lossy_emit`]). With the same declarations
    ///   and the same files, nothing the snapshot reads differs from what the original's read
    ///   (the disk cache's outside inputs, `TypeReply::inputs`, list the base snapshot's
    ///   programs). Comparing every importer's diagnostics instead would need the reverse
    ///   edges, which tsrs does not list and the host's graph does not hold whole (a
    ///   `require`, an `import()` type, a `/// <reference`).
    ///
    /// Nothing new, the same surface and files, in every program that can hold the file:
    /// [`Verdict::Clean`]. A failed request, a program not rebuilt: unknown.
    #[allow(clippy::too_many_arguments)]
    fn verify_one(
        &mut self,
        snapshot: u64,
        projects: &[Value],
        all: bool,
        before: &[Judged],
        path: &str,
        text: &str,
        edits: &[solid_kernel::Edit],
    ) -> Verdict {
        let Some(edited) = edited(text, edits) else {
            return Verdict::Unknown;
        };
        if edited == text {
            return Verdict::Clean;
        }
        let files: serde_json::Map<String, Value> =
            std::iter::once((path.to_owned(), Value::String(edited.clone()))).collect();
        // The judging configured projects' programs rebuilt over the layer: tsrs updates only
        // the programs an opened file's search reaches, so a project holding the file under a
        // nearer config that does not (a package's `tsconfig.json` over `src` only, the file
        // in `dev/`, held by the root's) would keep its program, and the old text's
        // diagnostics with it.
        let ensure: Vec<&Value> = projects
            .iter()
            .filter(|project| project.as_str() != Some(INFERRED_PROJECT))
            .collect();
        let Ok(next) = self.call(
            "updateSnapshot",
            json!({
                "snapshot": snapshot,
                "changes": {
                    "openFiles": [path],
                    "ensurePrograms": ensure,
                    "fileSystem": { "kind": "layer", "files": files },
                },
            }),
        ) else {
            return Verdict::Unknown;
        };
        let Some(derived) = next.get("snapshot").and_then(Value::as_u64) else {
            return Verdict::Unknown;
        };
        if derived == snapshot {
            return Verdict::Unknown;
        }
        // A judging project still not rebuilt: its diagnostics would be the old text's.
        let stale = next
            .get("projects")
            .and_then(Value::as_array)
            .is_some_and(|listed| {
                listed.iter().any(|info| {
                    info.get("id").is_some_and(|id| projects.contains(id))
                        && info.get("dirty").and_then(Value::as_bool) != Some(false)
                })
            });
        let verdict = if stale {
            Verdict::Unknown
        } else {
            self.judge_derived(derived, projects, all, before, path, text, edits)
        };
        let _ = self.call("release", json!({ "snapshot": derived }));
        verdict
    }

    /// [`TsrsOracle::verify_one`]'s reading of the derived snapshot.
    #[allow(clippy::too_many_arguments)]
    fn judge_derived(
        &mut self,
        derived: u64,
        projects: &[Value],
        all: bool,
        before: &[Judged],
        path: &str,
        text: &str,
        edits: &[solid_kernel::Edit],
    ) -> Verdict {
        let shifts = Shifts::new(text, edits);
        // `@internal` (in the text or the edited text): under `stripInternal` the emit leaves
        // the declaration out on both sides while importers still read it, whatever the
        // program's options say (opus-23 round 2). The edited text, not the replacements: an
        // edit can complete the tag across its boundary (`@` before an existing `internal`).
        let mut same = !text.contains("@internal")
            && edited(text, edits).is_some_and(|edited| !edited.contains("@internal"));
        for (project, before) in projects.iter().zip(before) {
            solid_kernel::work::tick();
            let mut entries = Vec::new();
            for method in ["getSyntacticDiagnostics", "getSemanticDiagnostics"] {
                self.stats.diagnostics += 1;
                match self.call(
                    method,
                    json!({ "snapshot": derived, "project": project, "files": [path] }),
                ) {
                    Ok(Value::Array(diagnostics)) => {
                        entries.extend(Diagnosed::of(&diagnostics).all);
                    }
                    _ => return Verdict::Unknown,
                }
            }
            if let Some(code) = verdict(&before.entries, &entries, &shifts) {
                return Verdict::Breaks(code);
            }
            if !same {
                continue;
            }
            let Some(surface) = self.surface(derived, project, path) else {
                return Verdict::Unknown;
            };
            let Ok(Value::Array(names)) = self.call(
                "getSourceFileNames",
                json!({ "snapshot": derived, "project": project }),
            ) else {
                return Verdict::Unknown;
            };
            same = surface.is_some()
                && surface == before.surface
                && names.len() == before.files.len()
                && names
                    .iter()
                    .zip(before.files.iter())
                    .all(|(name, key)| name.as_str().map(config_key).as_ref() == Some(key));
        }
        match (same, all) {
            (false, _) => Verdict::Surface,
            (true, true) => Verdict::Clean,
            (true, false) => Verdict::Unknown,
        }
    }

    /// The semantic diagnostics of the file at `path` in `project` ([`Diagnosed`]): asked once
    /// per run while nothing changed (a configured
    /// project's; an inferred project's change with the files opened). `None`: the request
    /// failed.
    fn diagnostics(&mut self, snapshot: u64, project: &Value, path: &str) -> Option<Reported> {
        let key = project
            .as_str()
            .filter(|id| *id != INFERRED_PROJECT)
            .map(|id| (path.to_owned(), id.to_owned()));
        if let Some(reported) = key.as_ref().and_then(|key| self.memo.diagnostics.get(key)) {
            return Some(std::sync::Arc::clone(reported));
        }
        self.stats.diagnostics += 1;
        let Ok(Value::Array(diagnostics)) = self.call(
            "getSemanticDiagnostics",
            json!({ "snapshot": snapshot, "project": project, "files": [path] }),
        ) else {
            return None;
        };
        let reported = std::sync::Arc::new(Diagnosed::of(&diagnostics));
        if let Some(key) = key {
            self.memo
                .diagnostics
                .insert(key, std::sync::Arc::clone(&reported));
        }
        Some(reported)
    }

    /// The source files of the configured project `id` ([`config_key`]s), listed once per run
    /// while nothing changed and shared by the membership and holders indices. `None`: the
    /// request failed.
    fn source_files(&mut self, snapshot: u64, id: &str) -> Option<std::sync::Arc<Vec<String>>> {
        self.listing(snapshot, id)
            .map(|listing| std::sync::Arc::clone(&listing.keys))
    }

    /// The project `id`'s source files (`getSourceFileNames`, once per project while the memo
    /// lasts), as keys and as the program names them; a project listed is an input of the
    /// batch's answers ([`TsrsOracle::consulted`]).
    fn listing(&mut self, snapshot: u64, id: &str) -> Option<std::sync::Arc<Listing>> {
        self.consulted.insert(id.to_owned());
        if let Some(listing) = self.memo.listings.get(id) {
            return Some(std::sync::Arc::clone(listing));
        }
        let Ok(Value::Array(names)) = self.call(
            "getSourceFileNames",
            json!({ "snapshot": snapshot, "project": id }),
        ) else {
            return None;
        };
        let names: Vec<String> = names
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let listing = std::sync::Arc::new(Listing {
            keys: std::sync::Arc::new(names.iter().map(|name| config_key(name)).collect()),
            names,
        });
        self.memo
            .listings
            .insert(id.to_owned(), std::sync::Arc::clone(&listing));
        Some(listing)
    }

    /// The source files of every program the batch's answers read
    /// ([`TsrsOracle::consulted`]), as they name them, the bundled libraries aside: what
    /// [`TypeReply::inputs`] holds. `None` when a listing failed.
    fn inputs(&mut self, snapshot: u64) -> Option<Vec<String>> {
        let mut ids: Vec<String> = self.consulted.iter().cloned().collect();
        ids.sort_unstable();
        let mut inputs: FxHashSet<String> = FxHashSet::default();
        for id in ids {
            solid_kernel::work::tick();
            let listing = self.listing(snapshot, &id)?;
            for name in &listing.names {
                solid_kernel::work::tick();
                if !name.starts_with("bundled:") && !inputs.contains(name) {
                    inputs.insert(name.clone());
                }
            }
        }
        let mut inputs: Vec<String> = inputs.into_iter().collect();
        inputs.sort_unstable();
        Some(inputs)
    }

    /// The holders index of a batch that asks [`Ask::Rejected`]: every configured project of the
    /// snapshot (the universe's programs opened), its source files (`getSourceFileNames`, once
    /// per project) inverted to the projects holding each path. Built once per batch.
    fn holders_index(
        &mut self,
        snapshot: u64,
        programs: Option<&solid_project::ProgramConfigs>,
        tracked: Option<&FxHashSet<String>>,
    ) -> Holders {
        let mut index = Holders {
            doubt: self.open_failed || programs.is_none(),
            live: programs.is_none_or(|programs| !programs.one_shot),
            ..Holders::default()
        };
        let run: Option<FxHashSet<String>> = programs
            .and_then(|programs| programs.run.as_ref())
            .map(|run| run.iter().map(|config| config_key(config)).collect());
        let by_config: FxHashMap<&str, &str> = self
            .projects
            .iter()
            .filter_map(|(config, project)| Some((config.as_str(), project.get("id")?.as_str()?)))
            .collect();
        // Every listed program config must have been opened.
        if let Some(programs) = programs {
            for config in &programs.programs {
                solid_kernel::work::tick();
                if !by_config.contains_key(config_key(config).as_str()) {
                    index.doubt = true;
                }
            }
        }
        index.run = run.map(|run| {
            by_config
                .iter()
                .filter(|(config, _)| run.contains(**config))
                .map(|(_, id)| (*id).to_owned())
                .collect()
        });
        let mut ids: Vec<String> = by_config.values().map(|id| (*id).to_owned()).collect();
        ids.sort_unstable();
        let unkeyed = programs.map(Unkeyed::of);
        // The first program read through an untracked file, by id, with that file's key.
        let mut unseen: Option<(String, String)> = None;
        for id in ids {
            solid_kernel::work::tick();
            match self.source_files(snapshot, &id) {
                Some(names) => {
                    for key in names.iter() {
                        solid_kernel::work::tick();
                        let key = key.clone();
                        // A program reading a file the host does not track may hold a file
                        // through it unseen: no span is proven unreported.
                        if untracked(&key, tracked) {
                            index.untracked.insert(id.clone());
                            if index.live && unseen.is_none() && index.judges_any(&id) {
                                unseen = Some((id.clone(), key.clone()));
                            }
                        }
                        index.unkeyed |=
                            unkeyed.as_ref().is_none_or(|unkeyed| unkeyed.misses(&key));
                        index.held.entry(key).or_default().push(id.clone());
                    }
                }
                None => index.doubt = true,
            }
            index.listed.insert(id);
        }
        if let Some((id, file)) = unseen {
            self.note_unseen(snapshot, &id, &file);
        }
        index
    }

    /// [`Ask::Accessor`] of a type response.
    fn accessor(&mut self, snapshot: u64, project: &Value, ty: &Value) -> Answer {
        const ANY: u64 = 1;
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::No;
        };
        let flags = ty.get("flags").and_then(Value::as_u64).unwrap_or(0);
        // `any` (or an unresolved import, typed `any`): untyped, not disproven.
        if flags & ANY != 0 {
            return Answer::Unknown;
        }
        if ty.get("aliasSymbol").is_none_or(Value::is_null) {
            return Answer::No;
        }
        let Ok(alias) = self.call(
            "getAliasSymbolOfType",
            json!({ "snapshot": snapshot, "project": project, "objectId": id }),
        ) else {
            return Answer::Unknown;
        };
        let name = alias.get("name").and_then(Value::as_str).unwrap_or("");
        let file = alias
            .pointer("/reference/file/fileName")
            .and_then(Value::as_str)
            .unwrap_or("");
        if ACCESSORS.contains(&name) && solid_declaration(file) {
            Answer::Yes
        } else {
            Answer::No
        }
    }

    /// [`Ask::NeverBlankMember`] of the type response `ty` (a parameter's declared type): the
    /// type of its property `name`, as [`Ask::NeverBlank`]; no such property: no.
    fn never_blank_member(
        &mut self,
        snapshot: u64,
        project: &Value,
        ty: &Value,
        name: &str,
    ) -> Answer {
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::Unknown;
        };
        match self.call(
            "getTypeOfPropertyOfType",
            json!({ "snapshot": snapshot, "project": project, "type": id, "name": name }),
        ) {
            Ok(property) if property.get("id").is_some() => {
                self.never_blank_type(snapshot, project, &property, 0)
            }
            Ok(_) => Answer::No,
            Err(_) => Answer::Unknown,
        }
    }

    /// [`Ask::PrimitiveItemsMember`] of the type response `ty` (a parameter's declared type):
    /// the type of its property `name` (none: no) is an array of primitives
    /// ([`TsrsOracle::primitive_items`]).
    fn primitive_items_member(
        &mut self,
        snapshot: u64,
        project: &Value,
        ty: &Value,
        name: &str,
    ) -> Answer {
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::Unknown;
        };
        match self.call(
            "getTypeOfPropertyOfType",
            json!({ "snapshot": snapshot, "project": project, "type": id, "name": name }),
        ) {
            Ok(property) if property.get("id").is_some() => {
                self.primitive_items(snapshot, project, &property)
            }
            Ok(_) => Answer::No,
            Err(_) => Answer::Unknown,
        }
    }

    /// Whether the type response `ty` holds only arrays of primitives
    /// ([`Ask::PrimitiveItemsMember`]): not `any` or `unknown`, and it, or each member of its
    /// union, is an array type (`isArrayType`: `Array<T>` or `ReadonlyArray<T>`) whose element
    /// type (its first type argument) [`primitive_type`] accepts. Anything else is no: a tuple,
    /// `null`, `undefined`, an object, an intersection, a type parameter.
    fn primitive_items(&mut self, snapshot: u64, project: &Value, ty: &Value) -> Answer {
        let Some(members) = self.union_members(snapshot, project, ty) else {
            return Answer::Unknown;
        };
        if members.is_empty() {
            return Answer::No;
        }
        for member in &members {
            solid_kernel::work::tick();
            let Some(id) = member.get("id").and_then(Value::as_u64) else {
                return Answer::Unknown;
            };
            let flags = member.get("flags").and_then(Value::as_u64).unwrap_or(0);
            // Only an object type can be an array; `any` and `unknown` are no.
            if flags != TYPE_OBJECT {
                return Answer::No;
            }
            match self.call(
                "isArrayType",
                json!({ "snapshot": snapshot, "project": project, "type": id }),
            ) {
                Ok(Value::Bool(true)) => {}
                Ok(Value::Bool(false)) => return Answer::No,
                _ => return Answer::Unknown,
            }
            let Ok(Value::Array(arguments)) = self.call(
                "getTypeArguments",
                json!({ "snapshot": snapshot, "project": project, "type": id }),
            ) else {
                return Answer::Unknown;
            };
            let Some(element) = arguments.first() else {
                return Answer::Unknown;
            };
            let Some(elements) = self.union_members(snapshot, project, element) else {
                return Answer::Unknown;
            };
            if elements.is_empty() {
                return Answer::No;
            }
            for element in &elements {
                solid_kernel::work::tick();
                match primitive_type(element) {
                    Answer::Yes => {}
                    other => return other,
                }
            }
        }
        Answer::Yes
    }

    /// The members of the type response `ty`: a union's (`getTypesOfType`), or `ty` itself.
    /// `None`: a request failed.
    fn union_members(&mut self, snapshot: u64, project: &Value, ty: &Value) -> Option<Vec<Value>> {
        const UNION: u64 = 1 << 27;
        let flags = ty.get("flags").and_then(Value::as_u64).unwrap_or(0);
        if flags & UNION == 0 {
            return Some(vec![ty.clone()]);
        }
        let id = ty.get("id").and_then(Value::as_u64)?;
        match self.call(
            "getTypesOfType",
            json!({ "snapshot": snapshot, "project": project, "objectId": id }),
        ) {
            Ok(Value::Array(members)) => Some(members),
            _ => None,
        }
    }

    /// The checker's intrinsic `number`, `string` and `bigint` types of `project` in
    /// `snapshot`, asked once per snapshot and project ([`TsrsOracle::intrinsics`]).
    fn intrinsic_types(&mut self, snapshot: u64, project: &Value) -> Option<[u64; 3]> {
        let key = (snapshot, project.to_string());
        if let Some(found) = self.intrinsics.get(&key) {
            return Some(*found);
        }
        let mut found = [0u64; 3];
        for (slot, intrinsic) in
            found
                .iter_mut()
                .zip(["getNumberType", "getStringType", "getBigIntType"])
        {
            *slot = self
                .call(
                    intrinsic,
                    json!({ "snapshot": snapshot, "project": project }),
                )
                .ok()
                .and_then(|found| found.get("id").and_then(Value::as_u64))?;
        }
        if self.intrinsics.len() > 64 {
            self.intrinsics.clear();
        }
        self.intrinsics.insert(key, found);
        Some(found)
    }

    /// The type of the symbol response `symbol` as declared (`getTypeOfSymbol`: a property's
    /// declared type, never the type a read of it is narrowed to). `None`: no symbol there
    /// (a member an index signature gives) or a request failed.
    fn declared_type(&mut self, snapshot: u64, project: &Value, symbol: &Value) -> Option<Value> {
        let reference = symbol.get("reference")?;
        self.call(
            "getTypeOfSymbol",
            json!({ "snapshot": snapshot, "project": project, "symbol": reference }),
        )
        .ok()
        .filter(|ty| ty.get("id").is_some())
    }

    /// [`Ask::KeyNames`] of a type response (`called`: [`Ask::KeyNamesCalled`], the return type
    /// of each of its call signatures).
    fn key_names(&mut self, snapshot: u64, project: &Value, ty: &Value, called: bool) -> Answer {
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::Unknown;
        };
        if !called {
            return self.key_names_type(snapshot, project, ty);
        }
        let Ok(Value::Array(signatures)) = self.call(
            "getSignaturesOfType",
            json!({ "snapshot": snapshot, "project": project, "type": id, "kind": 0 }),
        ) else {
            return Answer::Unknown;
        };
        if signatures.is_empty() {
            return Answer::No;
        }
        let mut answer = Answer::Yes;
        for signature in &signatures {
            solid_kernel::work::tick();
            let Some(signature) = signature.get("id").and_then(Value::as_u64) else {
                return Answer::Unknown;
            };
            let Ok(returned) = self.call(
                "getReturnTypeOfSignature",
                json!({ "snapshot": snapshot, "project": project, "objectId": signature }),
            ) else {
                return Answer::Unknown;
            };
            match self.key_names_type(snapshot, project, &returned) {
                Answer::No => return Answer::No,
                Answer::Unknown => answer = Answer::Unknown,
                Answer::Yes => {}
            }
        }
        answer
    }

    /// Whether the type response `ty` admits only keys that name no route F4 reads
    /// ([`Ask::KeyNames`]): not `any` or `unknown`, and each member of it (itself, or a
    /// union's) is `undefined`, `null`, `number`, `bigint`, `boolean`, a number, bigint or
    /// boolean literal (an enum's too), or a string literal (an enum's too) whose value
    /// `inert_key_name` accepts. Anything else is no: `string`, a template literal, a string
    /// mapping, `symbol`, `void`, `never`, an object, an intersection (a branded number), an
    /// enum type that is no union of literals, and an instantiable type whatever its constraint
    /// (a type parameter, `keyof T`, an indexed access, a conditional).
    fn key_names_type(&mut self, snapshot: u64, project: &Value, ty: &Value) -> Answer {
        // Undefined, Null, Number, BigInt, Boolean, NumberLiteral, BigIntLiteral,
        // BooleanLiteral.
        const NAMES_NOTHING: u64 = (1 << 2)
            | (1 << 3)
            | (1 << 6)
            | (1 << 7)
            | (1 << 8)
            | (1 << 11)
            | (1 << 12)
            | (1 << 13);
        const STRING_LITERAL: u64 = 1 << 10;
        const LITERALS: u64 = (1 << 10) | (1 << 11);
        const ENUM_LITERAL: u64 = 1 << 15;
        const UNION: u64 = 1 << 27;
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::Unknown;
        };
        let flags = ty.get("flags").and_then(Value::as_u64).unwrap_or(0);
        let members = if flags & UNION != 0 {
            let Ok(Value::Array(members)) = self.call(
                "getTypesOfType",
                json!({ "snapshot": snapshot, "project": project, "objectId": id }),
            ) else {
                return Answer::Unknown;
            };
            members
        } else {
            vec![ty.clone()]
        };
        if members.is_empty() {
            return Answer::No;
        }
        for member in &members {
            solid_kernel::work::tick();
            // Every type has a kind flag: a response without one is no answer.
            let Some(flags) = member
                .get("flags")
                .and_then(Value::as_u64)
                .filter(|&flags| flags != 0)
            else {
                return Answer::Unknown;
            };
            // An enum's member is a literal, a number's or a string's: read as that literal.
            let flags = if flags & LITERALS != 0 {
                flags & !ENUM_LITERAL
            } else {
                flags
            };
            if flags == STRING_LITERAL {
                match member.get("value").and_then(Value::as_str) {
                    Some(name) if solid_check::types::inert_key_name(name) => {}
                    Some(_) => return Answer::No,
                    None => return Answer::Unknown,
                }
            } else if flags & !NAMES_NOTHING != 0 {
                return Answer::No;
            }
        }
        Answer::Yes
    }

    /// [`Ask::NeverBlank`] of a type response (`called`: [`Ask::NeverBlankCalled`], the return
    /// type of each of its call signatures).
    fn never_blank(&mut self, snapshot: u64, project: &Value, ty: &Value, called: bool) -> Answer {
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::Unknown;
        };
        if !called {
            return self.never_blank_type(snapshot, project, ty, 0);
        }
        let Ok(Value::Array(signatures)) = self.call(
            "getSignaturesOfType",
            json!({ "snapshot": snapshot, "project": project, "type": id, "kind": 0 }),
        ) else {
            return Answer::Unknown;
        };
        if signatures.is_empty() {
            return Answer::No;
        }
        let mut answer = Answer::Yes;
        for signature in &signatures {
            solid_kernel::work::tick();
            let Some(signature) = signature.get("id").and_then(Value::as_u64) else {
                return Answer::Unknown;
            };
            let Ok(returned) = self.call(
                "getReturnTypeOfSignature",
                json!({ "snapshot": snapshot, "project": project, "objectId": signature }),
            ) else {
                return Answer::Unknown;
            };
            match self.never_blank_type(snapshot, project, &returned, 0) {
                Answer::No => return Answer::No,
                Answer::Unknown => answer = Answer::Unknown,
                Answer::Yes => {}
            }
        }
        answer
    }

    /// Whether the type response `ty` admits none of `0`, `-0`, `0n`, `""` and `NaN`
    /// ([`Ask::NeverBlank`]): no primitive `number`, `string` or `bigint` is assignable to it (the
    /// checker's `isTypeAssignableTo`: `{}`, `Object`, a structural interface, a numeric enum),
    /// and each member of it (itself, or a union's) is a boolean, `null`, `undefined`, `void`,
    /// `never`, a symbol, a literal other than those values, or an object type; an
    /// instantiable member (a type parameter, `keyof`, an indexed access, a conditional) by its
    /// base constraint, once (`depth`).
    fn never_blank_type(
        &mut self,
        snapshot: u64,
        project: &Value,
        ty: &Value,
        depth: u8,
    ) -> Answer {
        const ANY_OR_UNKNOWN: u64 = 0b11;
        // Undefined, Null, Boolean, ESSymbol, BooleanLiteral, UniqueESSymbol, Never. Not `void`:
        // a `() => void` may return anything (`0` too).
        const BLANK_FREE: u64 =
            (1 << 2) | (1 << 3) | (1 << 8) | (1 << 9) | (1 << 13) | (1 << 14) | (1 << 18);
        const STRING_LITERAL: u64 = 1 << 10;
        const NUMBER_LITERAL: u64 = 1 << 11;
        const BIGINT_LITERAL: u64 = 1 << 12;
        const NON_PRIMITIVE: u64 = 1 << 17;
        const OBJECT: u64 = 1 << 20;
        // TypeParameter, Index, Substitution, IndexedAccess, Conditional.
        const INSTANTIABLE: u64 = (1 << 19) | (1 << 21) | (1 << 24) | (1 << 25) | (1 << 26);
        const UNION: u64 = 1 << 27;
        let Some(id) = ty.get("id").and_then(Value::as_u64) else {
            return Answer::Unknown;
        };
        let flags = ty.get("flags").and_then(Value::as_u64).unwrap_or(0);
        if flags & ANY_OR_UNKNOWN != 0 {
            return Answer::No;
        }
        // Decided by the checker: a primitive the type admits.
        let Some(intrinsics) = self.intrinsic_types(snapshot, project) else {
            return Answer::Unknown;
        };
        for source in intrinsics {
            solid_kernel::work::tick();
            match self.call(
                "isTypeAssignableTo",
                json!({ "snapshot": snapshot, "project": project, "source": source, "target": id }),
            ) {
                Ok(Value::Bool(false)) => {}
                Ok(Value::Bool(true)) => return Answer::No,
                _ => return Answer::Unknown,
            }
        }
        let members = if flags & UNION != 0 {
            let Ok(Value::Array(members)) = self.call(
                "getTypesOfType",
                json!({ "snapshot": snapshot, "project": project, "objectId": id }),
            ) else {
                return Answer::Unknown;
            };
            members
        } else {
            vec![ty.clone()]
        };
        let mut answer = Answer::Yes;
        for member in &members {
            solid_kernel::work::tick();
            let Some(member_id) = member.get("id").and_then(Value::as_u64) else {
                return Answer::Unknown;
            };
            let flags = member.get("flags").and_then(Value::as_u64).unwrap_or(0);
            let value = member.get("value");
            let verdict = if flags & ANY_OR_UNKNOWN != 0 {
                Answer::No
            } else if flags & INSTANTIABLE != 0 && flags & UNION == 0 {
                if depth > 0 {
                    Answer::No
                } else {
                    match self.call(
                        "getBaseConstraintOfType",
                        json!({ "snapshot": snapshot, "project": project, "type": member_id }),
                    ) {
                        Ok(constraint) if constraint.get("id").is_some() => {
                            self.never_blank_type(snapshot, project, &constraint, depth + 1)
                        }
                        Ok(_) => Answer::No,
                        Err(_) => Answer::Unknown,
                    }
                }
            } else if flags & STRING_LITERAL != 0 {
                match value.and_then(Value::as_str) {
                    Some(text) if !text.is_empty() => Answer::Yes,
                    Some(_) => Answer::No,
                    None => Answer::Unknown,
                }
            } else if flags & NUMBER_LITERAL != 0 {
                match value {
                    // `NaN` and the infinities are strings; only the infinities are truthy.
                    Some(Value::Number(number)) => {
                        if number.as_f64().is_some_and(|number| number != 0.0) {
                            Answer::Yes
                        } else {
                            Answer::No
                        }
                    }
                    Some(Value::String(text)) if text.ends_with("Infinity") => Answer::Yes,
                    Some(_) => Answer::No,
                    None => Answer::Unknown,
                }
            } else if flags & BIGINT_LITERAL != 0 {
                match value.and_then(Value::as_str) {
                    Some(text) => {
                        let digits = text.trim_start_matches('-').trim_end_matches('n');
                        if !digits.is_empty() && digits.bytes().any(|digit| digit != b'0') {
                            Answer::Yes
                        } else {
                            Answer::No
                        }
                    }
                    None => Answer::Unknown,
                }
            } else if flags & !BLANK_FREE == 0 {
                Answer::Yes
            } else if flags & (OBJECT | NON_PRIMITIVE) != 0
                && flags & !(OBJECT | NON_PRIMITIVE) == 0
            {
                // An object type: what is assignable to it of `0` or `""` goes through `Number`'s
                // or `String`'s members, as `number`'s or `string`'s does: decided above.
                Answer::Yes
            } else {
                // `string`, `number`, `bigint`, a computed enum member, a template literal, an
                // intersection, a nested union: not decided here.
                Answer::No
            };
            match verdict {
                Answer::No => return Answer::No,
                Answer::Unknown => answer = Answer::Unknown,
                Answer::Yes => {}
            }
        }
        answer
    }

    /// [`Ask::AcceptsFunction`] of the symbol response at the attribute `name`.
    fn accepts_function(
        &mut self,
        snapshot: u64,
        project: &Value,
        name: &str,
        symbol: &Value,
    ) -> Answer {
        const ANY: u64 = 1;
        const UNKNOWN: u64 = 2;
        const UNION: u64 = 1 << 27;
        // The attribute's own symbol, declared once, by the `JsxAttribute` node.
        if symbol.get("name").and_then(Value::as_str) != Some(name) {
            return Answer::Unknown;
        }
        let Some([declaration]) = symbol
            .get("declarations")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        else {
            return Answer::Unknown;
        };
        let Some((index, file, _)) = declaration.as_str().and_then(node_handle) else {
            return Answer::Unknown;
        };
        let handle = |offset: u32| format!("{}.#{file}", index + offset);
        // The pre-order numbering: the attribute's name is the next node.
        let at_name = self.call(
            "getSymbolAtLocation",
            json!({ "snapshot": snapshot, "project": project, "location": handle(1) }),
        );
        if !matches!(&at_name, Ok(found) if found.get("name").and_then(Value::as_str) == Some(name)
            && found.get("declarations") == symbol.get("declarations"))
        {
            return Answer::Unknown;
        }
        let Ok(contextual) = self.call(
            "getContextualType",
            json!({ "snapshot": snapshot, "project": project, "location": handle(3) }),
        ) else {
            return Answer::Unknown;
        };
        let Some(id) = contextual.get("id").and_then(Value::as_u64) else {
            // No contextual type: TypeScript checks nothing there.
            return Answer::Yes;
        };
        let flags = contextual.get("flags").and_then(Value::as_u64).unwrap_or(0);
        if flags & (ANY | UNKNOWN) != 0 {
            return Answer::Yes;
        }
        let mut types = vec![id];
        if flags & UNION != 0 {
            let Ok(Value::Array(members)) = self.call(
                "getTypesOfType",
                json!({ "snapshot": snapshot, "project": project, "objectId": id }),
            ) else {
                return Answer::Unknown;
            };
            types = members
                .iter()
                .filter_map(|member| member.get("id").and_then(Value::as_u64))
                .collect();
        }
        for ty in types {
            solid_kernel::work::tick();
            match self.call(
                "getSignaturesOfType",
                json!({ "snapshot": snapshot, "project": project, "type": ty, "kind": 0 }),
            ) {
                Ok(Value::Array(signatures)) if !signatures.is_empty() => return Answer::Yes,
                Ok(_) => {}
                Err(_) => return Answer::Unknown,
            }
        }
        Answer::No
    }

    /// [`Ask::ArrayMap`] of a symbol response.
    fn array_map(&mut self, snapshot: u64, project: &Value, symbol: &Value) -> Answer {
        let bundled = |declarations: Option<&Value>| {
            declarations
                .and_then(Value::as_array)
                .is_some_and(|declarations| {
                    !declarations.is_empty()
                        && declarations.iter().all(|declaration| {
                            declaration
                                .as_str()
                                .is_some_and(|text| text.contains("bundled:///libs/lib."))
                        })
                })
        };
        // No symbol: the receiver is `any` or does not resolve (a missing package): untyped,
        // not disproven.
        if symbol.is_null() {
            return Answer::Unknown;
        }
        if symbol.get("name").and_then(Value::as_str) != Some("map")
            || !bundled(symbol.get("declarations"))
        {
            return Answer::No;
        }
        let Some(reference) = symbol.get("reference") else {
            return Answer::No;
        };
        let Ok(parent) = self.call(
            "getParentOfSymbol",
            json!({ "snapshot": snapshot, "project": project, "symbol": reference }),
        ) else {
            return Answer::Unknown;
        };
        let name = parent.get("name").and_then(Value::as_str);
        if matches!(name, Some("Array" | "ReadonlyArray")) && bundled(parent.get("declarations")) {
            Answer::Yes
        } else {
            Answer::No
        }
    }

    /// [`Ask::Declared`] for the symbol at a token (`symbol`, as `getSymbolsAtPositions` gave
    /// it; see the crate documentation): through its aliases (`getAliasedSymbol`), each of
    /// its declarations is in TypeScript's own library or in a file whose verdict
    /// ([`TsrsOracle::declaring`]) is yes. Any no: no. No symbol, no declaration, a failed
    /// request, any unknown verdict: unknown.
    fn declared(
        &mut self,
        snapshot: u64,
        project: &Value,
        symbol: &Value,
        programs: Option<&solid_project::ProgramConfigs>,
        index: &Membership,
    ) -> Answer {
        // `SymbolFlags::Alias`: an import, an `export … from`, an `import * as`.
        const ALIAS: u64 = 1 << 21;
        let alias = |symbol: &Value| {
            symbol
                .get("flags")
                .and_then(Value::as_u64)
                .is_none_or(|flags| flags & ALIAS != 0)
        };
        if symbol.is_null() {
            return Answer::Unknown;
        }
        let resolved;
        let symbol = if alias(symbol) {
            let Some(reference) = symbol.get("reference") else {
                return Answer::Unknown;
            };
            match self.call(
                "getAliasedSymbol",
                json!({ "snapshot": snapshot, "project": project, "symbol": reference }),
            ) {
                Ok(target) if !target.is_null() && !alias(&target) => {
                    resolved = target;
                    &resolved
                }
                _ => return Answer::Unknown,
            }
        } else {
            symbol
        };
        let Some(declarations) = symbol
            .get("declarations")
            .and_then(Value::as_array)
            .filter(|declarations| !declarations.is_empty())
        else {
            return Answer::Unknown;
        };
        let mut answer = Answer::Yes;
        for declaration in declarations {
            solid_kernel::work::tick();
            let Some((_, _, path)) = declaration.as_str().and_then(node_handle) else {
                return Answer::Unknown;
            };
            match self.declaring(snapshot, path, programs, index) {
                Answer::No => return Answer::No,
                Answer::Unknown => answer = Answer::Unknown,
                Answer::Yes => {}
            }
        }
        answer
    }

    /// [`Ask::Declared`]'s verdict on a file holding a declaration (`path`, as tsrs spells it),
    /// once per file while the memo stands. Yes: TypeScript's bundled library (the built-ins,
    /// as the standard describes them), or a file [`Ask::Checked`] answers yes for, that is
    /// no declaration file and holds no `declare` (`solid_project::types::mentions_declare`: an ambient
    /// declaration states what nothing runs). No: a declaration file (`.d.ts`, `.d.mts`,
    /// `.d.cts`, `.d.{ext}.ts`), or a file [`Ask::Checked`] proves unchecked. Unknown
    /// otherwise: a `declare`, its text unread, a doubt about its programs. A `.tsrx` file is
    /// read as [`Ask::Checked`] reads it, and its mapper's virtual TSX must hold no `declare`
    /// nor pragma doubt either (Unknown in a build without the mapper).
    fn declaring(
        &mut self,
        snapshot: u64,
        path: &str,
        programs: Option<&solid_project::ProgramConfigs>,
        index: &Membership,
    ) -> Answer {
        if path.starts_with("bundled:///") {
            return Answer::Yes;
        }
        if let Some(answer) = self.memo.declaring.get(path) {
            return *answer;
        }
        let answer = if declaration_file(path) {
            Answer::No
        } else {
            let key = config_key(path);
            let text = match self.texts.get(&key) {
                Some(text) => Some(std::sync::Arc::clone(text)),
                None => std::fs::read_to_string(path)
                    .ok()
                    .map(std::sync::Arc::<str>::from),
            };
            match text {
                None => Answer::Unknown,
                Some(text) => {
                    let checked = match self.memo.checked.get(path) {
                        Some(answer) => *answer,
                        None => {
                            let answer = self.checked(snapshot, path, &text, programs, index);
                            self.memo.checked.insert(path.to_owned(), answer);
                            answer
                        }
                    };
                    // What the program holds of a `.tsrx` file: its mapper's virtual TSX,
                    // which must hold no `declare` nor pragma doubt either (none without it).
                    let generated = is_mapped(path).then(|| mapped(path, &text, &[]));
                    let doubt = match &generated {
                        None => false,
                        Some(None) => true,
                        Some(Some((virtual_text, _))) => {
                            solid_project::types::mentions_declare(virtual_text)
                                || Pragma::of(virtual_text) == Pragma::Doubt
                        }
                    };
                    match checked {
                        Answer::Yes if doubt || solid_project::types::mentions_declare(&text) => {
                            Answer::Unknown
                        }
                        answer => answer,
                    }
                }
            }
        };
        self.memo.declaring.insert(path.to_owned(), answer);
        answer
    }

    /// Opens the session and its first snapshot with `overlays` (an editor's open documents,
    /// by path, with their texts) before anything is asked, so the programs they belong to
    /// are built while the host prepares the first batch. Does nothing once a snapshot
    /// exists; a failure is kept, as [`TypeOracle::answer`] keeps one.
    pub fn open(&mut self, overlays: &[(String, std::sync::Arc<str>)]) -> Result<(), String> {
        if self.snapshot.is_some() || overlays.is_empty() {
            return Ok(());
        }
        let started = Instant::now();
        let batch = TypeBatch {
            overlays: overlays.to_vec(),
            ..TypeBatch::default()
        };
        let result = self.update(&batch);
        self.stats.busy += started.elapsed();
        if let Err(error) = &result {
            self.failed = Some(error.clone());
            self.client = None;
        }
        result
    }

    fn run(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
        let mut reply = TypeReply::default();
        // The declarations of the edited files before the update (as last seen, or from the
        // previous snapshot), then after: a stale request asks again only if one changed.
        let mut before: FxHashMap<String, Option<u64>> = FxHashMap::default();
        for path in &batch.signatures {
            solid_kernel::work::tick();
            let old = match self.signatures.get(path) {
                Some(old) => *old,
                None => self.signature(path),
            };
            before.insert(path.clone(), old);
        }
        self.update(batch)?;
        let digest = batch.programs.as_ref().map(|programs| programs.digest);
        if !batch.changed.is_empty()
            || !batch.overlays.is_empty()
            || self.open_failed
            || ((self.memo.membership.is_some() || self.memo.holders.is_some())
                && self.memo.digest != digest)
        {
            self.memo = Memo::default();
            // An answer the memo serves was read from a project consulted since it was made.
            self.consulted.clear();
        }
        self.memo.digest = digest;
        let mut changed: FxHashSet<String> = FxHashSet::default();
        for path in &batch.signatures {
            solid_kernel::work::tick();
            let new = self.signature(path);
            self.signatures.insert(path.clone(), new);
            if new.is_none() || before.get(path).copied().flatten() != new {
                changed.insert(path.clone());
            }
        }
        // Every changed file's last signature is now unknown, unless just computed.
        for path in &batch.changed {
            solid_kernel::work::tick();
            if !batch.signatures.contains(path) {
                self.signatures.remove(path);
            }
        }
        // The host's files, keyed as tsrs's paths are, once per batch that reads programs.
        let tracked: Option<FxHashSet<String>> = batch
            .tracked
            .as_ref()
            .map(|files| files.iter().map(|path| config_key(path)).collect());
        // What the snapshot reads of the files the batch carries ([`Ask::Declared`]).
        self.texts.clear();
        for (path, text) in batch
            .requests
            .iter()
            .map(|request| (&request.path, &request.text))
            .chain(batch.overlays.iter().map(|(path, text)| (path, text)))
        {
            solid_kernel::work::tick();
            self.texts
                .insert(config_key(path), std::sync::Arc::clone(text));
        }
        // The membership index, once for the batch, when a file asks it (or asks
        // [`Ask::Declared`], which reads the declaring files' membership).
        let membership = match self.snapshot {
            Some(snapshot)
                if batch.requests.iter().any(|request| {
                    request
                        .questions
                        .iter()
                        .any(|question| reads_membership(question.ask))
                }) =>
            {
                if self.memo.membership.is_none() {
                    let index = self.membership_index(
                        snapshot,
                        batch.programs.as_deref(),
                        tracked.as_ref(),
                    );
                    self.memo.membership = Some(std::sync::Arc::new(index));
                }
                self.memo.membership.clone()
            }
            _ => None,
        };
        // The holders index, once for the batch, when a file asks [`Ask::Rejected`].
        let holders = match self.snapshot {
            Some(snapshot) if asks_rejected(batch) => {
                if self.memo.holders.is_none() {
                    let index =
                        self.holders_index(snapshot, batch.programs.as_deref(), tracked.as_ref());
                    self.memo.holders = Some(std::sync::Arc::new(index));
                }
                self.memo.holders.clone()
            }
            _ => None,
        };
        for request in &batch.requests {
            solid_kernel::work::tick();
            if !request.because.is_empty()
                && !request.because.iter().any(|path| changed.contains(path))
            {
                self.stats.skipped += 1;
                reply.answers.push(None);
                continue;
            }
            self.stats.files += 1;
            self.stats.questions += request.questions.len();
            let answers = self.answer_file(
                &request.path,
                &request.text,
                &request.questions,
                &request.verify,
                batch.programs.as_deref(),
                membership.as_deref(),
                holders.as_deref(),
            );
            for (question, answer) in request.questions.iter().zip(&answers) {
                solid_kernel::work::tick();
                match answer {
                    Answer::Yes => self.stats.yes += 1,
                    Answer::No => self.stats.no += 1,
                    Answer::Unknown => self.stats.unknown += 1,
                }
                if std::env::var_os("SOLID_TYPES_DEBUG").is_some() {
                    eprintln!(
                        "solid-types: {}:{} {} {:?} -> {answer:?}",
                        request.path,
                        question.span.start,
                        question.ask.as_str(),
                        &request.text[question.span.start as usize..question.span.end as usize]
                    );
                }
            }
            // Read through a program holding an untracked file, or one the cache's key does not
            // hold: not kept across runs.
            let volatile = request.questions.iter().any(|question| {
                (reads_membership(question.ask)
                    && membership
                        .as_ref()
                        .is_some_and(|index| index.untracked || index.unkeyed))
                    || (question.ask.reads_diagnostics()
                        && holders
                            .as_ref()
                            .is_some_and(|index| !index.untracked.is_empty() || index.unkeyed))
            });
            if volatile {
                reply.volatile.insert(reply.answers.len());
            }
            reply.answers.push(Some(answers));
        }
        reply.signatures_changed = changed;
        // What the answers read: the disk cache records its state before keeping any. A
        // listing that failed keeps none.
        match self.snapshot.and_then(|snapshot| self.inputs(snapshot)) {
            Some(inputs) => reply.inputs = inputs,
            None => {
                for (index, answers) in reply.answers.iter().enumerate() {
                    if answers.is_some() {
                        reply.volatile.insert(index);
                    }
                }
            }
        }
        reply.read_since = self.since;
        Ok(reply)
    }
}

impl TypeOracle for TsrsOracle {
    fn identity(&self) -> String {
        self.identity.clone()
    }

    fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
        if batch.requests.is_empty() {
            return Ok(TypeReply::default());
        }
        let started = Instant::now();
        self.stats.batches += 1;
        // F4's told keys (`Ask::KeyNames` and its forms) also ask the file's coverage and
        // diagnostics and the declaration's: each request asks those too, and the key's answer
        // is the conjunction.
        let expanded = expand_key_names(batch);
        let result = match &expanded {
            Some((expanded, plans)) => self.run(expanded).map(|mut reply| {
                fold_key_names(&mut reply, plans);
                reply
            }),
            None => self.run(batch),
        };
        self.stats.busy += started.elapsed();
        if let Err(error) = &result {
            // Give up for the process: the next batches answer unknown at once.
            self.failed = Some(error.clone());
            self.client = None;
        }
        result
    }
}

/// For one request of a batch [`expand_key_names`] grew: how many questions it had, and for
/// each told key's question (by index) the indices of the questions its answer also needs.
struct KeyPlan {
    asked: usize,
    keys: Vec<(usize, Vec<usize>)>,
}

/// `batch` with each request asking a told key ([`Ask::is_key_names`]) also asking
/// [`Ask::Checked`], [`Ask::Unreported`] over the whole file and, for a member's or a
/// callee's, [`Ask::Declared`] at its token (each once, the request's own when it asks it
/// already); `None` when no request asks one.
fn expand_key_names(batch: &TypeBatch) -> Option<(TypeBatch, Vec<KeyPlan>)> {
    if !batch.requests.iter().any(|request| {
        request
            .questions
            .iter()
            .any(|question| question.ask.is_key_names())
    }) {
        return None;
    }
    let mut expanded = batch.clone();
    let mut plans = Vec::with_capacity(expanded.requests.len());
    for request in &mut expanded.requests {
        let asked = request.questions.len();
        let mut keys = Vec::new();
        let index_of = |questions: &mut Vec<Question>, question: Question| match questions
            .iter()
            .position(|asked| *asked == question)
        {
            Some(index) => index,
            None => {
                questions.push(question);
                questions.len() - 1
            }
        };
        for index in 0..asked {
            solid_kernel::work::tick();
            let question = request.questions[index];
            if !question.ask.is_key_names() {
                continue;
            }
            let whole = solid_kernel::Span::new(0, request.text.len() as u32);
            let mut needs = vec![
                index_of(&mut request.questions, Question::checked()),
                index_of(
                    &mut request.questions,
                    Question::new(Ask::Unreported, whole),
                ),
            ];
            if question.ask != Ask::KeyNames {
                needs.push(index_of(
                    &mut request.questions,
                    Question::new(Ask::Declared, question.span),
                ));
            }
            keys.push((index, needs));
        }
        plans.push(KeyPlan { asked, keys });
    }
    Some((expanded, plans))
}

/// The answers of a batch [`expand_key_names`] grew, back to its own questions: each told
/// key's answer is yes only where it and each question it needs answer yes, no where one
/// answers no, unknown otherwise.
fn fold_key_names(reply: &mut TypeReply, plans: &[KeyPlan]) {
    for (answers, plan) in reply.answers.iter_mut().zip(plans) {
        let Some(answers) = answers else {
            continue;
        };
        for (index, needs) in &plan.keys {
            let mut folded = answers[*index];
            for &need in needs {
                folded = match (folded, answers[need]) {
                    (Answer::No, _) | (_, Answer::No) => Answer::No,
                    (Answer::Yes, Answer::Yes) => Answer::Yes,
                    _ => Answer::Unknown,
                };
            }
            answers[*index] = folded;
        }
        answers.truncate(plan.asked);
    }
}

/// Whether the program reads `path` through a content mapper (a `.tsrx` file): its questions'
/// positions are mapped into the virtual text ([`mapped`]).
fn is_mapped(path: &str) -> bool {
    path.ends_with(".tsrx")
}

/// For a `.tsrx` file, the virtual TSX its content mapper serves for `text` (what the program
/// holds, `solid_tsrx_mapper::transform_tsrx`'s text) and each question's start in it (`None`:
/// generated, or no verbatim run copies the token whole). `None` for any other file, and for
/// `.tsrx` in a build without it.
#[cfg(feature = "tsrx")]
fn mapped(path: &str, text: &str, questions: &[Question]) -> Option<(String, Vec<Option<u32>>)> {
    if !is_mapped(path) {
        return None;
    }
    let spans: Vec<(u32, u32)> = questions
        .iter()
        .map(|question| (question.span.start, question.span.end))
        .collect();
    Some(solid_tsrx_mapper::virtual_starts(path, text, &spans))
}

#[cfg(not(feature = "tsrx"))]
fn mapped(_: &str, _: &str, _: &[Question]) -> Option<(String, Vec<Option<u32>>)> {
    None
}

/// The project id tsrs gives its inferred project (files no config holds).
const INFERRED_PROJECT: &str = "/dev/null/inferred";

/// [`TsrsOracle`]'s answers kept for the run (see its `memo` field).
#[derive(Default)]
struct Memo {
    /// The universe's digest the membership answers were read under.
    digest: Option<u128>,
    membership: Option<std::sync::Arc<Membership>>,
    holders: Option<std::sync::Arc<Holders>>,
    /// Each configured project's source files, by id ([`TsrsOracle::source_files`]).
    listings: FxHashMap<String, std::sync::Arc<Listing>>,
    checked: FxHashMap<String, Answer>,
    /// [`Ask::Declared`]'s verdict on each declaring file, by its path as tsrs spells it
    /// ([`TsrsOracle::declaring`]).
    declaring: FxHashMap<String, Answer>,
    /// By (file, configured project id): each code's diagnostics' starts, sorted.
    diagnostics: FxHashMap<(String, String), Reported>,
}

/// A project's source files ([`TsrsOracle::listing`]).
struct Listing {
    /// As [`config_key`] spells them.
    keys: std::sync::Arc<Vec<String>>,
    /// As the program names them.
    names: Vec<String>,
}

/// A file's semantic diagnostics, indexed once: each code's starts (UTF-16), sorted.
type Reported = std::sync::Arc<Diagnosed>;

/// A file's semantic diagnostics in one program, as `getSemanticDiagnostics` lists them
/// (sorted by position, a diagnostic repeated with the same position and text listed once).
#[derive(Debug, Default)]
struct Diagnosed {
    /// Each code's starts (UTF-16), sorted ([`Ask::Rejected`]).
    by_code: FxHashMap<u64, Vec<u64>>,
    /// Every start, sorted ([`Ask::Reported`]).
    starts: Vec<u64>,
    /// Each diagnostic as [`Ask::Verify`] compares them ([`Entry`]).
    all: Vec<Entry>,
}

impl Diagnosed {
    fn of(diagnostics: &[Value]) -> Diagnosed {
        let mut out = Diagnosed::default();
        for diagnostic in diagnostics {
            solid_kernel::work::tick();
            let Some(code) = diagnostic.get("code").and_then(Value::as_u64) else {
                continue;
            };
            let pos = diagnostic.get("pos").and_then(Value::as_u64);
            if let Some(pos) = pos {
                out.by_code.entry(code).or_default().push(pos);
                out.starts.push(pos);
            }
            let mut message = String::new();
            message_of(diagnostic, &mut message);
            out.all.push((code, message, pos));
        }
        for starts in out.by_code.values_mut() {
            solid_kernel::work::tick();
            starts.sort_unstable();
        }
        out.starts.sort_unstable();
        out
    }
}

/// A diagnostic's text, then each of its message chain's (depth first), one per line, indented
/// by depth: what tells two diagnostics of one code apart (the types they name).
fn message_of(diagnostic: &Value, out: &mut String) {
    fn walk(diagnostic: &Value, depth: usize, out: &mut String) {
        solid_kernel::work::tick();
        if depth > 0 {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', depth));
        }
        out.push_str(diagnostic.get("text").and_then(Value::as_str).unwrap_or(""));
        if depth < 64
            && let Some(Value::Array(chain)) = diagnostic.get("messageChain")
        {
            for next in chain {
                walk(next, depth + 1, out);
            }
        }
    }
    walk(diagnostic, 0, out);
}

/// What [`Ask::Verify`] answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Nothing new in any program, and those are all the programs that can hold the file.
    Clean,
    /// A program reports this code where the original has no such diagnostic.
    Breaks(u64),
    /// Nothing new in the file, but its declarations or the program's files changed: another
    /// file may break (unknown).
    Surface,
    Unknown,
}

/// Whether a declaration emit's `text` drops a type another file can still read: it names a
/// `private` member (a TS `private` property, method, accessor or constructor parameter
/// property, a JSDoc `@private` in JavaScript, a private constructor), which `.d.ts` prints
/// without its type while `new A()["x"]` in an importer is typed (opus-23 round 2, B1). A
/// `private` anywhere in the text counts (a comment's word too: conservative); an ECMAScript
/// `#private` field, which the emit prints as `#private;` and nothing outside reads, does not.
fn lossy_emit(text: &str) -> bool {
    let bytes = text.as_bytes();
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$';
    starts_of(bytes, b"private").any(|at| {
        let before = at.checked_sub(1).map(|at| bytes[at]);
        let after = bytes.get(at + 7).copied();
        !before.is_some_and(|byte| word(byte) || byte == b'#') && !after.is_some_and(word)
    })
}

/// The starts of `needle` in `haystack`.
fn starts_of<'h>(haystack: &'h [u8], needle: &'h [u8]) -> impl Iterator<Item = usize> + 'h {
    haystack
        .windows(needle.len())
        .enumerate()
        .filter(move |(_, window)| *window == needle)
        .map(|(at, _)| at)
}

/// The most [`Ask::Verify`] questions typed per file in a batch (each an overlay of the file
/// and a check of it): the others are unknown, their fixes withheld. A rule that offers one fix
/// per element (`solid/style-prop`) would otherwise cost a check of the whole file per element.
pub const MAX_VERIFIED: usize = 8;

/// A diagnostic as [`Ask::Verify`] compares them: its code, its message (the top-level text,
/// then each message of its chain, depth first), its start (`None`: no position).
type Entry = (u64, String, Option<u64>);

/// What [`Ask::Verify`] compares of a file in one program, before and after the edits
/// ([`TsrsOracle::judged`]).
struct Judged {
    /// Its syntactic and semantic diagnostics.
    entries: Vec<Entry>,
    /// Its declaration surface ([`TsrsOracle::surface`]; `None`: the emit is lossy).
    surface: Option<u64>,
    /// The program's source files ([`config_key`]s), in order.
    files: std::sync::Arc<Vec<String>>,
}

/// `text` with `edits` (sorted, as a suggestion holds them) applied; `None` when they overlap,
/// run past the text or split a character.
fn edited(text: &str, edits: &[solid_kernel::Edit]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for edit in edits {
        let (start, end) = (edit.span.start as usize, edit.span.end as usize);
        if start < at || end < start {
            return None;
        }
        out.push_str(text.get(at..start)?);
        text.get(start..end)?;
        out.push_str(&edit.replacement);
        at = end;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}

/// Where a diagnostic is, for [`verdict`]: a start outside every edit, in the edited text's
/// UTF-16 offsets (the original's moved by the edits before it), or inside an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Anchor {
    At(u64),
    Edit,
    Nowhere,
}

/// The edits in UTF-16 offsets: each one's start and end in the original text and the length of
/// its replacement.
struct Shifts(Vec<(u64, u64, u64)>);

impl Shifts {
    /// Each edit trimmed to its core first: the bytes its replacement shares with the text it
    /// replaces at either end are left out (`const b` → `/* c */ const b` inserts the comment
    /// only), so a diagnostic there is anchored as one outside every edit, the text around it
    /// being the same. Only what an edit really rewrites hides where an error went.
    fn new(text: &str, edits: &[solid_kernel::Edit]) -> Shifts {
        let cores: Vec<(u32, u32, &str)> = edits
            .iter()
            .map(|edit| {
                let (start, end) = (edit.span.start as usize, edit.span.end as usize);
                let old = &text[start..end];
                let new = edit.replacement.as_str();
                let mut prefix = old
                    .bytes()
                    .zip(new.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                while !old.is_char_boundary(prefix) {
                    prefix -= 1;
                }
                let mut suffix = old[prefix..]
                    .bytes()
                    .rev()
                    .zip(new[prefix..].bytes().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                while !old.is_char_boundary(old.len() - suffix) {
                    suffix -= 1;
                }
                (
                    (start + prefix) as u32,
                    (end - suffix) as u32,
                    &new[prefix..new.len() - suffix],
                )
            })
            .collect();
        let bytes: Vec<u32> = cores
            .iter()
            .flat_map(|&(start, end, _)| [start, end])
            .collect();
        let units = utf16_offsets(text, &bytes);
        Shifts(
            cores
                .iter()
                .zip(units.chunks(2))
                .map(|(&(_, _, replacement), range)| {
                    (
                        u64::from(range[0]),
                        u64::from(range[1]),
                        replacement.encode_utf16().count() as u64,
                    )
                })
                .collect(),
        )
    }

    /// The anchor of a start in the original text.
    fn before(&self, pos: Option<u64>) -> Anchor {
        let Some(pos) = pos else {
            return Anchor::Nowhere;
        };
        let mut delta: i64 = 0;
        for &(start, end, length) in &self.0 {
            if pos < start {
                break;
            }
            if pos < end {
                return Anchor::Edit;
            }
            delta += length as i64 - (end - start) as i64;
        }
        Anchor::At((pos as i64 + delta) as u64)
    }

    /// The anchor of a start in the edited text.
    fn after(&self, pos: Option<u64>) -> Anchor {
        let Some(pos) = pos else {
            return Anchor::Nowhere;
        };
        let mut delta: i64 = 0;
        for &(start, end, length) in &self.0 {
            let moved = (start as i64 + delta) as u64;
            if pos < moved {
                break;
            }
            if pos < moved + length {
                return Anchor::Edit;
            }
            delta += length as i64 - (end - start) as i64;
        }
        Anchor::At(pos)
    }
}

/// Whether the edited text's diagnostics (`after`) are, as a multiset of (code, message,
/// anchor), among the original's (`before`): `None` when they are, the code of the first that
/// is not otherwise. The anchor tells a diagnostic the edit moved from a new one with the same
/// text elsewhere (a fix that removes one error and makes another just like it). `tsrs` lists
/// a file's diagnostics sorted by position and drops only exact repeats (same position, text
/// and related information), so two equal texts at two places are two entries on both sides.
/// A diagnostic of the edited text that starts inside an edit's core ([`Shifts::new`]: what it
/// rewrites, the text it keeps at either end aside) is always new: within it nothing tells an
/// error the edit kept from one it moved (one replacement that fixes the error on its first
/// line and makes the same on its second), so none is matched there.
fn verdict(before: &[Entry], after: &[Entry], shifts: &Shifts) -> Option<u64> {
    let mut held: FxHashMap<(u64, &str, Anchor), usize> = FxHashMap::default();
    for (code, message, pos) in before {
        solid_kernel::work::tick();
        let anchor = shifts.before(*pos);
        if matches!(anchor, Anchor::Edit) {
            continue;
        }
        *held.entry((*code, message.as_str(), anchor)).or_default() += 1;
    }
    for (code, message, pos) in after {
        solid_kernel::work::tick();
        let anchor = shifts.after(*pos);
        if matches!(anchor, Anchor::Edit) {
            return Some(*code);
        }
        match held.get_mut(&(*code, message.as_str(), anchor)) {
            Some(count) if *count > 0 => *count -= 1,
            _ => return Some(*code),
        }
    }
    None
}

/// A batch's index for [`Ask::Checked`] ([`TsrsOracle::membership_index`]).
#[derive(Default)]
struct Membership {
    /// The listed projects that check JavaScript.
    projects: Vec<ProjectInfo>,
    /// Their indices by project id.
    by_id: FxHashMap<String, usize>,
    /// Some of them reads a file the host does not track ([`untracked`]).
    untracked: bool,
    /// Some of them reads a file the disk cache's key does not hold ([`Unkeyed`]).
    unkeyed: bool,
    /// Whether the host may never hear an edit of such a file
    /// ([`solid_project::ProgramConfigs::one_shot`] not set): it is then a doubt.
    live: bool,
    /// Per source file ([`config_key`]): the indices of those projects holding it.
    held: FxHashMap<String, Vec<usize>>,
    /// The listed configs ([`config_key`]).
    listed: FxHashSet<String>,
    /// A listed config not opened, a project not read, or the configs not opened at all: no
    /// file is proven unchecked.
    doubt: bool,
}

/// A batch's index for [`Ask::Rejected`] ([`TsrsOracle::holders_index`]).
#[derive(Default)]
struct Holders {
    /// Per source file ([`config_key`]): the ids of the configured projects holding it.
    held: FxHashMap<String, Vec<String>>,
    /// The ids of the configured projects listed.
    listed: FxHashSet<String>,
    /// No universe, a program config not opened, or a listing failed: no span is proven
    /// unreported.
    doubt: bool,
    /// The ids of the projects that read a file the host does not track ([`untracked`]).
    untracked: FxHashSet<String>,
    /// Some project reads a file the disk cache's key does not hold ([`Unkeyed`]).
    unkeyed: bool,
    /// Whether the host may never hear an edit of such a file
    /// ([`solid_project::ProgramConfigs::one_shot`] not set): they are then a doubt.
    live: bool,
    /// The ids of the projects the workspace's builds type-check
    /// (`solid_project::ProgramConfigs::run`): with a file's default project, its judges.
    /// `None`: every project judges.
    run: Option<FxHashSet<String>>,
}

impl Holders {
    /// Whether the project `id` judges every file: one a build type-checks (every one when that
    /// cannot be told). Another judges only the files it is the default project of.
    fn judges_any(&self, id: &str) -> bool {
        self.run.as_ref().is_none_or(|run| run.contains(id))
    }

    /// Whether the project `id` judges a file whose default project is `default`: its default
    /// project, or one a build type-checks (every one when that cannot be told).
    fn judges(&self, id: &str, default: &Value) -> bool {
        default.as_str() == Some(id) || self.run.as_ref().is_none_or(|run| run.contains(id))
    }
}

/// Whether a program's source file (`key`, [`config_key`]) is one the host does not track: a
/// module outside `node_modules` and outside the host's files (`tracked`; none given: every one
/// counts as untracked). A module is any source file but a declaration file
/// ([`solid_project::is_declaration_name`], the rule the universe's walk reads them by) and a
/// JSON one, whatever its extension (a `.mjs`, a `.tsrx` or another content mapper's file):
/// those two are read whole into the disk cache's key
/// ([`solid_project::ProgramConfigs::digest`]). A file under `node_modules` is in the key by
/// its state on disk (the outside inputs' manifest, `solid_project::types`).
fn untracked(key: &str, tracked: Option<&FxHashSet<String>>) -> bool {
    let name = key.rsplit('/').next().unwrap_or(key);
    !solid_project::is_declaration_name(name)
        && !ends_with_ignoring_case(name, ".json")
        && !key.starts_with("bundled:")
        && !key.split('/').any(|segment| segment == "node_modules")
        && tracked.is_none_or(|tracked| !tracked.contains(key))
}

/// Where the disk cache's key ([`solid_project::ProgramConfigs::digest`]) holds no file: outside
/// the searched roots, and in the cache directories the search skipped (#158). A program's
/// file there (a declaration file a relative import reaches outside the repository, a module
/// in a skipped cache) may appear or change unseen, so an answer read through it is not kept.
/// A file under any `node_modules` directory (an installed package's, or one a relative import
/// reaches in the sources) is held otherwise, by the outside inputs' manifest
/// (`solid_project::types`, *Outside inputs*: its contents, its package's `package.json`, and
/// the `node_modules` listings above every program file, checked before an answer is taken);
/// the bundled libraries by the oracle's identity. No lockfile stands in for them (#164).
struct Unkeyed {
    /// The searched roots, as [`config_key`] spells paths.
    searched: Vec<String>,
    /// The cache directories, likewise.
    caches: Vec<String>,
}

impl Unkeyed {
    fn of(programs: &solid_project::ProgramConfigs) -> Unkeyed {
        Unkeyed {
            searched: programs
                .searched
                .iter()
                .map(|root| config_key(root))
                .collect(),
            caches: programs
                .caches
                .iter()
                .map(|cache| config_key(cache))
                .collect(),
        }
    }

    /// Whether the disk cache's key misses the file `key` ([`config_key`]): it lies where the
    /// key holds nothing.
    fn misses(&self, key: &str) -> bool {
        let within = |prefixes: &[String]| {
            prefixes.iter().any(|prefix| {
                key.starts_with(prefix.trim_end_matches('/')) && {
                    let rest = &key[prefix.trim_end_matches('/').len()..];
                    rest.is_empty() || rest.starts_with('/')
                }
            })
        };
        !key.starts_with("bundled:")
            && !key.split('/').any(|segment| segment == "node_modules")
            && (!within(&self.searched) || within(&self.caches))
    }
}

/// Whether an answer to `ask` reads the batch's membership index ([`Ask::Checked`], and
/// [`Ask::Declared`] for the declaring files).
fn reads_membership(ask: Ask) -> bool {
    matches!(ask, Ask::Checked | Ask::Declared)
}

/// Whether TypeScript reads `path` as a declaration file (`isDeclarationFileName`): a
/// `.d.ts`, `.d.mts` or `.d.cts`, or a `.ts` whose name holds `.d.` (an arbitrary extension's
/// declarations, `styles.d.css.ts`). Read loosely (any of the three endings with `.d.` in the
/// name, ASCII case aside): one more file taken for a declaration file only silences.
fn declaration_file(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    (lower.ends_with(".ts") || lower.ends_with(".mts") || lower.ends_with(".cts"))
        && lower.contains(".d.")
}

/// Whether a request of `batch` asks a question the file's semantic diagnostics answer
/// ([`Ask::reads_diagnostics`]: [`Ask::Rejected`], [`Ask::Reported`], [`Ask::Verify`]).
fn asks_rejected(batch: &TypeBatch) -> bool {
    batch.requests.iter().any(|request| {
        request
            .questions
            .iter()
            .any(|question| question.ask.reads_diagnostics())
    })
}

/// A file's `// @ts-check` and `// @ts-nocheck` pragmas, as [`TsrsOracle::checked`] reads them
/// from its text: the line comments before its first token (after a `#!` line), the last
/// one winning, as TypeScript reads them (`solid_semantic::pragmas`, which reads the parsed
/// file's comments; the oracle has the text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pragma {
    None,
    /// The last is a canonical `// @ts-check` (TypeScript 6 and 7 read it alike).
    Check,
    /// The last is `// @ts-nocheck`, or a pragma is spelled so TypeScript versions may read it
    /// apart, or the leading comments hold a character this scan does not read as TypeScript's
    /// scanner does (a non-ASCII space).
    Doubt,
}

impl Pragma {
    fn of(text: &str) -> Pragma {
        use solid_syntax::comments::{ts_check_canonical, ts_check_like, ts_check_pragma};
        let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
        if rest.starts_with("#!") {
            rest = rest.find(['\n', '\r']).map_or("", |end| &rest[end..]);
        }
        let mut last = None;
        let mut doubt = false;
        loop {
            solid_kernel::work::tick();
            let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if let Some(body) = trimmed.strip_prefix("//") {
                let end = body
                    .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                    .unwrap_or(body.len());
                let comment = &body[..end];
                doubt |= ts_check_like(comment) && ts_check_canonical(comment).is_none();
                if let Some(check) = ts_check_pragma(comment) {
                    last = Some(check);
                }
                rest = &body[end..];
            } else if let Some(body) = trimmed.strip_prefix("/*") {
                let Some(end) = body.find("*/") else {
                    break;
                };
                rest = &body[end + 2..];
            } else {
                // TypeScript skips the vertical tab and U+FEFF as spaces between comments
                // (`isWhiteSpaceLike`), which `is_ascii_whitespace` and `char::is_whitespace`
                // do not hold: read as a doubt (never proven unchecked), not as a pragma
                // (this change only withdraws answers).
                doubt |= trimmed.starts_with(|c: char| {
                    (!c.is_ascii() && c.is_whitespace()) || c == '\u{b}' || c == '\u{feff}'
                });
                break;
            }
        }
        match (doubt, last) {
            (true, _) | (false, Some(false)) => Pragma::Doubt,
            (false, Some(true)) => Pragma::Check,
            (false, None) => Pragma::None,
        }
    }
}

/// What [`Ask::Checked`] reads of a configured project, from its snapshot response.
/// A node handle as tsrs answers it (7.1.0-rc.2, TypeScript 7.1's API):
/// `{index}.{kind}.#{sourceFileId}.{path}`, as its index in the file's pre-order numbering, its
/// source file's node id (one exact AST) and its path (which may hold dots). A request names
/// a node as `{index}.#{sourceFileId}`.
fn node_handle(handle: &str) -> Option<(u32, u64, &str)> {
    let mut parts = handle.splitn(4, '.');
    let index = parts.next()?.parse().ok()?;
    let _kind = parts.next()?;
    let file = parts.next()?.strip_prefix('#')?.parse().ok()?;
    Some((index, file, parts.next()?))
}

/// The handles of the projects a session reported, by `id`: requests name a project by its
/// handle (tsrs 7.1.0-rc.2, TypeScript 7.1's API), this oracle by its `id`. A handle names one
/// project's lifetime across snapshot clones and is never reused, so the handle a snapshot
/// reported is the one asked with it; a project a snapshot did not list (an unchanged one) has
/// the latest handle reported for its `id`. A stale handle names no project in the snapshot:
/// the request fails and its answer is unknown, never another project's.
#[derive(Default)]
struct ProjectHandles {
    latest: FxHashMap<String, u64>,
    by_snapshot: FxHashMap<(u64, String), u64>,
}

impl ProjectHandles {
    fn of(&self, snapshot: Option<u64>, id: &str) -> Option<u64> {
        snapshot
            .and_then(|snapshot| self.by_snapshot.get(&(snapshot, id.to_owned())))
            .or_else(|| self.latest.get(id))
            .copied()
    }

    fn record(&mut self, snapshot: Option<u64>, project: &Value) {
        let (Some(id), Some(handle)) = (
            project.get("id").and_then(Value::as_str),
            project.get("handle").and_then(Value::as_u64),
        ) else {
            return;
        };
        self.latest.insert(id.to_owned(), handle);
        if let Some(snapshot) = snapshot {
            self.by_snapshot.insert((snapshot, id.to_owned()), handle);
        }
    }

    /// A `createSnapshot` or `updateSnapshot` response: the projects it lists, in its snapshot.
    fn listed(&mut self, response: &Value) {
        let snapshot = response.get("snapshot").and_then(Value::as_u64);
        if let Some(Value::Array(projects)) = response.get("projects") {
            for project in projects {
                self.record(snapshot, project);
            }
        }
    }

    /// A `getDefaultProjectForFile` response, in the snapshot it was asked in.
    fn read(&mut self, snapshot: Option<u64>, project: &Value) {
        self.record(snapshot, project);
    }

    fn release(&mut self, snapshot: Option<u64>) {
        if let Some(snapshot) = snapshot {
            self.by_snapshot.retain(|(at, _), _| *at != snapshot);
        }
    }
}

struct ProjectInfo {
    id: String,
    /// Its config ([`config_key`]).
    config: String,
    checks_js: bool,
    no_check: bool,
    /// A config error other than TS18003 (no inputs: a solution's own `files: []`).
    errors: bool,
    dirty: bool,
    /// It has project references: a file is its own only as a root.
    referenced: bool,
    /// Its root files ([`config_key`]).
    roots: FxHashSet<String>,
    /// Only extended by other configs ([`solid_project::ProgramConfigs::bases`]).
    base: bool,
    /// It reads a file the host does not track ([`untracked`]).
    untracked: bool,
}

impl ProjectInfo {
    fn of(project: &Value) -> Option<ProjectInfo> {
        let id = project.get("id")?.as_str()?.to_owned();
        let config = config_key(project.get("configFileName")?.as_str()?);
        let line = project.get("parsedCommandLine")?;
        let option = |name: &str| line.get("options")?.get(name)?.as_bool();
        let referenced = line
            .get("projectReferences")
            .and_then(Value::as_array)
            .is_some_and(|references| !references.is_empty());
        Some(ProjectInfo {
            id,
            config,
            checks_js: option("checkJs") == Some(true),
            no_check: option("noCheck") == Some(true),
            errors: line
                .get("errors")
                .and_then(Value::as_array)
                .is_some_and(|errors| {
                    errors
                        .iter()
                        .any(|error| error.get("code").and_then(Value::as_u64) != Some(18003))
                }),
            dirty: project.get("dirty").and_then(Value::as_bool) != Some(false),
            referenced,
            roots: line
                .get("fileNames")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(config_key)
                .collect(),
            base: false,
            untracked: false,
        })
    }
}

/// How a config's path is compared with the paths tsrs reports: normalized, and case-folded
/// where the file system folds case (macOS, Windows).
fn config_key(path: &str) -> String {
    let path = solid_project::normalize_path(path);
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        path.to_lowercase()
    } else {
        path
    }
}

/// Whether `name` ends with `suffix`, ASCII case aside.
fn ends_with_ignoring_case(name: &str, suffix: &str) -> bool {
    name.len() >= suffix.len()
        && name.as_bytes()[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

/// The UTF-16 code-unit offsets of the UTF-8 byte offsets `bytes` in `text` (each clamped to
/// its length), in one pass over the text: sorted once, then swept (O(text + n log n), not a
/// prefix scan per offset).
fn utf16_offsets(text: &str, bytes: &[u32]) -> Vec<u32> {
    if text.is_ascii() {
        return bytes
            .iter()
            .map(|&byte| byte.min(text.len() as u32))
            .collect();
    }
    let mut order: Vec<usize> = (0..bytes.len()).collect();
    order.sort_unstable_by_key(|&at| bytes[at]);
    let mut out = vec![0; bytes.len()];
    let mut chars = text.char_indices().peekable();
    let mut units = 0u32;
    for at in order {
        solid_kernel::work::tick();
        let target = (bytes[at] as usize).min(text.len());
        while let Some(&(byte, c)) = chars.peek() {
            solid_kernel::work::tick();
            if byte >= target {
                break;
            }
            units += c.len_utf16() as u32;
            chars.next();
        }
        out[at] = units;
    }
    out
}

/// A hash of what the type layer's answers depend on outside the project's source texts
/// (D12): the oracle's identity, the content of `paths` (the host's configuration files: every
/// `tsconfig*.json`/`jsconfig.json`/`package.json`, the lockfile, the `.d.ts` files of the
/// project), and the set of the project's source files (`files`, by path: a file added or
/// removed can change what an import resolves to).
pub fn environment(identity: &str, paths: &[std::path::PathBuf], files: &[&str]) -> u128 {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    hasher.update(identity.as_bytes());
    let mut files = files.to_vec();
    files.sort_unstable();
    for file in files {
        solid_kernel::work::tick();
        hasher.update(file.as_bytes());
        hasher.update(&[0]);
    }
    let mut paths: Vec<&std::path::PathBuf> = paths.iter().collect();
    paths.sort();
    for path in paths {
        solid_kernel::work::tick();
        hasher.update(path.to_string_lossy().as_bytes());
        hasher.update(&[0]);
        if let Ok(bytes) = std::fs::read(path) {
            hasher.update(&xxhash_rust::xxh3::xxh3_64(&bytes).to_le_bytes());
        }
    }
    hasher.digest128()
}

/// Whether `name` (a file name) is one [`environment`] reads: a TypeScript or JavaScript
/// configuration, a lockfile, a declaration file ([`solid_project::is_declaration_name`]).
pub fn is_environment_file(name: &str) -> bool {
    (name.starts_with("tsconfig") && name.ends_with(".json"))
        || name == "jsconfig.json"
        || matches!(
            name,
            "package.json"
                | "pnpm-lock.yaml"
                | "package-lock.json"
                | "yarn.lock"
                | "bun.lock"
                | "bun.lockb"
        )
        || solid_project::is_declaration_name(name)
}

/// TypeScript 7's `TypeFlags.Object`.
const TYPE_OBJECT: u64 = 1 << 20;

/// Whether the type response `ty`, a member of an array's element type (no union), is a
/// primitive ([`Ask::PrimitiveItemsMember`]): its flags are exactly one of `string`,
/// `number`, `bigint`, `boolean`, `null`, `undefined`, or a string, number, bigint or boolean
/// literal: yes. Anything else no: `any`, `unknown`, an enum or an enum's literal (its flags
/// hold `EnumLiteral` beside the literal's), `symbol`, `void`, `never`, a template literal, a
/// string mapping, an object (`String`, `{}`, `object`), an intersection (a branded
/// `string & { … }`, a primitive at runtime, but not one flag), a type parameter or another
/// instantiable type whatever its constraint. A response without flags: unknown.
fn primitive_type(ty: &Value) -> Answer {
    // Undefined, Null, String, Number, BigInt, Boolean, StringLiteral, NumberLiteral,
    // BigIntLiteral, BooleanLiteral.
    const PRIMITIVES: [u64; 10] = [
        1 << 2,
        1 << 3,
        1 << 5,
        1 << 6,
        1 << 7,
        1 << 8,
        1 << 10,
        1 << 11,
        1 << 12,
        1 << 13,
    ];
    match ty.get("flags").and_then(Value::as_u64) {
        None | Some(0) => Answer::Unknown,
        Some(flags) if PRIMITIVES.contains(&flags) => Answer::Yes,
        Some(_) => Answer::No,
    }
}

/// [`Ask::Any`] of a type response: `any` yes, another type no, no type unknown.
fn any(ty: &Value) -> Answer {
    const ANY: u64 = 1;
    if ty.get("id").and_then(Value::as_u64).is_none() {
        return Answer::Unknown;
    }
    if ty.get("flags").and_then(Value::as_u64).unwrap_or(0) & ANY != 0 {
        Answer::Yes
    } else {
        Answer::No
    }
}

/// The identifier ending at byte `end` of `text` ([`Ask::NeverBlankMember`]'s property name):
/// none when it is empty or written with an escape.
fn member_name(text: &str, end: usize) -> Option<&str> {
    let before = text.get(..end)?;
    let start = before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c == '_' || c == '$' || c.is_alphanumeric())
        .last()
        .map(|(at, _)| at)?;
    let name = &before[start..];
    (!name.starts_with(|c: char| c.is_ascii_digit()) && !before[..start].ends_with('\\'))
        .then_some(name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn member_name_reads_the_identifier_ending_the_span() {
        let text =
            "function A(props: P) { return props.open && props.$x_1 && props.\\u0061 && p.1; }";
        let end = |needle: &str| text.find(needle).unwrap() + needle.len();
        assert_eq!(member_name(text, end("props.open")), Some("open"));
        assert_eq!(member_name(text, end("props.$x_1")), Some("$x_1"));
        assert_eq!(member_name(text, end("\\u0061")), None);
        assert_eq!(member_name(text, end("p.1")), None);
        assert_eq!(member_name(text, end("props.open ")), None);
        assert_eq!(member_name(text, text.len() + 1), None);
    }

    // rule: event-handlers
    #[test]
    fn any_answers() {
        use serde_json::json;
        assert_eq!(super::any(&json!({ "id": 1, "flags": 1 })), Answer::Yes);
        assert_eq!(super::any(&json!({ "id": 1, "flags": 4 })), Answer::No);
        assert_eq!(super::any(&json!(null)), Answer::Unknown);
    }

    use super::*;

    fn diagnosed(entries: &[(u64, &str, u64)]) -> Vec<Entry> {
        entries
            .iter()
            .map(|(code, message, pos)| (*code, (*message).to_owned(), Some(*pos)))
            .collect()
    }

    /// [`Ask::Verify`]'s comparison: an error the edits move is not new; one they make is, even
    /// with the text of one they remove elsewhere, and so is any inside an edit (opus-23 B2:
    /// one edit that moves an error from its first line to its second); a multibyte text counts
    /// in UTF-16.
    #[test]
    fn verdicts_anchor_each_diagnostic() {
        use solid_kernel::{Edit, Span};
        let text = "let a = 1; let b = 2; let c = 3;";
        let at = |name: &str| text.find(name).unwrap() as u32;
        let edit =
            |from: &str, to: &str| Edit::new(Span::new(at(from), at(from) + from.len() as u32), to);
        let m = "Type 'string' is not assignable to type 'number'.";
        // An insertion before `b`: its error moves with it.
        let edits = [Edit::new(Span::new(0, 0), "/**/ ")];
        let shifts = Shifts::new(text, &edits);
        let before = diagnosed(&[(2322, m, u64::from(at("b")))]);
        assert_eq!(
            verdict(
                &before,
                &diagnosed(&[(2322, m, u64::from(at("b")) + 5)]),
                &shifts
            ),
            None
        );
        assert_eq!(
            verdict(
                &before,
                &diagnosed(&[(2322, m, u64::from(at("b")))]),
                &shifts
            ),
            Some(2322)
        );
        // `b` fixed (`2` → `22`, longer) and the same error made at `c`.
        let edits = [edit("2", "22"), edit("c = 3", "c = 4")];
        let shifts = Shifts::new(text, &edits);
        let removed = diagnosed(&[(2322, m, u64::from(at("2")))]);
        let moved = diagnosed(&[(2322, m, u64::from(at("c")) + 1)]);
        assert_eq!(verdict(&removed, &moved, &shifts), Some(2322));
        // The error at `2`, where `2` → `22` inserts after it: outside the edit's core, kept.
        let kept = diagnosed(&[(2322, m, u64::from(at("2")))]);
        assert_eq!(verdict(&removed, &kept, &shifts), None);
        // One edit over two lines that fixes the first and breaks the second (opus-23 B2): the
        // new error starts in what the edit rewrites, so it is new, whatever it matches.
        let text2 = "let x: number = \"s\";\nlet y: number = 1;";
        let after2 = "let x: number = 1;\nlet y: number = \"s\";";
        let whole = [Edit::new(Span::new(0, text2.len() as u32), after2)];
        let shifts2 = Shifts::new(text2, &whole);
        let y = after2.find("y:").unwrap() as u64;
        assert_eq!(shifts2.before(Some(4)), Anchor::At(4));
        assert_eq!(shifts2.after(Some(y)), Anchor::Edit);
        assert_eq!(
            verdict(
                &diagnosed(&[(2322, m, 4)]),
                &diagnosed(&[(2322, m, y)]),
                &shifts2
            ),
            Some(2322)
        );
        // An error the edit removes (it started inside the edit) leaves nothing behind.
        assert_eq!(verdict(&removed, &diagnosed(&[]), &shifts), None);
        // Two of one text where there was one: the second is new.
        let twice = diagnosed(&[(1, "x", 0), (1, "x", 0)]);
        assert_eq!(
            verdict(&diagnosed(&[(1, "x", 0)]), &twice, &shifts),
            Some(1)
        );
        // Fewer, or none: clean.
        assert_eq!(verdict(&twice, &diagnosed(&[]), &shifts), None);
        // UTF-16: an edit after a character of two units.
        let text = "const s = \"\u{1F600}\"; let x = 1;";
        let x = text.find("x =").unwrap() as u32;
        let edits = [Edit::new(Span::new(x, x + 1), "yy")];
        let shifts = Shifts::new(text, &edits);
        let units = text[..x as usize].encode_utf16().count() as u64;
        assert_eq!(shifts.before(Some(units)), Anchor::Edit);
        assert_eq!(shifts.after(Some(units + 1)), Anchor::Edit);
        assert_eq!(shifts.after(Some(units + 2)), Anchor::At(units + 2));
        assert_eq!(shifts.before(Some(units + 1)), Anchor::At(units + 2));
        // Overlapping or out-of-range edits are refused.
        assert_eq!(
            edited(
                "abc",
                &[
                    Edit::new(Span::new(0, 2), ""),
                    Edit::new(Span::new(1, 3), "")
                ]
            ),
            None
        );
        assert_eq!(edited("abc", &[Edit::new(Span::new(2, 9), "")]), None);
        assert_eq!(
            edited("abc", &[Edit::new(Span::new(1, 2), "XY")]).as_deref(),
            Some("aXYc")
        );
    }

    /// [`Pragma::of`]: the leading line comments, the last pragma winning, TypeScript 6 and 7
    /// alike or a doubt.
    #[test]
    fn pragmas_are_read_from_the_leading_comments() {
        assert_eq!(Pragma::of("// @ts-check\nlet a;"), Pragma::Check);
        assert_eq!(
            Pragma::of("#!/usr/bin/env node\n/* x */\n// @ts-check\nlet a;"),
            Pragma::Check
        );
        assert_eq!(Pragma::of("let a;\n// @ts-check\n"), Pragma::None);
        assert_eq!(Pragma::of("/* @ts-check */\nlet a;"), Pragma::None);
        assert_eq!(Pragma::of("// @ts-check\n// @ts-nocheck\n"), Pragma::Doubt);
        assert_eq!(Pragma::of("// @ts-nocheck\n// @ts-check\n"), Pragma::Check);
        assert_eq!(Pragma::of("//\u{a0}@ts-check\n"), Pragma::Doubt);
        assert_eq!(Pragma::of("\u{a0}// @ts-check\n"), Pragma::Doubt);
        assert_eq!(Pragma::of("// plain\nlet a;"), Pragma::None);
        // Checklist P: a digit suffix (7 reads `ts-check`, 6 `ts-check2`), prose naming the
        // pragma, the canonical pragma then such prose, a directive before it.
        assert_eq!(Pragma::of("// @ts-check2\nlet a;"), Pragma::Doubt);
        assert_eq!(Pragma::of("// see ts-check\nlet a;"), Pragma::None);
        assert_eq!(
            Pragma::of("// @ts-check\n// see ts-check below\nlet a;"),
            Pragma::Check
        );
        assert_eq!(Pragma::of("\"use client\";\n// @ts-check\n"), Pragma::None);
        assert_eq!(Pragma::of("/// @ts-check\nlet a;"), Pragma::Check);
        assert_eq!(Pragma::of("/* open\n// @ts-check\n"), Pragma::None);
    }

    /// Whether TypeScript 6.0.3 and 7.0.2 (`tsc -p`, `allowJs` without `checkJs`, a JSDoc
    /// `@type {number}` given a string after the header: checked when tsc reports TS2322)
    /// check a JavaScript file starting with each header, recorded from their output (#188:
    /// placement, `//` and block comments, JSDoc, `#!`, BOM, case, spaces).
    const TSC_PRAGMAS: &[(&str, bool, bool)] = &[
        ("// @ts-check\n", true, true),
        ("/* @ts-check */\n", false, false),
        ("/** @ts-check */\n", false, false),
        ("/**\n * @ts-check\n */\n", false, false),
        ("/// @ts-check\n", true, true),
        ("// @TS-CHECK\n", true, true),
        ("// @Ts-Check\n", true, true),
        ("#!/usr/bin/env node\n// @ts-check\n", true, true),
        ("\u{feff}// @ts-check\n", true, true),
        ("\u{feff}#!/usr/bin/env node\n// @ts-check\n", true, true),
        ("/* license */\n// @ts-check\n", true, true),
        ("/** @file x */\n// @ts-check\n", true, true),
        ("\"use client\";\n// @ts-check\n", false, false),
        ("let a = 1;\n// @ts-check\n", false, false),
        ("// @ts-check: on\n", true, true),
        ("// @ts-check because\n", true, true),
        ("// @ts-check2\n", false, true),
        ("//\u{a0}@ts-check\n", true, false),
        ("\u{a0}// @ts-check\n", true, true),
        ("//@ts-check\n", true, true),
        ("//\t@ts-check\n", true, true),
        ("// see @ts-check\n", false, false),
        ("// @ts-check\n// @ts-nocheck\n", false, false),
        ("// @ts-nocheck\n// @ts-check\n", true, true),
        ("// @ts-check\n// see ts-check below\n", true, true),
        ("// @ts-check\r\n", true, true),
        ("// @ts-check*\n", false, true),
        ("//// @ts-check\n", false, false),
        ("\n\n\n// @ts-check\n", true, true),
        ("// @ts-check\u{2028}", true, true),
        ("\u{c}// @ts-check\n", true, true),
        ("\u{b}// @ts-check\n", true, true),
        ("// x\n\u{feff}// @ts-check\n", true, true),
        ("// @ts-check\u{2003}more\n", true, true),
        ("// @ts-chec\u{212a}\n", true, false),
    ];

    /// [`Pragma::of`] against [`TSC_PRAGMAS`]: never no pragma where both versions check by
    /// one (the oracle would prove the file unchecked), never a check where neither does, a
    /// doubt where they disagree.
    #[test]
    fn pragmas_agree_with_tsc_6_and_7() {
        for &(header, six, seven) in TSC_PRAGMAS {
            let text = format!("{header}/** @type {{number}} */\nexport const y = \"s\";\n");
            let pragma = Pragma::of(&text);
            match (six, seven) {
                (true, true) => assert_ne!(pragma, Pragma::None, "{header:?}"),
                (false, false) => assert_ne!(pragma, Pragma::Check, "{header:?}"),
                _ => assert_eq!(pragma, Pragma::Doubt, "{header:?}"),
            }
        }
        // A vertical tab or U+FEFF before the pragma: a doubt, never no pragma.
        assert_eq!(Pragma::of("\u{b}// @ts-check\n"), Pragma::Doubt);
        assert_eq!(Pragma::of("// x\n\u{feff}// @ts-check\n"), Pragma::Doubt);
        // The plain spellings both read alike are read, not doubted.
        for header in [
            "// @ts-check\n",
            "#!/usr/bin/env node\n// @ts-check\n",
            "\u{feff}// @ts-check\n",
        ] {
            assert_eq!(Pragma::of(header), Pragma::Check, "{header:?}");
        }
    }

    /// [`declaration_file`]: TypeScript's declaration file names.
    #[test]
    fn declaration_files_by_name() {
        for path in [
            "/a/b.d.ts",
            "/a/b.d.mts",
            "/a/b.d.cts",
            "/a/styles.d.css.ts",
            "/A/B.D.TS",
            "bundled:///libs/lib.dom.d.ts",
        ] {
            assert!(declaration_file(path), "{path}");
        }
        for path in [
            "/a/b.ts",
            "/a/b.tsx",
            "/a/b.d.tsx",
            "/a.d/b.ts",
            "/a/b.js",
            "/a/d.ts",
        ] {
            assert!(!declaration_file(path), "{path}");
        }
    }

    /// [`lossy_emit`]: a `private` member, whatever it is, but not an ECMAScript `#private`
    /// field nor a name that holds the word.
    #[test]
    fn a_private_member_makes_the_emit_lossy() {
        assert!(lossy_emit("export declare class A {\n    private x;\n}\n"));
        assert!(lossy_emit("export declare class A {\n    private m;\n}\n"));
        assert!(lossy_emit(
            "export declare class A {\n    private constructor();\n}\n"
        ));
        assert!(!lossy_emit("export declare class A {\n    #private;\n}\n"));
        assert!(!lossy_emit(
            "export declare const privateKey: string;\nexport declare const isPrivate: boolean;\nexport declare const $private_: 1;\n"
        ));
        assert!(!lossy_emit(
            "export declare class A {\n    protected x: number;\n}\n"
        ));
    }

    #[test]
    fn node_handles_as_tsrs_answers_them() {
        assert_eq!(
            super::node_handle("75.261.#14653./src/a.b/view.tsx"),
            Some((75, 14653, "/src/a.b/view.tsx"))
        );
        assert_eq!(
            super::node_handle("5652.174.#7416.bundled:///libs/lib.es5.d.ts"),
            Some((5652, 7416, "bundled:///libs/lib.es5.d.ts"))
        );
        // The handle tsrs 7.1.0-beta answered (no source file id) is not read as one.
        assert_eq!(super::node_handle("75.262./src/view.tsx"), None);
        assert_eq!(super::node_handle("x.1.#2./a.ts"), None);
    }

    #[test]
    fn project_handles_by_snapshot_then_latest() {
        let mut handles = super::ProjectHandles::default();
        handles.listed(&serde_json::json!({
            "snapshot": 1,
            "projects": [{ "id": "/a/tsconfig.json", "handle": 1 }],
        }));
        // Recreated in a derived snapshot: a new handle there, the old one in the first.
        handles.listed(&serde_json::json!({
            "snapshot": 2,
            "projects": [{ "id": "/a/tsconfig.json", "handle": 3 }],
        }));
        assert_eq!(handles.of(Some(1), "/a/tsconfig.json"), Some(1));
        assert_eq!(handles.of(Some(2), "/a/tsconfig.json"), Some(3));
        // A snapshot that did not list it (unchanged): the latest.
        assert_eq!(handles.of(Some(4), "/a/tsconfig.json"), Some(3));
        handles.read(
            Some(4),
            &serde_json::json!({ "id": "/dev/null/inferred", "handle": 5 }),
        );
        assert_eq!(handles.of(Some(4), "/dev/null/inferred"), Some(5));
        handles.release(Some(1));
        assert_eq!(handles.of(Some(1), "/a/tsconfig.json"), Some(3));
        assert_eq!(handles.of(None, "/b/tsconfig.json"), None);
    }

    #[test]
    fn utf16_conversion() {
        let text = "const s = \"日本語🚀\";\nconst arr = [1];";
        let byte = text.find("arr").unwrap() as u32;
        let s = text.find('s').unwrap() as u32;
        // Unsorted, repeated, past the end.
        assert_eq!(
            super::utf16_offsets(text, &[byte, s, byte, 999]),
            [25, 3, 25, 35]
        );
        assert_eq!(super::utf16_offsets("abc", &[2, 9]), [2, 3]);
    }

    #[test]
    fn solid_declarations_by_path() {
        assert!(solid_declaration(
            "/a/node_modules/.pnpm/@solidjs+signals@2.0.4/node_modules/@solidjs/signals/dist/types/signals.d.ts"
        ));
        assert!(solid_declaration(
            "/a/node_modules/solid-js/types/index.d.ts"
        ));
        assert!(!solid_declaration("/a/src/solid-js/accessor.ts"));
        assert!(!solid_declaration("/a/node_modules/my-solid-js/index.d.ts"));
    }
}
