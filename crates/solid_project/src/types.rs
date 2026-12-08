//! The type layer's side of the project host (ARCHITECTURE.md D12): which files' type questions
//! need answers, what a batch of them asks a [`TypeOracle`], and which answers an edit makes
//! stale. The host stays I/O-free: the oracle (`solid_types`: TypeScript 7's API, served in
//! process by tsrs) is the host's, as the disk cache's [`Store`] is.
//!
//! # What a file's answers depend on
//!
//! The type of an expression in a file depends on the file's text, on what its imports declare
//! (transitively: a type is read through re-exports and through the types the imported
//! declarations name), on the compiler configuration (the `tsconfig` chain), the global
//! declarations (`.d.ts` files, a script's top-level declarations) and the packages
//! installed. So a file's answers are kept while
//!
//! - its own text is unchanged (an edit drops them: their spans moved),
//! - no file in its transitive import closure changed its *declaration signature*: an edit to
//!   a file marks the answers of its transitive importers stale, and the next batch asks the
//!   oracle whether the edited file's declarations changed (its `.d.ts`, what `tsc --build`
//!   compares); when they did not, the stale answers are kept as they are and nothing is
//!   asked again (a body edit), when they did, the importers ask again (an
//!   [`Ask::Declared`] answer also when the edit changed the file's leading comments or its
//!   `declare`s, which the signature does not show: `coverage_token`),
//! - the environment ([`crate::Project::set_type_env`]: the host's hash of the configuration
//!   files, the lockfile, the `.d.ts` files, the set of project file paths, and the oracle's
//!   identity) is unchanged; an edited script (a file with no import or export: its
//!   declarations are global) makes every answer stale;
//! - across processes, what the programs read outside the project is as it was (*Outside
//!   inputs*).
//!
//! Each answer set records its file's closure as it was answered: the project files of the
//! transitive import closure (before a file's questions are first asked, the imports its
//! closure deferred under lazy resolution are worked out), each with its text's hash. An edit
//! makes stale exactly the answer sets whose recorded closure holds the edited file (or a file
//! whose imports resolve elsewhere now).
//!
//! # Program membership
//!
//! An [`Ask::Checked`] answer (whether a TypeScript program checks the file), and an
//! [`Ask::Rejected`] one (read in every program holding the file), depends on more than
//! the file's closure: on the configs a checking program can be opened from (the resolver's
//! `program_configs`) and on every import edge that leads from a program's root files to the file,
//! which an edit of any other file can add or remove. So, in a process, the [`Ask::Checked`]
//! answers of every file that asked are made provisional (asked again, shown until then) when an
//! edit changes any file's import specifiers or resolutions, when an edited text (before or after)
//! holds a reference the import graph does not record (`require`, a JSDoc `@import`, an
//! `import(...)` type, a `/// <reference`), and when the configs may have changed (the coverage's
//! own events, `rescope_js`). A reply planned before such an edit is provisional too. Across
//! processes, the disk cache key of a file that asks it also holds the configs' digest and every
//! project file's path and text: any edit anywhere, or any config change, asks it again. The
//! configs' digest ([`crate::ProgramConfigs::digest`]) also holds every other file a program
//! may take from the search, by path, and a declaration file's text (#158): a module the host
//! does not load (a `.mjs`, a gitignored importer) appearing or disappearing asks it again.
//! Such a module's edit is not in the key: an answer read through a program holding one is
//! never kept (`TypeReply::volatile`), so a kept answer was read with none. Nor is a file the
//! walk did not see: an answer read through a program holding one outside the searched roots
//! or in a cache directory is never kept either, and when a program may take files the walk
//! did not list ([`crate::ProgramConfigs::listed`]) no such answer is kept at all. A live host
//! (`--watch`, the language server) keeps none either: the walk is read once, and the modules
//! it does not track come and go unheard.
//!
//! # Outside inputs
//!
//! An answer also depends on what its programs read that the project does not hold: the
//! packages under `node_modules` (their declaration files, their JSON read with
//! `resolveJsonModule`, the `package.json` that says which file a specifier means), a
//! `node_modules` directory in the sources reached by a relative import, a gitignored module.
//! No lockfile stands in for them (#164): the checked directory may not hold the workspace's,
//! it may be gitignored or missing, and patch-package, `npm link` or a hand edit change
//! `node_modules` without it. So the disk cache keeps, per environment, a *manifest*
//! (`crate::outside`) of what each such input was on disk, and every answer's key holds the
//! manifest's *generation*, a hash of its entries:
//!
//! - after a batch, before an answer is kept, the oracle's [`TypeReply::inputs`] (every source
//!   file of the programs that answered) give the paths to record
//!   ([`crate::outside::outside_paths`]): each input the project does not hold, the
//!   directories holding it (in a package, down from its root: a file added beside one read),
//!   and the `node_modules` directory beside every directory above an input, where a bare
//!   specifier is looked up. TypeScript's API does not say where resolution looked and found
//!   nothing (its failed-lookup locations), so a `node_modules` directory's state covers every
//!   package in it, read or not: the names and link targets (a package added, removed or
//!   relinked), each package root's listing and `package.json` (an untyped package that gains
//!   `index.d.ts`, a `types` or `exports` edit), scopes (`@types/`) alike. Each is recorded as the
//!   host's store sees it ([`crate::cache::Store::disk`]: a file's text digest, a directory's
//!   listing, or nothing), only once it settled before the oracle's session began
//!   ([`TypeReply::read_since`]): an input that changed since, or a file the programs read that
//!   is gone, keeps nothing of the batch. Recording new paths grows the generation; the
//!   earlier ones stay (up to `crate::outside::GENERATIONS`), since what was kept under them
//!   read a part of the entries, so a run that reads a new package does not lose the others;
//!   A batch is kept only while every entry already recorded is still settled the same way;
//! - a later process reads the manifest once and checks every entry (a stat, and a read only
//!   when the metadata changed, or on a file system whose stamps are not trusted:
//!   `solid_cache`); any entry that differs (an edit, an install, a removal) takes nothing
//!   from the cache, and that run records a new manifest.
//!
//! The same inputs in the same states give the same generation, so switching back to an
//! earlier state finds its answers again. Not seen:
//! - a file appearing in a subdirectory of an installed package that holds none of the files
//!   read (`tp/sub/x.d.ts`, where `import('tp/sub/x')` failed), with the package's root and
//!   `package.json` unchanged;
//! - for the answers that do not read programs (not [`Ask::Checked`] nor [`Ask::Rejected`]),
//!   a hand edit of an installed package's config a `tsconfig` extends (the membership key's
//!   universe reads it, the lockfile in the environment stands for its installs).
//!
//! # Across processes
//!
//! Answers are kept in the disk cache (the project's [`crate::cache::Store`]) under the key of
//! the environment, the outside inputs' generation and the file's path and text, with the
//! recorded closure: a hit counts only
//! if every file of the closure is in the project with the recorded text. What the closure is
//! depends only on those texts, the resolver's configuration and the set of files (all in the
//! environment), so a warm run checks it without resolving anything, and a warm run whose
//! files all hit never creates the type layer.

