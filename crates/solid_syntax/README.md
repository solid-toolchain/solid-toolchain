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
  `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`, `solid_compile`, `solid_diff`,
  `solid_fuzz`.

## Key types and entry points

- `Module` (`program`, `source_type`, `source()`, `is_tsrx()`, `comments()`, `has_marker`,
  `is_marked`, `opens_with_marker`, `has_jsx_import_source`): `src/lib.rs`.
- Constructors: `parse`, `parse_as` (TSX/JSX source), `parse_source` (a source without its
  document), `Module::from_program` (a tree another
  frontend built), `Module::from_tsrx_program` (the TSRX frontend's tree): `src/lib.rs`.
- `source_type`, `lenient_source_type`, `normalize_jsx_attribute_values`: `src/lib.rs`.
- `trivia` (`JsxTrivia`, `Module::jsx_trivia`, `Module::comment_text`): the comments of each
  JSX expression container, associated with the container when the module is built (for
  coverage pragmas): `src/trivia.rs`.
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
- `babel` output is a frozen contract (HMR signatures compare it across updates).

## Tests

No unit tests in the crate; covered by `solid_semantic`'s and `solid_compile`'s tests, the
`solid_diff` snapshot and the refresh suites (`packages/compiler/__tests__/refresh-*.test.js`).
