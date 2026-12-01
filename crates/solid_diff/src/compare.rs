//! This compiler against another build of the exports (the official `@solidjs/compiler`,
//! `crate::official`), every task on every input, both in canonical form: `solid-diff
//! --official <dir> --compare`.
//!
//! Each difference gets a kind (which field differs, or which side errors) and a signature (the
//! first differing line, or the error). The allowlist (`official-allowlist.tsv`) names the
//! intended ones with a reason each; the rest is new divergence, which the report lists by
//! task and kind with examples.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::tasks::{Binding, Native, TaskKind, run_on};
use crate::{Input, Outcome, Task, canonical};

/// One outcome that differs.
#[derive(Clone, Debug)]
pub struct Divergence {
    pub task: String,
    pub path: String,
    pub kind: &'static str,
    /// The first differing line of each side (ours, then upstream's), or the error.
    pub signature: String,
    /// The allowlist's reason, when it lists the difference.
    pub reason: Option<String>,
}

/// One allowlist entry: a difference that matches all four fields is intended, for `reason`.
///
/// Each field is `*` (anything) or terms: the difference matches when it matches one of the
/// plain terms (or there is none) and none of the `!` terms. `task`, `kind` and `path` take
/// comma-separated terms: a task-name prefix (a glob when it holds `*`), a kind, text the input's path contains. `pattern`
/// is one term (signatures hold commas): text the signature contains.
#[derive(Clone, Debug)]
pub struct Allowed {
    pub task: String,
    pub kind: String,
    pub path: String,
    pub pattern: String,
    pub reason: String,
}

/// Reads the allowlist: tab-separated `task kind path pattern reason`, `#` comments.
pub fn read_allowlist(file: &Path) -> Vec<Allowed> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert!(
                fields.len() == 5,
                "{}: an allowlist entry has 5 tab-separated fields: {line:?}",
                file.display()
            );
            Allowed {
                task: fields[0].to_owned(),
                kind: fields[1].to_owned(),
                path: fields[2].to_owned(),
                pattern: fields[3].to_owned(),
                reason: fields[4].to_owned(),
            }
        })
        .collect()
}

impl Allowed {
    fn matches(&self, divergence: &Divergence) -> bool {
        field(&self.task, |term| task_matches(term, &divergence.task))
            && field(&self.kind, |term| divergence.kind == term)
            && field(&self.path, |term| divergence.path.contains(term))
            && (self.pattern == "*"
                || match self.pattern.strip_prefix('!') {
                    Some(text) => !divergence.signature.contains(text),
                    None => divergence.signature.contains(&self.pattern),
                })
    }
}

/// A task term is a name prefix, or a glob when it holds `*`.
fn task_matches(term: &str, task: &str) -> bool {
    if !term.contains('*') {
        return task.starts_with(term);
    }
    let parts: Vec<&str> = term.split('*').collect();
    let mut rest = task;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(after) = rest.strip_prefix(part) else {
                return false;
            };
            rest = after;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            let Some(at) = rest.find(part) else {
                return false;
            };
            rest = &rest[at + part.len()..];
        }
    }
    true
}

fn field(spec: &str, matches: impl Fn(&str) -> bool) -> bool {
    if spec == "*" {
        return true;
    }
    let (negative, positive): (Vec<&str>, Vec<&str>) = spec
        .split(',')
        .map(str::trim)
        .partition(|term| term.starts_with('!'));
    (positive.is_empty() || positive.iter().any(|term| matches(term)))
        && !negative.iter().any(|term| matches(&term[1..]))
}

/// The comparison's counts and differences.
pub struct Comparison {
    pub outcomes: usize,
    pub divergences: Vec<Divergence>,
}

