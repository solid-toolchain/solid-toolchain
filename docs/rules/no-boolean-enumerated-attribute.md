# `no-boolean-enumerated-attribute`

A correctness rule (`crates/solid_check/src/rules/no_boolean_enumerated_attribute.rs`),
eslint-plugin-solid's id, `error` in `solid/v2` and `solid/v2-strict`. Built on facts: the
constants, the render facts' writers and tree membership, the printed-text table, the mode facts
(M) and the coverage fact. It reads no syntax a fact answers.

`draggable` is an enumerated attribute: its keywords are `"true"` and `"false"`, and any other
value (or none) is the `auto` state, where the element decides (an `<img>` and an `<a href>` are
draggable, nothing else is). Solid 2.0.4 writes a boolean to it as to any attribute
(`setAttribute` on the client, `ssrAttribute` on the server, `effective::print`): `true` prints
`draggable=""`, `false` removes it. Neither is a keyword.

The report says only that: "`true` on `draggable` renders `draggable=""`, which is not a
`draggable` keyword; write `draggable="true"`" (and for `false`, that it renders no attribute).
It claims nothing about whether the element drags, which CSS (`-webkit-user-drag`) may decide
either way. It is reported where the element's default is the other state than the boolean
names (`true` on an element not draggable by default, `false` on an `<img>`), and only where the
host says nothing hydrates (`hydratable: false` or `serverRender: false`): a hydrating client
keeps the element the server printed, which another branch may have printed with the keyword.

```jsx
// view.jsx: unchecked JavaScript, a host with `hydratable: false`
<li draggable>Item</li>                 // reported: "" is not a keyword
<div draggable={true} />                // reported
<img src={src} draggable={false} />     // reported: no attribute, no keyword

<div draggable="true" />                // fine
<div draggable={false} />               // fine: `auto` is not draggable either
<img draggable />                       // fine: `auto` is draggable
<a href="/" draggable>Open</a>          // silent: an <a> is not checked
<li draggable={dragging()} />           // silent: the value is not known
```

There is no fix: the keyword is not an equivalent rewrite of what Solid prints.

## ARIA states, `spellcheck`, booleans of unknown value

Lane A of the eslint-plugin-solid 0.20.1 evaluation (2026-12-09) proved these misses real bugs
in Solid 2.0.4 (runtime twins on the official compiler and ours):

```jsx
<button aria-expanded={false} />          // reported: no attribute, `undefined` ("not expandable"), not "false"
<div aria-hidden={true} />                // reported: `""` is no value, the default (not hidden)
<button aria-pressed={count() > 0} />     // reported: never "true", "false" (absent or "")
<li role="option" aria-selected={active() === item}>…</li>  // reported
<div draggable={!locked()} />             // reported: `auto` whatever the value
<input spellcheck={false} />              // reported: removed, the field is spell-checked (browser default)
<textarea spellcheck={false} />           // reported

<span aria-expanded={false} />            // silent: a span's role supports no aria-expanded
<div aria-hidden={false} />               // silent: `undefined` and "false" both expose it
<div role="checkbox" aria-checked={false} />  // silent: user agents read a missing required state as they choose
<button aria-disabled={false} />          // silent: not in the list (its default is "false")
<input type="email" spellcheck={false} /> // silent: only text/search fields and textareas
<div spellcheck="false"><input spellcheck={false} /></div>  // silent: an ancestor writes it
<input spellcheck="false" />              // fine
```