use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use solid_check::types::{Answer, Ask, Question};
use xxhash_rust::xxh3::Xxh3;

use crate::graph::FileId;

pub use crate::store::Answers;

/// What answers a batch of type questions: the host's type layer.
pub trait TypeOracle {
    /// What the answers depend on besides the files (the type checker and its version): part
    /// of every cache key.
    fn identity(&self) -> String;

    /// Answers `batch`. An error means nothing could be typed (the oracle failed or is missing):
    /// every question of the batch is then unknown, the fast-facts result.
    fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String>;
}

/// One file's questions.
#[derive(Clone, Debug)]
pub struct TypeRequest {
    pub file: FileId,
    pub path: String,
    /// The text the questions' spans are offsets in (the project's: an editor's unsaved text
    /// included).
    pub text: Arc<str>,
    pub questions: Vec<Question>,
    /// The project files whose edits made the file's answers stale, by path: the file asks
    /// again only when one of them changed its declaration signature. Empty: the file has no
    /// answers yet, it asks.
    pub because: Vec<String>,
    /// The file's revision the questions belong to ([`crate::Project::apply_types`] drops a
    /// reply to an older one).
    pub(crate) revision: u64,
    pub(crate) because_ids: Vec<FileId>,
    /// The edits each of the file's [`Ask::Verify`] questions applies, with the cases gating a
    /// suggestion on it, in the order of `questions` ([`Verify`]).
    pub verify: Vec<Verify>,
    /// For a file that asks [`Ask::Checked`]: [`TypeState::checked_epoch`] when planned (a
    /// reply planned before an edit that can move a file into or out of a program is
    /// provisional), and the disk cache key's membership part ([`crate::Project`]'s
    /// `checked_key`), as of the plan.
    pub(crate) checked: Option<(u64, Option<u128>)>,
    /// [`TypeState::verify_epoch`] when planned.
    pub(crate) verify_epoch: u64,
}

