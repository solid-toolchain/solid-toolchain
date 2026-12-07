# `solid/no-browser-globals-in-server-function`

eslint-plugin-solid 0.20.1's rule of the same name (MIT): "Disallow browser-only globals inside
server functions, which run exclusively on the server". Rebuilt on the facts, narrowed to what
provably throws. No options, no fix.

## What it reports

A read of `document` in the body of a function the server-function pass extracts, where nothing
before it can stop the body:

```ts
export async function saveTitle() {
  "use server";
  return document.title; // reported: ReferenceError: document is not defined
}
```

The pass registers the body on the server and replaces it on the client; Solid's runtime calls
it there. No server runtime defines `document`, so the read throws, every time the body runs.
Only the first such read of a body can run: it throws. The message claims only that: the body
runs only on the server, and the read throws whenever it runs.

**Silent where neither build creates the function** (ruling M at the creation, #266): the body
runs when the server calls the function in process or the client's reference fetches it, and
registering it runs nothing (ruling R). So a function whose head is in code that never runs in
either build (`CheckCx::dead` at the head, both builds: after a certain throw, in a function
nothing calls or only dead code calls, in an empty array's callback) is silent: no reference
exists to call it. `crates/solid_equiv/tests/server_functions_dead.rs` runs each dead form and
its twin in both builds: in the dead forms neither SSR nor the client calls it; every twin
throws on the server. A function only the client creates (`if (!isServer)`) is reported: the
client's call fetches it and the server's body throws (the same file runs it: the client's call
is rejected with the read's error, `Internal Server Error` in production). Silent too in the
closed world on function values (M10): a generator whose result is discarded (its body never
starts), a function value replaced before its call, and a function handed to a `forEach` or a
`call` the module replaced with one that ignores its arguments; each beside a twin that runs
(iterated, not replaced), reported.

## What the host must attest

The rule reports only where the host says both premises hold; otherwise it is silent (#88):

- **The pass runs on the module.** `RenderConfig::server_directive` known and set: a project's
  `serverDirective` in `solid-check.json`, the Vite plugin's `serverFunctions` for that module, a
  compile's `serverDirective`. A project that does not say (no `serverDirective`) is not assumed
  to run one: a plain Vite SPA's `"use server"` functions stay where they are written.
- **The project attests a DOM-free server** (#291). `RenderConfig::server_installs_dom` known
  `false`, which only the project says: `"render": { "serverInstallsDom": false }` in
  `solid-check.json` (the command line's `--render`, the language server's `render` setting, a
  compile's `render.serverInstallsDom`). It reads: the server runtime defines no `document`,
  and no shim, preload, adapter or polyfill installs one on its global object. Without it the
  rule is silent. Nothing else attests it: a list of DOM shims misses the next one
  (`browser-env`, `basichtml`, `happy-dom-without-node`), and a hand-written
  `globalThis.document = …` is in no manifest, so the manifests prove no absence.

  The one check on the attestation: where the project's manifests name a known DOM installer
  or a preload (`solid_project::installs`: jsdom, happy-dom and `@happy-dom/*`, linkedom,
  global-jsdom, jsdom-global, domino in any dependency field of the root's `package.json` or
  one above it, a workspace's included; a script that preloads a module, `--require`, `-r`,
  `--import`, `--preload`, `--loader`, `NODE_OPTIONS`, an env file; `preload` in
  `bunfig.toml`, `node-options` in `.npmrc`, `NODE_OPTIONS` in `.env`), the server may install
  one whatever the project says, and the rule is silent.

  **The residual is the project's word.** An attestation that is wrong (a shim the deny-list
  does not name, a preload set by the deployment, a runtime adapter that installs a DOM) makes
  the report wrong; the rule claims only what holds where the attestation does.

## The facts it reads

| Question | Fact |
| --- | --- |
| Is this function's body what the server runs? | The pass's own sites under the host's directive (`server::extracted`, the slot `CheckCx::server_functions`): a declaration, expression or block-bodied arrow whose directive prologue holds the directive; not a method or an accessor; not nested in another; nothing where the host does not attest a pass (`RenderConfig::server_directive`) |
| Is `document` the global? | Scoping: a reference with no symbol, read (a write such as `document = x` is not; `typeof document` looks nothing up) |
| Does nothing before it stop the body? | Normal completion from the body's start (`solid_semantic::effects`): the read is the body's first evaluation not proven to complete normally. Proven: literals, function and arrow expressions, declarations of plain identifiers, `typeof` of a binding, `void`, `!`, `===`/`!==`, array and object literals without spread, `await` of a primitive literal, reads of parameters, `var`s, functions, `let`/`const` already declared and Solid's own imports, and a branch the mode facts decide. Not: a call (`await Promise.reject(1)`, a helper that throws), a member read, `await` of anything else (`await new Promise(() => {})`), a conversion, a loop, `try`, a `switch` past its first test, `typeof` of anything but a name and `delete` (their operand is not judged), a branch on runtime data, an earlier `document` read, a read of a top-level `var` or function (or, outside its block, of a function declared in a top-level block: Annex B) in a file that may be a classic script (the global object's property: an accessor may run), any read in a file with a `with` |
| Does it run in the server build? | The mode facts (`CheckCx::reach`, with the pass's sites read: `Modes::find_extracted`): `Run::Runs` only. The server runs the body whenever a reference from either build is called, so the body starts with the join of where each build creates it: `Runs` where either build creates it (a function created only under `if (!isServer)`, or under `typeof document !== "undefined"`, which the client build folds, is created by the client, which fetches it), `Never` where neither does, `Unknown` where neither build provably creates it (request data, `process.env`); then every condition in the body on the way: `typeof document` guards, `process.env`, request data are `Unknown`; code after an `isServer` exit (`@solidjs/web`) is `Never` |
| Is the function ever created? | The dead-code fact at its head (`CheckCx::dead`), in both builds: silent where both are proven dead |
| Is there no DOM shim? | The project's attestation, `server_installs_dom` (above), unless a manifest names a known installer; in the module: no reference to `global`, `globalThis` or `require`, no side-effect import, no import of a DOM installer, no `import()` |
| Is it TypeScript's? | The gate (`Ask::Rejected` on TS2304, TS2349, TS2351, TS2552, TS2584 at the token): only where TypeScript is known to accept the token, or does not check the file |

## Why only `document`

The rule claims the read throws, so the name must be absent from every runtime a Solid 2.0.4
server can run on (its `node`, `deno`, `worker` conditions). Node 26.13 and Bun 1.4.4 (run
here, with and without Node's `--localstorage-file`) define no `document`; nor do workerd or
Deno 1 and 2 (their documented globals). Every other name the plugin lists is defined somewhere (sol-pr21
P1): `window` by Deno 1, `localStorage` by Node with `--localstorage-file` and by Deno and Bun,
`location` by Deno with `--location`, `alert` by Bun, `caches` by workerd, `navigator` by all of
them. A read of those may succeed, so none is reported. The runtime a host names
(`render.serverRuntime`, which the Vite plugin fills from `ssr.target`) is a build target, not
the deployment's runtime, so it proves no other name absent. A server that installs a DOM shim
on `globalThis` (jsdom, happy-dom, linkedom) is outside the premise: the host attests there is
none, and a module whose text may install one is silent.

## What it leaves out

Silence, never a guess:

- a read after anything not proven to complete normally (a call, a member read, `await` of a
  promise, a guard on runtime data, a loop, `try`, an earlier read), or one the mode facts do not
  prove runs in the server build (any `Unknown`), or prove never runs;
- a read in a nested function or class (a callback: whether and when it runs is the callee's),
  in JSX (when the server's markup reads it is the renderer's), in the parameters (a default runs
  only without an argument), in a generator (its body runs when iterated);
- a helper the server function calls, a module-level `"use server"` file;
- a project that does not attest the pass (no `serverDirective`) or a DOM-free server (a DOM
  installer or a preload in its manifests, a workspace, the Vite plugin, a compile);
- a module naming `@solidjs/web` where the host may redirect Solid's packages (`CheckCx::solid_host`): M folds `isServer` by its specifier, so a guard on it proves nothing there;
- a file TypeScript checks when no type layer answers (the compile's own checks,
  `solid-check --no-types`): TypeScript reports TS2584 there without the DOM library.

Each is a follow-up in issue #88. One assumption stays: a direct `eval` in an enclosing sloppy
function could declare a `var document` the analysis does not see (the code is in a string).

## TypeScript

`tsc` 6.0.3, `lib: ["es2022"]`: `document` is TS2584 ("Cannot find name 'document'. Do you need
to change your target library?") at the token, so TypeScript already reports it. With the DOM
library TypeScript accepts the read (`document.title`); a call or `new` of it is TS2349/TS2351 at
the token. The gate asks those codes there and reports only on a "no".

## Runtime agreement

`crates/solid_equiv/tests/no_browser_globals_in_server_function.rs`: each probe compiled by
`transformDirectives` in server mode, bundled for Node, looked up in Solid 2.0.4's registry
(`@solidjs/web/server-functions`) and called, in production and development, with the realm's
built-ins intact and replaced (`runner/captures.cjs`). The 16 reported probes throw
`ReferenceError: document is not defined` in all 4 runs (a read after a proven prefix among
them). The operand of `typeof` or `delete` is not judged (`typeof document.title` stays silent). The 21 silent probes, the
review's reproducers among them, run to completion in all 4 runs. The 6 probes whose read
follows a prefix that never completes (#88: `await Promise.reject(1)`, a helper that throws, a
`throw`, a TDZ read, a missing global, a member of `undefined`) end with that prefix's error in
all 4 runs, never the read's.

## Corpus

| Input | Reports |
| --- | ---: |
| corpus (5,384 files), as it is | 0 (no server function reads `document`) |
| injected: `document.title;` after each `"use server"` that opens a block in the corpus's 34 files that hold one, `// @ts-nocheck`, a git root with `serverDirective` and a `package.json` that lists no DOM installer | **44** of 48 extracted sites |

The 42 injected sites not reported are 37 inside template strings of spec files (test inputs,
not code), one generator, and the 4 sites of 3 modules that call `import()` (it may load a
shim). Every report is an injected read. Without `serverDirective`, or with a DOM installer in
the `package.json`, nothing is reported.

## Cost

One walk of the module for the pass's sites (`server::extracted`, once per module), one walk to
find them again, and from each site's body start one walk in evaluation order that stops at the
first evaluation not proven to complete (`solid_semantic::effects`: each node at most once,
one hash-set lookup per identifier); the mode facts asked for a branch and per candidate (a
binary search). Cheap gates first: the name's text, the host's attestations, the module's shim
gates, the directive's text, the depth gate. Scaling shapes:
`siblings/server-function-document-reads`, `siblings/server-function-proven-prefix` and
`nesting/server-function-document-deep`, linear by counters and allocations in every workload.
