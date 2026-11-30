# solid_html

## Purpose

HTML knowledge the plan and the string-writing output modes (DOM templates, SSR strings) share:
void, SVG and MathML elements and their template wrapper, stateful DOM properties, text and
attribute escaping, and `validate`, which detects markup a browser would restructure.

## Layer

Leaf (above the kernel). Reads no syntax tree.

## Depends on / Used by

- **Depends on:** `solid_kernel` (plus html5ever, markup5ever_rcdom).
- **Used by:** `solid_plan`, `solid_emit_dom`, `solid_emit_ssr`.

## Key types and entry points

- `is_void_element`, `is_svg_element`, `is_mathml_element`, `xml_wrapper`, `is_child_property`,
  `escape_text_value`, `escape_attribute`, `normalize_attribute_value`: `src/lib.rs`.
- Stateful properties, Babel's special case for them and the attribute dedupe after it (generic
  over each mode's attribute type, `NamedAttribute`): `src/properties.rs`.
- `validate`: port of the Babel plugin's `isInvalidMarkup` (re-parses the template with
  html5ever and compares), with its compile error: `src/validate.rs`.

## Invariants

- Nothing here reads the tree: every function takes the names and values it decides on.
- Shared by DOM and SSR so neither emitter depends on its sibling; HTML facts live here, not in
  an emitter.

## Tests

Unit tests in `src/validate.rs`: `cargo test -p solid_html`. Escaping and wrappers are covered
by `solid_diff` (snapshot) and the host's fixture suites (`packages/compiler/__tests__`).