/// An [`Ask::Verify`] question of a [`TypeRequest`] (research 2.3, T1): the edits of the
/// suggestion it verifies, so the oracle can type the edited text (an overlay of the file in a
/// snapshot of its own), and the file's cases gating a suggestion on it: the oracle answers it
/// unknown, without typing anything, when none of them reports that suggestion under the
/// request's other answers ([`solid_check::types::Pending::offers`]).
#[derive(Clone, Debug)]
pub struct Verify {
    pub question: Question,
    pub edits: Vec<solid_kernel::Edit>,
    pub cases: Vec<solid_check::types::Pending>,
}

/// The [`Verify`] list of `cases`' questions: one per [`Ask::Verify`] question, sorted by it.
pub(crate) fn verify_list<'c>(
    cases: impl Iterator<Item = &'c solid_check::types::Pending>,
) -> Vec<Verify> {
    let mut list: Vec<Verify> = Vec::new();
    // Each question's place in `list`, and the last case listed for it.
    let mut at: FxHashMap<Question, (usize, usize)> = FxHashMap::default();
    for (number, case) in cases.enumerate() {
        for gate in &case.fixes {
            for question in &gate.questions {
                solid_kernel::work::tick();
                if !matches!(question.ask, Ask::Verify(_)) {
                    continue;
                }
                match at.get_mut(question) {
                    Some((index, last)) => {
                        // A case is listed once (it may gate several fixes on one question).
                        if *last != number {
                            *last = number;
                            list[*index].cases.push(case.clone());
                        }
                    }
                    None => {
                        at.insert(*question, (list.len(), number));
                        list.push(Verify {
                            question: *question,
                            edits: gate.suggestion.edits.clone(),
                            cases: vec![case.clone()],
                        });
                    }
                }
            }
        }
    }
    list.sort_by_key(|verify| verify.question);
    list
}

/// The notice a live host (`solid-check --watch`, the language server) prints once when a
/// TypeScript program reads a file it does not hold (`config`'s program, `file`): an input whose
/// edits it never hears ([`TypeBatch::tracked`]), so the oracle proves nothing that may depend
/// on it.
pub fn unseen_notice(config: &str, file: &str) -> String {
    format!(
        "the TypeScript program of {config} reads {file}, which is not checked here (ignored, or \
         an extension the checker does not load), so its edits are never heard while this session \
         lasts: no span that program may report on is proven accepted, nor any JavaScript file \
         unchecked, and the rules that report only there report nothing. A single run (`solid-check` \
         without `--watch`) reads it as it is."
    )
}

/// A batch of questions for the oracle, made by [`Project::type_plan`].
#[derive(Clone, Debug, Default)]
pub struct TypeBatch {
    pub requests: Vec<TypeRequest>,
    /// The project files whose text changed since the previous batch, by path: the oracle
    /// reads them again.
    pub changed: Vec<String>,
    /// The files whose declaration signature the stale requests depend on (the union of their
    /// `because`), by path.
    pub signatures: Vec<String>,
    /// Texts that differ from the disk's, by path (an editor's open documents): the host adds
    /// them; the oracle reads these instead of the files.
    pub overlays: Vec<(String, Arc<str>)>,
    /// Questions answered from the disk cache while planning (not in `requests`).
    pub from_cache: usize,
    /// The files whose results those cached answers changed: [`crate::Project::apply_types`]
    /// reports them with the oracle's (sol-pr42 P1: a cache hit reaches the host's
    /// publication as an answer does).
    pub cached_changed: Vec<FileId>,
    /// When a request asks [`Ask::Checked`] or [`Ask::Rejected`]: the configs a program can be
    /// opened from (`Resolver::program_configs`), what the oracle opens to answer them. `None`
    /// otherwise, or when the resolver knows no workspace (the oracle then proves nothing
    /// unchecked, and no span unreported).
    pub programs: Option<Arc<crate::ProgramConfigs>>,
    /// With `programs`: the project's files (normalized paths), what the host tracks. A source
    /// file of a program outside them (a gitignored importer, an extension the host does not
    /// load) is an input whose edits the host never hears: the oracle proves nothing that may
    /// depend on it (sol-pr42 P1).
    pub tracked: Option<Arc<Vec<String>>>,
}

impl TypeBatch {
    /// The number of questions the batch asks.
    pub fn questions(&self) -> usize {
        self.requests
            .iter()
            .map(|request| request.questions.len())
            .sum()
    }
}

