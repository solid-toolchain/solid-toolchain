# solid_emit_ssr

## Purpose

The SSR output mode: each native root becomes a template of string parts that the runtime's
`ssr` joins with the root's escaped holes, laid out from the render plan; includes props
hoisting (`hoistProps`).

## Layer

Emit: above `solid_plan`, beside `solid_emit_dom` (no dependency between them).

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_html`, `solid_props`, `solid_syntax`,
  `solid_semantic`, `solid_plan` (plus oxc_semantic).
- **Used by:** `solid_passes` (the `jsx` pass), `solid_compile` (re-exports `SsrOptions`).

## Key types and entry points

- `SsrEmitter::new(&SsrOptions)` and `SsrEmitter::layout`, `Refusal`, `Layout`, `RootLayout`,
  `NodeLayout`, `Temp`, `Prelude`: `src/lib.rs`.
- `build`: `Builder`, `build_node`, `build_prelude`: `src/build.rs` (plus
  `src/build_component.rs`, `src/build_spread.rs`).
- Plan to layout: `src/lower.rs`; attributes `src/attrs.rs`; escaping `src/escape.rs`;
  templates `src/template.rs`; spreads `src/spread.rs`; props hoisting `src/hoist.rs`.

## Invariants

- Two steps, as in the DOM: layout everything first, then build; a refusal changes nothing.
- Matches the plan exhaustively: the `PlanNode` match over a template's children (`src/lower.rs`)
  has no wildcard arm, so a new plan variant does not compile until this mode handles it.
- Reads facts and plans; never calls `analyze`.
- Decisions by node/symbol identity and walk order, never spans: props hoisting
  (`src/hoist.rs`) finds its sites and the capture arrows around module-level roots by the
  nodes the output wrote, and decides `declared_before` from how far its walk is through a
  binding's declaration.

## Tests

No unit tests in the crate; held by the `solid_diff` snapshot (every SSR task), the fuzz gate
and `packages/compiler/__tests__/ssr-*.test.js`.
