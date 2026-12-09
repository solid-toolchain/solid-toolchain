# solid_tsrx

## Purpose

The TSRX frontend: calls the TSRX parser engine and reports its diagnostics, walks its tape,
builds the compiler-owned semantic IR, and lowers TSRX (control flow, template sites, scoped
styles) to the `solid_syntax::Module` the pipeline compiles.

## Layer

Frontend: above `solid_syntax`, beside `solid_tsrx_typecheck` (which builds on it). Optional
end to end behind the `tsrx` feature of `solid_compile` and the host.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_style` (plus `tsrx_parser_engine`,
  `tsrx_tape_schema`, `tsrx_syntax` pinned by git revision, and oxc).
- **Used by:** `solid_tsrx_typecheck`, `solid_compile` (feature `tsrx`), the host
  `packages/compiler` (feature `tsrx`), `solid_frontend` (feature `tsrx`, the tools' entry).

## Key types and entry points

- `lower_module(allocator, source, filename, module_name) -> Result<Lowered, Diagnostic>` and
  `Lowered` (`module`, `css`, `css_hash`): the pipeline's entry, `src/module.rs`. `module_name`
  is the compile's `moduleName` (`DEFAULT_MODULE_NAME` for a caller without one).
- `lower_module_with_origin(allocator, source, filename, module_name) -> Result<(Lowered,
  Origin), _>`: the
  tools' entry (ARCHITECTURE.md D11), the same tree with its origin table
  (`solid_syntax::origin::Origin`, recorded by `src/origin.rs`: the scaffold parse's authored
  nodes against the lowered tree) and the TSRX lexer set on the module, `src/module.rs`.
- `tokens::lex(source) -> Result<Tokens, LexError>` (and `lex_table`, the module's
  `solid_syntax::Lexer`): the lossless token table of a `.tsrx` source, `solid_syntax`'s
  `Tokens` with oxc's kinds (`@` is `At`, TSRX words their keyword or `Ident`, raw
  `<style>`/`<script>` text one `JSXText`), built from the parser projection's tokens carried
  back through its segments plus a small lexer for the bytes the projection rewrote,
  `src/tokens.rs`.
- `spelling::Spelling::of(&program, source, &tokens)` and `respell(&[Edit])`: a fix the rules
  wrote as TSX in TSRX's own spelling, where the mapping is exact (a shorthand attribute's
  value replaced becomes `name={...}`; an edit of a dynamic tag's expression is made in its
  `</{...}>` too, matched by nesting among the tags spelled the same, on token boundaries),
  `src/spelling.rs`. `solid_frontend::FrontEnd::admit` applies it before checking each fix.
  `Spelling::find(&program, source, || tokens)` asks for the token table only when the tree has
  a dynamic tag with a closing tag (a shorthand is read from the tree: its container keeps the
  `{name}` span); `shorthands()` and `dynamic_tags()` list what it found
  (`solid_frontend::rename` reads them).
- `check_with_origin(allocator, source, filename, &semantic)`: the compile's verdict
  (`lower::check`) keeping the tree it lowers, with its origin table, as
  `lower_module_with_origin` returns it, for a caller that needs both without lowering twice
  (the typecheck projection, for `renamed_elsewhere`).
- `ENGINE_REV`: the engine's pinned revision (held to `Cargo.lock` by `tests/engine_rev.rs`),
  which the tools' persistent cache keys `.tsrx` results by (`solid_frontend::identity`).
- `FrontendError`, `FrontendErrorKind`, `parse_tape`, `lower_semantic`, `line_column`:
  `src/lib.rs`.
- `parse_recovering_tape`, `lower_recovered_semantic`: the engine's editor recovery and an IR
  that allows a code block without rendered output, for the typecheck projection of a module the
  compile rejects (never for compiling), `src/lib.rs`.
- `lower::check(source, filename, &semantic)`: the compile's verdict on a parsed module (the
  style plan and the whole lowering into a scratch arena), which the typecheck projection runs
  so that it reports exactly what the compile rejects, `src/lower.rs`.
- `tape` (read-only view over the engine's `FlatTape`), `semantic` (the IR), `leaf`, `lower`
  (`lower::frontend`: IR + scaffold to an oxc program), `spans` (`clear_generated_spans`),
  `style_projection` (scoped-style planning): `src/*.rs`.

## Invariants

- The engine is the only TSRX grammar authority; no oxc types cross its boundary (the tape is
  revision-neutral).
- Every span is in the `.tsrx` file. A generated node has an empty span (cleared to `(0, 0)`)
  or a span borrowed from the construct it stands for (`<Match>` over its `@case` block, the
  `return` over a `@{ ... }`, the `===` of a case, a `@for` key or `@catch` callback); the
  origin table lists the borrowed ones. An authored node whose text the projection
  interleaved with generated text (a function whose body is `@{ ... }`, its export, an element
  holding control flow) has `(0, 0)` too. A statement ended by the `;` the scanner inserts
  before line-leading markup keeps the whitespace before that `;` in its span. The tree is the
  same with or without a source map, and with or without the origin recorded.
- `Module::is_tsrx` is the only TSRX fact downstream; the stylesheet comes back beside the tree,
  not in it.
- A generated built-in tag (`<For>`, `<Show>`, `<Switch>`, `<Match>`, `<Errored>`, `<Loading>`,
  `<Dynamic>`) always renders Solid's built-in: where the module binds its name anywhere, the
  lowering writes it under an alias no authored word takes and imports it from `module_name`
  (`src/built_ins.rs`); otherwise the compile imports it as any built-in tag. Generated
  bindings (a bare `@catch`'s error) take `unused_name`s, so they shadow no authored name.
- Lowering is an entry into the pipeline, not part of the syntax layer: nothing below this crate
  may depend on it.

## Tests

Unit tests in `src/{lib,leaf,lower,module,semantic,style_projection,tokens}.rs`:
`cargo test -p solid_tsrx`. `tests/origin.rs`, over every `.tsrx` input in the repository:
spans inside the source, every node the origin table calls authored reads as itself at its
span and sits on token boundaries, every generated one is a shape the lowering builds, and
recording changes nothing. `tests/tokens.rs`: `check_lossless` on every `.tsrx` input, and edge
cases. `tests/leaf_scaling.rs`: the leaf lookups' counted work stays linear in the number of
`@if`/`@for` leaves (`solid_kernel`'s `count-work` feature, a dev-dependency). End to end: `packages/compiler/tests/tsrx_frontend.rs` (run with
`cargo test -p solidjs-compiler --no-default-features --features tsrx`), the `solid_diff`
snapshot and `packages/compiler/__tests__/tsrx-*.test.js`.
