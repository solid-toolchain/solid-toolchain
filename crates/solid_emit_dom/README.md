# solid_emit_dom

## Purpose

The DOM output mode (and universal and dynamic, `src/universal.rs`): each native root becomes a
cloned `template()` and the code that sets it up, laid out from the render plan, then built into
nodes the `jsx` pass splices.

## Layer

Emit: above `solid_plan`, beside `solid_emit_ssr` (no dependency between them).

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_html`, `solid_props`, `solid_syntax`,
  `solid_semantic`, `solid_plan`.
- **Used by:** `solid_passes` (the `jsx` pass), `solid_compile` (re-exports `DomOptions`,
  `DynamicOptions`, `UniversalOptions`).

## Key types and entry points

- `DomEmitter::new(&DomOptions)` and `DomEmitter::layout` (step 1: decide every root's output
  with one shared `Names`/`Imports`), `Refusal`, `Layout`, `RootLayout`, `NodeLayout`:
  `src/lib.rs`.
- `build` (step 2: layouts to oxc nodes): `src/build.rs`, `src/build_component.rs`.
- Plan to layout: `src/lower.rs`; attributes `src/attrs.rs`; components `src/component.rs`;
  template HTML `src/html.rs`; universal/dynamic: `src/universal.rs` (`UniversalOptions`,
  `NativeLayout`).

## Invariants

- Two steps: nothing changes the tree before every root's layout succeeds; a refusal
  (`Refusal::Unsupported` / `Refusal::Error`) leaves the module unchanged.
- Matches the plan exhaustively: the dispatch on `PlanNode` (`src/lower.rs`) has no wildcard
  arm, so a new plan variant does not compile until this mode handles it.
- Reads facts and plans; never calls `analyze` and never re-decides what a root means.
- No dependency on `solid_emit_ssr`: shared HTML and props code lives in `solid_html` /
  `solid_props`.

## Tests

No unit tests in the crate; held by the `solid_diff` snapshot (every DOM/universal/dynamic
task), the fuzz gate and `packages/compiler/__tests__/{dom,universal,dynamic}-*.test.js`.