/// What the oracle answered.
#[derive(Clone, Debug, Default)]
pub struct TypeReply {
    /// Of [`TypeBatch::signatures`], the paths whose declaration signature changed (or could
    /// not be compared).
    pub signatures_changed: FxHashSet<String>,
    /// One per request, in order: the answers to its questions in order, or `None` when the
    /// request was skipped (every file of its `because` kept its signature).
    pub answers: Vec<Option<Vec<Answer>>>,
    /// The requests (by index) whose answers read a program holding a file the disk cache's
    /// key does not hold: one the host does not track ([`TypeBatch::tracked`]), whose edit is
    /// never heard (sol-pr42 P1), or one outside the walk that keys it
    /// ([`crate::ProgramConfigs::digest`]: outside the searched roots, or in a cache
    /// directory). They are not kept in the disk cache.
    pub volatile: FxHashSet<usize>,
    /// Every source file of the programs that answered (their default projects, and those the
    /// membership and holders indexes read), as the programs name them, the bundled libraries
    /// aside: what the disk cache records the state of before it keeps an answer (*Outside
    /// inputs*). An oracle that cannot list them marks its answers `volatile`.
    pub inputs: Vec<String>,
    /// When the oracle may first have read them (its session's start): an input changed
    /// since is not recorded, and nothing of the batch is kept. `None` with `inputs`: nothing
    /// is kept.
    pub read_since: Option<std::time::SystemTime>,
}

/// A file's type answers and whether they are current.
#[derive(Clone, Debug, Default)]
pub(crate) struct FileTypes {
    pub answers: Answers,
    /// The project files of the file's import closure when it was answered, sorted.
    pub closure: Vec<FileId>,
    /// The files whose edits made these answers stale (empty: current).
    pub stale: Vec<FileId>,
    /// Answered by the oracle in this process (not taken from the disk cache): its snapshot
    /// then held every file of the closure, so it can compare an edited file's declarations
    /// with what these answers saw. Stale answers that are not live are asked again.
    pub live: bool,
    /// Carried through an edit of the file's own text ([`carry`]): shown until the file's
    /// questions are asked again, never cached, never a reason to skip a question.
    pub provisional: bool,
}

/// The length of the longest common prefix of `a` and `b`, compared a word at a time (an
/// editor's keystroke carries the answers of a large file through this).
fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    let len = a.len().min(b.len());
    let mut at = 0;
    while at + 8 <= len && a[at..at + 8] == b[at..at + 8] {
        at += 8;
    }
    while at < len && a[at] == b[at] {
        at += 1;
    }
    at
}

/// The length of the longest common suffix of `a` and `b`, a word at a time.
fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    let len = a.len().min(b.len());
    let (a, b) = (&a[a.len() - len..], &b[b.len() - len..]);
    let mut at = 0;
    while at + 8 <= len && a[len - at - 8..len - at] == b[len - at - 8..len - at] {
        at += 8;
    }
    while at < len && a[len - at - 1] == b[len - at - 1] {
        at += 1;
    }
    at
}

/// The answers of `old` that still describe `new` (an edit of the file): those whose question
/// lies wholly before the first changed byte keep their span, those wholly after the last one
/// move by the edit's length; the rest are dropped. They are provisional: the file asks again,
/// but meanwhile an editor does not lose the typed results of the code the edit did not touch.
pub(crate) fn carry(old: &str, new: &str, answers: &Answers) -> Answers {
    if answers.is_empty() {
        return Answers::default();
    }
    let prefix = common_prefix(old.as_bytes(), new.as_bytes());
    let suffix = common_suffix(&old.as_bytes()[prefix..], &new.as_bytes()[prefix..]);
    let (prefix, old_tail) = (prefix as u32, (old.len() - suffix) as u32);
    let delta = new.len() as i64 - old.len() as i64;
    answers
        .iter()
        // An edited text's typing depends on the whole file: an edit anywhere may make a fix
        // break, so no verdict survives one; nor a declaration's coverage, which a pragma or a
        // `declare` anywhere in the file changes; nor a grant's gate (a type-granted fix is offered
        // only on the answers of the text it edits).
        .filter(|(question, _)| {
            !matches!(
                question.ask,
                Ask::Verify(_)
                    | Ask::Declared
                    | Ask::NeverBlank
                    | Ask::NeverBlankCalled
                    | Ask::NeverBlankMember
                    | Ask::PrimitiveItemsMember
                    | Ask::KeyNames
                    | Ask::KeyNamesMember
                    | Ask::KeyNamesCalled
                    | Ask::Unreported
            )
        })
        .filter_map(|(question, answer)| {
            let span = question.span;
            let span = if span.end <= prefix {
                span
            } else if span.start >= old_tail {
                solid_kernel::Span::new(
                    (i64::from(span.start) + delta) as u32,
                    (i64::from(span.end) + delta) as u32,
                )
            } else {
                return None;
            };
            Some((Question::new(question.ask, span), *answer))
        })
        .collect()
}

