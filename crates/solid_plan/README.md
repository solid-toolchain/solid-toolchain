# solid_plan

## Purpose

The mode-neutral render plan: what each JSX root *means* (elements, attributes, children, holes,
components, fragments), decided once on the untouched tree after analysis and before any pass
changes anything.

## Layer

Analysis: above `solid_semantic`, below the emitters.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_html`, `solid_syntax`, `solid_semantic` (plus
  htmlize).
- **Used by:** `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`, `solid_compile`;
  `solid_diff` (dev).

## Key types and entry points

- `build(&Module, &Facts, &AnalysisOptions) -> Result<Plans, Unsupported>`: `src/build.rs`;
  `precheck(&Module)` (its errors carry fix suggestions where one is mechanical: a callback
  ref for `solid/ref-optional-target`, `export` removed or the `import` moved for
  `solid/module-declaration-position`): `src/precheck.rs`.
- `Plans`, `Root`, `RootKey`, `RootSite`, `PlanNode`, `Element`, `AttrSlot`, `InlineValue`,
  `Confident`, `Unsupported`, `INTERNAL`, and `AnalysisOptions` re-exported from
  `solid_semantic`: `src/lib.rs`.
- `lay_out` and `LayOut`/`Capture`/`Dropped` (emit order shared by every mode): `src/layout.rs`;
  capture plans `src/capture.rs`; coverage pragmas `src/coverage.rs`; prechecks
  `src/precheck.rs`; `<Show>` lowering `src/show.rs`; `CallbackReads` (a lowered callback's
  reads as the emitters' substitution asks: sorted, and the callback arrows it may skip by
  their node range, `Plans::show_callback_ends`): `src/lib.rs`.
- `Dropped`'s memory: each of its two `Innermost` segment trees holds `2 · next_pow2(max
  recorded id + 1)` `u32`s, so a module pays up to about 32 bytes per node id up to the
  greatest one in a dropped (or kept) range, once per module (one `Dropped` per `Layout`), and
  nothing when no range is recorded. Fine at today's module sizes; coordinate compression or a
  stack of sorted ranges would make it O(ranges) if it ever matters.
<!-- no-unassigned-vars:begin -->
- `assigned_ref(tag, value)`: the variable a `ref={value}` assigns, by the rules the plans
  use (`element_ref_target`: a native or universal element's, through `!` and `as`;
  `component_ref_target`: a component's, through `satisfies` too); `solid/no-unassigned-vars`
  reads it, and `solid_compile/tests/assigned_ref.rs` checks it against the DOM and universal
  output: `src/component.rs`.
<!-- no-unassigned-vars:end -->
- `effective` (render facts): the emitters' per-mode attribute planning (`effective::dom`:
  special case, dedupe, style and class passes, `disposition`, `write_shape`; `effective::ssr`:
  `plan`, `classify`, `write_form`, child-property content, spread omissions;
  `effective::universal`), which `solid_emit_dom` and `solid_emit_ssr` lay elements out from;
  `Effective::of(element, mode, options, placement)`, per attribute its fate (affirmative only
  in the confident core: no client `ref`, spread or custom element anywhere in the module, no
  spread in the root's family, one writer per sink in every spelling, no client property, a
  value known at compile time, not an attribute the browser rewrites on insertion (`nonce`, a
  named `details`' `open`); of the server's markup (SSR, hydratable SSR, a hydrating client),
  no raw server HTML in the module (`innerHTML`, any `<script>`, style text, `<plaintext>`,
  `textContent`/`innerText` of a runtime value, a spread on a native element, `Dynamic` or a
  component given `innerHTML`/`is`), no JSX in an attribute value of the family, no
  case spelling of the server's own `_hk`/`_key`, and not a document shell's attributes;
  tree membership and content writers only on a fresh client, where nothing in the family may
  change the tree: client properties, HTML in foreign content (the server's markup is parsed
  where it is written: no tree is claimed of it, and its only content writer is a text content
  operation of a string or a number known at compile time; a `<selectedcontent>`'s content,
  which the platform fills, is never known); `Unknown` everywhere else; code in
  other modules is outside the facts), writes (target, path, value) and
  whether its value is emitted, the content writer and the children emitted; `RenderFacts` per build of plans
  (`Plans::id`), lazy per mode, with `emitted`/`in_root_tree` (`None` when not known) and the
  `Verdict`s the compile gives. Its contract (which plans and options the answers hold under)
  is the module documentation: `src/effective/`. `solid_diff/tests/render_facts.rs` holds the
  facts to the DOM and SSR output, `solid_equiv/tests/render_facts.rs` to the runtime on the
  review cases.
- `RenderFacts::namespace(plans, node, mode)`: the namespace the HTML parser creates a planned
  element in (`solid_html::namespace`), a DOM template's from its root's wrapper down, the
  server's markup's from a root whose own tag decides it (a breakout tag), `None` where the
  parser makes no element (inside a `textarea`, a nested `form`). `tests/namespaces.rs`; held
  to the runtime's `namespaceURI` by `solid_equiv/tests/jsx_no_script_url.rs`.
<!-- writers:begin -->
- `effective::Writers` (`RenderFacts::writers(plans, node, mode)`), FACTS2 W: per element,
  mode and `Sink` (an attribute by spelling, the class, a class token, the style, a style
  property, an event's listeners, the content, the refs), every attribute that writes it, the
  winner the plan leaves last (`None` when the parser or the runtime orders the writers), and
  `Reasons` bit flags for what else on the element may write it (`SPREAD_BEFORE`,
  `SPREAD_AFTER`, `REF_MAY_WRITE`, `DIRECTIVE`, `REPEATED`, `ALIAS`, `REFUSED`,
  `CUSTOM_ELEMENT`, `UNIVERSAL`, `ADOPTED`, `PLATFORM`, `SERVER_KEY`, `MARKUP`,
  `UNPLANNED`); `SinkWriters::decided`/`sole`. `effective::ComponentProps`
  (`RenderFacts::component_props(plans, node)`): per prop name the entries, the winner, and
  the spreads that may supply it (a `__proto__` prop is an own prop like any other). Narrower than `Fate::Final`: only
  the element's own attributes. Built on the first question of a mode from the planned fates
  the fact keeps (one pass over each element's attributes), a query is a hash lookup. `src/effective/writers.rs`; `tests/writers.rs` (reasons, n/2n/4n);
  `solid_equiv/tests/render_facts.rs` (`writers_agree_with_the_runtime`: 1,651 generated
  elements and components with mixed writers, every decided winner held to Solid 2.0.4 in the
  DOM, SSR and hydration after an update, one witness per reason).
<!-- writers:end -->
- `effective::print` (FACTS2 P): the sink coercion table, `print(sink, mode, value) ->
  Printed::{Text, Absent, OneOf, Unknown(Unprinted)}`: what Solid 2.0.4's `className`,
  `setAttribute`, `style` (client) and `ssrClassName`, `ssrAttribute`, `ssrStyle` (server, as
  this compiler's SSR output calls them) leave in the attribute for a value the constants know
  (`solid_semantic::values`), written at run time; a hydrating client answers only where both
  sides agree. `Unknown` too for a server text the HTML parser changes (a carriage return, a
  NUL: `Unprinted::Parsed`) and for a client class choice that holds an array beside another
  array or `true` (`className` applies an array as a difference against the previous write:
  `Unprinted::Previous`). `tokens(text) -> Tokens { list, clean, quirky }`: HTML's class tokens, whether
  JavaScript's `\s` splits the text the same, and whether a token is one the array and object
  forms treat apart. `style_declarations(text) -> StyleText::{Declarations, Unknown(Undeclared)}`:
  the declarations a `style` string sets the same in the markup (after the emitters'
  normalization), through `cssText` and in the server's runtime markup, and only where the object
  literal of them prints the string's own text in the markup, byte for byte (plain declarations
  only; an empty custom property, a priority, a quote, a comment, a name twice, white space the
  normalization reads apart, a text the object would respell (a trailing `;`, an uppercase
  name: `Respelled`), a text over `MAX_STYLE_TEXT` (4 KiB): `Unknown` with the reason).
  `style_name(key) -> StyleName::{Property, Custom, Unknown(Unnamed)}`: the CSS property a style
  object's key names for both of its readers, `setProperty` and the CSS parser of the markup,
  known for a plain identifier only; `plain_style_value(text)`: whether a value's text stays
  inside its own declaration in the markup. `src/effective/print.rs`; `tests/print.rs`;
  `solid_equiv/tests/printed.rs` (every answer rendered in the DOM, SSR and hydration, and held
  after each update); `solid/style-prop`'s fix check holds the declarations to Solid 2.0.4.

## Invariants

- Plans own their data and refer to the tree by `NodeId` only: no oxc references.
- No output-mode decisions: no template strings, walks, markers or generated names (those are
  the emitters'). Plans read only `AnalysisOptions`, which holds what changes what a root
  means (the few mode-dependent rules as explicit fields: `wrap_conditionals`,
  `memo_wrapper`, `universal`, `dom_elements`), never how a mode prints it; equal
  `AnalysisOptions` give equal plans in every mode (`solid_compile/tests/analysis.rs`).
- Anything outside the supported constructs answers `Unsupported` for the whole module
  (`solid/internal`), never an approximation.
- A new attribute, child kind or built-in is a new plan variant; emitters must handle it.
- No decision reads a node's span: coverage pragmas (`src/coverage.rs`) take a container's
  comments from `solid_syntax`'s build-time association and key components by `NodeId`; only
  the pragmas' own positions remain, as the place codegen prints them.

## Tests

`tests/build.rs`, `tests/effective.rs`, `tests/writers.rs`, `tests/print.rs` and unit tests in
`src/text.rs`: `cargo test -p solid_plan`. Output effects:
the `solid_diff` snapshot.
