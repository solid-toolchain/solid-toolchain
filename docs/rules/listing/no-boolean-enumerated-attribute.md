<!-- solid/no-boolean-enumerated-attribute: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-boolean-enumerated-attribute` | a boolean on `draggable` that Solid 2.0.4 prints as no keyword (`""`, or nothing), where the element's default is the other state: `true` (bare, or `Value::Known(Bool(true))`) on an HTML element (a breakout tag, `solid_plan::breaks_out`) whose `auto` state is not draggable (not `img`, `embed`), `false` on an `<img>`; `false` on `autocorrect` on an element that is not an autocapitalize-and-autocorrect inheriting one (removed: On); `aria-hidden`/`aria-checked`/`aria-expanded`/`aria-pressed`/`aria-selected` where the element's role supports the state (one constant `role` token, a `<button>`'s implicit role; `aria-hidden` everywhere): `true` (`""`, no value), `false` on `aria-expanded`/`aria-pressed`/`aria-selected` (`undefined`); a boolean of unknown value by its operator (`!`, comparisons, `in`, `instanceof`, `&&`/`||` of such) on these and `draggable`; `spellcheck={false}` on a text field (`textarea`, `input` with no type or `text`/`search`/`url`, not always read-only or disabled: a `readonly`/`disabled` whose value may be absent is edited then) or an editing host (one bare, `""`, `"true"` or `"plaintext-only"` `contenteditable` kept in every mode) with no JSX ancestor writing `spellcheck` or spreading keys it cannot close (`CheckCx::spreads_closed`: static keys the module spells, each a plain attribute no check reads), where the host's browser checks spelling (`RenderConfig::spell_checker` not known `false`: a VS Code extension's manifest); only where the element is built (`Render::built_where_placed`, DOM: a component's JSX child or prop from its own template's root; or `Render::placed_unless_refs` where every ancestor `ref` only keeps its element, `CheckCx::refs_around_write_nothing`, and every spread on it and them is closed, its values primitives) and, in every web mode, emitted with this attribute the `draggable` sink's winner and no reason (`Writers::of`, a hydrating client's `ADOPTED` aside; a closed spread's `SPREAD_BEFORE`/`SPREAD_AFTER` aside), `draggable` only where a press starts a drag (`drag_happens`: the root's style picture known, `ProgramScan::styles_known`: plain paint-only CSS, no style tool, no style or interaction construct in any module or page, only quiet packages; the module's other `draggable`s settled; no `width`/`height`; static text for `true`; an `<img>` `src` that loads), printing `""`/absent (`print`), in a build that may run it (`reach`, `Run::possible`), and where the host may hydrate (`hydratable`/`server_render` not known `false`) only where the element's JSX runs whenever its function does in the client's and the server's build (`Run::Runs`) and no module branches on the build (`ProgramScan::builds_agree`: the server prints this element, which the client adopts); nothing with no root read unless the host compiles (`Host::compiles`); `spellcheck` nothing with no root and no configured `spell_checker`; where the host attests the client's build alone, also where that build's runtime data decides (`Why::Data`, `Entangled`, `Component`); every value on `report_where_accepted` (TS2322 and the value diagnostics in the attribute). [`docs/rules/no-boolean-enumerated-attribute.md`](../../docs/rules/no-boolean-enumerated-attribute.md) | none (the keyword is not what Solid prints) |

## check-readme-facts

- `no-boolean-enumerated-attribute`: the constants' attribute values, the mode facts (`reach`), the render facts' tree membership, emission, namespace and the attribute's (and `role`'s) writers per mode (planned on first use, for a candidate only), the printed text (`print`), the host's `hydratable`, `server_render`, `spell_checker` and `program` (the root scan: `ProgramScan`), the closed spreads' keys, the refs' bodies; types (`Ask::Rejected`, the gate) for each report.

## compiler-readme

| `solid/no-boolean-enumerated-attribute` | a boolean on `draggable`, which Solid prints as `""` or nothing, no `draggable` keyword: `true` (bare, or a constant) on an HTML element that is not draggable by default, `false` on an `<img>`; only where the element and its attribute are what every web mode builds, the server prints this same element where the project may hydrate (no condition or component between the element and its function, or a host with `hydratable: false`), and TypeScript reports nothing in the attribute (in a checked file, with the type layer's answer); in a component's JSX children or props too (imported or not: the element's own template); `false` on `autocorrect` where no form owner decides it (removed, it is On); `true` (and `false` where `undefined` differs) on `aria-hidden`, `aria-checked`, `aria-expanded`, `aria-pressed`, `aria-selected` where the role supports the state; an expression that always yields a boolean on these and `draggable`; `spellcheck={false}` on a text field (`text`, `search`, `url`) or an editing host no JSX ancestor writes it on (not in a VS Code extension: `render.spellChecker`, or `projectRoot`'s manifests); not where the project's styles keep a press from dragging the element (`pointer-events: none`, `user-drag: none`: the element's own markup, and the stylesheets under `projectRoot` or a project host's root); not `contenteditable`, `translate`, `writingsuggestions` or the other `aria-*`, whose `""` is their true state or whose default depends on ancestors; no fix |

## architecture

- `solid/no-boolean-enumerated-attribute`: a boolean on `draggable` (`true` bare or `{true}`,
  `{false}`; the constants' attribute value, `CheckCx::attribute_value`) on an HTML element by
  the parser's breakout list (`solid_plan::breaks_out`, not a universal tag), where the state
  it prints (`effective::print`: `""` or no attribute, no keyword) differs from the element's
  default (`true` on a tag not draggable by default, `false` on `<img>`); the element built
  (`Render::in_root_tree`), the attribute the sole writer in every web mode (`Render::emitted`,
  `Writers::of`), rendered by a build (`CheckCx::reach`); where the project may hydrate, only
  where the element's JSX runs whenever its function does in both builds (`Run::Runs`: the
  server prints this element, the client adopts it); and TypeScript accepts the value
  (`report_where_accepted`). No fix (`docs/rules/no-boolean-enumerated-attribute.md`).

## lint-design-status

✅ shipped, narrowed to `draggable` where the printed value is no keyword and the element's default is the other state (`true` on an HTML element not draggable by default, `false` on an `<img>`, a boolean of unknown value), the ARIA states where the role supports them, `spellcheck={false}` on a text field or an editing host, `autocorrect={false}` with no form owner (the render facts' writers and tree membership, the printed text, the mode facts; under hydration only where the server prints the same element; nothing TypeScript rejects)

## lint-design-plan

the other enumerated attributes (`spellcheck`, `contenteditable`, `translate`, `autocorrect`, `writingsuggestions`, `aria-*`), whose state without a keyword depends on ancestors, input types or roles: see [`docs/rules/no-boolean-enumerated-attribute.md`](rules/no-boolean-enumerated-attribute.md)

## lint-comparison

- [`no-boolean-enumerated-attribute`](../rules/no-boolean-enumerated-attribute.md)
