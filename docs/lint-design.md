# Lint design: aligned with eslint-plugin-solid

> Status: **plan**. Linting is a proof of concept: the rule count stays at six until decided
> otherwise. This document fixes the *design* so that any rule added later, and the
> configuration around the rules, match eslint-plugin-solid's `v2-strict` (0.20.1).

## Principles

1. **Same names and configuration as eslint-plugin-solid.** A rule that exists in the plugin
   has the plugin's id (`solid/<name>`), meaning, options shape and default level. A user moving
   from `eslint-plugin-solid` (or running both) reads the same names.
2. **Built on the compiler's facts.** Rules read D4 facts, D8 summaries and, where needed, D12
   type answers; they never re-parse or re-derive what the compiler knows.
3. **Never duplicate TypeScript's check** (D12). A rule reports only what TypeScript accepts but
   is wrong for Solid. Where the plugin's rule is a TypeScript duplicate, solid-check does not
   ship it.
4. **Never duplicate the compiler.** Where the compiler already rejects or warns about
   something the plugin lints, the compiler's diagnostic is exposed under the plugin's rule id
   (so configuration and suppression use one name), not reimplemented.
5. **Precision over coverage:** zero false positives on the real apps and the corpus; every fix
   compiles and removes its diagnostic; the plugin's valid/invalid cases are ported as tests, each
   non-reported invalid case documented.

## Configuration

`solid-check.json` (and the LSP's `solid` settings) take the plugin's presets and levels:

```json
{
  "extends": "solid/v2-strict",
  "rules": { "solid/prefer-for": "off", "solid/reactivity": ["warn", { "customReactiveFunctions": ["useThing"] }] }
}
```

- Presets: `solid/recommended`, `solid/typescript`, `solid/v2`, `solid/v2-strict`, with the
  plugin's levels (`0`/`1`/`2` and `"off"`/`"warn"`/`"error"` both accepted). A preset entry for
  a rule solid-check does not ship is accepted and ignored (listed by `--list-rules` as
  "not shipped: reason").
<!-- presets:begin -->
- Default with no config: `solid/v2-strict` (before: every rule on as a warning).
- Rule options: the plugin's option names where the rule exists; unknown options are a config
  warning, not an error.
- Status: shipped (`solid_project::presets`, `solid_project::config`). The preset table lists
  every plugin rule id with its levels; a rule's level is looked up by id, and whether it runs
  by whether a rule is registered under that id, so a new rule under a plugin id needs no
  configuration change. The same configuration is read by `solid-check`, the LSP settings
  (`solid.extends`, `solid.rules`), the compiler's `check`/`checks` and the Vite plugin's
  `checks`, where `true` stays "every `v2-strict` rule as a warning" (an error fails the
  transform; a preset name opts into its errors). No shipped rule reads an option yet: the
  plugin's options are accepted and reported as unsupported.
<!-- presets:end -->

**Compatibility with eslint-plugin-solid 0.20.1, exactly.** The same: the 38 `solid/*` rule
ids; each preset's level for each of them (`solid/recommended`, `solid/typescript`, `solid/v2`,
`solid/v2-strict`, also written `plugin:solid/<name>`); a level written `0`/`1`/`2` (any JSON
number equal to one: `1.0` too) or `"off"`/`"warn"`/`"error"`, alone or as `[level, options]`;
`extends` as one preset or an array of them (a later one wins), with `rules` over them. It is
not an ESLint config, and an ESLint config's `rules` do not all carry over:

