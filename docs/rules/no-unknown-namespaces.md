# `no-unknown-namespaces`: not shipped

In `v2` mode (`settings.solid.version: 2`, every preset solid-check follows) the plugin
(eslint-plugin-solid 0.20.1) reports two things. Checked on 2026-12-02 against Solid 2.0.4's
JSX types and runtime, this compiler, and `tsc` from `typescript@7.0.2`:

- **`on:`, `oncapture:`, `use:`, `attr:`, `bool:` on a native element** (`<div on:click>`,
  `<my-el use:tip>`; any event name, `on:unit-event` too). Also reported on a member-expression
  component (`<UI.Widget on:click>`), which takes the same branch.
  - **The DOM and SSR builds** reject every one, in `.jsx` and `.tsx`: `solid/removed-attribute`
    (`solid_plan::RemovedAttribute`), a compile error with the replacement named, e.g.
    "`on:click` on <div> uses the `on:` namespace, which was removed in Solid 2.0. Use a
    camelCase handler such as `onClick={handler}`…".
  - **solid-check and the LSP do not report it.** Their project check (`solid_project`: the
    compiler's analysis and its check rules) does not lower to DOM or SSR, where the error is
    raised. `solid-check` prints `0 errors` on `.jsx` and `.tsx` files with all ten forms (five
    prefixes on `<div>` and `<my-el>`), with or without the type layer; the LSP runs the same
    project check (by code path). The error shows up only when the file is built.
    This is the known gap of the `removed-api` row: exposing the compiler's removed-JSX-form
    error to the check paths (for the web targets) is that rule's work, under one public id.
    It is not a reason to ship this plugin rule, whose broad report would be a second name for it.
  - The universal renderer receives the prop as written
    (`createElement("div", { "on:click": f })`): a custom renderer may give it meaning, and the
    plugin's report there would be wrong.
  - TypeScript rejects all five on a known element (TS2322: `Property 'on:click' does not
    exist`) but accepts a hyphenated name: `<div on:unit-event={f}>` type-checks (TypeScript
    admits any hyphenated JSX attribute name). The build still rejects it.
- **A namespaced prop on a component written as a simple identifier** (`<Widget foo:bar>`:
  "Namespaced props have no effect on components"). The plugin is silent on
  `<UI.Widget foo:bar>`: its component branch tests a `JSXIdentifier` name only.
  - Whether TypeScript reports it depends on the key, not on the file being checked: TS2322 on a
    props type that does not declare the name (`<W a={1} foo:bar="x">` with `{ a?: number }`, and
    `<Dynamic component="button" on:click={f}>`). A props type that declares it
    (`(p: { "foo:bar": string })`) accepts it, and that code works: the compiler passes the key
    as written (`createComponent(Comp, { "foo:bar": … })`) and the component reads it. TypeScript
    also accepts any hyphenated name on any props type (`<W a={1} on:unit-event={f}>`).
  - Where the name is not checked (a declared key, a hyphenated name, `any` props, a file
    TypeScript does not check), the plugin's premise is not Solid 2's behaviour. A component can
    read the prop, or spread it onto a native element, where `@solidjs/web`'s `assignProp` sets
    `prop:x` as a property and other names as attributes (`setAttributeNS` for a known namespace
    such as `xlink:`, else `setAttribute`). Whether the prop has an effect depends on what
    the receiving component does with that key, often in another module, and no fact the rules
    read decides it. Reporting by name would report working code.

Known miss, in checked TSX too: `<Dynamic component="button" on:unit-event={f}>` (a hyphenated
event name through `Dynamic` with a literal native tag) type-checks, compiles without a
diagnostic in DOM and SSR, and renders a literal attribute (`<button on:unit-event="…">`); the
handler is never called (jsdom: dispatching `unit-event` calls it 0 times). The non-hyphenated
`on:click` there is TS2322. A file TypeScript does not check misses `on:click` the same way
(`.jsx`: it compiles, and solid-check reports nothing). A targeted compiler diagnostic for `Dynamic` imported from `@solidjs/web` with a literal native
tag could catch it; the broad plugin rule cannot ship for it, since it would also report working
components and custom renderers.


