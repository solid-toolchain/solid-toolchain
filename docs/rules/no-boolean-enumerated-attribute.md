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
It is made only where the wrong state is observable: a press on the element starts a drag (or,
for `false` on an `<img>`, does). That needs the program's whole style picture known ("The style
picture", below): anything unknown is silent. It is reported where the element's default is the
other state than the boolean names (`true` on an element not draggable by default, `false` on an
`<img>`). Where the project may hydrate (`hydratable` or `serverRender` not known `false`), a
hydrating client keeps the element the server printed, which another branch may have printed
with the keyword: there it is reported only where the element's JSX runs whenever its function
does, in the client's build and the server's (`Run::Runs`: no undecided condition, no component
between them), and no module of the program branches on the build (`ProgramScan::builds_agree`:
no `isServer`, `import.meta.env.SSR`, `typeof window`, ...; review-a B1), so the server prints
this element. Where the host attests one build, the client's (`serverRender: false`),
only that build runs the element: a condition the build may decide through state (an environment
read kept in a `let`, `Why::Entangled`) is that build's runtime data, as any data condition is.

```jsx
// view.jsx: unchecked JavaScript, a host with `hydratable: false`, a root whose styles are
// paint-only plain CSS
<li draggable>Item</li>                 // reported: "" is not a keyword
<div draggable={true}>Handle</div>      // reported
<img src="/logo.png" draggable={false} />  // reported: no attribute, no keyword

<a href="/x"><img src="/logo.png" draggable={false} /></a>  // reported: the anchor drags instead of the image
<img width="120" src="/logo.png" draggable={false} />        // reported: a positive width keeps the loaded image's box

<div draggable={true} />                // silent: no text, the box may be empty
<img src={src} draggable={false} />     // silent: whether the image loads is not known
<img width="0" src="/logo.png" draggable={false} />  // silent: no box
<div draggable="true" />                // fine
<div draggable={false} />               // fine: `auto` is not draggable either
<img draggable />                       // fine: `auto` is draggable
<a href="/" draggable>Open</a>          // silent: an <a> is not checked
<li draggable={dragging()} />           // silent: the value is not known
```

There is no fix: the keyword is not an equivalent rewrite of what Solid prints.

Every report needs the root's facts (`solid-check` and the language server read them from their
root, the compiler's `transform`/`check` from `projectRoot`): which JSX runtime owns the module,
whether the builds agree, the style picture. With no root read, the rule is silent unless the
host itself compiles the module with Solid's transform (`Host::compiles`).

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

The rest is `draggable`'s table: the element built, the attribute the sink's sole writer in every
web mode, the printed text for each value it may be, a build that renders it, what a hydrating
client adopts,
TypeScript's gate. `solid_equiv`'s `aria_states_and_spellcheck_print_no_keyword` reads the content
attribute each probe prints (client, hydratable client, server; production and development) and
the rule's verdict on it.

## The decision, fact by fact

