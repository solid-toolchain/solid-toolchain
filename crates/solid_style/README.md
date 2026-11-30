# solid_style

## Purpose

TSRX's scoped-CSS engine, shared by any frontend: parse a `<style>` block, scope its selectors,
hash it. A frontend describes the elements the block governs; the crate returns the scoped
stylesheet, its `tsrx-` hash, the class map and the elements to annotate.

## Layer

Leaf. Depends on no internal crate and on no AST.

## Depends on / Used by

- **Depends on:** nothing (no dependencies at all).
- **Used by:** `solid_tsrx` (the lowering and the style projection) and the host
  `packages/compiler`, which re-exports it as `solidjs_compiler::style` in every build.

## Key types and entry points

- `compile_style(StyleInput) -> Result<StyleOutput, StyleError>` and
  `compile_style_with_class_map_selectors`: `src/lib.rs`.
- Input model: `StyleInput`, `StyleLocation`, `StyleKind`, `Element` (caller-owned ids),
  `ElementKind`, `Attribute`, `AttributeValue`, `ElementChild`: `src/lib.rs`.
- Output: `StyleOutput`, `ClassMapEntry`, `StyleError`: `src/lib.rs`.
- Internals: `src/parser.rs`, `src/analysis.rs`, `src/render.rs`, `src/hash.rs`.

## Invariants

- No dependency on TSRX syntax, Oxc or the `tsrx` feature, so non-TSRX frontends (the host's
  `style` export) get the same bytes a `.tsrx` file with that stylesheet at that location gets.
- Element ids are the caller's; the crate never invents node identities.

## Tests

`src/tests.rs` (`#[cfg(test)]`): `cargo test -p solid_style`. End to end:
`packages/compiler/tests/style_engine.rs` and `__tests__/tsrx-style-parity.test.js`.
