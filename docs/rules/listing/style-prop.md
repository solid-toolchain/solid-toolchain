<!-- solid/style-prop: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/style-prop` | in a native element's `style`, decided from facts (`docs/rules/style-prop.md`): the render facts' writers (the DOM or the server writes it, the plan's winner of the style sink, none of `SPREAD_AFTER`/`REPEATED`/`ALIAS`/`REFUSED`/`UNIVERSAL`/`UNPLANNED`), the host's output mode (`RenderConfig::dom_tag`), the style object fact (`CheckCx::style_object`) and the constants' attribute values; a camelCase key whose lowercase spelling no CSS property is (`fontSize`, `unknownStyleProp`; not `COLOR`, not a name the data does not know, not a key that is no plain identifier: `" coLor "` is `color` in the markup), only where TypeScript does not report TS2353/TS2561 on it (`report_where_accepted`); a string written in place (a literal or a template), unless the plugin's `allowString: true` (`StyleProp::with_options`; absent is `false`; `solid_project`'s `Config::checks` picks the configured instance; the camelCase report reads no option, and the plugin's `styleProps` is not supported: a native element's `style` is always checked) | `"font-size"` for a key, where the rename is proven to add that declaration and change no other (every key named, no spread or `__proto__`, the key defined once, every other key a custom property or a camelCase key that is no property, with a plain literal value; not computed; in a file TypeScript may check not into a declared property); a string's object form from its declarations (`print::style_declarations`: plain ones only, and only where the object prints the string's own text in the markup; every name a known or custom property; in a file TypeScript may check, one over a property whose type takes only keywords is `Suggestion::verified`: offered only where the edited file type-checks, #69 item 2), not beside a spread (`SPREAD_BEFORE`), nor where the server's markup may not be as written (`MARKUP`), nor over a comment |

## compiler-readme

| `solid/style-prop` | in a native element's `style` (the output mode known to lay it out): a camelCase key, which names no CSS property (`fontSize`; Solid writes names as written), unless TypeScript rejects it; a string (the object form; not with the plugin's `allowString: true`); fixes: `"font-size"`, `{{"color":"red"}}` for a string of plain declarations |

## architecture

- `solid/style-prop` (style): a native element's `style` as the render facts' writers say it is
  written (the plan's winner of the style sink, no later spread, no unordered spelling, the
  host's output mode known): a camelCase key, which no CSS property spells (Solid 2.0.4 writes
  names as written; `setProperty` and the CSS parser drop it), named by the style object fact
  (`CheckCx::style_object`: the constants' keys, `values::keys`, and for each the property both
  readers of the key see, `print::style_name`), reported only where TypeScript does not
  (TS2353/TS2561, asked), renamed only where that adds one declaration and changes no other
  (the key defined once, beside keys that write nothing); a string written in place (the
  plugin's default), whose fix, the object of its declarations, comes from the printed-text
  fact (`print::style_declarations`: what every mode sets for the text, plain declarations
  only, and only where the object prints the string's own text). Fixes declared to the fix check (`Renames::Styles`) and held
  to Solid 2.0.4 there. On the shared walk (`Check::jsx_whole_element`).

## lint-design-status

✅ shipped, narrowed (render facts' writers, the constants' keys, the style sink's printed declarations; a camelCase key whose lowercase spelling no CSS property is, unless TypeScript rejects it (TS2353/TS2561, asked); a string written in place; fixes held to Solid 2.0.4 by the fix check)

## lint-design-plan

numbers on lengths (quirks mode), names the data does not know, `style={S}`: see [`docs/rules/style-prop.md`](rules/style-prop.md)

## lint-comparison

- [`style-prop`](../rules/style-prop.md): rebuilt on the writers, keys and printed-text facts; fixes held to Solid 2.0.4
