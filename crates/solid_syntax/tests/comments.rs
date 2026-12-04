//! `comments::ending_at`: the comment a backward scan over trimmed source meets.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use solid_syntax::comments::ending_at as comment_ending_at;

#[test]
fn a_trimmed_offset_finds_the_comment_ending_there() {
    let source = "/** @type {number} */\n// padded   \n/* block */  \nlet x;\n";
    let allocator = Allocator::default();
    let program = Parser::new(&allocator, source, SourceType::mjs())
        .parse()
        .program;
    let comments = &program.comments;
    let text = |c: &oxc_ast::Comment| &source[c.span.start as usize..c.span.end as usize];
    // Walk back from `let` as a rule does: trim, find the comment, continue before it.
    let mut at = source.find("let").unwrap();
    let mut seen = Vec::new();
    loop {
        let end = source[..at].trim_end().len() as u32;
        let Some(comment) = comment_ending_at(comments, end) else {
            break;
        };
        seen.push(text(comment).trim_end().to_owned());
        at = comment.span.start as usize;
    }
    assert_eq!(seen, ["/* block */", "// padded", "/** @type {number} */"]);
    // Code before the offset, or no comment at all.
    assert!(comment_ending_at(comments, source.find("x;").unwrap() as u32).is_none());
    assert!(comment_ending_at(&[], 3).is_none());
    assert!(comment_ending_at(comments, 0).is_none());
}

// ---------------------------------------------------------------------------------------------
// `comments::classify` and `CommentTable` (FACTS2 K).

use oxc_ast::ast::CommentContent;
use solid_syntax::comments::{self, CommentTable, FileRefresh, Kinds, Meaning};
use solid_syntax::head;

fn kinds_of(text: &str) -> Kinds {
    comments::classify(text, text.starts_with("//"), CommentContent::None)
}

fn table(source: &str) -> CommentTable {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    CommentTable::of(module.comments(), source)
}

#[test]
fn every_kind_is_recognized() {
    let cases: &[(&str, Kinds)] = &[
        (
            "/* @jsxImportSource @solidjs/web */",
            Kinds::JSX_IMPORT_SOURCE,
        ),
        ("/** @jsxImportSource react */", Kinds::JSX_IMPORT_SOURCE),
        ("// @jsxImportSource preact", Kinds::JSX_IMPORT_SOURCE),
        ("/* @jsx h */", Kinds::JSX_PRAGMA),
        ("/* @jsxFrag Fragment */", Kinds::JSX_PRAGMA),
        ("/* @jsxRuntime classic */", Kinds::JSX_PRAGMA),
        // Twice: the compiler does not read it, Babel does: still meaningful.
        (
            "/* @jsxImportSource a @jsxImportSource b */",
            Kinds::JSX_PRAGMA,
        ),
        ("// @refresh skip", Kinds::REFRESH),
        ("/* @refresh reload */", Kinds::REFRESH),
        ("/* @refresh component */", Kinds::REFRESH),
        ("/* @refresh granular */", Kinds::REFRESH),
        ("/*@once*/", Kinds::STATIC_MARKER),
        ("/* @static */", Kinds::STATIC_MARKER),
        ("// @ts-check", Kinds::TS_DIRECTIVE),
        ("// @TS-NOCHECK", Kinds::TS_DIRECTIVE),
        ("// @ts-ignore", Kinds::TS_DIRECTIVE),
        ("/* @ts-expect-error */", Kinds::TS_DIRECTIVE),
        (
            "/// <reference types=\"vite/client\" />",
            Kinds::TS_DIRECTIVE,
        ),
        ("/// <amd-module name=\"x\" />", Kinds::TS_DIRECTIVE),
        ("/** @type {number} */", Kinds::JSDOC),
        ("/**\n * Adds.\n * @param a first\n */", Kinds::JSDOC),
        ("/** @deprecated */", Kinds::JSDOC),
        ("/* istanbul ignore next */", Kinds::COVERAGE),
        ("/* c8 ignore start */", Kinds::COVERAGE),
        ("/* v8 ignore next */", Kinds::COVERAGE),
        ("/* node:coverage disable */", Kinds::COVERAGE),
        ("/* @__PURE__ */", Kinds::PURE),
        ("/*#__PURE__*/", Kinds::PURE),
        ("/* #__NO_SIDE_EFFECTS__ */", Kinds::PURE),
        ("/* @__KEY__ */", Kinds::PURE),
        ("/* webpackChunkName: \"x\" */", Kinds::BUNDLER_MAGIC),
        ("/* webpackIgnore: true */", Kinds::BUNDLER_MAGIC),
        ("/* turbopackOptional: true */", Kinds::BUNDLER_MAGIC),
        ("/* @vite-ignore */", Kinds::BUNDLER_MAGIC),
        ("/*! MIT */", Kinds::LEGAL),
        ("//! keep", Kinds::LEGAL),
        ("/* @license MIT */", Kinds::LEGAL),
        ("/** @preserve */", Kinds::LEGAL),
        (
            "// eslint-disable-next-line no-console",
            Kinds::LINT_DIRECTIVE,
        ),
        ("/* eslint no-console: off */", Kinds::LINT_DIRECTIVE),
        ("/* global window */", Kinds::LINT_DIRECTIVE),
        ("// prettier-ignore", Kinds::LINT_DIRECTIVE),
        ("// biome-ignore lint: reason", Kinds::LINT_DIRECTIVE),
        ("// oxlint-disable-line", Kinds::LINT_DIRECTIVE),
        ("// deno-lint-ignore no-explicit-any", Kinds::LINT_DIRECTIVE),
        // #60: the formatters' and the other tools' next-node directives.
        ("// deno-fmt-ignore", Kinds::LINT_DIRECTIVE),
        ("/* deno-fmt-ignore */", Kinds::LINT_DIRECTIVE),
        ("// deno-fmt-ignore-file", Kinds::LINT_DIRECTIVE),
        ("// dprint-ignore", Kinds::LINT_DIRECTIVE),
        ("// dprint-ignore-file", Kinds::LINT_DIRECTIVE),
        ("// rome-ignore lint: reason", Kinds::LINT_DIRECTIVE),
        ("// biome-ignore-all lint: reason", Kinds::LINT_DIRECTIVE),
        ("/* stylelint-disable-next-line */", Kinds::LINT_DIRECTIVE),
        ("//noinspection JSUnusedLocalSymbols", Kinds::LINT_DIRECTIVE),
        ("// $FlowFixMe[incompatible-type]", Kinds::LINT_DIRECTIVE),
        ("// $FlowExpectedError", Kinds::LINT_DIRECTIVE),
        (
            "// oxlint-disable-next-line no-console",
            Kinds::LINT_DIRECTIVE,
        ),
        ("// eslint-disable-next-line", Kinds::LINT_DIRECTIVE),
        ("// deno-coverage-ignore", Kinds::COVERAGE),
        ("// deno-coverage-ignore-start", Kinds::COVERAGE),
        ("/* c8 ignore next */", Kinds::COVERAGE),
        ("// v8 ignore next", Kinds::COVERAGE),
        ("/* @custom-tool */", Kinds::ANNOTATION),
        ("/* #region */", Kinds::ANNOTATION),
    ];
    for &(text, kind) in cases {
        let kinds = kinds_of(text);
        assert!(kinds.contains(kind), "{text}: {kinds:?}");
    }
}

