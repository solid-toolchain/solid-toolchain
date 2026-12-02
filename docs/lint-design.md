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
  "not shipped: reason"), so a plugin config can be pasted in.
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
| `removed-api` | error | partly compiler (removed 1.x JSX forms) | expose the compiler's part; the API part is a future rule |
| `no-unknown-namespaces` | error (off in `typescript`) | compiler (`solid/removed-attribute`) on native elements; TypeScript duplicate (TS2322) on components | not shipped (see [below](#no-unknown-namespaces-not-shipped)) |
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
| `self-closing-comp` | warn | — | future rule (style) |
| `imports` | warn | — | future rule (style) |
| `no-react-deps`, `prefer-classlist` | off in v2 | — | not planned (obsolete in Solid 2) |
| `no-array-handlers`, `prefer-show`, `no-proxy-apis` | off | — | not planned |
| `action-yield-after-await` | not in a preset | — | not planned |

<!-- no-unknown-namespaces:begin -->
### `no-unknown-namespaces`: not shipped

In `v2` mode (`settings.solid.version: 2`, every preset solid-check follows) the plugin reports
two things. Checked against Solid 2.0.4, this compiler and `tsc` on 2026-12-02:

- **`on:`, `oncapture:`, `use:`, `attr:`, `bool:` on a native element.** The compiler already
  rejects every one: `solid/removed-attribute`, a compile error in the DOM and SSR transforms
  (`solid_plan::RemovedAttribute`) with the replacement named, e.g. "`on:click` on <div> uses the
  `on:` namespace, which was removed in Solid 2.0. Use a camelCase handler…". That covers custom
  elements (`<my-el on:click>`) and every dialect. solid-check, the LSP and the compile all report
  it already, and the file does not compile, so a lint id there would be a second name for an
  error that cannot be turned off. A universal renderer gets the attribute as a prop by design,
  and the plugin's report there would be wrong. TypeScript also rejects these names under Solid
  2's JSX types (TS2322: `Property 'on:click' does not exist`).
- **Any namespaced prop on a component** ("Namespaced props have no effect on components").
  - In a file TypeScript checks, it rejects the name unless the props type is `any` or has an
    index signature that admits it (TS2322 on `Component<{ a?: number }>`, and on
    `<Dynamic component="div" on:click>`), so the rule would duplicate it.
  - Where TypeScript does not check, the plugin's premise is not Solid 2's behaviour. The
    compiler passes the prop as written (`createComponent(Comp, { "foo:bar": 1 })`). A component
    can read it. Spread onto a native element, `@solidjs/web`'s `assignProp` sets `prop:x` as a
    property, and the other names as literal attributes. Whether it has an effect is a fact
    about the component's body, often in another module, which no fact the rules read decides.
    Reporting by name would report working code.

Known miss: `<Dynamic component="div" on:click={f}>` (a literal native tag) in a file TypeScript
does not check renders a literal `on:click` attribute, the compiler's removed form at runtime,
and nothing reports it.
<!-- no-unknown-namespaces:end -->

## Order, when rules are allowed again

1. Naming and configuration: the rename, presets, levels, options, compiler diagnostics under
   plugin ids. No new rule logic.
2. Solid 2 correctness rules, most valuable first.
3. Small rules; then style rules.

Each step keeps the bar above and is measured against eslint-plugin-solid on oxlint and ESLint
(`docs/real-apps/lint-comparison.md`).