| Question | Fact | Silent when |
| --- | --- | --- |
| Is the value a boolean? | syntax: a constant (as above), or an expression whose operator always yields one (`!`, `==`/`===`/`!=`/`!==`, `<`/`<=`/`>`/`>=`, `in`, `instanceof`, `&&`/`\|\|` of such) | `??`, a conditional, a call, a signal, a type's word (Solid 2.0.4's types reject `boolean` on these: TS2322) |
| ARIA: does the role support the state? | one `role` attribute whose constant value is one token among the state's roles (WAI-ARIA 1.2), or none and a `<button>` (implicit `button` role: `aria-pressed`, `aria-expanded`), an HTML element in the client's template; `aria-hidden` on any element; the element keeps that `role` (`Writers::of(Sink::Attribute("role"))`) | another role, a dynamic one, several tokens or attributes, a spread, a `ref`; a custom element, a component |
| ARIA: does the printed value differ? | `true` → `""`: no value, the default, for all five; `false` → absent, `undefined`, differs for `aria-expanded`, `aria-pressed`, `aria-selected` | `false` on `aria-hidden`, `aria-checked` |
| `spellcheck`: a text field? | `<textarea>`, `<input>` with no `type` or a constant `text`/`search` one (any case), none of `readonly`, `disabled`, `contenteditable`; an HTML element in the client's template | another type, a dynamic `type`, a read-only field |
| `spellcheck`: does an ancestor decide? | the JSX elements around it (across nested roots: a conditional's, a callback's) write no `spellcheck` in any case and spread nothing; one a component renders around it is not known (the message says the ancestors decide) | an ancestor writes it or spreads |
| `spellcheck`: does the browser check spelling? | `RenderConfig::spell_checker`: known `false` where the project says so (`render.spellChecker: false`) or its manifests (`package.json` at the root or above it) declare `engines.vscode` (a VS Code extension: webviews wire no spell checker, microsoft/vscode#214367) | that host |

The rest is `draggable`'s table: the element built, the attribute the sink's sole writer in every
web mode, the printed text for each value it may be, a build that renders it, nothing hydrating,
TypeScript's gate. `solid_equiv`'s `aria_states_and_spellcheck_print_no_keyword` reads the content
attribute each probe prints (client, hydratable client, server; production and development) and
the rule's verdict on it.

## The decision, fact by fact

| Question | Fact | Silent when |
| --- | --- | --- |
| Is it an HTML element? | `solid_plan::breaks_out`: a tag the HTML parser makes an HTML element of wherever it is written (the tree builder's breakout list: `div`, `span`, `li`, `p`, `img`, ...); not a universal renderer's (`universal_tag`, `RenderConfig::dom_tag`) | any other tag (`button`, `a`, `section`, an SVG or MathML element, a custom element, a component) |
| Is the value the boolean? | `CheckCx::attribute_value`: `Value::Known(Const::Bool(..))`, or a bare attribute | a choice (`Value::OneOf`), a signal, a prop, a call, a fold through a built-in a program may replace (`Values::relies_on_builtins`: `String(true) === "true"`) |
| Does the state differ? | `true` on a tag whose `auto` state is not draggable (not `img`, `embed`); `false` on `img` | the states agree |
| Is the element built? | `Render::built_where_placed(node, Dom)`: the tree as a fresh client builds it, before user code at mount (a `ref`, a spread or a custom element elsewhere may change it afterwards, as any later code may: #85 item 4), read from the element's own template: in a component's JSX child or prop (imported or not, the component unread), a conditional's branch or a `<Show>`'s body, from that template's root down (the client clones it as written and the component inserts the clone through the DOM; whether the component renders it is the reach question, as for any root); not where this module inserts that template below an element that may not render it as built (a `<template>`, a `<noscript>`, a `<select>`, SVG or MathML content, a custom element, an ancestor's spread, `ref` or content writer: review of the recall round) | dropped or replaced by the parser within that template (`<select>`, `<option>`, an ancestor's `innerHTML`, `ref` or spread, `<template>`, `<noscript>`, HTML in foreign content, a client property that may replace children) |
| Is this attribute what every web mode leaves? | per mode (DOM, hydratable DOM, SSR, hydratable SSR): `Render::emitted`, `Writers::of(Sink::Attribute("draggable"))` with this attribute the winner and no reason (a hydrating client's `ADOPTED` aside: it keeps the hydratable server's markup) | a spread, a ref on the element, another spelling (`Draggable`, `prop:draggable`), a custom element, a family the parser may rebuild (`MARKUP_ATTRIBUTE`, `MARKUP_FOREIGN`); raw server HTML elsewhere (`MARKUP_RAW`: a spread or a custom element anywhere, an `innerHTML`, a `<script>`) is no reason, as it may keep the parser from building the element but never builds it with another `draggable` |
| What does it print? | `effective::print(Sink::Attribute, mode, value)`: `""` for `true`, absent for `false` | (always answered for a boolean) |
| Does a build render it? | `CheckCx::reach` (`Run::possible`) | both builds `Never` or unknown (an unreferenced function, a dead branch) |
| Does nothing hydrate? | `RenderConfig::hydratable` known `false`, or `server_render` known `false` | the project may hydrate (`true` or unknown): the hydrating client adopts the server's element, whose writer may be another branch (sol-pr22-r2 B1) |
| Does TypeScript report it? | Solid 2.0.4's types: `draggable?: "true" \| "false" \| undefined \| false` (a project's may reject `false` too). Every value through `report_where_accepted`, asking TS2322 and the value diagnostics a folding expression raises in the attribute (TS2352, TS2365, TS2367, TS2839, TS2845, TS2872, TS2873): in a checked file reported only where the type layer says none is reported there | a checked file with no type layer, or where TypeScript reports one of them |

## Runtime evidence

`crates/solid_equiv/tests/no_boolean_enumerated_attribute.rs`: 38 probes compiled by this
compiler and run against Solid 2.0.4 (`runner/modes.cjs`: DOM, hydratable DOM and SSR, production
and development; `el.draggable` on the clients, the server's markup through HTML's algorithm,
which jsdom implements), and through the harness's hydration of the server's markup. Every
reported probe leaves the other state in every build, every agreeing one the same state, and the
rule's verdict is the probe's. #85 item 4: beside a `ref`, a spread or a custom element elsewhere,
and raw server HTML before the element (an `innerHTML` whose unclosed `<b draggable="true">` the
parser reconstructs around it), the element keeps the printed state; where a sibling's `ref`
writes the attribute at mount, the server's markup holds the printed state and the clients the
`ref`'s write (reported: the report is what Solid prints, not what later code does).

## `autocorrect` (#85 item 1)

The other attributes the plugin names, measured against HTML and Solid 2.0.4's runtime
(`setAttribute`: `true` writes `""`, `false` removes the attribute, `aria-*` included; the server
the same):

| Attribute | `true` prints `""` | `false` removes it | Reported |
| --- | --- | --- | --- |
| `spellcheck` | the empty value default, True: right | Default: the ancestors', else the user agent's (on for a text field) | `false` on a text field (above) |
| `contenteditable`, `writingsuggestions` | the empty value default, True: right | Default/Inherit: the parent (any ancestor of a root is unknown) or the user agent | never |
| `translate` | the empty value default, Yes: right | Inherit: the parent | never |
| `autocorrect` | the empty value default, On: right | the used autocorrection state: an inheriting element (`button`, `fieldset`, `input`, `output`, `select`, `textarea`) takes its form owner's (an ancestor `form`, or `form="id"` anywhere), every other element is On | `false` on an element that inherits nothing |
| `aria-hidden`, `aria-checked`, `aria-expanded`, `aria-pressed`, `aria-selected` | no value: the default | `undefined` | where the role supports it (above) |
| other `aria-*` (`aria-disabled`, `aria-busy`, ...) | no value: the default | `undefined`, the same as `"false"` | never |

`<div contenteditable autocorrect={false}>` is reported ("`false` on `autocorrect` renders no
`autocorrect` attribute, which leaves autocorrection on; write `autocorrect="off"`"). Solid
2.0.4's types accept `false` there (`"on" | "off" | undefined | false`): in a checked file the
type layer's gate decides, as for `draggable`.

## Not reported (false negatives)

- `contenteditable`, `translate`, `writingsuggestions`, `autocorrect` on an inheriting element,
  `spellcheck` on anything but a text field (a `contenteditable` element, an ancestor whose
  descendants inherit it, an `email`/`url` input), and the ARIA states the table leaves: an
  ancestor, a form owner, the role or a native state decide (sol-pr22 P2).
- `draggable` on a tag that is no breakout tag (`button`, `a`, `section`, `label`, ...), whose
  namespace depends on its parent (#19's namespace fact will decide it).
- An element under an ancestor's `ref` or spread (a writer of the ancestor's content), or
  with its own.
- A value that is neither one known boolean nor an expression an operator makes one.
- In a checked file with no type layer, any value.
- Where the project may hydrate (`hydratable` not known `false`, a server that renders).