/// What the project keeps for the type layer.
#[derive(Default)]
pub(crate) struct TypeState {
    /// The environment's hash ([`crate::Project::set_type_env`]), the oracle's identity in it.
    pub env: u128,
    /// The paths whose text changed since the last plan (a file's first load is not a
    /// change: the oracle reads the same disk; [`crate::Project::types_changed`] adds a
    /// watched change).
    pub changed: FxHashSet<String>,
    /// The files whose text changed since the last propagation of staleness.
    pub edited: Vec<FileId>,
    /// The files an edit ever changed the [`coverage_token`] of in this process (an old text
    /// not read counts): a stale file asking [`Ask::Declared`] for one of their edits asks
    /// again whatever their signatures. Never cleared: such edits are rare, and a later edit
    /// that changes no token may follow one the file did not ask again for yet.
    pub coverage_edited: FxHashSet<FileId>,
    /// Of `edited`, the files loaded for the first time: not edits of what the oracle read
    /// (it read the same disk), so a script among them leaves the other answers alone (a file
    /// a host adds while running changes its environment's set of paths instead).
    pub first_loads: FxHashSet<FileId>,
    /// The files edited since the last pass that were scripts before the edit (what a file was
    /// decides with what it is: a script turned module takes its globals away).
    pub were_scripts: FxHashSet<FileId>,
    /// A script was removed since the last pass: its globals went with it.
    pub script_removed: bool,
    /// [`crate::Project::set_typed_fixes`] turned off: no [`Ask::Verify`] is typed (each
    /// answers unknown, its fix withheld) and no answer set holding one is kept in the disk
    /// cache.
    pub untyped_fixes: bool,
    /// Bumped on every edit of a project file (see [`crate::Project`]'s `drop_verified`): a
    /// reply planned before one types fixes against texts that changed since, so its
    /// [`Ask::Verify`] answers are dropped.
    pub verify_epoch: u64,
    /// The files whose answers hold an [`Ask::Verify`] one (a superset).
    pub verify_files: FxHashSet<FileId>,
    /// The files that may wait for answers: every file whose questions, answers or staleness
    /// changed since the last plan (a superset; the plan keeps those that do), so neither
    /// [`crate::Project::wants_types`] nor the plan looks at the others.
    pub candidates: FxHashSet<FileId>,
    /// For each file, the files whose answers recorded it in their closure (added when a
    /// closure is recorded, never removed: each use checks the closure still holds it).
    pub dependents: FxHashMap<FileId, Vec<FileId>>,
    /// Working out deferred imports: an import resolved late means what it always meant, so
    /// it changes no answer.
    pub resolving: bool,
    /// Bumped each time the [`Ask::Checked`] answers are made provisional (see *Program
    /// membership*).
    pub checked_epoch: u64,
    /// The files whose answers hold an [`Ask::Checked`] one (a superset).
    pub checked_files: FxHashSet<FileId>,
    /// Whether a batch ever asked [`Ask::Checked`] (or the disk cache answered one): only then
    /// does an edit's text get searched for references the graph does not record.
    pub checked_asked: bool,
    /// An edit since the last propagation changed a text that may refer to a file outside the
    /// import graph (see *Program membership*).
    pub unseen_references: bool,
    /// The graph's count of specifier edits when last propagated.
    pub specifier_edits: u64,
    /// The outside inputs' manifest (*Outside inputs*), as read for [`TypeState::env`].
    pub outside: Outside,
}

/// The outside inputs' manifest of the disk cache (*Outside inputs*), as this process knows it.
#[derive(Default)]
pub(crate) struct Outside {
    /// The environment it was read for (`None`: not read yet).
    pub env: Option<u128>,
    /// The generations answers are taken under, the latest (what they are kept under) last:
    /// the cache's manifest's while every entry still holds what it recorded, then grown with
    /// what this process records. Empty: no manifest held (none kept, or an input changed):
    /// nothing is taken.
    pub generations: Vec<u128>,
    /// Its entries, sorted by path.
    pub entries: Vec<(String, crate::cache::OnDisk)>,
    /// Their paths.
    pub recorded: FxHashSet<String>,
}

