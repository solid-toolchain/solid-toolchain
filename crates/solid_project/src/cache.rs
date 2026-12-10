//! What the store computes for a file, kept across processes (ARCHITECTURE.md D10, *Disk
//! cache*): the project host is I/O-free, so it defines the key and the encoding and a host
//! plugs in where the bytes live ([`Store`]; `solid_cache::DiskCache` keeps them in a file).
//!
//! # Key
//!
//! An entry is the result of one parse of a file ([`crate::store::process`]: its import
//! records, its summary, and with checks its single-file diagnostics and the file's side of the
//! cross-module rules), which depends on the file's text and path (the dialect) and on the
//! checks' options only. Its key is the 128-bit xxh3 of, length-prefixed: the encoding's
//! version ([`FORMAT`]), the toolchain's build ([`BUILD_ID`]: the sources of every crate the
//! results depend on, and `Cargo.lock`), D4's and D8's format versions, the front ends the
//! build loads files with ([`solid_frontend::identity`]: whether it reads TSRX, and the TSRX
//! engine's revision), the checks (or none), the path and the text's [`Digest`] (its length and
//! 128-bit xxh3), so a host that knows a file's digest without reading it (`solid_cache`: the
//! file's metadata unchanged since it was last read) finds its entry. An entry records the path
//! and the digest, checked on read, so a key collision is never taken for a hit. A hit decodes to what
//! [`crate::store::process`] returns for that text, exactly (`tests/cache.rs` holds it over
//! every repository and corpus input).
//!
//! # Encoding
//!
//! Little-endian, length-prefixed (LEB128) binary: a version byte, the path, the text's length
//! and 128-bit hash, then the imports (or the scan error), the summary ([`Summary::encode`]'s text, or
//! the error), and the checks (analyzed, diagnostics with their suggestions, uses, a generating
//! front end's generated-only spans and whether its fixes were checked to load again), then a
//! 64-bit checksum of all of it. Anything that does not check or decode is a miss.

use std::sync::{Arc, Mutex, OnceLock};

use rustc_hash::FxHashSet;
use solid_check::types::{Ask, ImportedToken, Pending, Question, TypeScope};
use solid_kernel::{Diagnostic, Edit, Severity, Span, Suggestion};
use solid_summary::Summary;
use xxhash_rust::xxh3::{Xxh3, xxh3_64_with_seed, xxh3_128};

use crate::foreign_props::{FileFacts, Free, ImportFacts, LoadFacts, RenderFacts};
use crate::rules::{ImportUse, ProjectRule};
use crate::scan::{ImportKind, ImportRecord};
use crate::store::{Checks, FileChecks, Parsed};

/// The encoding's version: bumped whenever [`encode`] changes (or [`Digest`]).
pub const FORMAT: u32 = 20;

/// The toolchain's build: a hash of the sources of the crates a file's results depend on and of
/// `Cargo.lock`, computed by `build.rs`. Two builds from the same sources share entries (the
/// CLI and the language server); any change to the compiler, the rules or the summaries makes
/// every entry stale.
pub const BUILD_ID: &str = env!("SOLID_PROJECT_BUILD_ID");

/// Where a host keeps entries by key. Called from every core during a batch load.
pub trait Store: Send + Sync {
    /// The bytes stored under `key`, if any.
    fn get(&self, key: u128) -> Option<Vec<u8>>;
    /// Stores `value` under `key` (it may be dropped: a cache is never required to keep it).
    fn put(&self, key: u128, value: Vec<u8>);

    /// What `path` holds on disk now ([`OnDisk`]): an input of the type answers that the
    /// project does not hold (`crate::types`, *Outside inputs*). With `since`: `None` unless
    /// what it holds was there before `since` by more than this store's margin
    /// ([`crate::outside::read_disk`]), so a reader that started at `since` read the same
    /// (nothing there is returned as it is: it has no time of its own, the caller judges).
    /// `None` too when it cannot be read, or when this store cannot tell (the default): the
    /// type answers that read it are then neither kept nor taken.
    fn disk(&self, path: &str, since: Option<std::time::SystemTime>) -> Option<OnDisk> {
        let _ = (path, since);
        None
    }
}

