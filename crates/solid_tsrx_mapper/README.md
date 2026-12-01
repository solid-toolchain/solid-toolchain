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
- **Used by:** the binary `solid-tsrx-mapper` (`src/main.rs`), `packages/tsrx-mapper`, the type
  layer of `solid-check` and `solid-lsp` (`solid_types` maps positions with `virtual_starts`;
  `tools/types/solid_types_tsrs` serves `TsrxMapper` in process, ARCHITECTURE.md D12).

## Key types and entry points

- `TsrxMapper` (the `Mapper`: UTF-8 positions, diagnostic source `solid-tsrx`, a per-project
  cache keyed by file name and content hash, `Stats`): `src/lib.rs`.
- `virtual_starts(file_name, content, spans)`: where authored spans are in the virtual TSX
  (`transform_tsrx`'s text): the first verbatim run copying each whole, or `None` (generated);
  the type layer maps its `.tsrx` questions with it (`solid_types`, D12).
- `transform_tsrx(file_name, content)`: one file's result; `segments` (the projection's span
  map as protocol segments): `src/lib.rs`.
- Binary flags: `--threads <n>`, `--stats` (or `SOLID_TSRX_MAPPER_STATS=1`), `--version`,
  `--transform <file>...` (no server: one JSON transform result per line, for debugging and
  tests).

## Invariants

- The virtual text is `project_tsrx_for_mapper(content).code`, named `<file>.tsrx.tsx`: the
  text `project_tsrx_for_typecheck` parses and prints, unprinted (the same program; the
  compiler package's `tsrx-mapper-virtual-text.test.js` checks ASTs and TypeScript's
  diagnostics on both). Both report the compile's error for the same files.
- Authored text in it is verbatim (merged when adjacent on both sides, all features). Generated
  text is an atom for the authored construct it stands for (design §2.2): a construct head
  (`<__tsrx_For0` → `@for`) with hover and go-to-definition, everything else (`each=` → the
  iterable, a closing tag → the construct's `}`, an IIFE → `@{`, a helper import → the helper's
  first use) for diagnostics only. Whitespace and inserted `;` stay unmapped. A shorthand attribute's
  name (`title` of `{title}`, projected `title={title}`) is an alias: hover, definition,
  references and highlights, never completion or an edit (a prop renamed through it would
  rewrite the binding the value reads).
- The rename feature is off on the identifiers whose renames `solid-lsp` answers
  (`TsrxMapperProjection::renamed_elsewhere`: a binding a shorthand attribute reads, which
  TypeScript would rename to `{label}`), and on the character either side of each (tsrs maps a
  position to every segment holding it, ends included), so the checker declines
  `prepareRename` exactly there and an editor asks `solid-lsp`.
- A file the compile's frontend rejects gets exactly one mapper diagnostic, the compile's error
  (`solid-tsrx1` parse, `solid-tsrx2` transform) at the position its `(line:column)` names,
  over the projection of the parser's editor recovery (so the editor keeps the file's types),
  or over a stub `export {};` when even the recovery does not project; a panic is
  `solid-tsrx3` over the stub. Never an RPC error.

## Tests

`cargo test -p solid_tsrx_mapper`: a shorthand-bound binding with no rename at any offset of
its occurrences while the prop's keeps it, an exported one left to the checker; every `.tsrx` in the repository and 3,000-odd deterministic
mutations of them (CRLF, BOM, truncations, deletions): maps validate, nothing is dropped, a file
the compile's frontend (`solid_tsrx::lower_module`) accepts projects to text that parses with no
diagnostic, one it rejects reports exactly its message once (over the recovery or the stub, and
`project_tsrx_for_typecheck` serves the same recovery or rejects it with the same error), and it
never panics; CRLF and BOM shift segments exactly; parse-error positions; non-ASCII sources; the
binary over pipes (`tests/binary.rs`). End to end with the real tsrs:
`packages/tsrx-mapper/test/e2e.mjs`.