/// Whether `text` may refer to another file in a way the import graph does not record: a
/// CommonJS `require`, a JSDoc `@import`, an `import(...)` type or a dynamic import of a computed
/// specifier, a triple-slash `/// <reference`. A TypeScript program follows them.
pub(crate) fn may_refer_unseen(text: &str) -> bool {
    let bytes = text.as_bytes();
    memchr::memmem::find(bytes, b"require").is_some()
        || memchr::memmem::find(bytes, b"import").is_some_and(|_| {
            memchr::memmem::find(bytes, b"@import").is_some()
                || memchr::memmem::find_iter(bytes, b"import")
                    .any(|at| call_follows(&bytes[at + 6..]))
        })
        || memchr::memmem::find(bytes, b"<reference").is_some()
}

/// Whether `rest` (what follows an `import` token) may open a call: `(` after any whitespace,
/// or a comment there (`import /* gap */ (`, sol-pr42 P1) or a character the scan does not
/// read (non-ASCII whitespace): a doubt counts as a call. Constant work per token.
fn call_follows(rest: &[u8]) -> bool {
    match rest.iter().find(|byte| !byte.is_ascii_whitespace()) {
        Some(b'(' | b'/') => true,
        Some(byte) => !byte.is_ascii(),
        None => false,
    }
}

/// Whether `text` may hold TypeScript's `declare` keyword (an ambient declaration: `declare
/// const`, `declare global`, `declare module`, a class's `declare` field), each of its letters
/// written as itself or as a `\u` escape (TypeScript's scanner reads an escaped keyword as the
/// keyword), not inside a longer ASCII identifier. Comments and strings are not told apart:
/// a word there is a doubt, which only silences. One pass, bounded work per position.
pub fn mentions_declare(text: &str) -> bool {
    const WORD: &[u8] = b"declare";
    let bytes = text.as_bytes();
    let ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$';
    // The letter at `at`, as itself or a `\uXXXX` / `\u{X…}` escape: its end.
    let letter = |at: usize, expected: u8| -> Option<usize> {
        match *bytes.get(at)? {
            byte if byte == expected => Some(at + 1),
            b'\\' if bytes.get(at + 1) == Some(&b'u') => {
                let (digits, end) = if bytes.get(at + 2) == Some(&b'{') {
                    let close = bytes[at + 3..].iter().take(9).position(|&b| b == b'}')?;
                    (&bytes[at + 3..at + 3 + close], at + 4 + close)
                } else {
                    (bytes.get(at + 2..at + 6)?, at + 6)
                };
                let digits = std::str::from_utf8(digits).ok()?;
                (u32::from_str_radix(digits, 16).ok()? == u32::from(expected)).then_some(end)
            }
            _ => None,
        }
    };
    solid_kernel::work::add(bytes.len());
    (0..bytes.len()).any(|start| {
        if !matches!(bytes[start], b'd' | b'\\') || (start > 0 && ident(bytes[start - 1])) {
            return false;
        }
        let mut at = start;
        for &expected in WORD {
            match letter(at, expected) {
                Some(end) => at = end,
                None => return false,
            }
        }
        bytes.get(at).is_none_or(|&byte| !ident(byte))
    })
}

/// What [`Ask::Declared`] reads of a file's text beyond its declaration signature, hashed: the
/// text before its first token (a BOM, a `#!` line, the spaces and comments where TypeScript
/// reads `// @ts-check` and `// @ts-nocheck`, raw: any change there counts) and whether it
/// may hold a `declare` ([`mentions_declare`]). An edit that changes it makes the files asking
/// [`Ask::Declared`] that recorded the edited file ask again whatever its signature
/// (`TypeState::coverage_edited`). Linear in the text.
pub(crate) fn coverage_token(text: &str) -> u64 {
    let bytes = text.as_bytes();
    let mut at = 0;
    if bytes.starts_with("\u{feff}".as_bytes()) {
        at = 3;
    }
    if bytes[at..].starts_with(b"#!") {
        at += bytes[at..]
            .iter()
            .position(|&byte| byte == b'\n' || byte == b'\r')
            .unwrap_or(bytes.len() - at);
    }
    solid_kernel::work::add(bytes.len());
    loop {
        let rest = &text[at..];
        if let Some(body) = rest.strip_prefix("//") {
            at += 2 + body
                .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                .unwrap_or(body.len());
        } else if let Some(body) = rest.strip_prefix("/*") {
            match body.find("*/") {
                Some(end) => at += 2 + end + 2,
                None => {
                    at = text.len();
                    break;
                }
            }
        } else if let Some(c) = rest
            .chars()
            .next()
            .filter(|c| c.is_whitespace() || *c == '\u{feff}')
        {
            at += c.len_utf8();
        } else {
            break;
        }
    }
    let mut hasher = Xxh3::new();
    hasher.update(&text.as_bytes()[..at]);
    hasher.update(&[u8::from(mentions_declare(text))]);
    hasher.digest()
}

