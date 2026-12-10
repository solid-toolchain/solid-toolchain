# `no-boolean-enumerated-attribute`

A correctness rule (`crates/solid_check/src/rules/no_boolean_enumerated_attribute.rs`),
eslint-plugin-solid's id, `error` in `solid/v2` and `solid/v2-strict`. Built on facts: the
constants, the render facts' writers and tree membership, the printed-text table, the mode facts
(M) and the coverage fact. It reads no syntax a fact answers.

`autocorrect`, `spellcheck` and the ARIA states are enumerated attributes: their keywords are
`"on"`/`"off"` or `"true"`/`"false"`, and any other value (or none) is a default the element or
its ancestors decide. Solid 2.0.4 writes a boolean to them as to any attribute (`setAttribute`
on the client, `ssrAttribute` on the server, `effective::print`): `true` prints `""`, `false`
removes it. Neither is a keyword. The rule reports a boolean there only where the state it
leaves is observably not the one the boolean names.

Where the project may hydrate (`hydratable` or `serverRender` not known `false`), a hydrating
client keeps the element the server printed, which another branch may have printed with the
keyword: there it is reported only where the element's JSX runs whenever its function does, in
the client's build and the server's (`Run::Runs`: no undecided condition, no component between
them), and no module of the program branches on the build (`ProgramScan::builds_agree`: no
`isServer`, `import.meta.env.SSR`, `typeof window`, ...; review-a B1), so the server prints this
element. Where the host attests one build, the client's (`serverRender: false`), only that build
runs the element: a condition the build may decide through state (an environment read kept in a
`let`, `Why::Entangled`) is that build's runtime data, as any data condition is.

There is no fix: the keyword is not an equivalent rewrite of what Solid prints.

Every report needs the root's facts (`solid-check` and the language server read them from their
root, the compiler's `transform`/`check` from `projectRoot`): which JSX runtime owns the module,
whether the builds agree, the pages and the marks the program may write. With no root read, the
rule is silent unless the host itself compiles the module with Solid's transform
(`Host::compiles`), and `spellcheck` and the ARIA states are silent.

## `draggable` is not reported

A boolean on `draggable` prints `""` or nothing, the `auto` state. Whether that is observable is
whether a press on the element starts a drag, which the page's styles and layout decide
(`pointer-events`, `display`, an overlay, a cancelling listener, an image that does not load, a
size the data gives). No static fact here holds the rendered page, so the rule reports no
`draggable` (owner ruling, 2026-12-10). A browser-backed check may revisit it.

## ARIA states, `spellcheck`, booleans of unknown value

Lane A of the eslint-plugin-solid 0.20.1 evaluation (2026-12-09) proved these misses real bugs
in Solid 2.0.4 (runtime twins on the official compiler and ours):

```jsx
<button aria-expanded={false} />          // reported: no attribute, `undefined` ("not expandable"), not "false"
<div aria-hidden={true} />                // reported: `""` is no value, the default (not hidden)
<button aria-pressed={count() > 0} />     // reported: never "true", "false" (absent or "")
<li role="option" aria-selected={active() === item}>…</li>  // reported
<input spellcheck={false} />              // reported: removed, the field is spell-checked (browser default)
<textarea spellcheck={false} />           // reported

<span aria-expanded={false} />            // silent: a span's role supports no aria-expanded
<div aria-hidden={false} />               // silent: `undefined` and "false" both expose it
<div role="checkbox" aria-checked={false} />  // silent: user agents read a missing required state as they choose
<button aria-disabled={false} />          // silent: not in the list (its default is "false")
<input type="url" spellcheck={false} />   // reported: HTML's URL state is checkable (Chromium: on)
<div contentEditable spellcheck={false} />  // reported: an editing host
<input type="email" spellcheck={false} /> // silent: only text/search/url fields, textareas, editing hosts
<div spellcheck="false"><input spellcheck={false} /></div>  // silent: an ancestor writes it
<input spellcheck="false" />              // fine
```