| Question | Fact | Silent when |
| --- | --- | --- |
| Is it an HTML element? | `solid_plan::breaks_out`: a tag the HTML parser makes an HTML element of wherever it is written (the tree builder's breakout list: `div`, `span`, `li`, `p`, `img`, ...); not a universal renderer's (`universal_tag`, `RenderConfig::dom_tag`) | any other tag (`button`, `a`, `section`, an SVG or MathML element, a custom element, a component) |
| Is the value the boolean? | `CheckCx::attribute_value`: `Value::Known(Const::Bool(..))`, or a bare attribute | a choice (`Value::OneOf`), a signal, a prop, a call, a fold through a built-in a program may replace (`Values::relies_on_builtins`: `String(true) === "true"`) |
| Does the state differ? | `true` on a tag whose `auto` state is not draggable (not `img`, `embed`); `false` on `img` | the states agree |
| Is the element built? | `Render::built_where_placed(node, Dom)`, or `Render::placed_unless_refs(node, Dom)` where the rule proves every `ref` on its JSX ancestors only keeps its element (`CheckCx::refs_around_write_nothing`) and every spread on it and on them closed (`CheckCx::spreads_closed`); an inserted expression beside it leaves it in place (Solid inserts at a marker and reconciles only what it inserted), and an element's own `ref` and `innerHTML` replace its children alone: the tree as a fresh client builds it, before user code at mount (a `ref`, a spread or a custom element elsewhere may change it afterwards, as any later code may: #85 item 4), read from the element's own template: in a component's JSX child or prop (imported or not, the component unread), a conditional's branch or a `<Show>`'s body, from that template's root down (the client clones it as written and the component inserts the clone through the DOM; whether the component renders it is the reach question, as for any root); not where this module inserts that template below an element that may not render it as built (a `<template>`, a `<noscript>`, a `<select>`, SVG or MathML content, a custom element, an ancestor's spread, `ref` or content writer: review of the recall round) | dropped or replaced by the parser within that template (`<select>`, `<option>`, an ancestor's `innerHTML`, `ref` or spread, `<template>`, `<noscript>`, HTML in foreign content, a client property that may replace children) |
| Is this attribute what every web mode leaves? | per mode (DOM, hydratable DOM, SSR, hydratable SSR): `Render::emitted`, `Writers::of(Sink::Attribute("draggable"))` with this attribute the winner and no reason (a hydrating client's `ADOPTED` aside: it keeps the hydratable server's markup) | a spread that is not closed, a ref on the element that may run code (not one that only keeps it: a `let`/`var` it assigns, a proven signal setter, a key of a `const` object literal read only as `r.key`, a literal kept in a `let`: `CheckCx::ref_writes_nothing`; a `ref` calling `focus`, `blur` or `select` runs the page's focus listeners, which may write anything: review-a B4), another spelling (`Draggable`, `prop:draggable`), a custom element, a family the parser may rebuild (`MARKUP_ATTRIBUTE`, `MARKUP_FOREIGN`); raw server HTML elsewhere (`MARKUP_RAW`: a spread or a custom element anywhere, an `innerHTML`, a `<script>`) is no reason, as it may keep the parser from building the element but never builds it with another `draggable` |
| Do the styles let a press drag it? (`draggable`) | see "The style picture" below | anything unknown |
| What does it print? | `effective::print(Sink::Attribute, mode, value)`: `""` for `true`, absent for `false` | (always answered for a boolean) |
| Does a build render it? | `CheckCx::reach` (`Run::possible`) | both builds `Never` or unknown (an unreferenced function, a dead branch) |
| Is the element the server prints what a hydrating client adopts? | `RenderConfig::hydratable` known `false`, or `server_render` known `false`; else `CheckCx::reach` is `Run::Runs` in the client's build and the server's (the JSX runs whenever its function does) | the project may hydrate and a condition or a component lies between the function and the element: the hydrating client adopts the server's element, whose writer may be another branch (sol-pr22-r2 B1) |
| Does TypeScript report it? | Solid 2.0.4's types: `draggable?: "true" \| "false" \| undefined \| false` (a project's may reject `false` too). Every value through `report_where_accepted`, asking TS2322 and the value diagnostics a folding expression raises in the attribute (TS2352, TS2365, TS2367, TS2839, TS2845, TS2872, TS2873): in a checked file reported only where the type layer says none is reported there | a checked file with no type layer, or where TypeScript reports one of them |

## The style picture (`draggable`)

The report is made only where a press on the element starts a drag. A drag needs the press to
reach the element and the element to have a box: `pointer-events`, `user-drag`, `display`,
`visibility`, an overlay (`position`, `transform`, negative margins, a fixed size whose content
overflows under later content), a clip, `inert`, `hidden`, a modal dialog, a `dragstart` or
`mousedown` listener that cancels it, an ancestor that drags instead (`<a href>`,
`draggable="true"`) all may decide it (review-a B2, twins under `twins/review-a/`). The rule
reports only where every one of them is known absent:

| Question | Fact | Silent when |
| --- | --- | --- |
| Is the root read? | `CheckCx::program_facts` (`solid-check` and the language server from their root, the compiler from `projectRoot`) | no root (a bare `transform`/`check`) |
| Is the program's style picture known? | `ProgramScan::styles_known` (`crates/solid_semantic/src/program.rs`, the root scan in `crates/solid_project/src/installs.rs`): every stylesheet plain CSS (its local `@import`s read); no preprocessor file, no PostCSS, Tailwind, UnoCSS, ... configuration or `postcss` field; no module or HTML page naming a style or interaction construct (`STYLE_TOKENS`: `style`, `pointer-events`, `inert`, `hidden`, `<dialog`, `addEventListener`, `dragstart`, `mousedown`, `innerHTML`, `setAttribute`, ...); no code run from a string (review 3 B4: `eval`, `Function` called or constructed, a `.constructor` reached, `setTimeout`/`setInterval` given anything but a function, `with`, an `on*` attribute's string: any may write a style or build an element); a `<Dynamic>` only where its component is the module's own function or a plain tag; only Solid's, Vite's and the test runner's packages imported (`QUIET_PACKAGES`); the checked module's own text read in place of its copy on disk | a Tailwind build, a `.scss` file, an imported UI kit, a style token |
| Does any rule apply that may decide it? | every declaration paint-only (`HARMLESS`: colours, backgrounds, fonts' faces, shadows, `cursor`, ...) or box-preserving (`box_preserving`, review 3 B1, each kind proven in Chrome with the 9-point drag runner: non-negative margins; paddings of lengths whose top and bottom are `0`; a border on the left or right side, or a top or bottom one that draws nothing (a zero width, `none`/`hidden`, no style keyword); an outline; `box-sizing`; `text-align`; a `font-size` of at least 2px (a keyword, an absolute length, `rem` ≥ 0.5, `em` ≥ 1, `%` ≥ 100); `line-height: normal`; a list marker that is no image. A vertical padding or border, a `line-height` of a number or a length (a large font's line box covers the next line), a smaller or relative-below-one `font-size`, any `var()` or `calc()` there: unknown); any other declaration's rule matches no element: each selector of its list requires a class or id (outside `:not()`/`:is()`, spelled with no escape) that no element of the program carries (`selector_names`, `ProgramScan::rules`) | a rule whose selector needs no class or id (`img`, `*`, `[data-x]`), or one the program may carry: every module's and page's class and id names (`Names`) are spelled (strings, a conditional's branches, a template whose holes sit between spaces, an object's keys, a spread of an object literal; a JSX attribute's string decoded as the compilers decode it, `&amp;`/`&#x20;`/`&nbsp;`, and split on whitespace as the compilers split a class, review 3 B2), else any (`class={props.c}`, `{...props}`, `classList.add(k)`, `className =`, a string `"class"`, the router imported; review 3 B2: an `id` key or write anywhere, `el[k] = …` or `{ [k]: … }` whose key no `const` folds, `const { className } = …`) |
| Does code write a `draggable` the scan cannot place? | every `draggable` the program's text names is a JSX attribute's name (`flags::DRAGGABLE`: the scan counts the attributes); a page naming `draggable` is unknown | `el.draggable = …`, `attr:draggable`, a string naming it |
| Does the element have a box? | no `width`/`height` attribute that sizes it (`img`, `embed`, `hr`, `pre`, `table`; a `<div>`'s maps nothing), but a positive number on a loaded `<img>` (`"120"`, `{120}`); for `true`, static text among its children, and not a `table`, `head`, `meta` or `body` | an empty element, a size of `0`, a percentage, a dynamic one |
| Does an `<img>` load? (`<img>` only) | its `src` is a `data:image/` URL, an absolute path (a PNG, GIF, SVG, WebP, JPEG or AVIF whose header gives a nonzero size: `solid_semantic::image`, each format proven in Chrome, review 3 F2) to an image file under the root or its `public/` (`ProgramScan::image`), or the default import of an image file beside the module | any other `src` (a remote URL, a prop, a missing file) |

An ancestor never makes the two states agree (review lane-a F3, Chrome): in the state where the
element is not draggable, a press on it drags the `<a href>` (a router `<A>` under any name) or
the `draggable="true"` ancestor around it; in the other, the element itself. The drag differs,
so an ancestor is no reason for silence.

**Known limit, written down per the bar:** where a rule that may decide a drag (a `position`,
a `transform`, a size, a `display`, a `pointer-events`) applies to some element of the program,
whether it covers, hides or disables this element depends on the rendered page's layout and hit
test: the content's sizes (data, fonts, the viewport), which no static fact holds. Those
programs are silent. Rules that match no element, and the reset declarations that keep every
box in place, are decided statically and do not silence (`style_rules_and_their_selectors`).

On the corpus's real `draggable={false}` rows (review 3, read by hand), what keeps the rule
silent is not a CSS rule's selector: it is the element's own run-time `src`, size, position or
state. varro's `FileTypeIcon` loads a `data:` URL that module code builds from a package's
icons and sizes it through `calc()` over custom properties its `style` computes; synkopa's
`KeysPanel` loads a URL from `import.meta.glob` and sits in a window placed at run-time
coordinates, under overlays an open dialog renders; tailory's `CardThumb` gets its `src` from
an `IntersectionObserver` and a drawn thumbnail. Each needs the page run to decide, which no
static fact holds.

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
  `spellcheck` on anything but a text field or an editing host (an ancestor whose descendants
  inherit it, an `email` input), and the ARIA states the table leaves: an ancestor, a form
  owner, the role or a native state decide (sol-pr22 P2).
- `draggable` on a tag that is no breakout tag (`button`, `a`, `section`, `label`, ...), whose
  namespace depends on its parent (#19's namespace fact will decide it).
- An element under an ancestor's `ref` that may run code or spread that is not closed (a
  writer of the ancestor's content), or with its own. A spread of a component's props
  (`{...rest}` where `rest = omit(props, ...)`: its keys are every caller's) or of a value
  another module builds (`{...styles.x()}` from a styling library) is not closed: no fact here
  reads the callers or that module.
- A value that is neither one known boolean nor an expression an operator makes one.
- In a checked file with no type layer, any value.
- Where the project may hydrate (`hydratable` not known `false`, a server that renders), an
  element behind a condition or inside a component's children or props.
