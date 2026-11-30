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
  `packages/compiler` (feature `tsrx`).

## Key types and entry points

- `lower_module(allocator, source, filename) -> Result<Lowered, Diagnostic>` and `Lowered`
  (`module`, `css`, `css_hash`): the pipeline's entry, `src/module.rs`.
- `FrontendError`, `FrontendErrorKind`, `parse_tape`, `parse_tooling_tape`, `lower_semantic`,
  `lower_recovered_semantic`, `line_column`: `src/lib.rs`.
- `tape` (read-only view over the engine's `FlatTape`), `semantic` (the IR), `leaf`, `lower`
  (`lower::frontend`: IR + scaffold to an oxc program), `spans` (`clear_generated_spans`),
  `style_projection` (scoped-style planning): `src/*.rs`.

## Invariants

- The engine is the only TSRX grammar authority; no oxc types cross its boundary (the tape is
  revision-neutral).
- Authored nodes keep authored spans; generated nodes get empty spans cleared to `(0, 0)`. The
  tree is the same with or without a source map.
- `Module::is_tsrx` is the only TSRX fact downstream; the stylesheet comes back beside the tree,
  not in it.
- Lowering is an entry into the pipeline, not part of the syntax layer: nothing below this crate
  may depend on it.

## Tests

Unit tests in `src/{lib,leaf,lower,module,semantic,style_projection}.rs`:
`cargo test -p solid_tsrx`. End to end: `packages/compiler/tests/tsrx_frontend.rs` (run with
`cargo test -p solidjs-compiler --no-default-features --features tsrx`), the `solid_diff`
snapshot and `packages/compiler/__tests__/tsrx-*.test.js`.