pub use crate::outside::{OnDisk, read_disk};

/// A [`Store`] in memory (tests, and a host that wants reuse within one process only).
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<rustc_hash::FxHashMap<u128, Vec<u8>>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |entries| entries.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Store for MemoryStore {
    fn get(&self, key: u128) -> Option<Vec<u8>> {
        self.entries.lock().ok()?.get(&key).cloned()
    }

    fn put(&self, key: u128, value: Vec<u8>) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(key, value);
        }
    }

    /// Read every time, with no margin: a store in memory keeps no file's metadata.
    fn disk(&self, path: &str, since: Option<std::time::SystemTime>) -> Option<OnDisk> {
        read_disk(path, since, std::time::Duration::ZERO)
    }
}

/// Feeds a length-prefixed field to the key's hasher.
fn field(hasher: &mut Xxh3, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

/// The part of every key that does not depend on the file: the formats, the build and the
/// checks (computed once per [`Checks`] generation by the project).
pub(crate) fn context(checks: Option<&Checks>) -> Xxh3 {
    let mut hasher = Xxh3::new();
    field(&mut hasher, b"solid-project file");
    field(&mut hasher, &FORMAT.to_le_bytes());
    field(&mut hasher, BUILD_ID.as_bytes());
    field(
        &mut hasher,
        solid_compile::facts::FACTS_API_VERSION.as_bytes(),
    );
    field(&mut hasher, solid_summary::FORMAT_VERSION.as_bytes());
    // The front ends this build loads files with: a `.tsrx` file's results depend on whether
    // the build reads TSRX and on the engine revision it lowers with, neither of which the
    // build's sources (`BUILD_ID`) tell apart from a build with other features.
    field(&mut hasher, solid_frontend::identity().as_bytes());
    match checks {
        Some(checks) => field(&mut hasher, format!("{checks:?}").as_bytes()),
        None => field(&mut hasher, b"no checks"),
    }
    hasher
}

/// What identifies a file's text in the cache: its length in bytes and its 128-bit xxh3. A host
/// that read a text records its digest; one that can tell the file has not changed since
/// (`solid_cache`: its metadata) hands the digest to a batch load instead of the text
/// ([`crate::Contents::Unread`]), and the project reads the text only if it needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Digest {
    pub len: u64,
    pub hash: u128,
}

impl Digest {
    pub fn of(text: &str) -> Digest {
        Digest {
            len: text.len() as u64,
            hash: xxh3_128(text.as_bytes()),
        }
    }
}

/// The key of the text with `digest` at `path` under `context`. What the host knew of the
/// programs that hold a JavaScript file ([`crate::rules::TypeScope`]) is not part of it: it is
/// asked only when a rule needs it, so the entry records the answer it was computed under
/// ([`FileChecks::programs`]) and a lookup compares it (`Project`'s `lookup`). The same for
/// where the resolver sends the file's Solid specifiers ([`FileChecks::redirects`]).
pub(crate) fn key(context: &Xxh3, path: &str, digest: Digest) -> u128 {
    let mut hasher = context.clone();
    field(&mut hasher, path.as_bytes());
    field(&mut hasher, &digest.len.to_le_bytes());
    field(&mut hasher, &digest.hash.to_le_bytes());
    hasher.digest128()
}

