//! `check_lossless`: the token table of every TSX/JSX/JS/TS input in the repository (probes,
//! the conformance checkout, the compiler's test fixtures) and of the fetched corpus when
//! present (`packages/compiler/corpus/.cache`) spells its source, its entries do not overlap,
//! and every AST node starts and ends on token boundaries. Generated and mutated modules (the
//! fuzzer's generators) never panic, and lay out losslessly whenever they parse.

use std::fs;
use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, SourceType, Span};
use solid_syntax::tokens::{CommentKind, EntryKind, Kind, Tokens};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const EXTENSIONS: [&str; 8] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        // `fs::metadata` follows the corpus symlink.
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            if !name.starts_with('.') && !matches!(name.as_str(), "node_modules" | "dist" | "build")
            {
                walk(&path, out);
            }
        } else if path
            .extension()
            .is_some_and(|extension| EXTENSIONS.contains(&extension.to_string_lossy().as_ref()))
            && !name.ends_with(".min.js")
        {
            out.push(path);
        }
    }
}

/// The dialects tried in order: the path's, then TSX, then JSX (`code.js` fixtures hold JSX).
fn dialects(path: &Path) -> Vec<SourceType> {
    let mut dialects = Vec::new();
    if let Ok(source_type) = SourceType::from_path(path) {
        dialects.push(source_type);
    }
    dialects.push(SourceType::tsx());
    dialects.push(SourceType::jsx());
    dialects
}

/// Every node whose span does not start and end on a token boundary. A node inside one token is
/// expected only where the token holds more than the node: a template quasi (its token has the
/// backtick or `${`). Two nodes are trivia, checked as such: an empty JSX container's expression
/// (the inside of its braces) and the hashbang (a comment entry).
struct Boundaries<'t> {
    tokens: &'t Tokens,
    violations: Vec<(String, Span)>,
    nodes: usize,
}

impl<'a> Visit<'a> for Boundaries<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        let span = kind.span();
        self.nodes += 1;
        if span.is_empty() || matches!(kind, AstKind::Program(_) | AstKind::TemplateElement(_)) {
            return;
        }
        if let AstKind::Hashbang(_) = kind {
            let entry = self.tokens.entry_starting_at(span.start);
            if entry.map(|e| (self.tokens.kind(e), self.tokens.span(e)))
                != Some((EntryKind::Comment(CommentKind::Hashbang), span))
            {
                self.violations.push(("Hashbang".into(), span));
            }
            return;
        }
        // An empty container's expression is the inside of its braces, comments included.
        if let AstKind::JSXEmptyExpression(_) = kind {
            let after_open = self
                .tokens
                .entry_ending_at(span.start)
                .map(|e| self.tokens.kind(e));
            let before_close = self
                .tokens
                .entry_starting_at(span.end)
                .map(|e| self.tokens.kind(e));
            if after_open != Some(EntryKind::Token(Kind::LCurly))
                || before_close != Some(EntryKind::Token(Kind::RCurly))
            {
                self.violations.push(("JSXEmptyExpression".into(), span));
            }
            return;
        }
        let starts = self
            .tokens
            .entry_starting_at(span.start)
            .is_some_and(|entry| self.tokens.kind(entry).is_token());
        let ends = self
            .tokens
            .entry_ending_at(span.end)
            .is_some_and(|entry| self.tokens.kind(entry).is_token());
        if !starts || !ends {
            self.violations.push((kind.debug_name().into_owned(), span));
        }
    }
}

#[derive(Default)]
struct Totals {
    files: usize,
    bytes: usize,
    entries: usize,
    comments: usize,
    nodes: usize,
    unparsed: Vec<PathBuf>,
    failures: Vec<String>,
}

/// Checks one source; `None` when no dialect parses it.
fn check(path: &Path, source: &str, totals: &mut Totals) {
    for source_type in dialects(path) {
        let allocator = Allocator::default();
        let Ok(module) = solid_syntax::parse_source(&allocator, source, source_type) else {
            continue;
        };
        totals.files += 1;
        totals.bytes += source.len();
        let tokens = match Tokens::lex(source, source_type) {
            Ok(tokens) => tokens,
            Err(error) => {
                totals.failures.push(format!("{}: {error}", path.display()));
                return;
            }
        };
        if let Err(error) = tokens.check_lossless(source) {
            totals.failures.push(format!("{}: {error}", path.display()));
            return;
        }
        // `Module::tokens` is the same table.
        let cached = module.tokens().expect("a parsed module has a table");
        assert_eq!(cached.len(), tokens.len());
        totals.entries += tokens.len();
        totals.comments += tokens
            .entries()
            .filter(|(kind, _)| kind.is_comment())
            .count();
        let mut boundaries = Boundaries {
            tokens: &tokens,
            violations: Vec::new(),
            nodes: 0,
        };
        boundaries.visit_program(&module.program);
        totals.nodes += boundaries.nodes;
        for (kind, span) in boundaries.violations.iter().take(3) {
            totals.failures.push(format!(
                "{}: {kind} {span:?} {:?} is not on token boundaries",
                path.display(),
                span.source_text(source)
            ));
        }
        return;
    }
    totals.unparsed.push(path.to_owned());
}

