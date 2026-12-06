# `no-single-arg-create-effect`

A correctness rule (`crates/solid_check/src/rules/no_single_arg_create_effect.rs`),
eslint-plugin-solid's id, `error` in `solid/v2` and `solid/v2-strict`. Built on facts: the call
graph's identities, the host's build, the mode facts (M), `executes` (research F1) and the
coverage fact. It reads no
syntax a fact answers: no text markers, no rule-local `isServer` walk, no pragma parser.

Solid 2.0.4's `createEffect(compute, effect)` takes a compute function and an effect function.
Called with one, the client implementation (`@solidjs/signals`, which `solid-js`'s browser entry
re-exports) throws: `createEffect(fn)` at once (`MISSING_EFFECT_FN` in development, a
`TypeError` reading `effect` of `undefined` in production), `createRenderEffect(fn)` once it has
run the compute and calls the missing effect. `solid-js`'s server entry (`dist/server.js`) does
not throw: its `serverEffect` runs the compute and calls the effect optionally.

```jsx
// view.jsx: unchecked JavaScript, in a build the host says is the client's (each line in a
// module of its own: a reported call throws, and nothing after it runs)
import { createEffect, createRenderEffect as cre } from "solid-js";
import * as S from "@solidjs/signals";
import { isServer } from "@solidjs/web";
function track() {}

createEffect(() => console.log(count()));    // reported
cre(() => update(count()));                  // reported (render effect message)
S.createEffect(track);                       // reported (any build: one implementation)
if (!isServer) createEffect(track);          // reported: the client build runs it

createEffect(() => count(), (v) => log(v));  // fine
createEffect(...fns);                        // silent: a spread may pass two
if (isServer) createEffect(track);           // silent: the client build never runs it
if (props.ready) createEffect(track);        // silent: runtime data may skip it
```

The messages follow the plugin's two (`createEffect` / `createRenderEffect`). There is no fix:
the split between what to track and what to do is the author's.

## The decision, fact by fact

| Question | Fact | Silent when |
| --- | --- | --- |
| Is the callee Solid's effect? | `Calls::primitive` (`proven`: the import binding itself or a namespace member written directly, from `solid-js` or `@solidjs/signals`, not redirected by anything the host knows: `CheckCx::solid_host`, below), `arity == 1` | an alias (`const g = createEffect`), an object member, `.call`, a spread, a local re-export, a bundler alias that may touch a Solid specifier, a Solid specifier the project's own resolver sends elsewhere |
| Which implementation runs it? | `PrimitiveCall::package` (new): `solid-js` has two entries, `@solidjs/signals` one | `@solidjs/web` (exports no effect) |
| Which build runs the module? | `CheckCx::module_build` (new host fact, `RenderConfig::build`, `Host::test_module`) | unknown, with its reason (`Unbuilt`): a module may be loaded by the server build alone, a test runner's file, a universal renderer's output, a platform and conditions that disagree |
| Does the call run in that build? | `CheckCx::reach` (M): `Runs` | `Never` (an `isServer` guard, a constant test, dead code, an unreferenced declaration) and every `Unknown` (data, the environment, an entangled module, a module too deep) |
| Does anything run its function? | `Calls::runs`: not `Unrun::Unused` | a function nothing in or outside the module can run |
| Does the call really happen in the client build? | `executes` (research F1: the rule declares `Needs::executes(Build::Client)`; `CheckCx::push` drops every report not `Exec::Proven` at the call's span) | anything before the call, or its own callee and argument, that may complete abruptly (#253: a caught IIFE that throws; a helper that throws, an undeclared or TDZ argument, an earlier one-function effect); a function no entry is proven to invoke (a callback, a direct call of a local function, an exported function that is not a component); where the renderer defers it; in a loop or a `catch` clause |
| ... and in the server build, where the report rests on it? | `CheckCx::executes(span, Build::Server)` (`@solidjs/signals` in a server build, or with the build unknown) | as above, in the server build |
| Does TypeScript report it? | the coverage fact (`report_unless_checked`) | the file is checked (TS2554, TS2556 for a spread), or unknown (the type layer asked: `Ask::Checked`) |
| Is it server-only code? | `ServerOnly` | a `"use server"` function |

`solid-js`: reported on a proven client build and client `Runs`. `@solidjs/signals`: the module's
build's `Runs`, or, with the build unknown, `Runs` in both builds. Either way only where
`executes` proves the client build runs the call, and the server build too where the report rests
on it: a call only the server build runs is never reported.

## Whose `solid-js` it is (`CheckCx::solid_host`)

The host's premise is Solid 2.0.4. A redirect the host knows of leaves no identity proven, and
the rule (with every rule that reads `Calls::primitive`) is silent:

- **A compile**: the bundler's aliases the host forwarded (`render.aliases`,
  `Host::of_bundler`).