// ---- encoding ---------------------------------------------------------------------------

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn uint(&mut self, mut value: u64) {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                self.0.push(byte);
                return;
            }
            self.0.push(byte | 0x80);
        }
    }

    fn str(&mut self, value: &str) {
        self.uint(value.len() as u64);
        self.0.extend_from_slice(value.as_bytes());
    }

    fn span(&mut self, span: Span) {
        self.uint(u64::from(span.start));
        self.uint(u64::from(span.end));
    }

    fn strs(&mut self, values: &[String]) {
        self.uint(values.len() as u64);
        for value in values {
            self.str(value);
        }
    }

    fn free(&mut self, free: &Free) {
        match free {
            Free::No => self.u8(0),
            Free::Import(specifier, name) => {
                self.u8(1);
                self.str(specifier);
                self.str(name);
            }
            Free::Returns(specifier, name, index) => {
                self.u8(2);
                self.str(specifier);
                self.str(name);
                self.uint(u64::from(*index));
            }
        }
    }

    /// [`FileFacts`], field by field.
    fn foreign(&mut self, facts: &FileFacts) {
        self.u8(u8::from(facts.opaque));
        self.u8(u8::from(facts.loads.closed));
        self.u8(u8::from(facts.loads.evaluates));
        self.strs(&facts.loads.globs);
        self.strs(&facts.loads.loaded);
        match &facts.watched {
            None => self.u8(0),
            Some(text) => {
                self.u8(1);
                self.str(text);
            }
        }
        self.uint(facts.exports.len() as u64);
        for (span, names) in &facts.exports {
            self.span(*span);
            self.strs(names);
        }
        self.strs(&facts.free_exports);
        self.uint(facts.returns_free.len() as u64);
        for (name, index) in &facts.returns_free {
            self.str(name);
            self.uint(u64::from(*index));
        }
        self.uint(facts.imports.len() as u64);
        for import in &facts.imports {
            self.str(&import.specifier);
            self.u8(u8::from(import.whole));
            self.uint(import.named.len() as u64);
            for (name, only) in &import.named {
                self.str(name);
                self.u8(u8::from(*only));
            }
            self.strs(&import.handed);
            self.uint(import.rendered.len() as u64);
            for render in &import.rendered {
                self.str(&render.name);
                self.u8(u8::from(render.opaque));
                self.u8(u8::from(render.children));
                self.uint(render.keys.len() as u64);
                for (key, constant, frees) in &render.keys {
                    self.str(key);
                    self.u8(u8::from(*constant));
                    self.uint(frees.len() as u64);
                    for free in frees {
                        self.free(free);
                    }
                }
            }
        }
        self.u8(u8::from(facts.computed_import));
        self.strs(&facts.globals);
        self.uint(facts.rendered_here.len() as u64);
        for span in &facts.rendered_here {
            self.span(*span);
        }
        self.u8(u8::from(facts.bundler_open));
        self.u8(u8::from(facts.configurable));
    }

    fn diagnostic(&mut self, diagnostic: &Diagnostic) {
        self.str(diagnostic.code);
        self.u8(match diagnostic.severity {
            Severity::Error => 0,
            Severity::Warning => 1,
        });
        self.span(diagnostic.span);
        self.str(&diagnostic.message);
        self.uint(diagnostic.suggestions.len() as u64);
        for suggestion in &diagnostic.suggestions {
            self.suggestion(suggestion);
        }
    }

    fn diagnostics(&mut self, diagnostics: &[Diagnostic]) {
        self.uint(diagnostics.len() as u64);
        for diagnostic in diagnostics {
            self.diagnostic(diagnostic);
        }
    }

    fn questions(&mut self, questions: &[Question]) {
        self.uint(questions.len() as u64);
        for question in questions {
            self.str(&question.ask.as_str());
            self.span(question.span);
        }
    }

    fn suggestion(&mut self, suggestion: &Suggestion) {
        self.str(&suggestion.message);
        self.uint(suggestion.edits.len() as u64);
        for edit in &suggestion.edits {
            self.span(edit.span);
            self.str(&edit.replacement);
        }
    }

    fn pending(&mut self, pending: &[Pending]) {
        self.uint(pending.len() as u64);
        for case in pending {
            // The case's own questions; its fix gates' after its diagnostics.
            self.questions(case.own());
            self.diagnostics(&case.yes);
            self.diagnostics(&case.no);
            self.diagnostics(&case.unknown);
            self.uint(case.fixes.len() as u64);
            for gate in &case.fixes {
                self.suggestion(&gate.suggestion);
                self.questions(&gate.questions);
            }
        }
    }
}