- Only `solid/*` ids: an ESLint core rule (the plugin's own configs set `"no-unassigned-vars":
  0`) is an unknown rule, a configuration error. So is an unknown `solid/` id, even at `"off"`
  (ESLint accepts that).
- `solid-check.json` takes `extends`, `rules` and its own keys (`resolve`, `builtIns`,
  `staticMarker`); any other key, such as ESLint's `settings` (the plugin's
  `settings.solid.version`), is an error. The checker always analyzes Solid 2.
- Options: no shipped rule reads one. An option key a shipped rule does not take is a warning
  and the rule still runs (ESLint rejects the configuration); a rule not shipped ignores its
  options without a word. A preset's options (`solid/typescript`'s `jsx-no-undef`
  `typescriptEnabled`) are not kept, and an entry in the language server's `solid.rules`
  replaces the file's entry, options included (ESLint keeps inherited options under a bare
  level; `--rule id=level` does keep them).
- Extensions ESLint rejects: `"warning"`, and `"0"`/`"1"`/`"2"` as strings.

## Rule map (eslint-plugin-solid 0.20.1, `v2-strict` levels)

| Plugin rule | v2-strict | solid-check | Plan |
| --- | --- | --- | --- |
| `components-return-once` | warn | ✅ shipped | — |
| `no-destructure` | error | ✅ shipped (also covers destructured prop members) | — |
| `no-react-specific-props` | error | ✅ shipped | — |
| `prefer-for` | error | ✅ shipped | — |
| `reactivity` | warn | ✅ shipped (narrow subset) | widen within zero-false-positive bar |
| `no-accessor-as-prop` | error | ✅ shipped (renamed from `uncalled-signal`; scoped to what TypeScript accepts, D12) | done |
| `validate-jsx-nesting` | error | compiler (template validation) | expose the compiler's error under this id |
| `no-invalid-server-capture` | error | compiler (server-function capture validation) | expose under this id |
| `removed-api` | error | partly compiler (removed 1.x JSX forms, build only: solid-check and the LSP do not report them yet) | expose the compiler's part to the check paths; the API part is a future rule |
| `no-unknown-namespaces` | error (off in `typescript`) | removed prefixes on native elements: the DOM and SSR builds (`solid/removed-attribute`), not solid-check or the LSP yet (the `removed-api` gap); declared/undeclared props: TypeScript (TS2322) where the name is checked | not shipped (see [below](#no-unknown-namespaces-not-shipped)) |
| `jsx-no-undef` | error | TypeScript duplicate | not shipped |
| `jsx-no-duplicate-props` | error | TypeScript duplicate (TS17001) | not shipped |
| `jsx-uses-vars` | error | ESLint scope helper | not applicable |
| `no-unassigned-vars` | error | partly TypeScript (TS2454); `ref={el}` is Solid-specific | to check |
| `event-handlers` | error | — | future rule (Solid 2 correctness) |
| `no-store-mutation-outside-setter` | error | — | future rule (correctness) |
| `no-write-in-pure-computation` | error | — | future rule (correctness) |
| `no-single-arg-create-effect` | error | — | future rule (correctness; may be a TypeScript duplicate with Solid 2 types — check) |
| `valid-use-server` | error | — | future rule (server functions) |
| `require-async-server-function` | error | — | future rule (server functions) |
| `no-browser-globals-in-server-function` | error | — | future rule (server functions) |
| `no-module-scope-reactive-primitive` | error | — | future rule (SSR correctness) |
| `no-unused-signal` | error | — | future rule (D8/D10 facts) |
| `no-boolean-enumerated-attribute` | error | — | future rule |
| `no-innerhtml` | error | — | future rule (facts fold constant HTML) |
| `jsx-no-script-url` | error | — | future rule |
| `no-restated-default-options` | error | — | future rule (style) |
| `prefer-structured-class` | error | — | future rule (style) |
| `prefer-onSettled-for-side-effects` | warn | — | future rule (heuristic in the plugin; only if it can be exact) |
| `style-prop` | warn | — | future rule (style) |
| `self-closing-comp` | warn | ✅ shipped ("no children" is the compiler's; fix ` />`, the same output; the plugin's `component`/`html` options, read from `solid-check.json` and the LSP settings) | — |
| `imports` | warn | — | future rule (style) |
| `no-react-deps`, `prefer-classlist` | off in v2 | — | not planned (obsolete in Solid 2) |
| `no-array-handlers`, `prefer-show`, `no-proxy-apis` | off | — | not planned |
| `action-yield-after-await` | not in a preset | — | not planned |

<!-- no-unknown-namespaces:begin -->
### `no-unknown-namespaces`: not shipped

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
<!-- no-unknown-namespaces:end -->

## Order, when rules are allowed again

1. Naming and configuration: the rename, presets, levels, options, compiler diagnostics under
   plugin ids. No new rule logic.
2. Solid 2 correctness rules, most valuable first.
3. Small rules; then style rules.

Each step keeps the bar above and is measured against eslint-plugin-solid on oxlint and ESLint
(`docs/real-apps/lint-comparison.md`).