| Question | Fact | Silent when |
| --- | --- | --- |
| Is the value a boolean? | syntax: a constant (as above), or an expression whose operator always yields one (`!`, `==`/`===`/`!=`/`!==`, `<`/`<=`/`>`/`>=`, `in`, `instanceof`, `&&`/`\|\|` of such) | `??`, a conditional, a call, a signal, a type's word (Solid 2.0.4's types reject `boolean` on these: TS2322) |
| ARIA: does the role support the state? | one `role` attribute whose constant value is one token among the state's roles (WAI-ARIA 1.2), or none and a `<button>` (implicit `button` role: `aria-pressed`, `aria-expanded`), an HTML element in the client's template; `aria-hidden` on any element; the element keeps that `role` (`Writers::of(Sink::Attribute("role"))`) | another role, a dynamic one, several tokens or attributes, a spread, a `ref`; a custom element, a component |
| ARIA: does the printed value differ? | `true` → `""`: no value, the default, for all five; `false` → absent, `undefined`, differs for `aria-expanded`, `aria-pressed`, `aria-selected` | `false` on `aria-hidden`, `aria-checked` |
| `spellcheck`: a text field? | `<textarea>`, `<input>` with no `type` or a constant `text`/`search`/`url` one (any case), no `readonly` or `disabled` Solid always prints; or an editing host, a lowercase non-void HTML element whose one `contenteditable` is bare, `""`, `"true"` or `"plaintext-only"` (any case, and its `contenteditable` kept as written in every mode); a spread on it only where closed (`CheckCx::spreads_closed`: keys the module spells, each a plain lowercase attribute name no check reads, no `ref`, content or handler, each value a primitive: a literal or a constant the facts fold without the realm's built-ins; review-a B4) (bare, or every value the facts know of it printed: anything but `false`, `null`, `undefined`); an HTML element in the client's template | another type, a dynamic `type`, a field always read-only or disabled (one whose `disabled={busy()}` may be absent is edited then: en-passant's `GameImport.tsx`) |
| `spellcheck`: does an ancestor decide? | the JSX elements around it (across nested roots: a conditional's, a callback's) write no `spellcheck` in any case and spread nothing but closed spreads (`{...tool()}` where `const tool = () => c ? { toolname: n } : {}`); one a component renders around it is not known (the message says the ancestors decide) | an ancestor writes it or spreads anything else (`{...props}`, `{...rest}`) |
| `spellcheck`: does the browser check spelling? | `RenderConfig::spell_checker`: known `false` where the project says so (`render.spellChecker: false`) or its manifests (`package.json` at the root or above it) declare `engines.vscode` (a VS Code extension: webviews wire no spell checker, microsoft/vscode#214367), read by `solid-check` and the language server from their root and by the compiler's `transform`/`check` from `projectRoot` (one reader, `Config::with_root_facts`); with no root read and no `spellChecker` configured, unknown | that host, or no root and no configured `spellChecker` |

The rest is the table below: the element built, the attribute the sink's sole writer in every
web mode, the printed text for each value it may be, a build that renders it, what a hydrating
client adopts, TypeScript's gate. `solid_equiv`'s `aria_states_and_spellcheck_print_no_keyword` reads the content
attribute each probe prints (client, hydratable client, server; production and development) and
the rule's verdict on it.

## Code outside the element (review 6)

Code outside the element may write it after Solid does: a page script, a query at mount, a
sibling's `ref` walking to it. What base (main) reported keeps being reported unless a writer of
the attribute is proven (the base floor: an unknown writer never withdraws a report). Every
report base did not make (`spellcheck`, the ARIA states, a `ref` or spread base read as a
writer) also needs the program scan's proof that no code writes the attribute
(`CheckCx::outside_writers`, from `solid_semantic::program`). The proof is fail-closed: any
module or page script under the root that may reach an element it was not handed or write under
a name it does not spell makes every attribute unknown. That covers a DOM query or traversal
(`getElementById`, `nextElementSibling`, `form`, `ariaLabelledByElements`, an event's
`target`, ...), a subtree replaced or moved (`innerHTML`, `append`), a computed member with an
unspelled key, a global nothing declares, a package's code, an object's `ref` key, a `ref` that
does more than store its element (the allow-list: a plain `let`/`var` nothing else writes, a
signal's getter or setter, an arrow storing it in a binding or a name's static key), and a
module or page script the scan does not read (unparsed, oversized, an unknown script type, an
`on…` attribute). Otherwise only the names some code writes are unknown (`el.title = …`,
`setAttribute("title", …)`, `classList` for `class`, `show()` for `open`).

## The decision, fact by fact

| Question | Fact | Silent when |
| --- | --- | --- |
| Is it an HTML element? (`autocorrect`) | `solid_plan::breaks_out`: a tag the HTML parser makes an HTML element of wherever it is written (the tree builder's breakout list: `div`, `span`, `li`, `p`, `img`, ...); not a universal renderer's (`universal_tag`, `RenderConfig::dom_tag`) | any other tag (`button`, `a`, `section`, an SVG or MathML element, a custom element, a component) |
| Is the value the boolean? | `CheckCx::attribute_value`: `Value::Known(Const::Bool(..))`, or a bare attribute | a choice (`Value::OneOf`), a signal, a prop, a call, a fold through a built-in a program may replace (`Values::relies_on_builtins`: `String(true) === "true"`) |
| Is the element built? | `Render::built_where_placed(node, Dom)`, or `Render::placed_unless_refs(node, Dom)` where no code may replace or move a subtree (`CheckCx::outside_writers`, above) and every spread on it and on its ancestors is closed (`CheckCx::spreads_closed`, `CheckCx::spreads_around_closed`); an inserted expression beside it leaves it in place (Solid inserts at a marker and reconciles only what it inserted), and an element's own `ref` and `innerHTML` replace its children alone: the tree as a fresh client builds it, before user code at mount (a `ref`, a spread or a custom element elsewhere may change it afterwards, as any later code may: #85 item 4), read from the element's own template: in a component's JSX child or prop (imported or not, the component unread), a conditional's branch or a `<Show>`'s body, from that template's root down (the client clones it as written and the component inserts the clone through the DOM; whether the component renders it is the reach question, as for any root); not where this module inserts that template below an element that may not render it as built (a `<template>`, a `<noscript>`, a `<select>`, SVG or MathML content, a custom element, an ancestor's spread, `ref` or content writer: review of the recall round) | dropped or replaced by the parser within that template (`<select>`, `<option>`, an ancestor's `innerHTML`, `ref` or spread, `<template>`, `<noscript>`, HTML in foreign content, a client property that may replace children) |
| Is this attribute what every web mode leaves? | per mode (DOM, hydratable DOM, SSR, hydratable SSR): `Render::emitted`, `Writers::of(Sink::Attribute(name))` with this attribute the winner and no reason (a hydrating client's `ADOPTED` aside: it keeps the hydratable server's markup) | a spread that is not closed, a ref on the element where code outside may write the attribute (a report base made stands unless a writer is proven; a new one needs the program scan's proof, above), another spelling (`Autocorrect`, `prop:autocorrect`), a custom element, a family the parser may rebuild (`MARKUP_ATTRIBUTE`, `MARKUP_FOREIGN`); raw server HTML elsewhere (`MARKUP_RAW`: a spread or a custom element anywhere, an `innerHTML`, a `<script>`) is no reason, as it may keep the parser from building the element but never builds it with another value |
| What is around it? (`spellcheck`, ARIA) | see "Where the element is mounted" below | anything unknown |
| What does it print? | `effective::print(Sink::Attribute, mode, value)`: `""` for `true`, absent for `false` | (always answered for a boolean) |
| Does a build render it? | `CheckCx::reach` (`Run::possible`) | both builds `Never` or unknown (an unreferenced function, a dead branch) |
| Is the element the server prints what a hydrating client adopts? | `RenderConfig::hydratable` known `false`, or `server_render` known `false`; else `CheckCx::reach` is `Run::Runs` in the client's build and the server's (the JSX runs whenever its function does) | the project may hydrate and a condition or a component lies between the function and the element: the hydrating client adopts the server's element, whose writer may be another branch (sol-pr22-r2 B1) |
| Does TypeScript report it? | Solid 2.0.4's types (`autocorrect?: "on" \| "off" \| undefined \| false`; a project's may reject `false` too). Every value through `report_where_accepted`, asking TS2322 and the value diagnostics a folding expression raises in the attribute (TS2352, TS2365, TS2367, TS2839, TS2845, TS2872, TS2873): in a checked file reported only where the type layer says none is reported there | a checked file with no type layer, or where TypeScript reports one of them |

## Where the element is mounted (`spellcheck`, ARIA; review 4 B2)

An ancestor decides what these attributes show: `spellcheck` is inherited, and under
`aria-hidden="true"`, `hidden` or `inert` no ARIA state is exposed at all. The rule reports only
where every element around the checked one, up to the page, is known (`CheckCx::mounted_marks`,
`crates/solid_check/src/cx/mounts.rs`):

| Question | Fact | Silent when |
| --- | --- | --- |
| Does the module mount it? | the element's JSX, through components the module declares at its top level, does not export and uses only as JSX tags (each use itself mounted), reaches the module's own `render(() => …, point)` or `hydrate(() => …, point)` | an exported component (rendered by another module: not followed), one passed as a value, a `.map` callback is followed, any other callback or call is not |
| Is the mount point on a page? | `document.body`, `document.getElementById("id")` or `querySelector("#id")` where a page under the root (`*.html`) holds an element with that id, a `const` holding one of them, or `document` for `hydrate` | any other point, no page holding the id |
| Does an element on the way write the mark? | each JSX element between (native ones: their own attributes; Solid's control flow, `Show`, `For`, `Switch`, `Match`, `Loading`, `Errored`, ..., inserts its children and `fallback` in place) writes no `spellcheck` (for `spellcheck`), `aria-hidden`, `hidden` or `inert` but a value that leaves it unset (`false`, `null`, `undefined`, `aria-hidden="false"`); no spread on it that is not closed; no `ref` while code outside may write a mark (`CheckCx::outside_writers`); the element itself not `hidden` or `inert` | any other component around it (it renders its children where it chooses), a mark that may be set |
| Does the page or a module write the mark? | `ProgramScan::marks`: no page element carries `spellcheck`, `aria-hidden`, `hidden` or `inert` (an id holding `&` counts as one: it may be an entity); no page loads a script the scan does not read; no module assigns `.spellcheck`, `.hidden`, `.inert`, `.ariaHidden`, or calls `setAttribute`/`toggleAttribute` with one of those names or a name it does not spell; no module the scan does not read is imported (`flags::OUTSIDE`), nor another framework's component file (`.vue`, `.svelte`, `.astro`, `.mdx`) lies under the root | any of them |

**Known limit (recall):** a component exported and mounted by another module is not followed,
so `spellcheck` and the ARIA states in an app's deeper components are silent today. Following
the owned render chain across modules (the importer's `render` and every use of the export) is
the next step for this rule's recall.

## Runtime evidence

`crates/solid_equiv/tests/no_boolean_enumerated_attribute.rs`: probes compiled by this compiler
and run against Solid 2.0.4 (`runner/modes.cjs`: DOM, hydratable DOM and SSR, production and
development; the server's markup through HTML's algorithm, which jsdom implements), and through
the harness's hydration of the server's markup. Every reported probe prints the non-keyword in
every build, and the rule's verdict is the probe's; the `draggable` probes, which still print the
non-keyword, are pinned never reported.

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
type layer's gate decides.

## Not reported (false negatives)

- `contenteditable`, `translate`, `writingsuggestions`, `autocorrect` on an inheriting element,
  `spellcheck` on anything but a text field or an editing host (an ancestor whose descendants
  inherit it, an `email` input), and the ARIA states the table leaves: an ancestor, a form
  owner, the role or a native state decide (sol-pr22 P2).
- `draggable`, anywhere (above).
- `spellcheck` and the ARIA states in a component another module mounts (above).
- An element under an ancestor's `ref` that may run code or spread that is not closed (a
  writer of the ancestor's content), or with its own. A spread of a component's props
  (`{...rest}` where `rest = omit(props, ...)`: its keys are every caller's) or of a value
  another module builds (`{...styles.x()}` from a styling library) is not closed: no fact here
  reads the callers or that module.
- A value that is neither one known boolean nor an expression an operator makes one.
- In a checked file with no type layer, any value.
- Where the project may hydrate (`hydratable` not known `false`, a server that renders), an
  element behind a condition or inside a component's children or props.
