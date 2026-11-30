# solid_tsrx_mapper

## Purpose

The `.tsrx` content mapper: `solid-tsrx-mapper`, the process tsrs (or TypeScript 7.1) starts to
read `.tsrx` files. It answers `transform` with `project_tsrx_for_typecheck`'s virtual TSX and a
span map back to the authored file, so type errors are reported at `.tsrx` positions. Packaged
for npm as `packages/tsrx-mapper`. Design: `docs/typecheck-design.md`.

## Layer

Tooling, above the frontends (`solid_tsrx_typecheck`). Nothing in the compiler depends on it.

## Depends on / Used by

- **Depends on:** `ts_content_mapper` (protocol), `solid_tsrx_typecheck`, `solid_tsrx` (error
  kinds), `rustc-hash`.
- **Used by:** the binary `solid-tsrx-mapper` (`src/main.rs`), `packages/tsrx-mapper`.

## Key types and entry points

- `TsrxMapper` (the `Mapper`: UTF-8 positions, diagnostic source `solid-tsrx`, a per-project
  cache keyed by file name and content hash, `Stats`): `src/lib.rs`.
- `transform_tsrx(file_name, content)`: one file's result: `src/lib.rs`.
- Binary flags: `--threads <n>`, `--stats` (or `SOLID_TSRX_MAPPER_STATS=1`), `--version`.

## Invariants

- The virtual text is exactly `project_tsrx_for_typecheck(content).code`, named
  `<file>.tsrx.tsx`.
- Every exact mapping becomes one verbatim segment (merged when adjacent on both sides);
  generated scaffolding has no segment, so an error inside it is shown against the virtual text
  (atoms: design step 6).
- A file the frontend rejects becomes a stub `export {};` with one mapper diagnostic
  (`solid-tsrx1` parse, `solid-tsrx2` transform, `solid-tsrx3` internal) at the position the
  frontend's `(line:column)` names; never an RPC error.

## Tests

`cargo test -p solid_tsrx_mapper`: every `.tsrx` in the repository (text equals the
projection, maps validate, nothing dropped), parse-error positions, non-ASCII sources, and the
binary over pipes (`tests/binary.rs`). End to end with the real tsrs:
`packages/tsrx-mapper/test/e2e.mjs`.
