# solid_tsrx_mapper

## Purpose

The `.tsrx` content mapper: `solid-tsrx-mapper`, the process tsrs (or TypeScript 7.1) starts to
read `.tsrx` files. It answers `transform` with `project_tsrx_for_mapper`'s virtual TSX and its
span map back to the authored file, so type errors are reported at `.tsrx` positions, including
errors on generated code (atoms). Packaged
for npm as `packages/tsrx-mapper`. Design: `docs/typecheck-design.md`.

## Layer

Tooling, above the frontends (`solid_tsrx_typecheck`). Nothing in the compiler depends on it.

## Depends on / Used by

- **Depends on:** `ts_content_mapper` (protocol), `solid_tsrx_typecheck`, `solid_tsrx` (error
  kinds), `rustc-hash`, `serde_json` (`--transform`).
- **Used by:** the binary `solid-tsrx-mapper` (`src/main.rs`), `packages/tsrx-mapper`.

## Key types and entry points

- `TsrxMapper` (the `Mapper`: UTF-8 positions, diagnostic source `solid-tsrx`, a per-project
  cache keyed by file name and content hash, `Stats`): `src/lib.rs`.
- `transform_tsrx(file_name, content)`: one file's result; `segments` (the projection's span
  map as protocol segments): `src/lib.rs`.
- Binary flags: `--threads <n>`, `--stats` (or `SOLID_TSRX_MAPPER_STATS=1`), `--version`,
  `--transform <file>...` (no server: one JSON transform result per line, for debugging and
  tests).

## Invariants

- The virtual text is `project_tsrx_for_mapper(content).code`, named `<file>.tsrx.tsx`: the
  text `project_tsrx_for_typecheck` parses and prints, unprinted (the same program; the
  compiler package's `tsrx-mapper-virtual-text.test.js` checks ASTs and TypeScript's
  diagnostics on both). Both accept and reject the same files.
- Authored text in it is verbatim (merged when adjacent on both sides, all features). Generated
  text is an atom for the authored construct it stands for (design §2.2): a construct head
  (`<__tsrx_For0` → `@for`) with hover and go-to-definition, everything else (`each=` → the
  iterable, a closing tag → the construct's `}`, an IIFE → `@{`, a helper import → the helper's
  first use) for diagnostics only. Whitespace and inserted `;` stay unmapped.
- A file the frontend rejects becomes a stub `export {};` with one mapper diagnostic
  (`solid-tsrx1` parse, `solid-tsrx2` transform, `solid-tsrx3` internal) at the position the
  frontend's `(line:column)` names; never an RPC error.

## Tests

`cargo test -p solid_tsrx_mapper`: every `.tsrx` in the repository and 3,000-odd deterministic
mutations of them (CRLF, BOM, truncations, deletions): maps validate, nothing is dropped, the
virtual text parses, the mapper projects exactly what `project_tsrx_for_typecheck` accepts, both
reject exactly what the compile's frontend (`solid_tsrx::lower_module`) rejects with its message,
and it never panics; CRLF and BOM shift segments exactly; parse-error positions; non-ASCII sources; the
binary over pipes (`tests/binary.rs`). End to end with the real tsrs:
`packages/tsrx-mapper/test/e2e.mjs`.
