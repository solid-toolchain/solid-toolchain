//! The head of a file: what a file says only at its start, so that an edit elsewhere can change
//! it by moving text into or out of that position (issue #57).
//!
//! - **Leading pragmas.** TypeScript reads `// @ts-check` / `// @ts-nocheck`, the `@jsx`
//!   pragmas (`@jsx`, `@jsxFrag`, `@jsxImportSource`, `@jsxRuntime`) and the `///` directives
//!   only from the comments before the file's first token (after a `#!` line; a directive such
//!   as `"use client"` is a token). Recorded from `tsc` 7.0: a `// @ts-nocheck` after
//!   `export {};` is ignored, the same file without that statement is not type-checked; the
//!   same holds for `/** @jsxImportSource x */`.
//! - **The directive prologue.** The strings that open the file are directives (`"use client"`,
//!   `"use server"`, `"use strict"`); removing the statements before a string makes it one.
//!
//! [`Head`] is those comments (every one of these kinds, whatever the reader: a superset) and
//! the prologue, as text. Each fix that removes a node keeps the head of the file as it is
//! (`solid_check::fix`); fixes applied together in one pass must keep it too, which no fix can
//! check alone: two removals of the first two statements bring a comment after them to the top
//! although neither does alone. [`keep_head`] chooses, of the fixes a host applies at once, the
//! ones whose combined result keeps the head; the others wait for the next pass, where each is
//! checked again against the text the first ones left.

use oxc_allocator::Allocator;
use oxc_span::{GetSpan, SourceType};
use solid_kernel::{Edit, Suggestion};

use crate::comments::{self, Kinds};

/// What a file says only at its start (module documentation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// The comments before the first token that TypeScript or a JSX transform reads only
    /// there, as written.
    pub pragmas: Vec<String>,
    /// The directive prologue's strings, as written (quotes included).
    pub directives: Vec<String>,
    /// The end of the first statement that is not a directive (the source's length when there
    /// is none): an edit starting after it leaves the head as it is.
    pub bound: u32,
}

/// Whether the comment spelled `text` (delimiters included), of `kinds`, means something only
/// before the file's first token: a `// @ts-check` / `// @ts-nocheck` pragma, a `///`
/// directive, any `@jsx` pragma (a superset of what TypeScript and the JSX transforms read), or
/// a linter's or formatter's whole-file directive (`deno-lint-ignore-file`,
/// `deno-fmt-ignore-file`, `dprint-ignore-file`, `biome-ignore-all`:
/// [`comments::is_file_directive`]; Deno reads its directives only before the first statement,
/// Biome reports a `biome-ignore-all` below the top as unused). Not `@ts-ignore` /
/// `@ts-expect-error`: they apply to the next line wherever they are.
pub fn is_positional(text: &str, line: bool, kinds: Kinds) -> bool {
    if kinds.intersects(Kinds::JSX_PRAGMA) {
        return true;
    }
    let body = comments::body(text, line);
    if kinds.intersects(Kinds::LINT_DIRECTIVE) && comments::is_file_directive(body) {
        return true;
    }
    line && kinds.intersects(Kinds::TS_DIRECTIVE)
        && (comments::ts_check_pragma(body).is_some() || comments::is_triple_slash_directive(body))
}

/// The head of `source`, `None` when it does not parse.
pub fn head(source: &str, source_type: SourceType) -> Option<Head> {
    let allocator = Allocator::default();
    let module = crate::parse_source(&allocator, source, source_type).ok()?;
    let program = &module.program;
    let first = program
        .directives
        .first()
        .map(|directive| directive.span.start)
        .into_iter()
        .chain(program.body.first().map(|statement| statement.span().start))
        .min()
        .unwrap_or(u32::MAX);
    let pragmas = program
        .comments
        .iter()
        .take_while(|comment| comment.span.start < first)
        .filter_map(|comment| {
            let text = comment.span.source_text(source);
            let line = comment.is_line();
            is_positional(text, line, comments::classify(text, line, comment.content))
                .then(|| text.to_owned())
        })
        .collect();
    let directives = program
        .directives
        .iter()
        .map(|directive| directive.expression.span.source_text(source).to_owned())
        .collect();
    let bound = program
        .body
        .first()
        .map_or(source.len() as u32, |statement| statement.span().end);
    Some(Head {
        pragmas,
        directives,
        bound,
    })
}