/// Every task on every input it applies to, on `ours` and `theirs`, compared in canonical form.
pub fn compare(
    theirs: &dyn Binding,
    inputs: &[Input],
    tasks: &[Task],
    allowlist: &[Allowed],
    threads: usize,
) -> Comparison {
    let next = AtomicUsize::new(0);
    let outcomes = AtomicUsize::new(0);
    let mut divergences: Vec<Divergence> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(input) = inputs.get(index) else {
                            break;
                        };
                        for task in tasks.iter().filter(|task| task.applies_to(input)) {
                            outcomes.fetch_add(1, Ordering::Relaxed);
                            let ours = side(&Native, task, input);
                            let upstream = side(theirs, task, input);
                            if let Some(mut divergence) = diverge(&ours, &upstream) {
                                divergence.task = task.name.clone();
                                divergence.path = input.key();
                                divergence.reason = allowlist
                                    .iter()
                                    .find(|allowed| allowed.matches(&divergence))
                                    .map(|allowed| allowed.reason.clone());
                                found.push(divergence);
                            }
                        }
                    }
                    found
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("worker panicked"))
            .collect()
    });
    divergences.sort_by(|a, b| (&a.task, &a.path).cmp(&(&b.task, &b.path)));
    Comparison {
        outcomes: outcomes.into_inner(),
        divergences,
    }
}

fn side(binding: &dyn Binding, task: &Task, input: &Input) -> Outcome {
    let mut outcome = canonical(&run_on(binding, task, input), &input.filename);
    // The projection's mappings are this crate's `Debug` format natively: not comparable.
    if matches!(task.kind, TaskKind::TsrxProjection) {
        outcome.meta = None;
    }
    outcome
}

fn diverge(ours: &Outcome, upstream: &Outcome) -> Option<Divergence> {
    if ours == upstream {
        return None;
    }
    let first_line = |text: &str| text.lines().next().unwrap_or_default().to_owned();
    let (kind, signature) = match (&ours.error, &upstream.error) {
        (None, Some(error)) => ("upstream-error", format!("upstream: {}", first_line(error))),
        (Some(error), None) => ("our-error", format!("ours: {}", first_line(error))),
        (Some(a), Some(b)) if a != b => (
            "error-message",
            format!("ours: {} | upstream: {}", first_line(a), first_line(b)),
        ),
        // The same error or none: the other fields (a Vite chain's error keeps its passes' maps).
        _ if ours.code != upstream.code => ("code", first_difference(&ours.code, &upstream.code)),
        _ if ours.css != upstream.css || ours.css_hash != upstream.css_hash => (
            "css",
            first_difference(
                ours.css.as_deref().unwrap_or_default(),
                upstream.css.as_deref().unwrap_or_default(),
            ),
        ),
        _ if ours.meta != upstream.meta => (
            "meta",
            format!(
                "ours: {} | upstream: {}",
                clip(ours.meta.as_deref().unwrap_or("-")),
                clip(upstream.meta.as_deref().unwrap_or("-"))
            ),
        ),
        _ => ("map", String::new()),
    };
    Some(Divergence {
        task: String::new(),
        path: String::new(),
        kind,
        signature,
        reason: None,
    })
}

/// The first line where the two texts differ, each side trimmed and clipped.
fn first_difference(ours: &str, upstream: &str) -> String {
    let mut a = ours.lines();
    let mut b = upstream.lines();
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x == y => {}
            (x, y) => {
                return format!(
                    "ours: {} | upstream: {}",
                    clip(x.unwrap_or("<end>").trim()),
                    clip(y.unwrap_or("<end>").trim())
                );
            }
        }
    }
}

