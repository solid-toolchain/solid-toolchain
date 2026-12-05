# solid_html

## Purpose

HTML knowledge the plan and the string-writing output modes (DOM templates, SSR strings) share:
void, SVG and MathML elements and their template wrapper, stateful DOM properties, text and
attribute escaping, and `validate`, which detects markup a browser would restructure.

## Layer

Leaf (above the kernel). Reads no syntax tree.

## Depends on / Used by

- **Depends on:** `solid_kernel` (plus html5ever, markup5ever_rcdom).
- **Used by:** `solid_plan`, `solid_emit_dom`, `solid_emit_ssr`, `solid_check`.

## Key types and entry points

- `is_void_element`, `is_svg_element`, `is_mathml_element`, `xml_wrapper`, `is_child_property`,
  `escape_text_value`, `escape_attribute`, `normalize_attribute_value`: `src/lib.rs`.
- Stateful properties, Babel's special case for them and the attribute dedupe after it (generic
  over each mode's attribute type, `NamedAttribute`): `src/properties.rs`.
- `namespace` (`src/namespace.rs`): the namespace the HTML parser gives an element from its tag
  and its parent's (foreign content, breakout tags, integration points, where no element is
  made); `url` (`src/url.rs`): the WHATWG URL parser's scheme of a string or a known start
  (`is_javascript_url`, `scheme_prefix`), what markup makes of a value (`markup_value`), the URL
  sinks by element and namespace (`url_attribute`, `url_property`), the spellings Solid's JSX
  types declare (`typed_url_attribute`, checked with `tsc` 6.0.3 and 7.1), where following a
  URL runs it (`runs_url`). `tests/url.rs`.
- `content::same_tree` (`src/content.rs`, C8): whether two contents parse to the same DOM tree
  as the content of one element (html5ever's fragment parser in that context, the trees
  compared node by node); `Unknown` where the context or the runtimes are not pinned down (a
  select's family, `form`, `noscript`, foster parenting, HTML in foreign content, `<?`,
  `<![CDATA[`, a NUL, a `<p` with a `<table` (quirks mode), a node inserted past depth 256,
  past a parse budget linear in the text). Held to jsdom, Chromium (each in a page's, the template's, a quirks and a
  limited-quirks document) and Solid 2.0.4 by `solid_equiv/tests/content_oracle.rs`.
- `validate`: port of the Babel plugin's `isInvalidMarkup` (re-parses the template with
  html5ever and compares), with its compile error: `src/validate.rs`.

## Invariants

- Nothing here reads the tree: every function takes the names and values it decides on.
- Shared by DOM and SSR so neither emitter depends on its sibling; HTML facts live here, not in
  an emitter.

## Tests

Unit tests in `src/validate.rs` and `tests/url.rs`: `cargo test -p solid_html`. Escaping and wrappers are covered
by `solid_diff` (snapshot) and the host's fixture suites (`packages/compiler/__tests__`).
