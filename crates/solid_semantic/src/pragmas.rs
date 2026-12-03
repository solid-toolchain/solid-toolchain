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

use oxc_ast::ast::Program;
use oxc_span::GetSpan;

/// The file's last `@ts-check` (`Some(true)`) or `@ts-nocheck` (`Some(false)`) pragma, as
/// TypeScript reads it (see the module documentation).
pub fn ts_check(program: &Program<'_>) -> Option<bool> {
    let first = program
        .directives
        .first()
        .map(|directive| directive.span.start)
        .into_iter()
        .chain(program.body.first().map(|statement| statement.span().start))
        .min()
        .unwrap_or(u32::MAX);
    let mut pragma = None;
    for comment in &program.comments {
        if comment.span.start >= first {
            break;
        }
        if !comment.is_line() {
            continue;
        }
        let body = comment.content_span().source_text(program.source_text);
        // The scanner's reading is the comment classifier's (`solid_syntax::comments`).
        if let Some(check) = solid_syntax::comments::ts_check_pragma(body) {
            pragma = Some(check);
        }
    }
    pragma
}
