# `self-closing-comp`

Added 2026-12-02 (`crates/solid_check/src/rules/self_closing_comp.rs`), a style rule. An element
with no children is written self-closing (with the plugin's options: `component`, `html`, also
the reverse). "No children" is the compiler's: every child is ASCII whitespace that
`trim_jsx_text` (Babel's `trimWhitespace`) drops. The fix therefore compiles byte for byte the
same (but for where the printer keeps a comment written in a tag, which moves with the fix),
beside a spread or a content property (`children`, `innerHTML`, `textContent`,
`innerText`) too: whitespace children are none there in every mode.

| Input | eslint-plugin-solid | solid-check |
| --- | ---: | ---: |
| codeimage `bba0b86` | 0 | 0 |
| smail `bcd543d` | 0 | 0 |
| corpus (5,384 files) | 56 | 56 |

The same 56 locations: solid-start 23, solid-primitives 21, solid-devtools 6, tanstack-solid 6.
All are empty `<div class="…"></div>`-like elements and components. Every fix applied: the 29
files compile to the same output in DOM, DOM hydratable, SSR, SSR hydratable and universal mode,
and re-check clean. So do the repository's 133 (`checks.golden`) and the probes' 13.

A local fuzzer covered 18 tags × 14 children forms × 13 attribute forms (3,108 elements), in
`.tsx`/`.jsx`/`.tsrx` with the defaults and in `.tsx`/`.jsx` under each of the 6 option
combinations (through the Rust API).
- Tags: native, void, form, custom, SVG, namespaced and `this` tags, components, members,
  `Dynamic`, `For`.
- Children: none, empty, one-line space, whitespace across lines, tabs, `\r\n`, a non-breaking
  space on its own line, `&nbsp;`, `{' '}`, a comment, text, a child.
- Attributes: a spread, the child properties, `prop:innerHTML`, `value`, a comment and more.

Every one of the 9,028 applied fixes compiles to the same output in those five modes and
re-checks clean. Against the plugin, under the same options, solid-check reports a subset. The
plugin also reported a native element with whitespace across lines and a spread or a child
property (216 at the defaults), where its fix then changed the output (`<div {...p}>⏎</div>`
passed the spread `true` for "has children"; `<div children={x}>⏎</div>` rendered nothing).
Since the compiler reads such children as none in every mode (main `03ff0f06`, `7bf48404`),
those fixes compile byte for byte the same, and solid-check reports them as the plugin does
(`solid_compile`'s `self_closing_fixes` pins six modes).

The first version also counted a non-breaking space alone on a line as no child, since the trim
drops it. SSR still reads it as an `<option>`'s value (`ssrOption("\xA0")`), so the fix moved
SSR output: ASCII whitespace only now, as the plugin.

Cost: CPU over 61 interleaved runs (`--no-cache --no-types`), the same binary with the rule on and
off: codeimage −0.1 ms and +0.8 ms, the corpus −10.4 ms and −3.7 ms (two series; paired medians, inside the noise). It runs on the
shared walk (the whole-element hook). The compiler's trim runs only for a child that is all
whitespace.
