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

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_tsrx`, `solid_frontend` (feature
  `rename`, for `renamed_elsewhere`) (plus `tsrx_tape_schema`,
  oxc_codegen, oxc_sourcemap).
- **Used by:** the host `packages/compiler` (feature `tsrx`: `src/typecheck.rs`, `src/api.rs`),
  `solid_diff` (the `tsrx-projection` task), `solid_tsrx_mapper`.

## Key types and entry points

- `project_tsrx_for_mapper(source, &TsrxTypecheckProjectionOptions)` →
  `TsrxMapperProjection { code, segments: Vec<SpanSegment>, renamed_elsewhere, error }`
  (`SpanKind::Verbatim`, `Atom { head }`, or `Alias`: a shorthand attribute's name, the
  authored identifier in another role; `renamed_elsewhere`: the identifiers whose renames
  `solid-lsp` answers, `solid_frontend::rename`; `error`: the compile's error when `code` is the
  editor recovery): `src/lib.rs`.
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

- Compile-strict verdict: runs the compile's frontend up to its verdict (the engine's strict
  `parse_tape`, `lower_semantic`, `lower::check`: the style plan and the whole lowering) before
  it projects, so it reports an error for exactly the modules the compile's frontend rejects,
  with the compile's message and `(line:column)`. An error of Solid's JSX back end (a removed
  `classList`, malformed table markup) is not the frontend's: the projection accepts the module,
  as a `.tsx` file's types are checked whatever the transform makes of it.
- Recovery on rejection only: for a module the compile rejects, both entry points project the
  engine's editor recovery (`parse_recovering_tape`, `lower_recovered_semantic`; a block whose
  setup statements end without rendered output renders `null`) and return it with the compile's
  error (`error`), so an editor keeps the module's types. When the recovery fails they return
  the compile's error alone. A recovery the engine had to make up nodes for must parse as TSX
  (reparsed, on rejected modules only); one of a module the engine parsed completely is served
  by the mapper as it is (it can hold an authored syntax error the compile's scaffold parse
  rejects, which the checker then reports too), while `project_tsrx_for_typecheck`, which prints
  its projection, serves it only when it parses. A module the compile accepts pays nothing.
- Offsets are authored UTF-8 bytes in Rust; only the napi adapter converts to UTF-16.
- Never feeds the compile pipeline: its output is for type checkers only.
- The projection writes the generated helpers under aliases (`__tsrx_For0`, …) no authored text
  contains, and splices their imports in at the first statement that is not a directive, so a
  hashbang, a BOM, the directive prologue and the leading comments (with their
  `@jsxImportSource` pragmas) stay first.
- In the span map, verbatim runs are equal text and atoms cover only generated text: the two
  never overlap, and both are ordered in projected order.
- A module the compile accepts projects to valid TSX; the mapper output is not reparsed.
- A shorthand attribute `{title}` projects to `title={title}`: the name an `Alias` of the authored
  identifier (navigation, never an edit), the value its verbatim copy. A dynamic tag's closing
  tag `</{expr}>` projects its expression a second time, verbatim, as `__tsrx_closing={expr}` on
  the opening (the declared helper takes it as `unknown`), so a checker renames, finds and hovers
  it like the opening's.
- `renamed_elsewhere` is found only when the module has a shorthand attribute (the IR says so
  before lowering): the verdict then keeps the tree it lowers (`solid_tsrx::check_with_origin`,
  no second lowering) and asks `solid_frontend::rename::renamable` of it, the function
  `solid-lsp` answers with.

## Tests

Unit tests in `src/source_map.rs`, the atoms of each construct in `tests/atoms.rs` (the
shorthand's alias, the closing tag's copy), the compile's errors with the recovered projections
on both entry points in `tests/rejects.rs`, and in `tests/renames.rs` `renamed_elsewhere` equal to
what `solid-lsp` answers on `solid_frontend::load`'s tree, over every `.tsrx` input:
`cargo test -p solid_tsrx_typecheck`. End to end:
`packages/compiler/tests/tsrx_typecheck_projection.rs` (`--no-default-features --features
tsrx`), `__tests__/tsrx-typecheck-projection.test.js`, and the `solid_diff` snapshot.