/// Of `suggestions`, fixes a host applies to `source` in one pass (none overlapping another but
/// for identical edits, which are written once), which to apply now: each `true` one, applied
/// with the others, leaves the head of the file ([`head`]) as it is. All of them when the
/// combined result keeps it (or `source` does not parse: nothing to compare); otherwise each in
/// turn while the result with the ones taken still keeps it. The others wait for the next pass.
pub fn keep_head(source: &str, source_type: SourceType, suggestions: &[&Suggestion]) -> Vec<bool> {
    let mut keep = vec![true; suggestions.len()];
    let Some(before) = head(source, source_type) else {
        return keep;
    };
    // An edit after the first statement leaves the text before it, and that statement, as they
    // are.
    let near = |suggestion: &Suggestion, bound: u32| {
        suggestion.edits.iter().any(|edit| edit.span.start <= bound)
    };
    if !suggestions.iter().any(|s| near(s, before.bound)) {
        return keep;
    }
    // The head of the result of the fixes taken, its bound mapped back to `source`.
    let head_with = |keep: &[bool]| {
        let taken: Vec<&Suggestion> = suggestions
            .iter()
            .zip(keep)
            .filter(|(_, keep)| **keep)
            .map(|(suggestion, _)| *suggestion)
            .collect();
        let mut after = head(&apply(source, taken.iter().copied()), source_type)?;
        after.bound = to_source(&taken, after.bound);
        Some(after)
    };
    let same =
        |after: &Head| after.pragmas == before.pragmas && after.directives == before.directives;
    if head_with(&keep).is_some_and(|after| same(&after)) {
        return keep;
    }
    keep.fill(false);
    let mut bound = before.bound;
    for index in 0..suggestions.len() {
        // A fix whose edits all start after the first statement of the result of the ones
        // taken keeps its head: only the others are checked.
        if !near(suggestions[index], bound) {
            keep[index] = true;
            continue;
        }
        keep[index] = true;
        match head_with(&keep) {
            Some(after) if same(&after) => bound = after.bound,
            _ => keep[index] = false,
        }
    }
    keep
}

/// The offset in the source of `at`, an offset in the result of `suggestions`' edits: the
/// start of an edit whose replacement holds it.
fn to_source(suggestions: &[&Suggestion], at: u32) -> u32 {
    let mut edits: Vec<&Edit> = suggestions.iter().flat_map(|s| &s.edits).collect();
    edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
    edits.dedup();
    // `shift`: the result's offset minus the source's, after the edits seen.
    let mut shift: i64 = 0;
    let mut end = 0;
    for edit in edits {
        if edit.span.start < end {
            continue;
        }
        let start = i64::from(edit.span.start) + shift;
        if i64::from(at) < start {
            break;
        }
        let replaced = start + edit.replacement.len() as i64;
        if i64::from(at) < replaced {
            return edit.span.start;
        }
        shift += edit.replacement.len() as i64 - i64::from(edit.span.size());
        end = edit.span.end;
    }
    (i64::from(at) - shift).max(0) as u32
}

