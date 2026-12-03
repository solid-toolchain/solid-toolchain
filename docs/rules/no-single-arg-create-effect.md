# `no-single-arg-create-effect`

A correctness rule (`crates/solid_check/src/rules/no_single_arg_create_effect.rs`),
eslint-plugin-solid's id, `error` in `solid/v2` and `solid/v2-strict`. Built on facts: the call
graph's identities, the host's build, the mode facts (M) and the coverage fact. It reads no
syntax a fact answers: no text markers, no rule-local `isServer` walk, no pragma parser.

Solid 2.0.4's `createEffect(compute, effect)` takes a compute function and an effect function.
Called with one, the client implementation (`@solidjs/signals`, which `solid-js`'s browser entry
re-exports) throws: `createEffect(fn)` at once (`MISSING_EFFECT_FN` in development, a
`TypeError` reading `effect` of `undefined` in production), `createRenderEffect(fn)` once it has
run the compute and calls the missing effect. `solid-js`'s server entry (`dist/server.js`) does
not throw: its `serverEffect` runs the compute and calls the effect optionally.

```jsx
// view.jsx: unchecked JavaScript, in a build the host says is the client's
import { createEffect, createRenderEffect as cre } from "solid-js";
import * as S from "@solidjs/signals";
import { isServer } from "@solidjs/web";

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
| Is the callee Solid's effect? | `Calls::primitive` (`proven`: the import binding itself or a namespace member written directly, from `solid-js` or `@solidjs/signals`, not redirected by a bundler alias the host forwarded: `CheckCx::solid_host`), `arity == 1` | an alias (`const g = createEffect`), an object member, `.call`, a spread, a local re-export, an alias that may touch a Solid specifier |
| Which implementation runs it? | `PrimitiveCall::package` (new): `solid-js` has two entries, `@solidjs/signals` one | `@solidjs/web` (exports no effect) |
| Which build runs the module? | `CheckCx::module_build` (new host fact, `RenderConfig::build`) | unknown: a module may be loaded by the server build alone |
| Does the call run in that build? | `CheckCx::reach` (M): `Runs` | `Never` (an `isServer` guard, a constant test, dead code, an unreferenced declaration) and every `Unknown` (data, the environment, an entangled module, a module too deep) |
| Does anything run its function? | `Calls::runs`: not `Unrun::Unused` | a function nothing in or outside the module can run |
| Does TypeScript report it? | the coverage fact (`report_unless_checked`) | the file is checked (TS2554, TS2556 for a spread), or unknown (the type layer asked: `Ask::Checked`) |
| Is it server-only code? | `ServerOnly` | a `"use server"` function |

`solid-js`: reported on a proven client build and client `Runs`. `@solidjs/signals`: the module's
build's `Runs`, or, with the build unknown, `Runs` in both builds.

## The build that runs a module (new host fact)

`RenderConfig::build: Known<Build>` (`solid_semantic::host::{Build, Unbuilt}`), read through
`RenderConfig::module_build` / `CheckCx::module_build`, `Unknown` with its reason:

- **A compile** (the Vite plugin, the compiler's `check`/`transform`): its own output mode.
  `generate: "dom"` (and `dynamic`) is the client build: the Vite plugin compiles a module for
  the DOM only in its client environment, which resolves Solid's `browser` entries. `ssr` is the
  server build. A universal renderer's is unknown (`Unbuilt::Universal`).
- **A project** (`solid-check`, the language server): with `render.serverRender: false` in
  `solid-check.json` (and a `generate` that is not `ssr` or `universal`), every module runs in the
  build the resolver's conditions pick for `solid-js` (`Build::of_conditions`, from 2.0.4's
  `exports` order: `worker`, `browser`, `deno`, `node`, then `default`, the browser entry). So
  `--platform browser` (the default) is the client build and `--platform node` the server's
  (gate-pr23 A). Otherwise unknown: `Unbuilt::ServerRender` (a server render exists, and the
  project host does not know which modules each build loads: a helper only the server entry
  imports is the server's alone) or `Unbuilt::Unstated` (nothing said).

So the command line reports nothing unless the project says it has no server render. That is
the cost of soundness: no fact says which modules a server render loads, and markers in the
module's text (a `renderToString` import, a `.server.` path) were the old rule's guess, which
the server-only helper of gate-pr23 A defeats. Cross-module "loaded only by the server" is a
follow-up (issue linked from the PR).

## What it reports

| Input | Reports |
| --- | ---: |
| corpus (5,384 files), as it is | 0 (every call is in TypeScript, or in a project with no `render` settings) |
| the same, `render.serverRender: false` | 0 |
| injected: the corpus's 395 files that name an effect, types stripped to `.jsx` (esbuild), as one unchecked project (`checkJs: false`, a git root), `serverRender: false` | **209** in 123 files |
| the same, no `render` settings | 0 |
| the same, `serverRender: false` and `resolve.platform: "node"` | 0 |

A random sample of 12 of the 209, checked by hand: each a one-function `createEffect` (Solid 1.x
code: `createEffect(() => …)`, `s.createEffect(defer(…))`, `Solid.createEffect(…)`) of a proven
`solid-js` import, in a component's or a function's body that M proves runs in the client
build. Under Solid 2.0.4 each throws when it runs. Of the 219 one-argument calls a textual scan
finds, the 10 left silent are M's `Unknown`: a `<For>` child callback, an `ErrorBoundary`'s
`fallback`, a loop body, code after a `return` on runtime data, and a guard on another package's
`isServer` (`@tanstack/router-core`).

## Runtime agreement

`crates/solid_equiv/tests/no_single_arg_create_effect.rs`: 20 probes, each rendered under a
root and flushed, compiled by this compiler for the DOM (fresh and hydratable, jsdom, Solid's
browser entries) and SSR (Node, the server entries), in production and development; and each
against its twin with the effect filled in the harness's scenarios (DOM, SSR, the client
hydrating the server's HTML; production). The rule's verdict under a client build, a server
build and an unknown build must be the probe's, and a report in a build a throw there: the
reported shapes (direct, alias, namespace with parentheses and an optional call, the helper the
render calls, the `!isServer` branch, after a server return, `@solidjs/signals` in both builds
and in each `isServer` branch), the silent ones that do not throw (the named, aliased and
namespace `isServer` guards, an early client return, a constant test, a function nothing runs)
and the documented false negatives that do (a one-element spread, a `const` alias).

## False negatives (by design)

- Every file TypeScript checks (TS2554/TS2556), and JavaScript whose coverage is unknown.
- Every module whose build the host does not say (above).
- Every call M does not prove `Runs`: behind runtime data, a namespace `isServer`
  (`web.isServer`), `import.meta.env.SSR` and other bundler flags (issue #74), inside a
  component's children or props.
- A callee the call graph does not prove: a `const` alias, an object member, `.call`, a computed
  member, a local re-export; a spread argument.
- `createEffect()` with no argument (the plugin does not count it either).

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