struct Reader<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl<'b> Reader<'b> {
    fn u8(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn uint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn len(&mut self) -> Option<usize> {
        let len = usize::try_from(self.uint()?).ok()?;
        // Every element takes at least a byte: a length past the end is corrupt.
        (len <= self.bytes.len() - self.at).then_some(len)
    }

    fn str(&mut self) -> Option<&'b str> {
        let len = self.len()?;
        let bytes = self.bytes.get(self.at..self.at + len)?;
        self.at += len;
        std::str::from_utf8(bytes).ok()
    }

    fn u32(&mut self) -> Option<u32> {
        u32::try_from(self.uint()?).ok()
    }

    fn span(&mut self) -> Option<Span> {
        Some(Span::new(self.u32()?, self.u32()?))
    }

    fn bool(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn strs(&mut self) -> Option<Vec<String>> {
        let count = self.len()?;
        (0..count).map(|_| self.str().map(str::to_owned)).collect()
    }

    fn free(&mut self) -> Option<Free> {
        Some(match self.u8()? {
            0 => Free::No,
            1 => Free::Import(self.str()?.to_owned(), self.str()?.to_owned()),
            2 => Free::Returns(self.str()?.to_owned(), self.str()?.to_owned(), self.u32()?),
            _ => return None,
        })
    }

    /// [`Writer::foreign`]'s.
    fn foreign(&mut self) -> Option<FileFacts> {
        let opaque = self.bool()?;
        let loads = LoadFacts {
            closed: self.bool()?,
            evaluates: self.bool()?,
            globs: self.strs()?,
            loaded: self.strs()?,
        };
        let watched = match self.u8()? {
            0 => None,
            1 => Some(self.str()?.to_owned()),
            _ => return None,
        };
        let count = self.len()?;
        let mut exports = Vec::with_capacity(count);
        for _ in 0..count {
            exports.push((self.span()?, self.strs()?));
        }
        let free_exports = self.strs()?;
        let count = self.len()?;
        let mut returns_free = Vec::with_capacity(count);
        for _ in 0..count {
            returns_free.push((self.str()?.to_owned(), self.u32()?));
        }
        let count = self.len()?;
        let mut imports = Vec::with_capacity(count);
        for _ in 0..count {
            let specifier = self.str()?.to_owned();
            let whole = self.bool()?;
            let named_count = self.len()?;
            let mut named = Vec::with_capacity(named_count);
            for _ in 0..named_count {
                named.push((self.str()?.to_owned(), self.bool()?));
            }
            let handed = self.strs()?;
            let rendered_count = self.len()?;
            let mut rendered = Vec::with_capacity(rendered_count);
            for _ in 0..rendered_count {
                let name = self.str()?.to_owned();
                let opaque = self.bool()?;
                let children = self.bool()?;
                let key_count = self.len()?;
                let mut keys = Vec::with_capacity(key_count);
                for _ in 0..key_count {
                    let key = self.str()?.to_owned();
                    let constant = self.bool()?;
                    let free_count = self.len()?;
                    let frees = (0..free_count)
                        .map(|_| self.free())
                        .collect::<Option<Vec<_>>>()?;
                    keys.push((key, constant, frees));
                }
                rendered.push(RenderFacts {
                    name,
                    opaque,
                    children,
                    keys,
                });
            }
            imports.push(ImportFacts {
                specifier,
                whole,
                named,
                handed,
                rendered,
            });
        }
        Some(FileFacts {
            opaque,
            loads,
            watched,
            exports,
            free_exports,
            returns_free,
            imports,
            computed_import: self.bool()?,
            globals: self.strs()?,
            rendered_here: {
                let count = self.len()?;
                (0..count)
                    .map(|_| self.span())
                    .collect::<Option<Vec<_>>>()?
            },
            bundler_open: self.bool()?,
            configurable: self.bool()?,
        })
    }

    fn diagnostic(&mut self) -> Option<Diagnostic> {
        let code = intern(self.str()?);
        let severity = match self.u8()? {
            0 => Severity::Error,
            1 => Severity::Warning,
            _ => return None,
        };
        let span = self.span()?;
        let message = self.str()?.to_owned();
        let count = self.len()?;
        let mut suggestions = Vec::with_capacity(count);
        for _ in 0..count {
            suggestions.push(self.suggestion()?);
        }
        Some(Diagnostic {
            code,
            severity,
            span,
            message,
            suggestions,
        })
    }

    fn diagnostics(&mut self) -> Option<Vec<Diagnostic>> {
        let count = self.len()?;
        (0..count).map(|_| self.diagnostic()).collect()
    }

    fn suggestion(&mut self) -> Option<Suggestion> {
        let message = self.str()?.to_owned();
        let count = self.len()?;
        let mut edits = Vec::with_capacity(count);
        for _ in 0..count {
            edits.push(Edit {
                span: self.span()?,
                replacement: self.str()?.to_owned(),
            });
        }
        // As written: the edits were sorted when it was made.
        let mut suggestion = Suggestion::new(message, Vec::new());
        suggestion.edits = edits;
        Some(suggestion)
    }

    fn questions(&mut self) -> Option<Vec<Question>> {
        let count = self.len()?;
        (0..count)
            .map(|_| Some(Question::new(Ask::parse(self.str()?)?, self.span()?)))
            .collect()
    }

    fn pending(&mut self) -> Option<Vec<Pending>> {
        let count = self.len()?;
        let mut pending = Vec::with_capacity(count);
        for _ in 0..count {
            let questions = self.questions()?;
            let mut case = Pending::new(
                questions,
                self.diagnostics()?,
                self.diagnostics()?,
                self.diagnostics()?,
            );
            let fixes = self.len()?;
            for _ in 0..fixes {
                let suggestion = self.suggestion()?;
                let questions = self.questions()?;
                if questions.is_empty() {
                    return None;
                }
                case.gate(suggestion, questions);
            }
            pending.push(case);
        }
        Some(pending)
    }
}

/// A diagnostic's code as the `&'static str` the type holds: each distinct code is allocated
/// once per process (codes are a small fixed set: rule ids and compile error codes).
fn intern(code: &str) -> &'static str {
    static CODES: OnceLock<Mutex<FxHashSet<&'static str>>> = OnceLock::new();
    let codes = CODES.get_or_init(Mutex::default);
    let mut codes = codes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&known) = codes.get(code) {
        return known;
    }
    let leaked: &'static str = Box::leak(code.to_owned().into_boxed_str());
    codes.insert(leaked);
    leaked
}

