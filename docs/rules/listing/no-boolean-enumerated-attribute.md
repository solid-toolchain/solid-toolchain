<!-- solid/no-boolean-enumerated-attribute: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-boolean-enumerated-attribute` | `false` on `autocorrect` on an element that is not an autocapitalize-and-autocorrect inheriting one (removed: On), an HTML element by the parser's breakout list (`solid_plan::breaks_out`); `aria-hidden`/`aria-checked`/`aria-expanded`/`aria-pressed`/`aria-selected` where the element's role supports the state (one constant `role` token, a `<button>`'s implicit role; `aria-hidden` everywhere): `true` (`""`, no value), `false` on `aria-expanded`/`aria-pressed`/`aria-selected` (`undefined`); a boolean of unknown value by its operator (`!`, comparisons, `in`, `instanceof`, `&&`/`\|\|` of such) on these; `spellcheck={false}` on a text field (`textarea`, `input` with no type or `text`/`search`/`url`, not always read-only or disabled) or an editing host (one bare, `""`, `"true"` or `"plaintext-only"` `contenteditable` kept in every mode) with no JSX ancestor writing `spellcheck` or spreading keys it cannot close (`CheckCx::spreads_closed`), where the host's browser checks spelling (`RenderConfig::spell_checker` not known `false`: a VS Code extension's manifest); `spellcheck` and the ARIA states only where every element around it up to the page is known (`CheckCx::mounted_marks`: owned, unexported components used as JSX tags up to the module's `render`/`hydrate` into a mount point a page under the root holds, no element on the way, page or module writing `spellcheck`/`aria-hidden`/`hidden`/`inert`, `ProgramScan::marks`); only where the element is built (`Render::built_where_placed`, or `Render::placed_unless_refs` where no code may replace or move a subtree, `CheckCx::outside_writers`, and every spread on it and them is closed); a report base did not make only where the program scan proves no code outside writes the attribute (`CheckCx::outside_writers`, fail-closed), base's own reports withdrawn only by a proven writer and, in every web mode, emitted with this attribute the sink's winner and no reason (`Writers::of`, a hydrating client's `ADOPTED` aside), printing `""`/absent (`print`), in a build that may run it (`reach`, `Run::possible`), and where the host may hydrate (`hydratable`/`server_render` not known `false`) only where the element's JSX runs whenever its function does in the client's and the server's build (`Run::Runs`) and no module branches on the build (`ProgramScan::builds_agree`); nothing with no root read unless the host compiles (`Host::compiles`); `spellcheck` and the ARIA states nothing with no root; where the host attests the client's build alone, also where that build's runtime data decides (`Why::Data`, `Entangled`, `Component`); every value on `report_where_accepted` (TS2322 and the value diagnostics in the attribute); never `draggable` (its drag is the rendered page's). [`docs/rules/no-boolean-enumerated-attribute.md`](../../docs/rules/no-boolean-enumerated-attribute.md) | none (the keyword is not what Solid prints) |

## check-readme-facts

- `no-boolean-enumerated-attribute`: the constants' attribute values, the mode facts (`reach`), the render facts' tree membership, emission, namespace and the attribute's (and `role`'s) writers per mode (planned on first use, for a candidate only), the printed text (`print`), the host's `hydratable`, `server_render`, `spell_checker` and `program` (the root scan: `ProgramScan`, its pages' ids and marks), the module's mount chain (`mounts`), the closed spreads' keys, the refs' bodies; types (`Ask::Rejected`, the gate) for each report.

## compiler-readme

| `solid/no-boolean-enumerated-attribute` | `false` on `autocorrect` where no form owner decides it (removed, it is On); `true` (and `false` where `undefined` differs) on `aria-hidden`, `aria-checked`, `aria-expanded`, `aria-pressed`, `aria-selected` where the role supports the state; an expression that always yields a boolean on these; `spellcheck={false}` on a text field (`text`, `search`, `url`) or an editing host no JSX ancestor writes it on (not in a VS Code extension: `render.spellChecker`, or `projectRoot`'s manifests); `spellcheck` and the ARIA states only where the module mounts the element into a page under `projectRoot` and nothing around it may write `spellcheck`, `aria-hidden`, `hidden` or `inert`; only where the element and its attribute are what every web mode builds, the server prints this same element where the project may hydrate, and TypeScript reports nothing in the attribute; never `draggable` (whether a press drags is the rendered page's); not `contenteditable`, `translate`, `writingsuggestions` or the other `aria-*`, whose `""` is their true state or whose default depends on ancestors; no fix |

## architecture

- `solid/no-boolean-enumerated-attribute`: a boolean on `autocorrect` (no form owner),
  `spellcheck` (a text field or an editing host) or an ARIA state the role supports (the
  constants' attribute value, `CheckCx::attribute_value`, or an operator that always yields
  one), where the state it prints (`effective::print`: `""` or no attribute, no keyword) is not
  the one it names; the element built (`Render::in_root_tree`), the attribute the sole writer
  in every web mode (`Render::emitted`, `Writers::of`), rendered by a build (`CheckCx::reach`);
  `spellcheck` and the ARIA states only where the module's own render chain into a page's
  mount point proves every ancestor (`CheckCx::mounted_marks`, `ProgramScan::marks`); where
  the project may hydrate, only where the element's JSX runs whenever its function does in both
  builds (`Run::Runs`); and TypeScript accepts the value (`report_where_accepted`). Never
  `draggable`. No fix (`docs/rules/no-boolean-enumerated-attribute.md`).

## lint-design-status

✅ shipped, narrowed to the ARIA states where the role supports them and `spellcheck={false}` on a text field or an editing host (each where the module mounts the element into a known page), `autocorrect={false}` with no form owner; `draggable` never (its drag is the rendered page's) (the render facts' writers and tree membership, the printed text, the mode facts; under hydration only where the server prints the same element; nothing TypeScript rejects)

## lint-design-plan

the other enumerated attributes (`spellcheck`, `contenteditable`, `translate`, `autocorrect`, `writingsuggestions`, `aria-*`), whose state without a keyword depends on ancestors, input types or roles: see [`docs/rules/no-boolean-enumerated-attribute.md`](rules/no-boolean-enumerated-attribute.md)

## lint-comparison

- [`no-boolean-enumerated-attribute`](../rules/no-boolean-enumerated-attribute.md)
