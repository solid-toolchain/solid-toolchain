//! The file's `// @ts-check` and `// @ts-nocheck` pragmas, read as TypeScript reads them, and
//! whether TypeScript checks the file (ARCHITECTURE.md D12: a rule reports only what TypeScript
//! accepts, so it must agree with TypeScript on which files it checks).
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
        let content = comment.content_span().source_text(program.source_text);
        // `///` is a pragma comment too.
        let content = content.strip_prefix('/').unwrap_or(content);
        let Some(rest) = content.trim_start_matches([' ', '\t']).strip_prefix('@') else {
            continue;
        };
        let end = rest
            .find(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if name.eq_ignore_ascii_case("ts-check") {
            pragma = Some(true);
        } else if name.eq_ignore_ascii_case("ts-nocheck") {
            pragma = Some(false);
        }
    }
    pragma
}

/// Whether TypeScript checks the file: a TypeScript dialect (`.ts`, `.tsx`, `.mts`, `.cts`, and
/// `.tsrx` lowered to TSX), or JavaScript with `checks_js` (the `tsconfig.json`'s or
/// `jsconfig.json`'s `checkJs`, when the host knows it) or a `// @ts-check` pragma; never with
/// `// @ts-nocheck` as the last pragma ([`ts_check`]).
pub fn type_checked(program: &Program<'_>, checks_js: bool) -> bool {
    match ts_check(program) {
        Some(pragma) => pragma,
        None => program.source_type.is_typescript() || checks_js,
    }
}