fn report(name: &str, totals: &Totals) {
    eprintln!(
        "{name}: {} files, {} bytes, {} entries ({} comments), {} AST nodes on token boundaries, {} unparsed",
        totals.files,
        totals.bytes,
        totals.entries,
        totals.comments,
        totals.nodes,
        totals.unparsed.len()
    );
    for path in totals.unparsed.iter().take(10) {
        eprintln!("  unparsed: {}", path.display());
    }
    assert!(
        totals.failures.is_empty(),
        "{} failures:\n{}",
        totals.failures.len(),
        totals.failures.join("\n")
    );
}

#[test]
fn repository_inputs_are_lossless() {
    let repo = repo();
    let mut files = Vec::new();
    for root in [
        "crates/solid_diff/probes",
        "conformance/solid",
        "packages/compiler/__tests__",
        "packages/compiler/tests",
        "packages/compiler/benches",
        "packages/vite-plugin",
        "packages/tsrx-mapper/test",
    ] {
        walk(&repo.join(root), &mut files);
    }
    files.sort();
    let mut totals = Totals::default();
    for path in &files {
        let Ok(source) = fs::read_to_string(path) else {
            continue;
        };
        check(path, &source, &mut totals);
    }
    report("repository", &totals);
    assert!(totals.files > 500, "the inputs were not found");
}

/// The fetched corpus (a symlink to the main checkout's in a worktree). Skipped when absent.
#[test]
fn corpus_is_lossless() {
    let corpus = repo().join("packages/compiler/corpus/.cache");
    let mut files = Vec::new();
    walk(&corpus, &mut files);
    files.sort();
    let mut totals = Totals::default();
    for path in &files {
        let Ok(source) = fs::read_to_string(path) else {
            continue;
        };
        check(path, &source, &mut totals);
    }
    report("corpus", &totals);
}

/// The cases a lexer alone gets wrong, and the bytes a table must still cover.
#[test]
fn edge_cases() {
    let cases: &[(&str, SourceType)] = &[
        ("", SourceType::tsx()),
        ("\u{feff}const a = 1;\r\n", SourceType::tsx()),
        ("#!/usr/bin/env node\nlet a = 1", SourceType::mjs()),
        ("#!/usr/bin/env node\r\nlet a", SourceType::mjs()),
        (
            "let a = b / c / d, e = /re[/]x/g.test(f);",
            SourceType::tsx(),
        ),
        ("x = a\n/b/g", SourceType::tsx()),
        ("const t = `a${b}c${`n${d}`}e`;", SourceType::tsx()),
        (
            "const t = `\u{e9}${'\u{1F600}'}\u{2028}`;",
            SourceType::tsx(),
        ),
        (
            "let x: Map<string, Array<Set<number>>> = f<A<B>>(1) >> 2 >>> 3;",
            SourceType::tsx(),
        ),
        (
            "const f = <T,>(x: T) => x; const g = <T extends unknown>(x: T) => <div>{x}</div>;",
            SourceType::tsx(),
        ),
        ("const a = b < c && <i>d</i>;", SourceType::tsx()),
        (
            "const e = <div a=\"1\" b='2' c={/*x*/3} {...d}>\n  text &amp; more\n  {/* c */}\n</div>;",
            SourceType::tsx(),
        ),
        ("<a-b c:d=\"e\" f-g><x.y.z /></a-b>", SourceType::jsx()),
        (
            "/** @jsxImportSource solid-js */\n/* @__PURE__ */ f(); // tail\r\n/*@static*/ g\u{2029}h",
            SourceType::tsx(),
        ),
        ("a\u{a0}=\u{3000}b\u{2028}c\u{feff}", SourceType::tsx()),
        ("<!-- html comment\nx --> y", SourceType::script()),
        (
            "enum E { A = 1 } declare module 'm' { export type T<U> = U extends (infer V)[] ? V : never }",
            SourceType::ts(),
        ),
        (
            "@dec() class C<T> { #p = 1; static { this.#p } accessor q = 2; }",
            SourceType::ts(),
        ),
    ];
    for (source, source_type) in cases {
        let tokens =
            Tokens::lex(source, *source_type).unwrap_or_else(|error| panic!("{source:?}: {error}"));
        tokens
            .check_lossless(source)
            .unwrap_or_else(|error| panic!("{source:?}: {error}"));
        let allocator = Allocator::default();
        if let Ok(module) = solid_syntax::parse_source(&allocator, source, *source_type) {
            let mut boundaries = Boundaries {
                tokens: &tokens,
                violations: Vec::new(),
                nodes: 0,
            };
            boundaries.visit_program(&module.program);
            assert_eq!(boundaries.violations, [], "{source:?}");
        }
    }
}

