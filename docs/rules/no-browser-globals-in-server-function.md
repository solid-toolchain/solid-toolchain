# `solid/no-browser-globals-in-server-function`

eslint-plugin-solid 0.20.1's rule of the same name (MIT): "Disallow browser-only globals inside
server functions, which run exclusively on the server". Rebuilt on the facts, narrowed to what
provably throws. No options, no fix.

## What it reports

A read of `document` directly in the body of a function the server-function pass extracts,
where it runs whenever the function is called:

```ts
export async function saveTitle() {
  "use server";
  return document.title; // reported: ReferenceError: document is not defined
}
```

The pass registers the body on the server and replaces it on the client; Solid's runtime calls
it there. No server runtime defines `document`, so the read throws.

## The facts it reads

| Question | Fact |
| --- | --- |
| Is this function's body what the server runs? | The pass's own sites under the host's directive (`server::extracted`, the slot `CheckCx::server_functions`): a declaration, expression or block-bodied arrow whose directive prologue holds the directive; not a method or an accessor; not nested in another; nothing where the host runs no pass (`RenderConfig::server_directive`) |
| Is `document` the global? | Scoping: a reference with no symbol, read (a write such as `document = x` is not), not the operand of `typeof` or `delete` |
| Does the read run whenever the body runs? | The mode facts in the server build (`CheckCx::reach`): `Run::Runs` only. `typeof document` guards, `process.env`, request data, loops, `catch` bodies are `Unknown`; code after an `isServer` exit (`@solidjs/web`) is `Never` |
| Is it TypeScript's? | The gate (`Ask::Rejected` on TS2304, TS2349, TS2351, TS2552, TS2584 at the token): only where TypeScript is known to accept the token, or does not check the file |

## Why only `document`

The rule claims the read throws, so the name must be absent from every runtime a Solid 2.0.4
server can run on (its `node`, `deno`, `worker` conditions). Node 26.13 and Bun 1.4.4 (run
here, with and without Node's `--localstorage-file`) define no `document`; nor do workerd or
Deno 1 and 2 (their documented globals). Every other name the plugin lists is defined somewhere (sol-pr21
P1): `window` by Deno 1, `localStorage` by Node with `--localstorage-file` and by Deno and Bun,
`location` by Deno with `--location`, `alert` by Bun, `caches` by workerd, `navigator` by all of
them. A read of those may succeed, so none is reported. A server that installs a DOM shim on
`globalThis` (jsdom, happy-dom, linkedom) is outside the premise; a module whose text names
`globalThis` or `global.` is silent.

## What it leaves out

Silence, never a guess:

- a read the mode facts do not prove runs (any `Unknown`: a `typeof` guard, request data, the
  environment), or prove never runs;
- a read in a nested function or class (a callback: whether and when it runs is the callee's),
  in a `try` statement (a `catch` may handle it), in JSX (when the server's markup reads it is
  the renderer's), in the parameters (a default runs only without an argument), in a generator
  (its body runs when iterated);
- a helper the server function calls, a module-level `"use server"` file;
- a module naming `@solidjs/web` where the host may redirect Solid's packages (`CheckCx::solid_host`): M folds `isServer` by its specifier, so a guard on it proves nothing there;
- a file TypeScript checks when no type layer answers (the compile's own checks,
  `solid-check --no-types`): TypeScript reports TS2584 there without the DOM library.

Each is a follow-up in issue #88.

## TypeScript

`tsc` 6.0.3, `lib: ["es2022"]`: `document` is TS2584 ("Cannot find name 'document'. Do you need
to change your target library?") at the token, so TypeScript already reports it. With the DOM
library TypeScript accepts the read (`document.title`); a call or `new` of it is TS2349/TS2351 at
the token. The gate asks those codes there and reports only on a "no".

## Runtime agreement

`crates/solid_equiv/tests/no_browser_globals_in_server_function.rs`: each probe compiled by
`transformDirectives` in server mode, bundled for Node, looked up in Solid 2.0.4's registry
(`@solidjs/web/server-functions`) and called, in production and development, with the realm's
built-ins intact and replaced (`runner/captures.cjs`). The 9 reported probes throw
`ReferenceError: document is not defined` in all 4 runs. The 11 silent probes, the review's
reproducers among them, run to completion in all 4 runs.

## Corpus

| Input | Reports |
| --- | ---: |
| corpus (5,384 files), as it is | 0 (no server function reads `document`) |
| injected: `document.title;` after each `"use server"` that opens a block in the corpus's 34 files that hold one, `// @ts-nocheck`, a git root | **48** of 48 extracted sites |

The 38 injected sites not reported are 37 inside template strings of spec files (test inputs,
not code) and one generator. Every report is an injected read.

## Cost

One walk of the module for the pass's sites (`server::extracted`, once per module), one walk
for the reads, the mode facts asked per candidate (a binary search). Cheap gates first: the
name's text, the directive's text, the host's directive, the depth gate. Scaling shapes:
`siblings/server-function-document-reads` and `nesting/server-function-document-deep`, linear by
counters and allocations in every workload.
