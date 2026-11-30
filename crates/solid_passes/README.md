# solid_passes

## Purpose

Whole-file passes: `jsx` (the JSX transform, splicing an emitter's output), `lazy`, `refresh`,
server functions (with DCE) and source names. Each declares the facts it reads, then changes the
tree.

## Layer

Passes: above the emitters, below `solid_compile`.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_semantic`, `solid_plan`,
  `solid_emit_dom`, `solid_emit_ssr`.
- **Used by:** `solid_compile`.

## Key types and entry points

- `trait Pass { name, needs, run(&mut Module, &mut PassCx) }`, `PassCx` (facts, plans,
  diagnostics, `lines`: the session's line index, `mark_changed`, `unsupported`),
  `spelled_in`: `src/lib.rs`.
- `Jsx` and `Generate`: `src/jsx/` (`dom.rs`, `ssr.rs`).
- `Lazy` (`src/lazy.rs`), `Refresh`/`Bundler` (`src/refresh.rs`), `ServerFns`,
  `ServerFunction(s)`, `RuntimeImport` (`src/server_fns/`), `SourceNames`
  (`src/source_names.rs`); dead-code elimination is crate-private (`src/dce.rs`).

## Invariants

- A pass never analyzes: facts were computed on the untouched tree before the first pass ran
  and refer to nodes by `NodeId`. A pass declares what it reads with `needs()`.
- A pass that refuses leaves the tree as it was and records why (`PassCx::unsupported`).
- A pass that changes the tree calls `mark_changed`, so the pipeline prints it; otherwise the
  input is returned unprinted.
- A new whole-file pass is one `Pass` implementation; hosts need no new export to run it.

## Tests

No unit tests in the crate; covered by `crates/solid_compile/tests/`, `solid_diff`
(`tests/passes.rs` and the pass tasks) and `packages/compiler/__tests__/{lazy,refresh,
directives,source-names,transform-passes}*`.