/// #60: every next-node directive in common use applies to the node after it, and only the
/// whole-file ones are read only at the file's head.
#[test]
fn next_node_directives_apply_to_the_next_node() {
    for text in [
        "// @ts-expect-error",
        "// @ts-ignore",
        "// biome-ignore lint: reason",
        "// eslint-disable-next-line",
        "// prettier-ignore",
        "// oxlint-disable-next-line",
        "/* istanbul ignore next */",
        "/* c8 ignore next */",
        "// dprint-ignore",
        "// v8 ignore next",
        "// deno-fmt-ignore",
        "// deno-lint-ignore no-explicit-any",
        "// deno-coverage-ignore",
        "// rome-ignore lint: reason",
        "// stylelint-disable-next-line",
        "// noinspection JSUnusedLocalSymbols",
        "// $FlowFixMe",
    ] {
        let line = text.starts_with("//");
        let kinds = kinds_of(text);
        assert!(
            comments::applies_to_next(text, line, kinds),
            "{text}: {kinds:?}"
        );
        assert!(!head::is_positional(text, line, kinds), "{text}");
    }
    for text in ["// @ts-check", "// @ts-nocheck", "// keep identity"] {
        assert!(
            !comments::applies_to_next(text, true, kinds_of(text)),
            "{text}"
        );
    }
    for text in [
        "// deno-fmt-ignore-file",
        "// deno-lint-ignore-file no-explicit-any",
        "/* dprint-ignore-file */",
        "// biome-ignore-all lint: reason",
        "// rome-ignore-all lint: reason",
    ] {
        let line = text.starts_with("//");
        assert!(head::is_positional(text, line, kinds_of(text)), "{text}");
    }
}

#[test]
fn prose_is_plain() {
    for text in [
        "// keep identity",
        "/* c */",
        "/**/",
        "/** Adds two numbers. */",
        "// TODO: use webpack here",
        "// mail me at someone (at) example.com",
        "/* ignore this */",
        "// globally unique",
        "/* the jsx below */",
        "// see issue #12",
    ] {
        assert!(kinds_of(text).is_plain(), "{text}: {:?}", kinds_of(text));
    }
}