fn kind_tag(kind: ImportKind) -> u8 {
    match kind {
        ImportKind::Import => 0,
        ImportKind::ReExport => 1,
        ImportKind::Dynamic => 2,
        ImportKind::TypeOnly => 3,
    }
}

fn kind_of(tag: u8) -> Option<ImportKind> {
    Some(match tag {
        0 => ImportKind::Import,
        1 => ImportKind::ReExport,
        2 => ImportKind::Dynamic,
        3 => ImportKind::TypeOnly,
        _ => return None,
    })
}

/// The entry for `parsed`, the result of processing the text with `digest` at `path`.
pub(crate) fn encode(path: &str, digest: Digest, parsed: &Parsed) -> Vec<u8> {
    let mut out = Writer(Vec::with_capacity(256));
    out.u8(FORMAT as u8);
    out.str(path);
    out.uint(digest.len);
    out.0.extend_from_slice(&digest.hash.to_le_bytes());
    match &parsed.imports {
        Ok(imports) => {
            out.u8(0);
            out.uint(imports.len() as u64);
            for import in imports {
                out.str(&import.specifier);
                out.u8(kind_tag(import.kind));
                out.span(import.span);
            }
        }
        Err(error) => {
            out.u8(1);
            out.diagnostic(error);
        }
    }
    match &parsed.summary {
        Ok(summary) => {
            out.u8(0);
            out.str(&summary.encode());
        }
        Err(error) => {
            out.u8(1);
            out.diagnostic(error);
        }
    }
    match &parsed.checks {
        None => out.u8(0),
        Some(checks) => {
            out.u8(1);
            out.u8(u8::from(checks.analyzed));
            match checks.unattested {
                solid_check::Unattested::No => out.u8(0),
                solid_check::Unattested::Marker(comment) => {
                    out.u8(1);
                    out.span(comment);
                }
                solid_check::Unattested::BuiltIns => out.u8(2),
            }
            out.diagnostics(&checks.local_definite);
            out.pending(&checks.pending);
            out.pending(&checks.import_pending);
            out.uint(checks.imported.len() as u64);
            for token in &checks.imported {
                out.span(token.token);
                out.str(&token.specifier);
                out.str(&token.imported);
            }
            out.uint(checks.uses.len() as u64);
            for found in &checks.uses {
                out.str(found.rule.id());
                out.str(&found.specifier);
                out.str(&found.imported);
                out.str(&found.local);
                out.str(&found.attribute);
                out.str(&found.tag);
                out.span(found.span);
                out.span(found.token);
                match found.gate {
                    None => out.u8(0),
                    Some(gate) => {
                        out.u8(1);
                        out.span(gate);
                    }
                }
            }
            match &checks.generated {
                None => out.u8(0),
                Some(spans) => {
                    // 1: the fixes were checked to load again, 2: not yet.
                    out.u8(if checks.fixes_verified { 1 } else { 2 });
                    out.uint(spans.len() as u64);
                    for &span in spans {
                        out.span(span);
                    }
                }
            }
            out.u8(match checks.programs {
                None => 0,
                Some(TypeScope::Checked) => 1,
                Some(TypeScope::Unchecked) => 2,
                Some(TypeScope::Unknown) => 3,
            });
            // The resolver's answer for the file's Solid specifiers, when asked: 0, or 1 and
            // the set's bits.
            match checks.redirects {
                None => out.u8(0),
                Some(redirects) => {
                    out.u8(1);
                    out.u8(redirects.bits());
                }
            }
            // Which imports every bundler keeps (`FileChecks::live_imports`): their count, then
            // one byte per eight, low bit first.
            out.uint(checks.live_imports.len() as u64);
            for chunk in checks.live_imports.chunks(8) {
                out.u8(chunk
                    .iter()
                    .enumerate()
                    .fold(0u8, |bits, (index, &live)| bits | (u8::from(live) << index)));
            }
            // What the module summaries proved of the imports, when asked: 0, or 1 and each
            // (specifier, name, answer, asked for a component), the answer as `Fact::encode`
            // writes it (a 0 byte for none).
            match &checks.constants {
                None => out.u8(0),
                Some(asked) => {
                    out.u8(1);
                    out.uint(asked.len() as u64);
                    for constant in asked {
                        out.str(&constant.specifier);
                        out.str(&constant.name);
                        match &constant.answer {
                            None => out.u8(0),
                            Some(answer) => {
                                out.u8(1);
                                out.str(&answer.encode());
                            }
                        }
                        out.u8(u8::from(constant.component));
                    }
                }
            }
            // What the props questions read of the file: 0, or 1 and its facts.
            match &checks.foreign {
                None => out.u8(0),
                Some(facts) => {
                    out.u8(1);
                    out.foreign(facts);
                }
            }
        }
    }
    out.u8(u8::from(parsed.script));
    let checksum = entry_checksum(&out.0);
    out.0.extend_from_slice(&checksum.to_le_bytes());
    out.0
}

