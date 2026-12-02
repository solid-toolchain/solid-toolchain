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
| `removed-api` | error | partly compiler (removed 1.x JSX forms); API part ✅ shipped (where TypeScript does not reject it under Solid 2's types) | expose the compiler's part |
| `no-unknown-namespaces` | error (off in `typescript`) | to check: compiler / TypeScript | expose or skip |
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

## Order, when rules are allowed again

1. Naming and configuration: the rename, presets, levels, options, compiler diagnostics under
   plugin ids. No new rule logic.
2. Solid 2 correctness rules, most valuable first.
3. Small rules; then style rules.

Each step keeps the bar above and is measured against eslint-plugin-solid on oxlint and ESLint
(`docs/real-apps/lint-comparison.md`).
