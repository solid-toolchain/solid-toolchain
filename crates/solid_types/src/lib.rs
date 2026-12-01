//! The type layer of `solid-check` and `solid-lsp` (ARCHITECTURE.md D12): answers the rules'
//! type questions (`solid_check::types`) through TypeScript 7's API, the documented methods of
//! the `tsrs --api` protocol (`createSnapshot`, `getTypesAtPositions`, `getAliasSymbolOfType`,
//! `getSymbolsAtPositions`, `getParentOfSymbol`, `getDeclarationEmit`, ...).
//!
//! - [`ApiClient`] is the one boundary: a method name and its JSON parameters in, the JSON
//!   result out. [`InProcess`] (feature `tsrs`) serves it with tsrs's own `tsrs_api::Session`
//!   linked into the binary: no process, no IPC, the same handler `tsrs --api` serves. A
//!   sidecar (`tsrs --api` over stdio) would be another implementation of the same trait;
//!   nothing else changes. No internal checker API of tsrs is called.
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
//! `any` (an untyped value, an import of a package that is not installed) is unknown, not no:
//! nothing is disproven, so the rule's fast-facts result stands.
//!
//! A file no program can type (the API refuses it) answers unknown throughout; positions are
//! converted from the store's UTF-8 offsets to the API's UTF-16 ones. `.tsrx` files are not
//! asked (the store resolves their cases as unknown, D12).

use std::time::{Duration, Instant};

use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{Value, json};
use solid_check::types::{Answer, Ask, Question};
use solid_project::{TypeBatch, TypeOracle, TypeReply};

/// The tsrs release linked in (the npm package `packages/tsrx-mapper` pins, and the git
/// revision of the API crates in `Cargo.toml`): part of every cached answer's key.
pub const TSRS_VERSION: &str = "7.1.0-beta.tsrs6";

/// One request of TypeScript 7's API: `method` with JSON `params` (`Null`: none), its JSON
/// result. The boundary between the oracle and whatever serves the API.
pub trait ApiClient: Send {
    fn request(&mut self, method: &str, params: &Value) -> Result<Value, String>;
}

/// Opens an [`ApiClient`] for a project directory, called once, on the first question.
pub type Connect = Box<dyn FnMut(&str) -> Result<Box<dyn ApiClient>, String> + Send>;

/// The in-process client: tsrs's `tsrs_api::Session` (the handler `tsrs --api` serves), over
/// the bundled standard library and the real file system.
#[cfg(feature = "tsrs")]
pub struct InProcess {
    session: std::sync::Arc<tsrs_api::Session>,
}

#[cfg(feature = "tsrs")]
impl InProcess {
    /// A session whose current directory is `cwd`.
    pub fn new(cwd: &str) -> Self {
        use tsrs_vfs::{FS, bundled, osvfs};
        let fs: std::sync::Arc<dyn FS> = std::sync::Arc::new(bundled::wrap_fs(osvfs::fs()));
        let options =
            tsrs_api::SessionOptions::new(cwd.to_owned(), bundled::default_lib_path(), fs, false);
        Self {
            session: tsrs_api::Session::new(options),
        }
    }

    /// The [`Connect`] that opens this client.
    pub fn connect() -> Connect {
        Box::new(|cwd| Ok(Box::new(InProcess::new(cwd)) as Box<dyn ApiClient>))
    }
}

#[cfg(feature = "tsrs")]
impl ApiClient for InProcess {
    fn request(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        use tsrs_api::{Handler, Response};
        let bytes = if params.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(params).map_err(|error| error.to_string())?
        };
        match self.session.handle_request(method, &bytes) {
            Ok(Response::Json(json)) => serde_json::from_str(&json).map_err(|e| e.to_string()),
            Ok(Response::Binary(_)) => Err(format!("{method}: a binary response")),
            Err(error) => Err(format!("{method}: {error}")),
        }
    }
}

#[cfg(feature = "tsrs")]
impl Drop for InProcess {
    fn drop(&mut self) {
        self.session.close();
    }
}

/// Whether this build links a type layer (feature `tsrs`).
pub const AVAILABLE: bool = cfg!(feature = "tsrs");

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
    connect: Connect,
    client: Option<Box<dyn ApiClient>>,
    /// Set when the client could not be opened or failed: every later batch is unknown.
    failed: Option<String>,
    snapshot: Option<u64>,
    /// The last declaration signature seen per path.
    signatures: FxHashMap<String, Option<u64>>,
    pub stats: Stats,
}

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
    /// An oracle for the project at `cwd` whose client `connect` opens on the first question.
    pub fn new(cwd: impl Into<String>, connect: Connect) -> Self {
        Self {
            cwd: cwd.into(),
            connect,
            client: None,
            failed: None,
            snapshot: None,
            signatures: FxHashMap::default(),
            stats: Stats::default(),
        }
    }

    /// The in-process oracle (feature `tsrs`), or `None` in a build without it.
    pub fn in_process(cwd: impl Into<String>) -> Option<Self> {
        #[cfg(feature = "tsrs")]
        {
            Some(Self::new(cwd, InProcess::connect()))
        }
        #[cfg(not(feature = "tsrs"))]
        {
            let _ = cwd.into();
            None
        }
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

    /// Opens or updates the snapshot with the batch's files.
    fn update(&mut self, batch: &TypeBatch) -> Result<(), String> {
        let mut open: Vec<&str> = batch
            .requests
            .iter()
            .map(|request| request.path.as_str())
            .chain(batch.overlays.iter().map(|(path, _)| path.as_str()))
            .collect();
        open.sort_unstable();
        open.dedup();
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
        let utf16 = Utf16::new(text);
        let mut answers = unknown;
        for ask in [Ask::Accessor, Ask::ArrayMap, Ask::AcceptsFunction] {
            let indices: Vec<usize> = (0..questions.len())
                .filter(|&index| questions[index].ask == ask)
                .collect();
            if indices.is_empty() {
                continue;
            }
            let positions: Vec<u32> = indices
                .iter()
                .map(|&index| utf16.offset(questions[index].span.start))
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
                    _ => self.accessor(snapshot, &project, found),
                };
            }
        }
        answers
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
        format!("tsrs {TSRS_VERSION}")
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

#[cfg(test)]
mod tests {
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

    #[test]
    fn the_pinned_version_is_the_locked_one() {
        let lock = include_str!("../../../Cargo.lock");
        let at = lock
            .find("name = \"tsrs_api\"")
            .expect("tsrs_api in Cargo.lock");
        assert!(
            lock[at..].lines().nth(1).unwrap().contains(TSRS_VERSION),
            "TSRS_VERSION is not the locked tsrs_api"
        );
    }
}
