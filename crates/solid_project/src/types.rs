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
//!   asked again (a body edit), when they did, the importers ask again,
//! - the environment ([`crate::Project::set_type_env`]: the host's hash of the configuration
//!   files, the lockfile, the `.d.ts` files, the set of project file paths, and the oracle's
//!   identity) is unchanged; an edited script (a file with no import or export: its
//!   declarations are global) makes every answer stale.
//!
//! Each answer set records its file's closure as it was answered: the project files of the
//! transitive import closure (before a file's questions are first asked, the imports its
//! closure deferred under lazy resolution are worked out), each with its text's hash. An edit
//! makes stale exactly the answer sets whose recorded closure holds the edited file (or a file
//! whose imports resolve elsewhere now).
//!
//! # Across processes
//!
//! Answers are kept in the disk cache (the project's [`crate::cache::Store`]) under the key of
//! the environment and the file's path and text, with the recorded closure: a hit counts only
//! if every file of the closure is in the project with the recorded text. What the closure is
//! depends only on those texts, the resolver's configuration and the set of files (all in the
//! environment), so a warm run checks it without resolving anything, and a warm run whose
//! files all hit never creates the type layer.

use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use solid_check::types::{Answer, Question};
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
    /// Of `edited`, the files loaded for the first time: not edits of what the oracle read
    /// (it read the same disk), so a script among them leaves the other answers alone (a file
    /// a host adds while running changes its environment's set of paths instead).
    pub first_loads: FxHashSet<FileId>,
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
}

/// The disk-cache key of a file's answers: see the module documentation.
pub(crate) fn key(env: u128, path: &str, text: crate::cache::Digest) -> u128 {
    let mut hasher = Xxh3::new();
    let field = |hasher: &mut Xxh3, bytes: &[u8]| {
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    };
    field(&mut hasher, b"solid-project types");
    field(&mut hasher, &crate::cache::FORMAT.to_le_bytes());
    field(&mut hasher, crate::cache::BUILD_ID.as_bytes());
    field(&mut hasher, &env.to_le_bytes());
    field(&mut hasher, path.as_bytes());
    field(&mut hasher, &text.len.to_le_bytes());
    field(&mut hasher, &text.hash.to_le_bytes());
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