/// Whether the questions' answers depend on the programs holding the file ([`Ask::Checked`],
/// and [`Ask::Rejected`], read in every program holding it): they carry the membership key and
/// go provisional when an edit can move files into or out of programs.
pub(crate) fn asks_checked(questions: &[Question]) -> bool {
    questions
        .iter()
        .any(|question| reads_programs(question.ask))
}

/// Whether an answer to `ask` depends on the programs holding the file ([`asks_checked`]): the
/// membership ([`Ask::Checked`], and [`Ask::Declared`]'s of the declaring files) or their
/// diagnostics ([`Ask::reads_diagnostics`]).
pub(crate) fn reads_programs(ask: Ask) -> bool {
    matches!(ask, Ask::Checked | Ask::Declared) || ask.reads_diagnostics() || ask.is_key_names()
}

/// Whether an answer to `ask` reads another file's text beyond its declaration signature: an
/// [`Ask::Declared`] answer reads the declaring file's pragmas and whether it holds a
/// `declare`, which its declaration emit does not show (a `// @ts-check` added to a
/// JavaScript file, `const` made `declare const`). A stale file asking it asks again whatever
/// the signature of an edited file whose [`coverage_token`] changed (*What a file's answers
/// depend on*).
pub(crate) fn reads_texts(ask: Ask) -> bool {
    ask == Ask::Declared || matches!(ask, Ask::KeyNamesMember | Ask::KeyNamesCalled)
}

/// The disk-cache key of a file's answers: see the module documentation.
pub(crate) fn key(
    env: u128,
    outside: u128,
    path: &str,
    text: crate::cache::Digest,
    membership: u128,
) -> u128 {
    let mut hasher = Xxh3::new();
    let field = |hasher: &mut Xxh3, bytes: &[u8]| {
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    };
    field(&mut hasher, b"solid-project types");
    field(&mut hasher, &crate::cache::FORMAT.to_le_bytes());
    field(&mut hasher, crate::cache::BUILD_ID.as_bytes());
    field(&mut hasher, &env.to_le_bytes());
    // The generation of the outside inputs' manifest (*Outside inputs*).
    field(&mut hasher, &outside.to_le_bytes());
    field(&mut hasher, path.as_bytes());
    field(&mut hasher, &text.len.to_le_bytes());
    field(&mut hasher, &text.hash.to_le_bytes());
    // [`Ask::Checked`]'s inputs beyond the closure; 0 when the file does not ask it.
    field(&mut hasher, &membership.to_le_bytes());
    hasher.digest128()
}

/// The hash a closure records a file's path by.
pub(crate) fn path_hash(path: &str) -> u64 {
    xxhash_rust::xxh3::xxh3_64_with_seed(path.as_bytes(), 0x5011_d0c4_7e5e_0001)
}

/// The digest of a closure: its files' path hashes and text digests, in order.
pub(crate) fn digest(closure: impl Iterator<Item = (u64, u128)>) -> u64 {
    let mut hasher = Xxh3::new();
    for (path, text) in closure {
        hasher.update(&path.to_le_bytes());
        hasher.update(&text.to_le_bytes());
    }
    hasher.digest()
}

/// The cache entry of `answers` to `questions`, with the closure they were answered in (each
/// file's path hash and text hash): the path hashes, the closure's [`digest`], then one line
/// per question.
pub(crate) fn encode(
    questions: &[Question],
    answers: &Answers,
    closure: &[(u64, u128)],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + closure.len() * 8 + questions.len() * 16);
    out.extend_from_slice(&(closure.len() as u32).to_le_bytes());
    for (path, _) in closure {
        out.extend_from_slice(&path.to_le_bytes());
    }
    out.extend_from_slice(&digest(closure.iter().copied()).to_le_bytes());
    for question in questions {
        let answer = answers.get(question).copied().unwrap_or_default();
        out.extend_from_slice(
            format!(
                "{} {} {} {}\n",
                question.ask.as_str(),
                question.span.start,
                question.span.end,
                answer.as_char()
            )
            .as_bytes(),
        );
    }
    out
}

