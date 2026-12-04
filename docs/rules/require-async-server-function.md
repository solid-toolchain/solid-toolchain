# `require-async-server-function`

`solid/require-async-server-function` (eslint-plugin-solid 0.20.1's rule, `v2`/`v2-strict`:
error) reports a `"use server"` function that is not `async` while none of its `return`s gives a
Promise (`crates/solid_check/src/rules/require_async_server_function.rs`). Report only, no fix.

## What Solid 2.0.4 does with a non-`async` server function

Held to the runtime by `crates/solid_equiv/tests/require_async_server_function.rs`: each probe
is compiled by `transformDirectives` for both builds, and its function is called as an app
calls it. On the server, that is the exported reference in process, in a request event, and the
registered function. On the client, it is the reference, over the server's own HTTP handler.

| Probe | Server reference | Registry | Client reference |
| --- | --- | --- | --- |
| `return n + 1` (reported) | `2` | `2` | Promise → `2` |
| `getCount(n).toFixed(1)` in a caller | `"2.0"` | — | throws `toFixed is not a function` |
| `return Promise.resolve(n + 1)` (silent) | Promise → `2` | Promise → `2` | Promise → `2` |
| `async`, `return n + 1` (silent) | Promise → `2` | Promise → `2` | Promise → `2` |
| reported, server `transformDirectResult: v => Promise.resolve(v)` | Promise → `2` | `2` | Promise → `2` |
| reported, client `responseHandler.intercept: () => 7` | `2` | `2` | `7`, synchronously |
| reported, `Number.prototype.then` replaced | (the runtime calls `then`) | | Promise |

So a non-`async` server function works for callers that `await` it. What differs is the
call's result: by default, the server's in-process call returns the value and the client's
returns a Promise of it. TypeScript types the source declaration, so it types both as the value
and accepts a caller that uses it directly, which then throws in the browser. The rule is the
contract half of that: it flags the declaration whose `return`s can never be the Promise the
client receives. It does not prove that a caller misuses the value. The message states only
what is always true. It says what the code is (not `async`, and no `return` gives a Promise),
and what the client's call returns under the **default** runtime. Both runtimes can be
configured, as the table shows, so the message makes no claim about the server's side.

## What it reports

- Only a function the server-function pass extracts under the host's directive
  (`CheckCx::server_functions`, the pass's own sites). Nothing happens where the host runs no
  pass (`serverDirective`), and nothing in a module-level `"use server"` file.
- The function must not be `async`, must not be a generator, and must have at least one
  `return <value>`.
- Every `return` of its own body must give a value that is never a Promise, whatever the
  program has replaced. These values qualify:
  - literals, except regular expressions;
  - templates;
  - the results of unary, binary and update operators;
  - unbound `undefined`, `NaN` and `Infinity`;
  - array literals;
  - object literals with no spread, no computed key, and no `then` or `__proto__` key;
  - `&&`, `||`, `??`, `? :` and `,` over values of these kinds.

  A bare `return;` counts as `undefined`.
- **Not TypeScript's:** TypeScript rejects `return 1` against an expected `Promise` return type
  (TS2322). So the rule reads only functions that have no expected return type. That means a
  function declaration, or a variable's direct initializer, with no written return type, no
  variable type, no overload signatures, and no JSDoc type tag (`@type`, `@return`,
  `@satisfies`, `@overload`) anywhere in the module. TypeScript then infers the return type
  from the same `return`s the rule read.
- Nothing is reported where a redirect of Solid's packages may apply (`CheckCx::solid_host`),
  because the generated reference imports `@solidjs/web/server-functions`.
- **No fix.** Adding `async` turns a synchronous throw into a rejection: a caller's `try`
  around an un-awaited call stops catching it (sol-pr15 P1). It also turns the server's
  in-process value into a Promise for every caller. Neither change is equivalent.

## What it leaves out (follow-ups, #93)

- Returns of unknown type, such as `return db.count` or `return user.name`. The rule never asks
  the type layer: an inferred `number` may come from a branch that `isServer` removes, or from
  an erased callback type (sol-pr15 P1).
- Functions TypeScript gives an expected type: written return types, typed variables, inline
  arguments (`query(() => …)`), object properties, `export default () => …`, overloads, and
  JSDoc.
- Module-level `"use server"` files.
- Functions with no `return <value>`, such as `void` actions.

## Results

- **Corpus** (5,384 files, 56 hold the directive): 3 reports, all true, all in solid-start's
  `apps/tests`:
  - `return typeof getServerFunctionMeta()?.id`;
  - `return false` after a loop;
  - `return false` in a `catch`.

  Each one's only caller `await`s it, so these apps work. The reports show the contract
  mismatch, not a crash.
- **Cost:** one substring search per module, then one walk of the module only when the
  directive's text appears. Operands are read through a worklist (no recursion). The unit test
  `linear` checks many sites and many `return`s with the work counter.
