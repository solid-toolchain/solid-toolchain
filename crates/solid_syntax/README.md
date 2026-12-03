# solid_syntax

## Purpose

Parses TSX/JSX into the `Module` every later crate reads, and answers questions that need the
text around a node (static markers, coverage pragmas, `@jsxImportSource`). It also holds the
Babel-compatible printer refresh signatures hash.

## Layer

Syntax: above the kernel, below the frontends (`solid_tsrx`, `solid_tsrx_typecheck`) and
analysis.

## Depends on / Used by

- **Depends on:** `solid_kernel` (plus oxc_parser, oxc_ast, oxc_ast_visit, ...).
- **Used by:** `solid_tsrx`, `solid_tsrx_typecheck`, `solid_semantic`, `solid_plan`,
  `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`, `solid_compile`, `solid_frontend`,
  `solid_diff`, `solid_fuzz`.

## Key types and entry points

- `Module` (`program`, `source_type`, `source()`, `is_tsrx()`, `comments()`, `has_marker`,
  `is_marked`, `opens_with_marker`, `has_jsx_import_source`): `src/lib.rs`.
- Constructors: `parse`, `parse_as` (TSX/JSX source), `parse_source` (a source without its
  document), `Module::from_program` (a tree another
  frontend built), `Module::from_tsrx_program` (the TSRX frontend's tree): `src/lib.rs`.
- `source_type`, `lenient_source_type`, `normalize_jsx_attribute_values`, `comment_ending_at`
  (the comment a backward scan over trimmed source meets, a padded line comment included),
  `comments_in` and `Module::comments_in` (the comments wholly inside a span, two binary
  searches): `src/lib.rs`.
- `early_errors::early_error`: the `arguments` (class field initializer, static block) and
  `super` (outside the members that bind it) early errors oxc's parser leaves to its semantic
  checker; `parse_source` and the TSRX frontend report them as parse errors:
  `src/early_errors.rs`.
- `trivia` (`JsxTrivia`, `Module::jsx_trivia`, `Module::comment_text`): the comments of each
  JSX expression container, associated with the container when the module is built (for
  coverage pragmas): `src/trivia.rs`.
- `tokens` (`Tokens`, `EntryKind`, `CommentKind`, `LexError`, `Module::tokens`, `Tokens::of`,
  `Tokens::lex`): the lossless token table (ARCHITECTURE.md D7). Every byte of the source is one
  entry, a token with oxc's `Kind` or trivia (whitespace run, line-break run, comment, BOM).
  Queries: `entry_at`, `token_at`, `previous_token`/`next_token`, `tokens_in`, `find_token`,
  `leading_comments`/`trailing_comments` (line rules), `with_trailing_whitespace`,
  `line_breaks`, `check_lossless`; `Tokens::from_entries` for a table another front end laid
  out (the `.tsrx` lexer): `src/tokens.rs`.
- `Lexer`, `Module::with_lexer`: a front end's lexer (a plain `fn`), so `Module::tokens`
  answers for a module whose source is not TSX (the tools' TSRX modules): `src/lib.rs`.
- `origin` (`Origin`): which nodes of a front end's module are generated (empty span, or a
  borrowed span listed by span and node type), `is_generated`, `is_generated_span`,
  `generated_only` (the span view a tool that keeps no tree stores: the project store);
  `Origin::authored()` for every TSX/JSX/JS/TS module (ARCHITECTURE.md D11): `src/origin.rs`.
- `babel`: a printer reproducing `@babel/generator`'s default output, for refresh signature
  hashes: `src/babel.rs`.

## Invariants

- The only crate that reads TSX/JSX source bytes; the TSRX frontend (`solid_tsrx`) reads TSRX's
  and sits above this crate. No frontend dependency here: `solid_syntax` must never depend on
  `solid_tsrx` (or any frontend) and has no `tsrx` feature.
- The tree is not changed while facts are computed from it.
- Comments are associated with nodes when the module is built, while its spans are the
  source's (`trivia`); readers ask by node, so a tree whose spans were rewritten since answers
  the same.
- Parentheses are not kept as nodes (`preserve_parens: false`); the only parser diagnostic
  accepted is TS 18007 (comma operator in a JSX container).
- The token table is lossless: its entries, non-empty and contiguous on UTF-8 character
  boundaries, laid end to end are the source, and every AST node starts and ends on a token
  boundary (a template quasi lies inside its token). It is built only on request (a second parse
  with oxc's tokens on); `parse` never builds it. A TSRX module has one only when its front end
  set its lexer (`Module::with_lexer`: the tools' `solid_tsrx::lower_module_with_origin`; the
  compile's TSRX module has none).
- `babel` output is a frozen contract (HMR signatures compare it across updates).

## Tests

`tests/lossless.rs`: `check_lossless` and the token-boundary check on every TSX/JSX/JS/TS input
in the repository and the fetched corpus (`packages/compiler/corpus/.cache`, skipped when
absent), on generated and mutated modules (`solid_fuzz::generate`), and on edge cases; the
queries. `src/origin.rs` unit tests. `cargo run --release -p solid_syntax --example tokens_corpus` times the table over the
corpus against a plain parse. The rest is covered by `solid_semantic`'s and `solid_compile`'s tests, the
`solid_diff` snapshot and the refresh suites (`packages/compiler/__tests__/refresh-*.test.js`).