/// What an entry holds for exactly `questions`: the answers, the closure's path hashes and its
/// digest; `None` when it is for other questions or does not decode.
pub(crate) fn decode(bytes: &[u8], questions: &[Question]) -> Option<(Answers, Vec<u64>, u64)> {
    let word = |at: usize| -> Option<u64> {
        Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
    };
    let count = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?) as usize;
    let closure: Vec<u64> = (0..count)
        .map(|index| word(4 + index * 8))
        .collect::<Option<_>>()?;
    let digest = word(4 + count * 8)?;
    let text = std::str::from_utf8(bytes.get(12 + count * 8..)?).ok()?;
    let mut answers = FxHashMap::default();
    let mut lines = text.lines();
    for question in questions {
        let mut fields = lines.next()?.split(' ');
        let ask = solid_check::types::Ask::parse(fields.next()?)?;
        let start: u32 = fields.next()?.parse().ok()?;
        let end: u32 = fields.next()?.parse().ok()?;
        let answer = Answer::from_char(fields.next()?.chars().next()?)?;
        if ask != question.ask || start != question.span.start || end != question.span.end {
            return None;
        }
        answers.insert(*question, answer);
    }
    lines.next().is_none().then_some((answers, closure, digest))
}

/// The project files of `file`'s transitive import closure (itself excluded), sorted by id.
pub(crate) fn closure<R: crate::Resolver>(
    graph: &crate::ModuleGraph<R>,
    file: FileId,
) -> Vec<FileId> {
    let mut seen: FxHashSet<FileId> = FxHashSet::default();
    let mut stack = vec![file];
    while let Some(next) = stack.pop() {
        for &dependency in graph.dependencies(next) {
            if dependency != file && seen.insert(dependency) {
                stack.push(dependency);
            }
        }
    }
    let mut files: Vec<FileId> = seen.into_iter().collect();
    files.sort_unstable();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_ends() {
        for (a, b) in [
            ("", ""),
            ("abc", "abc"),
            ("abcdefghijklmnop", "abcdefghXjklmnop"),
            ("0123456789abcdefghij", "0123456789abcdefghijk"),
            ("x0123456789abcdefghij", "0123456789abcdefghij"),
        ] {
            let prefix = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
            assert_eq!(common_prefix(a.as_bytes(), b.as_bytes()), prefix, "{a} {b}");
            let suffix = a
                .bytes()
                .rev()
                .zip(b.bytes().rev())
                .take_while(|(x, y)| x == y)
                .count();
            assert_eq!(common_suffix(a.as_bytes(), b.as_bytes()), suffix, "{a} {b}");
        }
    }
}

#[cfg(test)]
mod coverage_tests {
    use super::{coverage_token, mentions_declare};

    /// [`mentions_declare`]: the keyword anywhere, escaped or not, but not inside a longer
    /// identifier.
    #[test]
    fn a_declare_keyword_is_found_whatever_its_spelling() {
        assert!(mentions_declare("declare const rows: string[];"));
        assert!(mentions_declare("export declare const rows: string[];"));
        assert!(mentions_declare("declare global { var rows: string[] }"));
        assert!(mentions_declare("class A { declare rows: string[]; }"));
        assert!(mentions_declare("\\u0064eclare const rows: string[];"));
        assert!(mentions_declare("decl\\u{61}re const rows: string[];"));
        assert!(mentions_declare("decl\\u{0061}re const rows: string[];"));
        assert!(mentions_declare("x;declare"));
        // Prose: a doubt, which only silences.
        assert!(mentions_declare("// we declare it here\nconst rows = [];"));
        assert!(!mentions_declare(
            "const declared = 1; const undeclare = 2;"
        ));
        assert!(!mentions_declare("const $declare = 1, declare_ = 2;"));
        assert!(!mentions_declare("const rows: string[] = [];"));
        assert!(!mentions_declare("\\u{"));
        assert!(!mentions_declare("decl\\u006"));
    }

    /// [`coverage_token`]: the leading comments and the `declare`s, nothing else.
    #[test]
    fn the_coverage_token_reads_the_leading_comments_and_declare() {
        let rows = "/** @type {string[]} */\nexport const rows = [];\n";
        let base = coverage_token(rows);
        assert_eq!(base, coverage_token(&rows.replace("= [];", "= [1];")));
        for changed in [
            format!("// @ts-check\n{rows}"),
            format!("// @ts-nocheck\n{rows}"),
            format!("\u{b}// @ts-check\n{rows}"),
            format!("#!/usr/bin/env node\n{rows}"),
            rows.replace("export const", "export declare const"),
            rows.replace("@type {string[]}", "@type {number[]}"),
        ] {
            assert_ne!(coverage_token(&changed), base, "{changed:?}");
        }
        assert_ne!(coverage_token("/* open"), coverage_token("/* open "));
    }
}
