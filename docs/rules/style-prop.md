# `style-prop`

A style rule (`crates/solid_check/src/rules/style_prop/`), eslint-plugin-solid's id, `warn` in
every preset. Rebuilt on the facts of #50 and #68: it decides from the render facts' writers, the
style object fact (the constants' keys, and what each writes), the constants' attribute values,
the style sink's printed declarations, the comments and TypeScript's answers, and reads no syntax
a fact answers.

Solid 2.0.4 writes a style object property by property with the name as written
(`style.setProperty(name, value)` on the client, `name:value` in the template and the server's
markup), so a camelCase key does nothing: `setProperty` lowercases it (`fontsize`), and the CSS
parser drops it from the markup. The rule reports those keys, renamed to the kebab-case spelling
where that is a property and the rename is proven to add that one declaration and change no
other, and style strings (the plugin's default, `allowString: false`), written as the object of
their declarations where the object prints the very text the string prints.

Options: the plugin's `allowString` (absent or `false`: strings reported; `true`: a string written
in place, attribute or string or template in braces, is not reported; anything but a boolean is
an error in `solid-check.json`, and the default runs). The camelCase key report reads no option.
The plugin's `styleProps` is not supported (solid-check warns that it is ignored): a native
element's `style` is always checked, since a camelCase key there writes no declaration in Solid
2.0.4 (the runtime twin in `solid_equiv/tests/style_prop.rs`), so `styleProps: ["css"]` would only
hide that bug.

```jsx
<div style={{ fontSize: "10px" }} />         // Use font-size instead of fontSize.   fix: "font-size"
<div style={{ WebkitTransform: "none" }} />  // Use -webkit-transform instead of WebkitTransform.   fix
<div style={{ unknownStyleProp: "1px" }} />  // unknownStyleProp is not a valid CSS property.
<div style="font-size: 10px; color: red" />  // Use an object for the style prop instead of a string.
                                             //   fix: style={{"font-size":"10px","color":"red"}}

<div style={{ color: "red", fontSize: "10px" }} />  // reported, no fix: `color` writes a property
<div style={{ gap: "10px", gridGap: "20px" }} />    // reported, no fix: `grid-gap` is `gap`
<div style="color:red;" />                          // reported, no fix: the server keeps the `;`
<div style={{ " coLor ": "red" }} />                // not reported: `color` in the markup
```

## Which fact answers what

| Question | Fact |
| --- | --- |
| Does the DOM or the server write this `style`, and does it remain? | The render facts' writers (`Render::writers`, `Writers::of(Sink::Style)`): the plan's winner of the style sink is the attribute, in the server's and the DOM's layout (the DOM's alone where the server drops the element: JSX in a handler), with none of `SPREAD_AFTER` (a later spread may replace it), `REPEATED`/`ALIAS` (a spelling the plan does not order), `REFUSED`, `UNIVERSAL`, `UNPLANNED` in either mode. The host's output mode (`RenderConfig::dom_tag`): silent where it is unknown. |
| What does the object write? | `CheckCx::style_object` (new, `cx/styles.rs`, kept by the object's node): the object's definitions (`solid_semantic::values::keys`, new: each property's name as JavaScript names it, `1e3` is `1000`; a computed key's from the constants, asked only for a computed key; its kind; whether a spread or `__proto__: value` may add keys the list does not hold), and for each definition the CSS property its key names for both readers, `setProperty` and the CSS parser of the markup (`print::style_name`, new: known for a plain identifier only; `" coLor "` and `"\\63oLor"` are `color` to the parser and nothing to `setProperty`, so `Unknown(Spelling)`), whether it is the key's only definition, and whether its value is a plain literal (`print::plain_style_value`: its text cannot leave its declaration in the markup). |
| What text does a string pass? | `Values::of_attribute` (new): a JSX string's text with its character references decoded by the transform's own decoder (moved to `solid_semantic::entities`), an expression's value from the constants. |
| What declarations does that text set, the same in every mode, and does the object print the same text? | `print::style_declarations` (new, the style sink's row of the printed-text fact): the declarations the markup (normalized by `solid_html::normalize_attribute_value`), `cssText` and the server's runtime markup all set, given only where the object literal of them prints the string's own text in the markup, byte for byte (`name:value` joined by `;`); else `Unknown` with the reason (a comment, a quote or escape, `!important`, a `;` in parentheses, a name twice, an empty custom property, white space the normalization reads apart, a text the object would respell: a trailing or doubled `;`, an empty declaration, an uppercase name, white space before a name, a `:` or a `;`; longer than 4 KiB). |
| Can the fix replace the value? | The comments fact (`CheckCx::comment_meaning`): no comment starts inside it. No spread on the element (`SPREAD_BEFORE`/`SPREAD_AFTER`: each spread update writes a string as `cssText`, which wipes what a `ref` or a library set), and the element's family parsed as written: not `MARKUP_ATTRIBUTE` (JSX in an attribute value of the family is written raw inside the quotes while static, `[object Object]` once the object makes it dynamic) nor `MARKUP_FOREIGN` (an HTML element in foreign content). Raw server HTML elsewhere in the module (`MARKUP_RAW`: an `innerHTML`, a `<script>`, a `<Dynamic>`) does not refuse it (C8, #69 item 4): both forms print the same bytes, so the markup around them parses alike. |
| Does TypeScript report the key itself? | `Ask::Rejected` in the gate form (`report_where_accepted`): reported only where TypeScript does not report TS2353 or TS2561 starting at the property (a computed key's `[`). A file it does not check reports at once; elsewhere, nothing without an answer. Held to `typescript@7.0.2` by `tools/types/solid_types_tsrs/tests/style_prop.rs` (10 rows, `.tsx` and `.jsx`). |
| Is it a CSS property? | Data, not a fact: one sorted table (1,411 names, `TYPED`/`KEYWORDS_ONLY`) generated by `scripts/style-properties.mjs` from known-css-properties 0.37.0, mdn-data 2.38.1 and csstype 3.2.4, the keyword-only flags decided by TypeScript 6.0.3. |

## Fixes and the fix check

- **Rename** (`fontSize` → `"font-size"`, a shorthand `{ fontSize }` → `"font-size": fontSize`).
  The fix adds the declaration `font-size` and must change no other. It is offered only where
  the style object fact proves that:
  - every definition is known: no spread, no `__proto__`, every key named;
  - the key has one definition (`{ fontSize: "10px", get fontSize() { return undefined } }`
    keeps the getter's value: renaming the first definition would revive `10px`);
  - every other definition is inert: a custom property, or another camelCase key that is no
    property (it writes nothing, like the renamed one), with a plain literal value.

  Any other key may already write the destination: through CSS syntax (`"font-size "`,
  `"font\\2d size"`), an alias (`gap` beside `gridGap`, `word-wrap` beside `overflowWrap`,
  `transform` beside `WebkitTransform`), a shorthand (`font` beside `lineHeight`), or its value's
  text (`"1px;font-size:30px"` in the markup, a dynamic value on the server). Which properties
  alias or contain one another is the engine's table, which no data here holds, so beside a key
  that writes a property (`color` too) there is no fix. Also not for a computed key; and in a
  file TypeScript may check, not into a property csstype declares (the value leaves the index
  signature's type).
- **String → object**: the declarations of `style_declarations`, every name a known or custom
  property, at least one; not beside a spread, not under `MARKUP_ATTRIBUTE` or
  `MARKUP_FOREIGN` (raw server HTML elsewhere, `MARKUP_RAW`, is no refusal), not over a comment, not a
  template with a substitution. In a file TypeScript may check, a name csstype types with only
  keywords (`position`, `fill-rule`, `mask-type`) may reject the value, which only TypeScript
  tells: the fix is then `Suggestion::verified` (research 2.3, T1; #69 item 2), offered only
  where the type layer types the edited file and finds no diagnostic the original lacks
  (`Ask::Verify`): `position: fixed` is fixed, `position: fixd` (TS2322) is not, and with
  no type layer (`--no-types`) or no answer neither is. At most 8 such fixes are typed per file
  (`solid_types::MAX_VERIFIED`); past them the fixes are withheld, in the editor too (no code
  action asks for them; an edit types the file's first 8 again, which an edit removing some
  of them brings others into). The human CLI output prints no fixes and
  types none. The type decides only that the fix
  type-checks; what it renders is the printed text's proof. The object prints the string's own text: the DOM's compiled code is the same,
  byte for byte, and the server's markup too (`style="color:red;"`, whose `;` the server keeps
  and an object does not print, is reported without a fix: under `[style="color:red;"]
  { display: none }` the fix would show the element after SSR and hydration).

Both are declared to the fix check (`solid_fuzz::fixes::DECLARED`, `Renames::Styles`):

- a **string's object form** declares no rename and no reading: the two sides are compared as
  written, `style` included, in the DOM (mount, update, events), SSR (the tree and the bytes) and
  hydration;
- a **rename** declares that one rename on the element its edit touches. There, the original's
  declaration block is read whole from the element's own CSSOM (names, values, priorities, in
  order) and must hold nothing the destination writes (the destination itself, or what the run's
  CSS engine expands or aliases it to: a preset destination fails as `!already writes`); the
  fixed side's block without what the destination writes must be that same block; the server's
  bytes must be equal once the original's one declaration is renamed; and every CSSOM write the
  run makes (`setProperty`, `removeProperty`) must be the same, the key under its new name.

`a_style_fix_changes_nothing_else` holds the controls, each a fix the rule does not offer applied
by hand and seen: a changed value, a dropped declaration, another attribute, the old fix of an
empty custom property (pr25 H1), of a trailing `;` (in the bytes, and in a `matches()` after
hydration), of a doubled `;`, of an uppercase name, a changed or dropped `!important`, the old
fix beside an earlier spread (rev-facts-pr25 B1); for a rename, another property, another value
(static and dynamic), another key's value, a dropped priority, a destination already written
through white space, through a value's text and through a shorthand, and a revived first
definition.

jsdom's CSS engine knows no alias (`grid-gap`, `word-wrap`), no escape and few shorthands
(`margin` is not `margin-top` there), so those controls are read in a real engine:
`the_fixes_hold_in_a_browser` (`crates/solid_equiv/tests/style_prop.rs`,
`SOLID_EQUIV_BROWSER=<a Chromium>`) parses the server's markup of 16 pairs in headless Chromium:
the rule's fixes keep their contract (a string: the same text, block and computed `display`
under `[style$=";"] { display: none }`; a rename: the block gains only what the destination
writes), and each refused fix breaks it (the trailing `;`, white space, an escape, `grid-gap`,
`word-wrap`, `-webkit-transform`, `font`, `margin`, a value's text, a getter).

`solid-fuzz --fixes --rule solid/style-prop`: the rule's tests, the in-repo inputs and 10,000
fuzzed modules, 293 offers, 171 rendered, 0 failing; the corpus, 14 offers, 0 failing.

## Runtime agreement

`crates/solid_equiv/tests/style_prop.rs` renders 45 probes, every reported shape, every refusal
above and every item of the "not reported" list, and each fix of a fixed one, under Solid 2.0.4
(DOM, SSR, hydration), and holds the rule's verdict on the same source (fixed, reported, silent)
to what the runs leave: the CSSOM's value of each property in the DOM and after hydration, the
server's `style` text. Each string's fix is also run as a pair against its source with no
reading of `style`: nothing differs, cross-hydration included. 155 observations. Not probed: a
universal renderer (no runtime in the harness), the host's knowledge of the output mode,
TypeScript (above).

## Results

`solid-check --no-types --no-cache` with `"render": { "generate": "dom" }` (without a `render`
section the output mode is unknown and the rule is silent):

| Input | solid-check |
| --- | ---: |
| corpus (8 repositories, 5,384 files) | 28 (12 fixed) |
| in-repo inputs (`checks.golden`) | 30 |

All are style strings on native elements. The corpus's 16 unfixed: 1 ends with a `;` the object
would not print (kobalte's `style="height: 2rem;"`), 14 name a keyword-only
property in a `.tsx` (`position` 4, `fill-rule` 2, `mask-type` 8: csstype takes no plain string
there), 1 is a template with a substitution. The one under `MARKUP` before C8 (solid-devtools'
`icons.tsx`, whose module renders `<Dynamic>`: `MARKUP_RAW` alone) is fixed now, and holds
under the fix check. With the type layer (the typed binary, same configuration), 4 of the 14 are verified
and fixed (`position` 2 in solid-primitives' `scroll/dev`, `fill-rule` 2 in solid-start's
`bun-logo.tsx`; 4 overlays, 0 breaks); the other 10 have a second refusal (`mask-type` 8 under an
`<svg {...props}>` whose spread may replace its children, `position` 2 in strings ending with a
`;`). No camelCase key is reported on
the corpus without a type layer: every key there is in a file TypeScript may check, where it
reports them itself.

## Not reported (false negatives by design)

- Numbers on lengths (`width: 10`): Solid writes `width:10`, which a quirks-mode document takes.
- Names the data does not know, without a camelCase hump (`colour`, `column-rule-inset`).
- A key that is no plain identifier (`"fontSize "`, `" coLor "`, `"\\63oLor"`): the CSS parser,
  which reads the markup, and `setProperty` read such a key apart.
- A string through a name or a condition (`style={S}`), a getter, a method or a setter.
- A component's `style`, a `style` a later spread may replace, a universal renderer's elements,
  an unknown output mode.
- What TypeScript reports, or may (no type layer in a file it may check).
- A fix over 4 KiB of text, in an opaque module (a file with no `import` or `export`: the
  constants know no text), or under `MARKUP_ATTRIBUTE` or `MARKUP_FOREIGN`.

## Cost

The trigger is a `style` written as a string, or as an object with a key the rule reports (the
style object fact: one pass over the object, one hash lookup per key, kept by node); only then
are the render facts asked (planned on first use). The scaling gate's catalog holds the rule's
shapes (`siblings/style-keys`, `style-repeated-keys`, `style-inert-keys`, `style-computed-keys`,
`style-declarations`, `style-spreads`, `style-elements`; `size/long-style`), all linear, its
`check` workload with the DOM's output mode so the rule runs past its premise.

The corpus gate, recorded in the arm64 Linux container (Valgrind 3.28.0):

| Meter | Before (`check` without an output mode) | Now (`check` for the DOM) |
| --- | ---: | ---: |
| counters, all workloads | 152,603,570 | 154,238,816 (+1.07%) |
| counters, `check` | 17,418,079 | 19,060,147 (+9.4%) |
| instructions, all workloads | 421,026,098 | 441,026,061 (+4.75%) |
| instructions, `check` | 46,493,311 | 67,882,133 (+46%) |

One file is 94% of the `check` workload's instructions: `solid-devtools/packages/frontend/
src/ui/icons.tsx` (855 lines of SVG, one `<div style="display:none">`), 3,978,033 to
24,052,710. Its one candidate asks the render facts, which plan the whole module for the server
and for the DOM and build every element's writers (about 36,000 allocations, which the counters
do not see): about 1.1 ms where the rest of the check takes 0.09 ms. The cost is the render
facts' (`solid_plan::effective`, shared with every rule that reads them), linear in the module,
and paid once per module that holds a candidate; the rule itself adds one pass over the
attribute. Without that file the workload's instructions rise by 2.8%. Making the render facts
answer one element without planning the module is tracked on #69.