/// The classifier is the readers' own code: on every comment where a reader finds its pragma, the
/// kind is set.
#[test]
fn the_readers_and_the_classifier_agree() {
    let bodies = [
        " @jsxImportSource @solidjs/web ",
        "@jsxImportSource x",
        " @refresh skip",
        "@refresh reload ",
        " @refresh component ",
        " @ts-check",
        "/ @ts-nocheck",
        "\t@Ts-Check",
        " istanbul ignore next",
        "c8 ignore else",
        " plain ",
    ];
    for body in bodies {
        for line in [true, false] {
            let text = if line {
                format!("//{body}")
            } else {
                format!("/*{body}*/")
            };
            let kinds = comments::classify(&text, line, CommentContent::None);
            assert_eq!(comments::body(&text, line), body);
            if comments::jsx_import_source(body).is_some() {
                assert!(kinds.contains(Kinds::JSX_IMPORT_SOURCE), "{text}");
            }
            if comments::refresh_file_mode(body).is_some()
                || comments::is_refresh_component(&text, line)
            {
                assert!(kinds.contains(Kinds::REFRESH), "{text}");
            }
            if line && comments::ts_check_pragma(body).is_some() {
                assert!(kinds.contains(Kinds::TS_DIRECTIVE), "{text}");
            }
            if comments::is_coverage_ignore(body.trim()) {
                assert!(kinds.contains(Kinds::COVERAGE), "{text}");
            }
        }
    }
}

#[test]
fn the_table_answers_by_span() {
    let source = "// @refresh reload\n/* @jsxImportSource @solidjs/web */\nconst a = f(/* x */ 1, /*#__PURE__*/ g());\n// @refresh skip\n";
    let table = table(source);
    let table = table.with(source);
    assert_eq!(table.entries().len(), 5);
    assert_eq!(table.refresh(), Some(FileRefresh::Reload));
    assert!(table.declares_jsx_import_source("@solidjs/web"));
    assert!(!table.declares_jsx_import_source("react"));
    let at = |needle: &str| source.find(needle).unwrap() as u32;
    let call = oxc_span::Span::new(at("f("), at(");") + 1);
    assert_eq!(table.in_span(call), 2..4);
    assert_eq!(table.meaning(call), Meaning::Some(Kinds::PURE));
    let first = oxc_span::Span::new(at("/* x */"), at(", /*#"));
    assert_eq!(table.meaning(first), Meaning::Plain);
    let none = oxc_span::Span::new(at("const"), at("f("));
    assert_eq!(table.meaning(none), Meaning::None);
    assert_eq!(
        table.starting_at(at("/* x */")).map(|c| c.line),
        Some(false)
    );
    assert!(table.starting_at(at("/* x */") + 1).is_none());
    assert!(
        table
            .all()
            .contains(Kinds::REFRESH | Kinds::PURE | Kinds::JSX_IMPORT_SOURCE)
    );
    // The same as the old reader on every comment of the module.
    let allocator = Allocator::default();
    let program = Parser::new(&allocator, source, SourceType::tsx())
        .parse()
        .program;
    for end in 0..=source.len() as u32 {
        assert_eq!(
            table.ending_at(end).map(|c| c.span),
            comment_ending_at(&program.comments, end).map(|c| c.span)
        );
    }
}

#[test]
fn the_first_file_refresh_pragma_wins() {
    assert_eq!(
        table("// @refresh skip\n// @refresh reload\nx;")
            .with("")
            .refresh(),
        Some(FileRefresh::Skip)
    );
    assert_eq!(table("/* @refresh  skip */ x;").with("").refresh(), None);
    assert_eq!(
        table("x; /* @refresh component */").with("").refresh(),
        None
    );
    assert_eq!(
        table("x; /* @refresh component */")
            .with("")
            .refresh_components(),
        [0]
    );
}

/// Building the table and asking it are linear: n, 2n and 4n comments (each asked about by
/// span), and one comment n, 2n and 4n bytes long full of triggers. Counted work
/// (`solid_kernel::work`: each comment, each question, each byte classified and each trigger
/// looked at), never timed.
#[test]
fn the_table_is_linear() {
    scaling::assert_linear(
        "comment table, many comments",
        2_000,
        |n| {
            (0..n)
                .map(|i| format!("f(/* c{i} */ a, /* @refresh skip */ b, // l\n c);\n"))
                .collect::<String>()
        },
        |source| {
            let table = table(source);
            let table = table.with(source);
            let total = table.entries().len() as u32;
            for (i, entry) in table.entries().iter().enumerate().step_by(3) {
                assert!(table.in_span(entry.span).start == i);
                let _ = table.meaning(oxc_span::Span::new(entry.span.start, entry.span.end + 3));
            }
            assert!(total > 0);
        },
    );
    scaling::assert_linear(
        "comment table, one long comment",
        2_000,
        |n| {
            format!(
                "/* {} */ x;",
                "@jsx @refresh @ts- webpackX @license @a #b ".repeat(n / 8)
            )
        },
        |source| {
            let table = table(source);
            assert!(!table.with(source).all().is_plain());
        },
    );
}