fn clip(text: &str) -> String {
    const MAX: usize = 160;
    if text.len() <= MAX {
        return text.to_owned();
    }
    let mut end = MAX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

impl Comparison {
    pub fn new_divergences(&self) -> impl Iterator<Item = &Divergence> {
        self.divergences.iter().filter(|d| d.reason.is_none())
    }

    /// The Markdown report: counts by reason, then the new divergence by task and kind, with up
    /// to `show` examples per group.
    pub fn report(&self, header: &str, show: usize) -> String {
        let new: Vec<&Divergence> = self.new_divergences().collect();
        let allowed = self.divergences.len() - new.len();
        let mut out = String::new();
        let _ = writeln!(out, "{header}\n");
        let _ = writeln!(
            out,
            "<!-- new-divergence: {} -->\n\n- outcomes compared: {}\n- identical (canonical form): {}\n- intended differences (allowlist): {allowed}\n- **new divergence: {}**\n",
            new.len(),
            self.outcomes,
            self.outcomes - self.divergences.len(),
            new.len()
        );

        let mut by_reason: BTreeMap<&str, usize> = BTreeMap::new();
        for divergence in &self.divergences {
            if let Some(reason) = &divergence.reason {
                *by_reason.entry(reason).or_default() += 1;
            }
        }
        if !by_reason.is_empty() {
            let _ = writeln!(out, "### Intended differences, by reason\n");
            let _ = writeln!(out, "| outcomes | reason |\n| ---: | --- |");
            let mut rows: Vec<_> = by_reason.into_iter().collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            for (reason, count) in rows {
                let _ = writeln!(out, "| {count} | {} |", cell(reason));
            }
            let _ = writeln!(out);
        }

        if !new.is_empty() {
            let mut groups: BTreeMap<(&str, &str), Vec<&Divergence>> = BTreeMap::new();
            for divergence in &new {
                groups
                    .entry((&divergence.task, divergence.kind))
                    .or_default()
                    .push(divergence);
            }
            let _ = writeln!(out, "### New divergence, by task and kind\n");
            let _ = writeln!(out, "| outcomes | task | kind |\n| ---: | --- | --- |");
            for ((task, kind), list) in &groups {
                let _ = writeln!(out, "| {} | `{task}` | {kind} |", list.len());
            }
            let _ = writeln!(out, "\n### Examples\n");
            for ((task, kind), list) in &groups {
                let _ = writeln!(
                    out,
                    "<details><summary><code>{task}</code> {kind} ({})</summary>\n",
                    list.len()
                );
                for divergence in list.iter().take(show) {
                    let _ = writeln!(
                        out,
                        "- `{}`: {}",
                        divergence.path,
                        cell(&divergence.signature)
                    );
                }
                let _ = writeln!(out, "\n</details>\n");
            }
        }
        out
    }

    /// Every difference, one per line: task, path, kind, reason (or `NEW`), signature.
    pub fn tsv(&self) -> String {
        let mut out = String::from("# task\tpath\tkind\treason\tsignature\n");
        for d in &self.divergences {
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                d.task,
                d.path,
                d.kind,
                d.reason.as_deref().unwrap_or("NEW"),
                d.signature.replace(['\t', '\n'], " ")
            );
        }
        out
    }
}

