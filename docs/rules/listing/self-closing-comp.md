<!-- solid/self-closing-comp: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/self-closing-comp` | an element with no children (every child ASCII whitespace the compiler's `trim_jsx_text` reduces to nothing: whitespace across lines) written with a closing tag; with the plugin's options (`SelfClosingComp::with_options`: `component` `"all"`/`"none"`, `html` `"all"`/`"void"`/`"none"`; `RULES` runs the defaults, `solid_project`'s `Config::checks` the configured instance), also a self-closing element that should not be. Beside a spread or a content property (`children`, `innerHTML`, `textContent`, `innerText`) too: whitespace children are none there in every mode (`has_jsx_children`) | ` />`; `></tag>` |

## compiler-readme

| `solid/self-closing-comp` | an element with no children (whitespace the compiler drops) written with a closing tag; fix: ` />` (the same compiled output) |

## architecture

- `solid/self-closing-comp` (style): an element with no children written with a closing tag,
  "no children" being the compiler's (`solid_plan::text::trim_jsx_text` drops every child), so
  the fix (` />`) compiles byte for byte the same (but for where the printer keeps a comment
  written in a tag); the plugin's options as configured static
  instances (`SelfClosingComp::with_options`, picked by `solid_project`'s `Config::checks` from
  the rule's options), which also report the other way (`></tag>`).
  Beside a spread or a content property too: whitespace children are none there in every mode
  (`solid_plan`'s `has_jsx_children`, which the DOM, SSR and universal emitters read alike).
  ASCII whitespace only (SSR
  reads a non-breaking space as an `<option>`'s value). On the shared walk
  (`Check::jsx_whole_element`).

## lint-design-status

✅ shipped ("no children" is the compiler's; fix ` />`, the same output; the plugin's `component`/`html` options, read from `solid-check.json` and the LSP settings)

## lint-design-plan

—

## lint-comparison

- [`self-closing-comp`](../rules/self-closing-comp.md)
