# solid_props

## Purpose

The props-object builders the DOM and SSR emitters share: property keys, `name: value`
properties, getters, the component ref method and its callable test. They were one copy in each
emitter (`docs/simplification.md` step 27).

## Layer

Leaf. Depends on no internal crate; it builds oxc nodes only.

## Depends on / Used by

- **Depends on:** none (oxc_allocator, oxc_ast, oxc_span, oxc_str).
- **Used by:** `solid_emit_dom`, `solid_emit_ssr`.

## Key types and entry points

All in `src/lib.rs`: `init_property`, `getter`, `getter_with_statements`, `ref_method`,
`apply_ref`, `callable_test`, `target_temp_ids`, `target_temps`, `statement`, `without_ts`,
`is_identifier_key`.

## Invariants

- Builders only: no facts, no plan, no mode decision. A caller decides what to build.
- Every function is `#[inline]`, so the DOM's hot path keeps them inlined across the crate
  boundary without LTO (the benchmark gate holds this, `packages/compiler/benches/compile.rs`).

## Tests

No unit tests; covered by the emitters' output in `solid_diff` (snapshot) and the host's
fixture suites.