/// Text for a Markdown table cell or list item: pipes escaped, code spans kept short.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn divergence(task: &str, kind: &'static str, path: &str, signature: &str) -> Divergence {
        Divergence {
            task: task.to_owned(),
            path: path.to_owned(),
            kind,
            signature: signature.to_owned(),
            reason: None,
        }
    }

    fn allowed(task: &str, kind: &str, path: &str, pattern: &str) -> Allowed {
        Allowed {
            task: task.to_owned(),
            kind: kind.to_owned(),
            path: path.to_owned(),
            pattern: pattern.to_owned(),
            reason: "r".to_owned(),
        }
    }

    #[test]
    fn allowlist_terms() {
        let d = divergence(
            "jsx/dynamic/dev",
            "code",
            "probes/a.tsrx",
            "ours: x, y | upstream: z",
        );
        assert!(allowed("*", "*", "*", "*").matches(&d));
        assert!(allowed("jsx/dynamic", "code", "*", "*").matches(&d));
        assert!(allowed("jsx/ssr,jsx/dynamic", "map,code", "a.tsrx", "x, y").matches(&d));
        assert!(allowed("jsx/dynamic*dev*", "*", "*", "*").matches(&d));
        assert!(!allowed("jsx/dynamic*hydratable*", "*", "*", "*").matches(&d));
        assert!(!allowed("!*dev*", "*", "*", "*").matches(&d));
        assert!(allowed("!*source-map*,!vite/*", "*", ".tsrx", "*").matches(&d));
        assert!(!allowed("*", "map", "*", "*").matches(&d));
        assert!(!allowed("*", "*", "!probes/", "*").matches(&d));
        assert!(!allowed("*", "*", "*", "!x, y").matches(&d));
    }

    #[test]
    fn the_allowlist_parses() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("official-allowlist.tsv");
        assert!(!read_allowlist(&file).is_empty());
    }

    /// Each difference gets the reason that explains it, not the reason of a broader entry
    /// that also matches it: the real allowlist, on differences solid-equiv once found
    /// misattributed.
    #[test]
    fn the_allowlist_gives_precise_reasons() {
        let allowlist =
            read_allowlist(&Path::new(env!("CARGO_MANIFEST_DIR")).join("official-allowlist.tsv"));
        let reason = |task: &str, kind: &'static str, path: &str, signature: &str| {
            let d = divergence(task, kind, path, signature);
            let allowed = allowlist.iter().find(|allowed| allowed.matches(&d));
            allowed.map_or("NEW".to_owned(), |allowed| allowed.reason.clone())
        };
        let starts = |reason: String, prefix: &str| {
            assert!(reason.starts_with(prefix), "{reason:?} is not {prefix:?}");
        };
        // A hex digit run in a fuzz finding's comment is not a hex integer.
        starts(
            reason(
                "jsx/ssr",
                "code",
                "crates/solid_diff/probes/ssr-stolen-setup-capture-declarator.tsx",
                "ours: var _v$g1 = _$escape(a); | upstream: // solid-fuzz finding (seed 0x8, \
                 iteration 147237): at module level",
            ),
            "batch 1 step 16:",
        );
        starts(
            reason(
                "jsx/ssr",
                "code",
                "conformance/solid/packages/web/test/frames-hole-row-ops.spec.tsx",
                "ours: let h = 0x811c9dc5; | upstream: let h = 2166136261;",
            ),
            "oxc 0.160 codegen (1aef65f): an integer prints as hex",
        );
        // TSRX built-in shadowing is not the TSRX spans catch-all.
        starts(
            reason(
                "jsx/dom",
                "code",
                "crates/solid_diff/probes/tsrx-shadow-local.tsrx",
                "ours: import { Match as _$Match } from \"@solidjs/web\"; | upstream: import { \
                 For as _$For } from \"@solidjs/web\";",
            ),
            "batch 1 step 2:",
        );
        starts(
            reason(
                "jsx/unsupported-generate",
                "error-message",
                "crates/solid_diff/probes/tsrx-shadow-local.tsrx",
                "ours: The @solidjs/compiler backend implements DOM, SSR, universal, and dynamic \
                 modes only | upstream: Expected a semicolon",
            ),
            "batch 4: an unknown `generate` on TSRX",
        );
        starts(
            reason(
                "jsx/dom",
                "code",
                "crates/solid_diff/probes/tsrx-comments.tsrx",
                "ours: // a comment | upstream: ",
            ),
            "batch 1 step 1:",
        );
    }

    #[test]
    fn kinds() {
        let outcome = |code: &str, map: Option<&str>, error: Option<&str>| Outcome {
            code: code.to_owned(),
            map: map.map(str::to_owned),
            error: error.map(str::to_owned),
            ..Outcome::default()
        };
        let same = outcome("a\nb", Some("m"), None);
        assert!(diverge(&same, &same.clone()).is_none());
        let code = diverge(&outcome("a\nb", None, None), &outcome("a\nc", None, None)).unwrap();
        assert_eq!(
            (code.kind, code.signature.as_str()),
            ("code", "ours: b | upstream: c")
        );
        assert_eq!(
            diverge(&outcome("", None, Some("e")), &outcome("x", None, None))
                .unwrap()
                .kind,
            "our-error"
        );
        // The same error, and a pass's map that differs: a map difference.
        let error_map = diverge(
            &outcome("", Some("1"), Some("e")),
            &outcome("", Some("2"), Some("e")),
        );
        assert_eq!(error_map.unwrap().kind, "map");
    }
}