/// The checksum that ends an entry: a damaged entry is a miss, never other results.
fn entry_checksum(bytes: &[u8]) -> u64 {
    xxh3_64_with_seed(bytes, 0x5011_d0c4_c4e5_0002)
}

/// What an entry holds, for the text with `digest` at `path` with checks at `generation`
/// (`None` without checks); `None` when the entry is for another file or text, or does not
/// decode.
pub(crate) fn decode(
    bytes: &[u8],
    path: &str,
    digest: Digest,
    generation: Option<u64>,
) -> Option<Parsed> {
    let (bytes, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if u64::from_le_bytes(checksum.try_into().ok()?) != entry_checksum(bytes) {
        return None;
    }
    let mut input = Reader { bytes, at: 0 };
    if u32::from(input.u8()?) != FORMAT || input.str()? != path {
        return None;
    }
    if input.uint()? != digest.len {
        return None;
    }
    let hash = input.bytes.get(input.at..input.at + 16)?;
    input.at += 16;
    if u128::from_le_bytes(hash.try_into().ok()?) != digest.hash {
        return None;
    }
    let imports = match input.u8()? {
        0 => {
            let count = input.len()?;
            let mut imports = Vec::with_capacity(count);
            for _ in 0..count {
                let specifier = input.str()?.to_owned();
                let kind = kind_of(input.u8()?)?;
                let span = input.span()?;
                imports.push(ImportRecord {
                    specifier,
                    kind,
                    span,
                });
            }
            Ok(imports)
        }
        1 => Err(input.diagnostic()?),
        _ => return None,
    };
    let summary = match input.u8()? {
        0 => Ok(Summary::decode(input.str()?).ok()?),
        1 => Err(input.diagnostic()?),
        _ => return None,
    };
    let checks = match (input.u8()?, generation) {
        (0, None) => None,
        (1, Some(generation)) => {
            let analyzed = match input.u8()? {
                0 => false,
                1 => true,
                _ => return None,
            };
            let unattested = match input.u8()? {
                0 => solid_check::Unattested::No,
                1 => solid_check::Unattested::Marker(input.span()?),
                2 => solid_check::Unattested::BuiltIns,
                _ => return None,
            };
            let local_definite = input.diagnostics()?;
            let pending = input.pending()?;
            let import_pending = input.pending()?;
            let count = input.len()?;
            let mut imported = Vec::with_capacity(count);
            for _ in 0..count {
                imported.push(ImportedToken {
                    token: input.span()?,
                    specifier: input.str()?.to_owned(),
                    imported: input.str()?.to_owned(),
                });
            }
            let count = input.len()?;
            let mut uses = Vec::with_capacity(count);
            for _ in 0..count {
                uses.push(ImportUse {
                    rule: ProjectRule::from_id(input.str()?)?,
                    specifier: input.str()?.to_owned(),
                    imported: input.str()?.to_owned(),
                    local: input.str()?.to_owned(),
                    attribute: input.str()?.to_owned(),
                    tag: input.str()?.to_owned(),
                    span: input.span()?,
                    token: input.span()?,
                    gate: match input.u8()? {
                        0 => None,
                        1 => Some(input.span()?),
                        _ => return None,
                    },
                });
            }
            let marker = input.u8()?;
            let generated = match marker {
                0 => None,
                1 | 2 => {
                    let count = input.len()?;
                    Some(
                        (0..count)
                            .map(|_| input.span())
                            .collect::<Option<Vec<_>>>()?,
                    )
                }
                _ => return None,
            };
            let programs = match input.u8()? {
                0 => None,
                1 => Some(TypeScope::Checked),
                2 => Some(TypeScope::Unchecked),
                3 => Some(TypeScope::Unknown),
                _ => return None,
            };
            let redirects = match input.u8()? {
                0 => None,
                1 => Some(solid_semantic::calls::Redirected::from_bits(input.u8()?)?),
                _ => return None,
            };
            // A count of bits, eight to a byte: bounded by the bytes left times eight.
            let count = usize::try_from(input.uint()?).ok()?;
            if count.div_ceil(8) > input.bytes.len().saturating_sub(input.at) {
                return None;
            }
            let mut live_imports = Vec::with_capacity(count);
            for _ in 0..count.div_ceil(8) {
                let bits = input.u8()?;
                for index in 0..8 {
                    if live_imports.len() < count {
                        live_imports.push(bits & (1 << index) != 0);
                    }
                }
            }
            let constants = match input.u8()? {
                0 => None,
                1 => {
                    let count = input.len()?;
                    let mut asked = Vec::with_capacity(count);
                    for _ in 0..count {
                        asked.push(crate::store::AskedConstant {
                            specifier: input.str()?.to_owned(),
                            name: input.str()?.to_owned(),
                            answer: match input.u8()? {
                                0 => None,
                                1 => Some(solid_summary::Fact::decode(input.str()?)?),
                                _ => return None,
                            },
                            component: match input.u8()? {
                                0 => false,
                                1 => true,
                                _ => return None,
                            },
                        });
                    }
                    Some(asked)
                }
                _ => return None,
            };
            let foreign = match input.u8()? {
                0 => None,
                1 => Some(std::sync::Arc::new(input.foreign()?)),
                _ => return None,
            };
            Some(FileChecks {
                generation,
                analyzed,
                unattested,
                analysis: OnceLock::new(),
                local: crate::store::resolved(&local_definite, &pending, None, generated.is_some()),
                local_definite,
                pending,
                import_pending,
                imported,
                uses,
                cross: Vec::new(),
                cross_definite: Vec::new(),
                cross_pending: Vec::new(),
                generated,
                fixes_verified: marker != 2,
                verdicts: std::sync::Mutex::default(),
                programs,
                redirects,
                constants,
                live_imports,
                foreign,
            })
        }
        _ => return None,
    };
    let script = match input.u8()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    (input.at == bytes.len()).then_some(Parsed {
        imports,
        summary,
        checks,
        script,
    })
}

// ---- modules summarized by another loader -----------------------------------------------

/// The key of a module another loader summarizes (`solid_resolve::Packages`: a package's
/// module) from `text` at `path`, in `namespace` (the loader's name and its own inputs, such
/// as the package's version), under this build and D8's format version.
pub fn module_key(namespace: &str, path: &str, text: &str) -> u128 {
    let mut hasher = Xxh3::new();
    field(&mut hasher, b"solid-project module");
    field(&mut hasher, &FORMAT.to_le_bytes());
    field(&mut hasher, BUILD_ID.as_bytes());
    field(&mut hasher, solid_summary::FORMAT_VERSION.as_bytes());
    field(&mut hasher, namespace.as_bytes());
    field(&mut hasher, path.as_bytes());
    field(&mut hasher, text.as_bytes());
    hasher.digest128()
}

/// The entry of a module's records and summary (`None`: opaque), for `text` at `path`.
pub fn encode_module(
    path: &str,
    text: &str,
    imports: &[ImportRecord],
    summary: Option<&Summary>,
) -> Vec<u8> {
    let parsed = Parsed {
        imports: Ok(imports.to_vec()),
        summary: summary
            .cloned()
            .ok_or_else(|| Diagnostic::error("solid/opaque", Span::default(), String::new())),
        checks: None,
        script: false,
    };
    encode(path, Digest::of(text), &parsed)
}

/// What [`encode_module`] stored for `text` at `path`; `None` on a miss.
pub fn decode_module(
    bytes: &[u8],
    path: &str,
    text: &str,
) -> Option<(Vec<ImportRecord>, Option<Summary>)> {
    let parsed = decode(bytes, path, Digest::of(text), None)?;
    Some((parsed.imports.ok()?, parsed.summary.ok()))
}

/// A store with the key context of the project's current checks.
#[derive(Clone)]
pub(crate) struct Cache {
    pub store: Arc<dyn Store>,
    pub context: Xxh3,
}
