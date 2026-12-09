<!-- solid/no-innerhtml: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-innerhtml` | on a native element a web renderer lays out (not a known universal output, not a component's prop), decided from facts (`docs/rules/no-innerhtml.md`): `innerHTML` or `prop:innerHTML` whose value is not proven to be text the program writes (`CheckCx::written` is not `Constant`: a prop, a call, an import, a `let`, a member of data other code may write, or a value the constants do not answer; #316 also reports a global read in an exported function when the module is opaque solely through inert literal evals, `CheckCx::evals_inert`; static: every value is a literal this module writes, through bindings nothing outside the module can reach, a closed signal, store, local function or forwarded prop included, ruling P; no type is asked of the value, a cast or a declaration proves nothing); the `innerHTML` that is the last child property the DOM keeps and that the server plans and drops (`SinkWriters::kept`), with no spread, refused form, custom element, universal or unplanned element, platform content or alias among the content writers' reasons, unless both modes are proven to print the same (`Writers::children_markup`: `null`/`""` beside children that print nothing, or a constant that is exactly the markup the JSX children write, in an element of ordinary content), asked once per element; in a client-only build (`generate: "dom"`, not hydratable, no server render), the final `innerHTML` the DOM writes over static JSX children (a compiler fact: the render facts' content writer over the template's children, `Writers::static_children`), unless the value builds the children's own tree (`same_tree`); a constant with no markup (`print::markup_text`); React's `dangerouslySetInnerHTML`. Reported unless the facts prove the element is never built (`CheckCx::dead`: in both builds, in the client for the conflict and `prop:innerHTML`). Every report where TypeScript is known to report no TS2322 in the attribute or does not check the file (`report_where_accepted`); a string written in place on `report_unless_rejected` | `textContent` for a constant with no markup where the DOM's write is final (`Fate::Final`: a value known at compile time, no `ref`, directive, spread or custom element anywhere in the module) and the attribute is the content's only writer in the DOM and on the server (the same output); none for React's form (the migration parses an inert attribute's text as content, which the element's context decides) |

## check-readme-facts

- `no-innerhtml`: the dead-code fact (`CheckCx::dead`, ruling M), the text fact (`written`: the constants' leaves, closed data, the module-closed literals of ruling P (`module_closed`: a signal, a store, a local function; a forwarded prop through `props_forwarded`), with a reason when unknown), the constants' attribute values, the printed text (`print::markup_text`, `Writers::children_markup`), the render facts' content writers and fates (`Writers::of(Sink::Content)`, `kept`, `Fate::Final`; planned on first use, for a fix or conflict candidate only), the compiler fact of `innerHTML` over static children in a client-only build (`Effective::content`, `Writers::static_children`, `same_tree`); types (`Ask::Rejected`, the gate and the non-gate form) for each report.

## compiler-readme

| `solid/no-innerhtml` | `innerHTML` on a native element whose value is not proven to be markup the program writes (a prop, a call, an import, a `let`, whatever its type; not a constant, `c() && "<b/>"`, closed data, an array of literals, or a literal this module writes through bindings nothing outside it can reach: a closed signal, store, local function or forwarded prop), `innerHTML` the server drops for the element's children while the browser writes it (not where both print the same), in a client-only build `innerHTML` written over static JSX children, which never show, a constant with no markup (fix: `textContent`, the same output, where nothing in the module can run with the element before the write), React's `dangerouslySetInnerHTML` (no fix); nothing TypeScript rejects (TS2322), nothing the facts prove is never built |

## architecture

- `solid/no-innerhtml` (security): on a native element a web renderer lays out, `innerHTML`
  (or `prop:innerHTML`) whose value is not proven to be text the program writes (the text
  fact, `solid_semantic::written`: the constants' result leaves and closed data; anything
  dynamic or unknown is reported, and no type is asked of the value: a type says what the
  program claims, not where a value comes from), `innerHTML` the server drops for the children
  while the DOM keeps it (the writers' `kept` content writers per mode; not where both print
  the same, `print::children_markup`), in a client-only build `innerHTML` the DOM writes over
  static JSX children (the compiler fact: template children, then the property), a constant with no markup (`print::markup_text`; fixed
  to `textContent` where the DOM write is final and nothing in the module can run with the
  element first), React's `dangerouslySetInnerHTML` (no fix). Reported unless the dead-code
  fact proves the element is never built (both builds; the client's for the conflict and `prop:innerHTML`). Every
  report gated on TypeScript
  reporting no TS2322 in the attribute (`Ask::Rejected`) where it may check the file.

## lint-design-status

✅ shipped, narrowed (the text fact: a value not proven to be text the program writes, whatever its type; the content writers per mode for the children conflict, not where both print the same; a constant with no markup; React's form, no fix; nothing TypeScript rejects; nothing the facts prove is never built; the `textContent` fix held to Solid 2.0.4 by the fix check)

## lint-design-plan

`allowStatic: false`, a spread's or a component's `innerHTML`, an imported constant (reported): see [`docs/rules/no-innerhtml.md`](rules/no-innerhtml.md)

## lint-comparison

- [`no-innerhtml`](../rules/no-innerhtml.md): rebuilt on the text, writers and printed-text facts and TypeScript's verdict on the attribute; its fix held to Solid 2.0.4
