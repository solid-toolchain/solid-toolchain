# solid_tsrx_typecheck

## Purpose

TSRX's typecheck projection (`projectTsrxForTypecheck`), a separate product from `transform`:
projects authored TSRX to the virtual TSX type checkers read, with a source map and exact
mappings back to the TSRX. It runs none of Solid's DOM, SSR or universal transforms.

## Layer

Frontend, above `solid_tsrx`. Optional behind the host's `tsrx` feature.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_tsrx` (plus `tsrx_tape_schema`,
  oxc_codegen, oxc_semantic, oxc_sourcemap).
- **Used by:** the host `packages/compiler` (feature `tsrx`: `src/typecheck.rs`, `src/api.rs`),
  `solid_diff` (the `tsrx-projection` task).

## Key types and entry points

- `project_tsrx_for_typecheck(source, &TsrxTypecheckProjectionOptions)`: `src/lib.rs`.
- `typecheck_tsx` (the back half: parse the projected TSX, rename generated helpers to
  `__tsrx_*` imports, print once, compose maps) and `ProjectedTsx`: `src/lib.rs`.
- Result types `TsrxTypecheckProjection`, `TsrxTypecheckMapping`, `TsrxEmbeddedRegion(Kind)`:
  `src/lib.rs`.
- Front half (TSRX to TSX text and its `ProjectionMap`): `src/project.rs`, `src/source_map.rs`;
  `utf16::to_utf16` converts offsets for UTF-16 hosts: `src/utf16.rs`.

## Invariants

- Tooling-tolerant: uses the engine's recovering parse (`parse_tooling_tape`) where the
  compiler's frontend would reject.
- Offsets are authored UTF-8 bytes in Rust; only the napi adapter converts to UTF-16.
- Never feeds the compile pipeline: its output is for type checkers only.

## Tests

Unit tests in `src/source_map.rs`: `cargo test -p solid_tsrx_typecheck`. End to end:
`packages/compiler/tests/tsrx_typecheck_projection.rs` (`--no-default-features --features
tsrx`), `__tests__/tsrx-typecheck-projection.test.js`, and the `solid_diff` snapshot.
