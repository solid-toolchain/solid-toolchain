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
//! - [`Ask::ThisAccepted`], [`Ask::ArgumentsAccepted`]: the file's semantic diagnostics
//!   (`getSemanticDiagnostics`, asked once per file that asks either) hold no TS2683 (`this`
//!   implicitly `any`) at the `this`, no TS2304 (Cannot find name) at the `arguments`: yes; one
//!   there: no. A file TypeScript does not check reports none: yes.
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
    /// What answered (`tsrs 7.1.0-beta.tsrs6`): part of every cached answer's key.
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
    /// Time in the API, all batches.
    pub busy: Duration,
    /// The answers given: proven, disproven, unknown.
    pub yes: usize,
    pub no: usize,
    pub unknown: usize,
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
            let mut client = (self.connect)(&self.cwd)?;
            client.request("initialize", &Value::Null)?;
            self.client = Some(client);
            self.stats.started = true;
            self.stats.start += started.elapsed();
        }
        Ok(self.client.as_mut().expect("just opened"))
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.client()?.request(method, &params)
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
        project.get("id").cloned().filter(|id| !id.is_null())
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
            text.push_str(output.get("text")?.as_str()?);
            text.push('\0');
        }
        Some(xxhash_rust::xxh3::xxh3_64(text.as_bytes()))
    }

    /// Opens or updates the snapshot with the batch's files. A file no project can hold (a
    /// `.tsrx` file no `tsconfig` maps: tsrs refuses the whole snapshot for it) is left out and
    /// the update made again; its questions then answer unknown.
    fn update(&mut self, batch: &TypeBatch) -> Result<(), String> {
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
            match self.update_with(batch, &open) {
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

    fn update_with(&mut self, batch: &TypeBatch, open: &[&str]) -> Result<(), String> {
        let mut changes = json!({ "openFiles": open });
        if !batch.overlays.is_empty() {
            let files: serde_json::Map<String, Value> = batch
                .overlays
                .iter()
                .map(|(path, text)| (path.clone(), Value::String(text.to_string())))
                .collect();
            changes["fileSystem"] = json!({ "kind": "layer", "files": files });
        }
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
        Ok(())
    }

    /// The answers to one file's questions, or unknown throughout when no program types it.
    fn answer_file(&mut self, path: &str, text: &str, questions: &[Question]) -> Vec<Answer> {
        let unknown = vec![Answer::Unknown; questions.len()];
        let Some(snapshot) = self.snapshot else {
            return unknown;
        };
        let Some(project) = self.project(path) else {
            return unknown;
        };
        // Each question's position in the text the program holds, in UTF-16: the file's own,
        // or for a `.tsrx` file the virtual TSX its content mapper serves (`None`: a token no
        // verbatim run copies, which nothing can be asked about).
        let positions: Vec<Option<u32>> = match mapped(path, text, questions) {
            Some((virtual_text, starts)) => {
                let utf16 = Utf16::new(&virtual_text);
                starts
                    .into_iter()
                    .map(|start| start.map(|start| utf16.offset(start)))
                    .collect()
            }
            None if is_mapped(path) => return unknown,
            None => {
                let utf16 = Utf16::new(text);
                questions
                    .iter()
                    .map(|question| Some(utf16.offset(question.span.start)))
                    .collect()
            }
        };
        let mut answers = unknown;
        self.accepted_by_typescript(
            snapshot,
            &project,
            path,
            questions,
            &positions,
            &mut answers,
        );
        for ask in [Ask::Accessor, Ask::ArrayMap, Ask::AcceptsFunction, Ask::Any] {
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
                Ask::ArrayMap | Ask::AcceptsFunction => "getSymbolsAtPositions",
                _ => "getTypesAtPositions",
            };
            let Ok(Value::Array(found)) = self.call(
                method,
                json!({ "snapshot": snapshot, "project": project, "file": path, "positions": positions }),
            ) else {
                continue;
            };
            for (&index, found) in indices.iter().zip(&found) {
                answers[index] = match ask {
                    Ask::ArrayMap => self.array_map(snapshot, &project, found),
                    Ask::AcceptsFunction => {
                        let span = questions[index].span;
                        let name = &text[span.start as usize..span.end as usize];
                        self.accepts_function(snapshot, &project, name, found)
                    }
                    Ask::Any => any(found),
                    _ => self.accessor(snapshot, &project, found),
                };
            }
        }
        answers
    }

    /// [`Ask::ThisAccepted`] and [`Ask::ArgumentsAccepted`] for the file's questions:
    /// TypeScript's own semantic diagnostics of the file, asked once, hold the ask's code
    /// (TS2683, TS2304) at the question's position (no), or not (yes). A failed request leaves
    /// them unknown.
    fn accepted_by_typescript(
        &mut self,
        snapshot: u64,
        project: &Value,
        path: &str,
        questions: &[Question],
        positions: &[Option<u32>],
        answers: &mut [Answer],
    ) {
        /// The diagnostic TypeScript reports at the question's token when it rejects it.
        fn code(ask: Ask) -> Option<u64> {
            match ask {
                // `'this' implicitly has type 'any' because it does not have a type annotation.`
                Ask::ThisAccepted => Some(2683),
                // `Cannot find name 'arguments'.`
                Ask::ArgumentsAccepted => Some(2304),
                _ => None,
            }
        }
        let asked: Vec<(usize, u64, u32)> = questions
            .iter()
            .zip(positions)
            .enumerate()
            .filter_map(|(index, (question, position))| {
                Some((index, code(question.ask)?, (*position)?))
            })
            .collect();
        if asked.is_empty() {
            return;
        }
        let Ok(Value::Array(diagnostics)) = self.call(
            "getSemanticDiagnostics",
            json!({ "snapshot": snapshot, "project": project, "files": [path] }),
        ) else {
            return;
        };
        let rejected: FxHashSet<(u64, u64)> = diagnostics
            .iter()
            .filter_map(|diagnostic| {
                Some((
                    diagnostic.get("code").and_then(Value::as_u64)?,
                    diagnostic.get("pos").and_then(Value::as_u64)?,
                ))
            })
            .collect();
        for (index, code, position) in asked {
            answers[index] = if rejected.contains(&(code, u64::from(position))) {
                Answer::No
            } else {
                Answer::Yes
            };
        }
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
        let Some((index, kind_path)) = declaration.as_str().and_then(|h| h.split_once('.')) else {
            return Answer::Unknown;
        };
        let (Ok(index), Some((_, path))) = (index.parse::<u32>(), kind_path.split_once('.')) else {
            return Answer::Unknown;
        };
        let handle = |offset: u32| format!("{}.0.{path}", index + offset);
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
            let old = match self.signatures.get(path) {
                Some(old) => *old,
                None => self.signature(path),
            };
            before.insert(path.clone(), old);
        }
        self.update(batch)?;
        let mut changed: FxHashSet<String> = FxHashSet::default();
        for path in &batch.signatures {
            let new = self.signature(path);
            self.signatures.insert(path.clone(), new);
            if new.is_none() || before.get(path).copied().flatten() != new {
                changed.insert(path.clone());
            }
        }
        // Every changed file's last signature is now unknown, unless just computed.
        for path in &batch.changed {
            if !batch.signatures.contains(path) {
                self.signatures.remove(path);
            }
        }
        for request in &batch.requests {
            if !request.because.is_empty()
                && !request.because.iter().any(|path| changed.contains(path))
            {
                self.stats.skipped += 1;
                reply.answers.push(None);
                continue;
            }
            self.stats.files += 1;
            self.stats.questions += request.questions.len();
            let answers = self.answer_file(&request.path, &request.text, &request.questions);
            for (question, answer) in request.questions.iter().zip(&answers) {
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
            reply.answers.push(Some(answers));
        }
        reply.signatures_changed = changed;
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
        let result = self.run(batch);
        self.stats.busy += started.elapsed();
        if let Err(error) = &result {
            // Give up for the process: the next batches answer unknown at once.
            self.failed = Some(error.clone());
            self.client = None;
        }
        result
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

/// UTF-8 byte offsets to UTF-16 code-unit offsets, for one text.
struct Utf16<'t> {
    text: &'t str,
    ascii: bool,
}

impl<'t> Utf16<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            ascii: text.is_ascii(),
        }
    }

    fn offset(&self, byte: u32) -> u32 {
        if self.ascii {
            return byte;
        }
        let byte = (byte as usize).min(self.text.len());
        self.text[..byte]
            .chars()
            .map(char::len_utf16)
            .sum::<usize>() as u32
    }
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
        hasher.update(file.as_bytes());
        hasher.update(&[0]);
    }
    let mut paths: Vec<&std::path::PathBuf> = paths.iter().collect();
    paths.sort();
    for path in paths {
        hasher.update(path.to_string_lossy().as_bytes());
        hasher.update(&[0]);
        if let Ok(bytes) = std::fs::read(path) {
            hasher.update(&xxhash_rust::xxh3::xxh3_64(&bytes).to_le_bytes());
        }
    }
    hasher.digest128()
}

/// Whether `name` (a file name) is one [`environment`] reads: a TypeScript or JavaScript
/// configuration, a lockfile, a declaration file.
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
        || name.ends_with(".d.ts")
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

#[cfg(test)]
mod tests {
    // rule: event-handlers
    #[test]
    fn any_answers() {
        use serde_json::json;
        assert_eq!(super::any(&json!({ "id": 1, "flags": 1 })), Answer::Yes);
        assert_eq!(super::any(&json!({ "id": 1, "flags": 4 })), Answer::No);
        assert_eq!(super::any(&json!(null)), Answer::Unknown);
    }

    use super::*;

    #[test]
    fn utf16_offsets() {
        let text = "const s = \"日本語🚀\";\nconst arr = [1];";
        let utf16 = Utf16::new(text);
        let byte = text.find("arr").unwrap() as u32;
        assert_eq!(utf16.offset(byte), 25);
        assert_eq!(Utf16::new("abc").offset(2), 2);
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
