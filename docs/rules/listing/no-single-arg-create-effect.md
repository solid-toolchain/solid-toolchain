<!-- solid/no-single-arg-create-effect: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-single-arg-create-effect` | Solid's `createEffect`/`createRenderEffect` called with one argument, not a spread (`Calls::primitive`, proven: the import binding or a namespace member, from `solid-js`/`@solidjs/signals`, no alias the host forwarded touching Solid and no redirect of the project's own resolver: `CheckCx::solid_host`), where the build that runs the module throws: `solid-js` only in the client build (`CheckCx::module_build`, the host's: a compile's own `generate`, a project's with `serverRender: false` and its resolver's platform and conditions, or a project host's build fact proving the client build loads the module, `CheckCx::loads` and the `Ask::Loaded` gate; unknown is silent, a test runner's file included) and `@solidjs/signals` in either (`PrimitiveCall::package`), and the mode facts prove the call `Runs` there (`CheckCx::reach`; not in a function nothing runs, `Calls::runs`), and `executes` proves the call happens in the client build (research F1, `Needs::executes`; in the server build too where the report rests on it). Only where the coverage fact proves TypeScript does not check the file (it rejects the call, TS2554/TS2556: `report_unless_checked`); not in server-only code ([`docs/rules/no-single-arg-create-effect.md`](../../docs/rules/no-single-arg-create-effect.md)) | none |

## check-readme-facts

- `no-single-arg-create-effect`: the call graph (`Calls::primitive` with its package, `Calls::runs`, built with the host's aliases), the host's build (`module_build`, `loads`; the project's build fact through `Ask::Loaded`), the mode facts (`reach`, for a candidate only), `executes` (the client build's for every report, `Needs::executes`; the server build's for a report that rests on it), the coverage fact (`report_unless_checked`; `Ask::Checked` when unknown), server code.

## compiler-readme

| `solid/no-single-arg-create-effect` | Solid 1.x's one-function `createEffect(fn)`/`createRenderEffect(fn)`, which throws in Solid 2 (it takes a compute and an effect function): `solid-js`'s in the client build (a `generate: "dom"` compile; not `ssr`, whose `solid-js` runs it), `@solidjs/signals`' in either, where the call is proven to run (not under an `isServer` that rules it out, nor behind runtime data, nor after code that may throw, nor in a callback or a function only an unseen caller calls); only where TypeScript does not check the file (`// @ts-nocheck`; JavaScript with `checkJs: false`); no fix |

## architecture

- `solid/no-single-arg-create-effect`: Solid's `createEffect`/`createRenderEffect` called with
  one argument where that throws: a proven primitive call (`Calls::primitive`, `arity` 1) whose
  package (`PrimitiveCall::package`) throws in the build that runs the module (`solid-js` in the
  client build only, its server entry running the call; `@solidjs/signals` in either), the build
  being the host's (`RenderConfig::build`: a compile's own `generate`, a project's with no
  server render from its resolver's platform and conditions; else, in a project host, the build
  fact's proof that the client build loads the module, `CheckCx::loads` and the `Ask::Loaded`
  gate; unknown is silent, a test runner's file among them), the identity the host's too (`CheckCx::solid_host`: no bundler alias and no
  redirect of the project's own resolver, `Resolver::solid_redirects`), the call proven to run there
  by the mode facts (`CheckCx::reach`, asked for a candidate only) and by `executes` (research F1:
  `Needs::executes(Build::Client)`, the server build's asked where a report rests on it). Only where the coverage fact
  proves the file unchecked (`report_unless_checked`: TypeScript rejects the call, TS2554). No
  fix. On the shared walk (`Check::call`).

## lint-design-status

✅ shipped, narrowed to what throws and TypeScript does not report: only where the coverage fact proves the file unchecked (Solid 2.0.4's types reject the call, TS2554), only in the build the host says runs the module (`solid-js`: the client build; a compile's `generate`, a project's `serverRender: false` with its resolver's platform and conditions, or a module the project's graph proves the client build loads from a Vite `index.html`'s scripts) and where `executes` proves it runs ([`docs/rules/no-single-arg-create-effect.md`](rules/no-single-arg-create-effect.md))

## lint-design-plan

SSR entries given on the command line (`vite build --ssr`) or by a custom server (follow-up)

## lint-comparison

- [`no-single-arg-create-effect`](../rules/no-single-arg-create-effect.md): where the build that runs it throws and TypeScript does not check; the host's build or the project's build fact, the mode facts, `executes`