/// The queries, on one module.
#[test]
fn queries() {
    let source = "import a from 'a';\n// leads\n/* also */ export const x = 1; // trails\n\n\nexport default <div>{a, /* in */ b}</div>;\r\n";
    let tokens = Tokens::lex(source, SourceType::tsx()).unwrap();
    tokens.check_lossless(source).unwrap();
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let declaration = module.program.body[1].span();
    // `export` without slicing.
    let export = tokens.find_token(declaration, Kind::Export).unwrap();
    assert_eq!(export.source_text(source), "export");
    assert_eq!(export.start, declaration.start);
    // Leading comments: both of the run after the previous line.
    let leading: Vec<_> = tokens
        .leading_comments(declaration)
        .into_iter()
        .map(|entry| tokens.span(entry).source_text(source))
        .collect();
    assert_eq!(leading, ["// leads", "/* also */"]);
    let trailing: Vec<_> = tokens
        .trailing_comments(declaration)
        .into_iter()
        .map(|entry| tokens.span(entry).source_text(source))
        .collect();
    assert_eq!(trailing, ["// trails"]);
    // The trailing comment does not lead the next statement; three line breaks follow it.
    let default = module.program.body[2].span();
    assert!(tokens.leading_comments(default).is_empty());
    let after = tokens
        .entry_ending_at(tokens.span(tokens.trailing_comments(declaration)[0]).end)
        .unwrap()
        + 1;
    assert_eq!(tokens.kind(after), EntryKind::Newline);
    assert_eq!(tokens.line_breaks(after, source), 3);
    // A comment in a run without a line break leads the next token.
    let b = source.find("b}").unwrap() as u32;
    let leading: Vec<_> = tokens
        .leading_comments(Span::new(b, b + 1))
        .into_iter()
        .map(|entry| tokens.kind(entry))
        .collect();
    assert_eq!(leading, [EntryKind::Comment(CommentKind::Block)]);
    // Token at an offset, and the significant neighbours.
    let at = tokens.token_at(export.start + 2).unwrap();
    assert_eq!(tokens.kind(at), EntryKind::Token(Kind::Export));
    let previous = tokens.previous_token(at).unwrap();
    assert_eq!(tokens.span(previous).source_text(source), ";");
    let next = tokens.next_token(at).unwrap();
    assert_eq!(tokens.kind(next), EntryKind::Token(Kind::Const));
    assert!(tokens.token_at(export.start - 1).is_none());
    // The last line break is CRLF, once.
    let last = tokens.len() - 1;
    assert_eq!(tokens.line_breaks(last, source), 1);
    // Removing a keyword keeps the comment after it.
    let source = "{ export /* kept */ const a = 1 }";
    let tokens = Tokens::lex(source, SourceType::tsx()).unwrap();
    let export = tokens
        .find_token(Span::new(0, source.len() as u32), Kind::Export)
        .unwrap();
    let removed = tokens.with_trailing_whitespace(export);
    assert_eq!(removed.source_text(source), "export ");
    // Comment kinds.
    let source = "/** doc */ /* plain */ /*@static*/ /* @__PURE__ */ f(); // line";
    let tokens = Tokens::lex(source, SourceType::tsx()).unwrap();
    let comments: Vec<_> = tokens
        .entries()
        .filter_map(|(kind, _)| match kind {
            EntryKind::Comment(kind) => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        comments,
        [
            CommentKind::Jsdoc,
            CommentKind::Block,
            CommentKind::Pragma,
            CommentKind::Pragma,
            CommentKind::Line
        ]
    );
}

/// A TSRX module has no table (its source is not TSX).
#[test]
fn tsrx_module_has_none() {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, "let a = 1", SourceType::tsx()).unwrap();
    let program = module.program;
    let tsrx = solid_syntax::Module::from_tsrx_program(program);
    assert!(tsrx.tokens().is_none());
}

/// Generated and mutated modules: no panic, and lossless whenever they parse.
#[test]
fn mutations_never_panic() {
    use solid_fuzz::generate::{Rng, module, mutate};
    let seeds = [
        "const a = <div class=\"x\" {...p}>{`t${b}`}{c / d}</div>;",
        "let f = <T,>(x: T): Map<string, Array<T>> => x >> 1; /re/g.test(`\u{e9}`)",
        "\u{feff}// c\r\n/** d */ export function F() { return <><A b={/*@static*/ c} />text</>; }",
    ];
    let mut totals = Totals::default();
    for index in 0..2000u64 {
        let mut rng = Rng::for_iteration(0x7d7, index);
        let source = if index % 2 == 0 {
            module(&mut rng)
        } else {
            let seed = seeds[rng.below(seeds.len())];
            mutate(&mut rng, seed)
        };
        // A mutation may not parse; the table must still not panic, and lay out what parses.
        let lexed = Tokens::lex(&source, SourceType::tsx());
        if let Ok(tokens) = &lexed {
            let _ = tokens.check_lossless(&source);
        }
        check(Path::new("generated.tsx"), &source, &mut totals);
    }
    report("mutations", &totals);
}
