# solid_kernel

## Purpose

The vocabulary every other crate shares: documents, spans, diagnostics, generated names and
helper imports, printing with source maps, and the xxHash32 used by frozen ids. It knows nothing
about Solid.

## Layer

Bottom (kernel). Depends on no internal crate.

## Depends on / Used by

- **Depends on:** none (oxc_allocator, oxc_ast, oxc_ast_visit, oxc_codegen, oxc_sourcemap,
  oxc_span, oxc_str, oxc_syntax, rustc-hash).
- **Used by:** every compiler crate except `solid_style` and `solid_props`: `solid_html`,
  `solid_syntax`, `solid_tsrx`, `solid_tsrx_typecheck`, `solid_semantic`, `solid_plan`,
  `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`, `solid_compile`, and the harnesses
  `solid_diff`, `solid_fuzz`.

## Key types and entry points

- `Document`, `Diagnostic` (`error`/`warning`, `with_suggestion`), `Suggestion` (a message and
  `Edit`s, `apply`), `Edit` (`span`, `replacement`), `Diagnostics`, `Severity`: `src/lib.rs`.
- `print` (one print, one optional source map; a tree deeper than `MAX_INDENTED_DEPTH` prints
  without indentation, so output stays linear in nesting, #143) and `Printed`; `compose_maps`:
  `src/lib.rs`.
- `Names`, `Imports`, `Import` (generated names and helper imports shared by every root a pass
  emits); `HelperRenames`, `helper`, `helper_local` (a helper whose generated local the module
  already spells is imported and called under a fresh one, `Imports::colliding_locals`, issue
  #359; the emitters build every helper reference through `helper`, never a user's name):
  `src/names.rs`.
- `work` (the work counter: `tick`, `add`, `count`, `counted`; a thread-local count of the
  units of work the walks and scans do, for the scaling gate, `crates/solid_scaling`; empty and
  free unless the `count-work` feature is on, which no shipped build turns on): `src/work.rs`.
- `location` (positions and paths as generated metadata spells them; `Lines`, and `LineIndex`,
  the lazily built line index a compile session shares): `src/location.rs`.
- `hash` (xxHash32, bit-exact with the JS port `solid-refresh` and server-function ids use):
  `src/hash.rs`.
- Re-exports `oxc_span::{SourceType, Span}`.

## Invariants

- Knows nothing about Solid, JSX semantics or output modes.
- `hash` never changes: its output is part of frozen contracts (HMR signatures, manifest ids).
- Diagnostics carry a stable `code` (`solid/parse`, `solid/configuration`, ...) and a span;
  line/column is rendered at the boundary, not stored. A suggestion's edits are byte spans of
  the same source, non-overlapping and in source order; applied together they make the code
  compile without the diagnostic.

## Tests

Unit tests in `src/hash.rs`, `src/names.rs`, `src/location.rs`: `cargo test -p solid_kernel`.
Its behavior is otherwise covered through `solid_diff` and the host's vitest suites.
