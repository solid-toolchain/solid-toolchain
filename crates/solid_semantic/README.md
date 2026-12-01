# solid_semantic

## Purpose

Facts about a module, computed once on the untouched tree: scoping, JSX classification, static
values, lazy/refresh/server-function sites, source names, DCE, built-in shadowing, `<Show>`
lowering. Callers ask only for the facts they need (`Needs`).

## Layer

Analysis: above `solid_syntax`, below `solid_plan`.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax` (plus oxc_semantic).
- **Used by:** `solid_plan`, `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`,
  `solid_compile`; `solid_diff` (dev, golden facts test).

## Key types and entry points

- `analyze(&Module, Needs, &AnalysisOptions) -> Facts`, `Needs`, `AnalysisOptions` (the key
  facts and plans depend on, shared with `solid_plan`), `Facts`: `src/lib.rs`. Its halves, for
  a caller that keeps the scopes between analyses of one tree (`solid_compile::Session`):
  `needs_scoping`, `build_scoping`, `analyze_scoped(&Module, Scoping, ..)`,
  `Facts::into_scoping`.
- `current::check(&Module, &Scoping)` (`src/current.rs`): whether a scoping, and the ids in
  the tree, are what building the scoping of the tree now gives; what `solid_compile::Session`
  asserts in debug builds before a new generation of an unchanged tree reuses its scoping.
- `Stamps` (`src/stamps.rs`, ARCHITECTURE.md D3): the ids semantic analysis writes into the
  tree (node, scope, symbol, reference, label), recorded in visit order and written into a fresh
  parse of the same source, so a cached analysis lines up with it without analyzing again.
- Fact families: `bindings` (`BindingFacts`, `StaticValues`, `Visible`), `jsx` (`JsxFacts`,
  `Dynamic`, `Extents`), `lazy`, `refresh` (`RefreshFacts`), `server` (`ServerFacts`),
  `source_names`, `dce`, `names` (`TakenNames`), `shadowing` (`BuiltinShadowing`, and
  `shadowing_at`: the same rule asked in a scope where no tag is written yet), `show`
  (`ShowFacts`), `static_value`: one module each under `src/`.
- Facts for the lint rules and the project host, computed on demand from a tree and its scopes
  (no `Needs` flag: the JSX transform does not read them, so a compile never computes them):
  `imports` (`Imports::find`: the value imports by local symbol, `is_solid`, `from_solid`,
  `imports_solid`, `is_solid_module`) and `origins` (`Origins::find`: what each binding never
  written is known to hold from its declaration: one of Solid's primitives (`Primitive`), an
  array, a function or class of its own type, a value that is no function; `Origins::accessor`
  (`Accessor::{Yes, No, Unknown}`, anything imported from Solid being no accessor),
  `Origins::is_array` (an expression known to be an array: a literal, `Array.from`/`of`,
  `Object.keys`/`values`/`entries`, array methods of an array, a binding holding one, an
  array-typed assertion or `as const`), and `reads_arguments` (a function's own `arguments`,
  from the scopes)). `solid_check`'s rules and `solid_project`'s `no-accessor-as-prop` read
  them; what they cannot settle goes to the module summaries (D8) and the type layer (D12).

## Invariants

- Read-only: `analyze` takes `&Module`; facts own their data and refer to the tree by `NodeId`
  and `SymbolId`, never by reference, so no fact can observe a tree a pass has changed.
- Facts read only `AnalysisOptions` (static marker, refresh, server, built-ins, lower show,
  conditional memoization, universal planning), never printing options (dev, hydratable,
  source maps, wrappers, delegation): those live in the emitters' option types, which this
  crate cannot name. What a mode changes about meaning is an explicit field, never read from
  the mode; the DOM and SSR compiles of one module share a key.
- Static values follow one rule in every mode (`src/bindings.rs`): scoping picks the
  declaration, and it is seen wherever a read of it can succeed (imports and function
  declarations everywhere in scope; a never-reassigned `const` or `let` except before its
  declarator in the function that declares it, where every read is in the temporal dead zone;
  a `var` only where provably assigned: in its function, after every declaration of it, each
  run unconditionally).
- Decisions are keyed by node/symbol identity. Where Babel parity needs text positions (refresh
  signatures, comment placement) the crate reads them from the module, not from another pass's
  output.
- Only the requested `Needs` (and what they depend on) are computed.

## Tests

`tests/bindings.rs`, `tests/jsx.rs`, `tests/names.rs`, `tests/origins.rs` (primitives by
symbol and shadowing, arrays and what is not one, accessors known yes, no and unknown, the
import table, `arguments` reads) and a unit test in `src/static_value.rs`: `cargo test -p
solid_semantic`. Golden facts over the probes:
`crates/solid_diff/tests/facts.rs` against `crates/solid_diff/facts.golden`.