- **A project** (`solid-check`, the language server): what its own resolver says of the Solid
  specifiers written in the file (`Resolver::solid_redirects`, asked once per file through
  `Host::redirects`, one resolution per directory and config). A specifier is redirected when
  - a `tsconfig.json`/`jsconfig.json` `paths` pattern matches it, or a `baseUrl` holds a file
    or directory of that name, in any config at or above the file or one such a config
    references or extends (a bundler applies the mapping whichever config TypeScript reads for
    the file); or
  - the resolver's answer is not a file of that package as installed
    (`node_modules/<name>/…`, under a manifest of that name): a workspace package or a linked
    directory of that name, another package installed under it (`"solid-js": "npm:other"`), a
    `browser` field's replacement.

  A package that is not installed keeps the premise. Kept per file in the persistent cache (an
  entry records the answer it was computed under) and recomputed when a config changes
  (`--watch`, the editor).

A `paths` alias that sends `solid-js` to a compatibility module whose `createEffect` takes one
function does not throw (opus-pr23-r2 B1, executed), and is not reported.

## The build that runs a module (new host fact)

`RenderConfig::build: Result<Build, Unbuilt>` (`solid_semantic::host::{Build, Unbuilt}`), read
through `RenderConfig::module_build` / `CheckCx::module_build`, unknown with its reason:

- **A compile** (the Vite plugin, the compiler's `check`/`transform`): its own output mode.
  `generate: "dom"` is the client build: the Vite plugin compiles a module for the DOM only in
  its client environment, which resolves Solid's `browser` entries. `ssr` is the server build.
  A universal renderer's is unknown, and a `dynamic` compile's with it (`Unbuilt::Universal`:
  where the output runs is the renderer's).
- **A project** (`solid-check`, the language server): with `render.serverRender: false` in
  `solid-check.json` and a DOM output, every module runs in the build the resolver's platform
  and listed conditions pick for `solid-js` (`Build::of_resolution`, from 2.0.4's `exports`
  order: `worker`, `browser`, `deno`, `node`, then `default`, the browser entry):

  | `resolve` | Build | As executed (Node 26, Bun 1.4, esbuild) |
  | --- | --- | --- |
  | browser (the default), or conditions that name no runtime (`development`) | client | a browser bundle loads `dist/solid.js` |
  | any platform, `worker` listed | server | `worker` is first in `exports` |
  | any platform, `browser` listed (no `worker`) | client | `node --conditions=browser` loads `dist/solid.js` too |
  | `node`, with or without conditions | server | Node resolves with `node` whatever `--conditions` adds: `--conditions=development` alone is `dist/server.dev.js` (opus-pr23-r2 B2) |
  | browser, with `node`, `deno`, `bun` or another runtime's condition and no `browser` | unknown (`Unbuilt::Conditions`) | a browser bundler adds `browser`, which wins; the runtime named loads the server entry |

  Otherwise unknown: `Unbuilt::ServerRender` (a server render exists, and the project host does
  not know which modules each build loads: a helper only the server entry imports is the
  server's alone), `Unbuilt::ServerOutput` (`generate: "ssr"`), `Unbuilt::Universal`
  (`"universal"`, `"dynamic"`) or `Unbuilt::Unstated` (nothing said).
- **A project's module graph** (`solid-check`, the language server, where the build is
  otherwise unknown: `Unbuilt::Unstated`, `Unbuilt::ServerRender`): the build fact
  (`solid_project::builds`, `Ask::Loaded`) proves which builds load the module, from the
  builds' entries over the imports every bundler keeps, read from a Vite app's own
  configuration: the one default-named `vite.config.*` of a directory whose `package.json`
  scripts run `vite` there (read as a shell splits them: no `cd`, `--dir`, `--filter`, `-C` before it, no other root or config; a command-line `--ssr` replaces the config's SSR entry), its default export an object literal (alone or in `defineConfig`
  from `vite`), read as written, never run, with no `root`, no `resolve` touching a Solid
  specifier, and no plugin but Solid's (not in `start` mode, its options plain data), `vite-tsconfig-paths` and Tailwind's (with no argument). The client build
  loads each `<script type="module" src>` of the `index.html` beside the config as Vite parses
  it (raw-text and RCDATA content is no markup; a public file of that path wins), unless the
  config moves the app type or the client inputs, and what it imports; the server build, the
  SSR entries the config names (`build.ssr: "<entry>"`, `build.ssr: true` with a literal
  `rollupOptions.input`, or `environments.ssr.build`'s input) that call `@solidjs/web`'s
  `renderToString` or `renderToStream` at their top level or in a function they export. Only
  imports that load the target under every host are followed (a relative specifier that names
  one file, or an alias every host maps to one; a binding a live value position uses, so no
  TypeScript elision or tree-shaking drops it; a literal `import()` only where the module's
  evaluation runs it, never in a callback, a handler or a branch): a module an unresolved or
  conditional edge alone reaches (an `import()` of a template or in an event handler, a
  workspace package) stays unknown, and silent. `solid-js` is reported where the client build
  is proven to load the module; `@solidjs/signals` where a build M proves runs the call is.
- **A test runner's file** (a project's, by its path: `*.test.*`, `*.spec.*`, `__tests__/`,
  `test/`, Node's, Bun's and Deno's default names; `Host::test_module`): unknown
  (`Unbuilt::TestRunner`). The runner's environment picks the entry (Vitest's
  `environment: "node"` resolves Solid's server entries, `jsdom` the browser's), and the
  project host reads no runner's configuration. The Vite plugin's compiles know their build.

So the command line and the editor report `solid-js` in a module the build fact proves the
client build loads, and everywhere when the project says it has no server render:

```jsonc
// solid-check.json
{ "render": { "serverRender": false } }
```

Markers in the module's text (a `renderToString` import, a `.server.` path) were the old rule's
guess, which the server-only helper of gate-pr23 A defeats: the build fact proves the client
build loads a module from its entries instead, and never claims a module is the server's
alone, so that helper stays silent (`a_vite_ssr_app_s_module_is_the_client_build_s`).

## What it reports

| Input | Reports |
| --- | ---: |
| corpus (5,384 files), as it is | 0 (every call is in TypeScript, or in a project with no `render` settings) |
| the same, `render.serverRender: false` | 0 |
| injected: the corpus's 394 files that name an effect, types stripped to `.jsx` (esbuild), as one unchecked project (`checkJs: false`, a git root), `serverRender: false` | **169** in 117 files |
| the same, no `render` settings | 0 |
| the same, `serverRender: false` and `resolve.platform: "node"` | 0 |
| the same, `serverRender: false`, `resolve.platform: "node"` and `resolve.conditions: ["development"]` | 0 |

Before the test runner's files were set apart the injected project had 209 reports in 123
files: the 40 no longer reported are all in `*.test.jsx` files and `test/` directories
(solid-primitives 33, solid-devtools 7), whose build is the runner's environment.

A random sample of 12 of the 209, checked by hand: each a one-function `createEffect` (Solid 1.x
code: `createEffect(() => …)`, `s.createEffect(defer(…))`, `Solid.createEffect(…)`) of a proven
`solid-js` import, in a component's or a function's body that M proves runs in the client
build. Under Solid 2.0.4 each throws when it runs. Of the one-argument calls a textual scan
finds outside test files, the ones left silent are M's `Unknown`: a `<For>` child callback, an
`ErrorBoundary`'s `fallback`, a loop body, code after a `return` on runtime data, and a guard on
another package's `isServer` (`@tanstack/router-core`).

No file of the corpus redirects a Solid specifier (72 configs have `paths` or `baseUrl`, none
matches one; no package is installed), so the identity fact changes nothing there. With an
alias injected at the corpus's root (`"paths": { "solid-js": ["./compat.js"] }`, and the same
for `@solidjs/web` and `@solidjs/signals`), the rules that read a Solid identity fall silent
(`solid/no-unused-signal`: 48 to 0; `solid/prefer-structured-class`: 1 to 0) and no rule
reports anything new.

## Runtime agreement

`crates/solid_equiv/tests/no_single_arg_create_effect.rs`: 51 probes, each rendered under a
root and flushed, compiled by this compiler for the DOM (fresh and hydratable, jsdom, Solid's
browser entries) and SSR (Node, the server entries), in production and development; and each
against its twin with the effect filled in the harness's scenarios (DOM, SSR, the client
hydrating the server's HTML; production). The rule's verdict under a client build, a server
build and an unknown build must be the probe's, and a reported call throws whenever that build
runs it: the reported shapes (direct, alias, namespace with parentheses and an optional call,
the `!isServer` branch, `@solidjs/signals` in both builds, a local component a native element
or a `<template>` holds, a JSX value never mounted), the silent ones that do not throw (the
named, aliased and namespace `isServer` guards, an early client return, a constant test, a
function nothing runs; #253 and the review bank's S2, S3, S8 and S9 shapes: after a caught
throw, IIFE or helper that throws, a break, an argument that throws; an arrow never called, an
empty array's callback, `<Show when={false}>`; a function value replaced before the call; an own
`forEach` or `call`) and the documented false negatives that do (a one-element spread, a
`const` alias, the helper the render calls, after a server return, a one-element signal
pattern, a called arrow, a one-element array's callback, `call`, `@solidjs/signals` in the
server's branch).

A report says the call **runs**, and throws there (`executes`): code the build never reaches at
run time (a function only a dead branch calls, a generator nobody iterates, a callback, a handler
never fired) is not reported.

The project host's premises are executed there too: `the_project_s_build_is_the_entry_tools_load`
(20 platform and condition rows, each loaded by Node, by Bun when installed, and bundled by
esbuild for the browser, for Node and with exactly the listed conditions: 68 runs) and
`a_redirected_solid_is_not_reported` (the `paths` alias and its siblings, bundled for the
browser: none throws, none is reported; the controls throw and are reported).

## False negatives (by design)

- Every file TypeScript checks (TS2554/TS2556), and JavaScript whose coverage is unknown.
- Every module whose build the host does not say (above): in a project, every module the build
  fact does not prove a build loads (no Vite `index.html` or SSR entry it can read from the
  config as written, an unresolved or dropped import on the way), until
  `render.serverRender: false` is set; and every test runner's file.
- Every file whose Solid specifiers the project's resolver sends elsewhere, or may (a `paths`
  wildcard such as `"*"` matches them all).
- Every call M does not prove `Runs`: behind runtime data, a namespace `isServer`
  (`web.isServer`), `import.meta.env.SSR` and other bundler flags (issue #74), inside a
  component's children or props.
- A callee the call graph does not prove: a `const` alias, an object member, `.call`, a computed
  member, a local re-export; a spread argument.
- `createEffect()` with no argument (the plugin does not count it either).
- Every call `executes` does not prove runs in the client build (research F1): in a function no
  entry invokes (a callback, `createRoot`'s included; a direct call of a local function; an
  exported function that is not component-shaped: whether it runs is an unseen caller's); after
  anything not on its list of what completes (a one-element signal pattern `const [n] =
  createSignal()`, a member read, a call of another module's function); a spread argument (the
  array's iterator, a built-in the module may replace); a call only the server build runs
  (`@solidjs/signals` under `isServer`).

## Cost

One argument and no spread first; a file whose pragma or dialect makes TypeScript check it
returns. Then a hash lookup in the call graph (computed once per module). Only a proven
candidate asks the host's build (a field), the mode facts (computed once per module, then a
binary search) and, last, the file's coverage. Scaling catalog (`crates/solid_scaling`):
`siblings/single-arg-effects@nocheck` (many calls, four kinds),
`siblings/single-arg-effects-is-server@nocheck` (each under `isServer` tests M folds),
`nesting/single-arg-effects-deep-is-server@nocheck` (an `&&` chain of n levels, a call at each)
and `siblings/single-arg-effect-aliases@nocheck` (n aliases and namespaces): linear by counters
and allocations under every workload; the check workload's project says it has no server render
and resolves for the browser, so the rule runs to its end there.
