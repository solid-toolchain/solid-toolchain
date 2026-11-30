# solid_tsrx_typecheck

## Purpose

TSRX's typecheck projection, a separate product from `transform`: projects authored TSRX to the
virtual TSX type checkers read, with a map back to the TSRX. Two outputs of one projection:

- for the tsrs content mapper (`project_tsrx_for_mapper`): the projected text as written, with
  its span map of verbatim runs and atoms (generated text standing for the authored construct:
  `<__tsrx_For0` for `@for`, ` each={` for the iterable, a helper import for its first use);
- for hosts that want a source map (`projectTsrxForTypecheck`, Volar): that text parsed and
  printed once, a source map composed back to the TSRX, and the exact equal-text mappings.

It runs none of Solid's DOM, SSR or universal transforms.

## Layer

Frontend, above `solid_tsrx`. Optional behind the host's `tsrx` feature.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_tsrx` (plus `tsrx_tape_schema`,
  oxc_codegen, oxc_sourcemap).
- **Used by:** the host `packages/compiler` (feature `tsrx`: `src/typecheck.rs`, `src/api.rs`),
  `solid_diff` (the `tsrx-projection` task), `solid_tsrx_mapper`.

## Key types and entry points

- `project_tsrx_for_mapper(source, &TsrxTypecheckProjectionOptions)` →
  `TsrxMapperProjection { code, segments: Vec<SpanSegment> }` (`SpanKind::Verbatim` or
  `Atom { head }`): `src/lib.rs`.
- `project_tsrx_for_typecheck(source, &TsrxTypecheckProjectionOptions)`: `src/lib.rs`.
- `typecheck_tsx` (the back half: parse the projected TSX, print once, compose maps) and
  `ProjectedTsx`: `src/lib.rs`.
- Result types `TsrxTypecheckProjection`, `TsrxTypecheckMapping`, `TsrxEmbeddedRegion(Kind)`:
  `src/lib.rs`.
- Front half (TSRX to TSX text and its `ProjectionMap`, which records verbatim runs and atoms):
  `src/project.rs`, `src/source_map.rs`; the generated helpers' `__tsrx_*` aliases and their
  import header: `src/helpers.rs`; `utf16::to_utf16` converts offsets for UTF-16 hosts:
  `src/utf16.rs`.

## Invariants

- Tooling-tolerant: uses the engine's recovering parse (`parse_tooling_tape`) where the
  compiler's frontend would reject.
- Offsets are authored UTF-8 bytes in Rust; only the napi adapter converts to UTF-16.
- Never feeds the compile pipeline: its output is for type checkers only.
- The projection writes the generated helpers under aliases (`__tsrx_For0`, …) no authored text
  contains, and splices their imports in at the first statement that is not a directive, so a
  hashbang, a BOM, the directive prologue and the leading comments (with their
  `@jsxImportSource` pragmas) stay first.
- In the span map, verbatim runs are equal text and atoms cover only generated text: the two
  never overlap, and both are ordered in projected order.
- A module the engine parses projects to valid TSX; for a recovered parse the mapper output is
  reparsed and rejected exactly when `project_tsrx_for_typecheck` rejects it.

## Tests

Unit tests in `src/source_map.rs` and the atoms of each construct in `tests/atoms.rs`:
`cargo test -p solid_tsrx_typecheck`. End to end:
`packages/compiler/tests/tsrx_typecheck_projection.rs` (`--no-default-features --features
tsrx`), `__tests__/tsrx-typecheck-projection.test.js`, and the `solid_diff` snapshot.
