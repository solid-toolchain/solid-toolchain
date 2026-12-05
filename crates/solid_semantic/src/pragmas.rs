//! The file's `// @ts-check` and `// @ts-nocheck` pragmas, read as TypeScript reads them, and
//! whether TypeScript checks the file (ARCHITECTURE.md D12: a rule reports only what TypeScript
//! accepts, so it must agree with TypeScript on which files it checks: [`crate::host::TypeScope`]).
//!
//! TypeScript (`processCommentPragmas`) reads these pragmas only from the comments before the
//! file's first token (after a `#!` line; a directive such as `"use client"` is a token), only
//! from `//` (or `///`) comments, and the last one there wins. A block comment, or a pragma after
//! the first token, is ignored. TypeScript 7's scanner (recorded from `tsc` 7.0.2) reads the
//! comment as `///?`, then ASCII spaces and tabs only (any other space, NBSP or U+2003
//! included, makes it no pragma), then `@` and the name: the longest run of ASCII letters and
//! `-`, compared without ASCII case, so any other character after it (a space of any kind, `:`,
//! `*`, a digit, `é`) ends it.
//!
//! TypeScript 6 reads them otherwise (`/^\/\/\/?\s*@([^\s:]+)/`: any Unicode space after `//`, a
//! name ending at a space or `:` only, lower-cased by Unicode rules), so a pragma not spelled
//! canonically (`solid_syntax::comments::ts_check_canonical`) may be read by one version and not
//! the other: `//\u{a0}@ts-nocheck` is 6's alone, `// @ts-nocheck2` 7's alone. [`ambiguous`] tells
//! such a file, which TypeScript may check or not ([`crate::host::TypeScope::of_file`]: unknown).

use oxc_ast::ast::Program;
use oxc_span::GetSpan;

/// The file's last `@ts-check` (`Some(true)`) or `@ts-nocheck` (`Some(false)`) pragma, as
/// TypeScript 7 reads it (see the module documentation).
pub fn ts_check(program: &Program<'_>) -> Option<bool> {
    let mut pragma = None;
    for body in leading_line_comments(program) {
        // The scanner's reading is the comment classifier's (`solid_syntax::comments`).
        if let Some(check) = solid_syntax::comments::ts_check_pragma(body) {
            pragma = Some(check);
        }
    }
    pragma
}

/// Whether a comment where pragmas are read is, as a whole, a directive line naming one
/// (`solid_syntax::comments::ts_check_like`) but not spelled canonically
/// (`solid_syntax::comments::ts_check_canonical`): TypeScript 6 and 7 may disagree on whether the
/// file is checked, so whether TypeScript checks it is unknowable, and every rule whose reports
/// rest on that is silent in it (`solid_check::run_typed`). Prose that mentions a pragma
/// (`// see ts-check`) is no directive line: it never changes the coverage.
pub fn ambiguous(program: &Program<'_>) -> bool {
    leading_line_comments(program).any(|body| {
        solid_syntax::comments::ts_check_like(body)
            && solid_syntax::comments::ts_check_canonical(body).is_none()
    })
}

/// The bodies (after `//`) of the line comments before the file's first token, where
/// TypeScript reads pragmas.
fn leading_line_comments<'p>(program: &'p Program<'_>) -> impl Iterator<Item = &'p str> {
    let first = program
        .directives
        .first()
        .map(|directive| directive.span.start)
        .into_iter()
        .chain(program.body.first().map(|statement| statement.span().start))
        .min()
        .unwrap_or(u32::MAX);
    program
        .comments
        .iter()
        .take_while(move |comment| comment.span.start < first)
        .filter(|comment| comment.is_line())
        .map(|comment| comment.content_span().source_text(program.source_text))
}