/// `source` with every edit of `suggestions` applied, an edit shared by two of them written
/// once (and one overlapping an edit written skipped).
pub fn apply<'s>(source: &str, suggestions: impl IntoIterator<Item = &'s Suggestion>) -> String {
    let mut edits: Vec<&Edit> = suggestions
        .into_iter()
        .flat_map(|suggestion| &suggestion.edits)
        .collect();
    edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
    edits.dedup();
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for edit in edits {
        let (start, end) = (edit.span.start as usize, edit.span.end as usize);
        if start < at || end > source.len() {
            continue;
        }
        out.push_str(&source[at..start]);
        out.push_str(&edit.replacement);
        at = end;
    }
    out.push_str(&source[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxc_span::Span;

    fn remove(source: &str, text: &str) -> Suggestion {
        let start = source.find(text).expect("in the source") as u32;
        Suggestion::new(
            "Remove it",
            vec![Edit::new(Span::new(start, start + text.len() as u32), "")],
        )
    }

    fn keep(source: &str, suggestions: &[Suggestion]) -> Vec<bool> {
        let all: Vec<&Suggestion> = suggestions.iter().collect();
        keep_head(source, SourceType::tsx(), &all)
    }

    #[test]
    fn the_head_is_the_leading_positional_comments_and_the_prologue() {
        let source = "#!/usr/bin/env node\n// note\n// @ts-nocheck\n/** @jsxImportSource x */\n\
                      // @ts-ignore\n\"use client\";\na();\n// @ts-check\n";
        let head = head(source, SourceType::tsx()).expect("parses");
        assert_eq!(
            head.pragmas,
            ["// @ts-nocheck", "/** @jsxImportSource x */"]
        );
        assert_eq!(head.directives, ["\"use client\""]);
        assert_eq!(
            &source[..head.bound as usize],
            source.trim_end_matches("\n// @ts-check\n")
        );
        assert_eq!(super::head("a(", SourceType::tsx()), None);
    }

    #[test]
    fn fixes_that_bring_a_pragma_up_together_are_taken_one_at_a_time() {
        let source = "a();\nb();\n// @ts-nocheck\nc();\nd();\n";
        let fixes = [
            remove(source, "a();\n"),
            remove(source, "b();\n"),
            remove(source, "d();\n"),
        ];
        assert_eq!(keep(source, &fixes), [true, false, true]);
        // In another order, the first one taken wins.
        let fixes = [
            remove(source, "d();\n"),
            remove(source, "b();\n"),
            remove(source, "a();\n"),
        ];
        assert_eq!(keep(source, &fixes), [true, true, false]);
        // A fix that keeps the head with the others: all of them.
        let source = "a();\nb();\nc();\n// @ts-nocheck\nd();\n";
        let fixes = [
            remove(source, "a();\n"),
            remove(source, "b();\n"),
            remove(source, "d();\n"),
        ];
        assert_eq!(keep(source, &fixes), [true, true, true]);
        // A source that does not parse: nothing to compare.
        let source = "a();\nb();\n// @ts-nocheck\nc(\n";
        let fixes = [remove(source, "a();\n"), remove(source, "b();\n")];
        assert_eq!(keep(source, &fixes), [true, true]);
    }

    #[test]
    fn a_fix_after_the_first_statement_of_what_was_taken_is_checked_too() {
        // `a` and `b` taken (the pragma stays after `c`); `c`, after the first statement of
        // the source, is the first one of the result.
        let source = "a();\nb();\nc();\n// @ts-nocheck\nd();\n";
        let fixes = [
            remove(source, "a();\n"),
            remove(source, "b();\n"),
            remove(source, "c();\n"),
        ];
        assert_eq!(keep(source, &fixes), [true, true, false]);
    }

    #[test]
    fn a_bound_in_the_result_maps_back_to_the_source() {
        let source = "abcdef";
        let edit = |start, end, text: &str| {
            Suggestion::new("", vec![Edit::new(Span::new(start, end), text)])
        };
        let (a, b) = (edit(1, 2, "XYZ"), edit(4, 6, ""));
        let taken = [&a, &b];
        assert_eq!(apply(source, taken), "aXYZcd");
        assert_eq!(to_source(&taken, 0), 0);
        assert_eq!(to_source(&taken, 2), 1);
        assert_eq!(to_source(&taken, 4), 2);
        assert_eq!(to_source(&taken, 6), 6);
    }
}
