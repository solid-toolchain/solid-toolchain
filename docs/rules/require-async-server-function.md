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
| `Number.prototype.then` replaced (silent: a write through a built-in prototype) | (the runtime calls `then`) | | Promise |
| `return { a: n, m() {} }` (silent, #287 P-1) | `{ a: 1, m }` | `{ a: 1, m }` | rejects: "could not be encoded" |
| `return [n, () => 2]`, a getter giving a function, a symbol, a class instance (silent) | the value | the value | rejects |
| `x.m = () => 1; return { x }`, through an alias, through `arguments`, a default (silent) | the value | the value | rejects |
| `return { a: n, b: [-0, 1n, NaN, , "x", undefined], c: { … then: true } }` (reported) | the value | the value | Promise → the value |
| ``return [x, { y, z: `${y}` }, x && y, y > 1 ? x : 0]`` (reported) | the value | the value | Promise → the value |
| `return { x }`, called with a `Blob` (reported; the residual) | `{ x }` | | rejects |
| rich arguments, `f(o, o)`: `b.m = () => 1; return [a]`, `b.o.m`, a destructured or rest sibling, `g(b)` (silent) | the value | the value | rejects |
| rich arguments, `f(o, o)`: `if (!b) return 0; return [a, b > 1]` (reported) | the value | the value | Promise → the value |
| `return "\uFEFFx"`, `return "a\uD800"` (silent) | the string | the string | Promise → `"x"`, `"a\uFFFD"` |
| `return { s: "a\uD800", t: ["\uFEFFx"] }` (reported) | the value | the value | Promise → the value |
| `return "\uFEFF" + "a,b\n" + n`, ``return `${""}\uFEFFx` ``, `return "a\uD800" + n` (silent) | the string | the string | Promise → another string |
| ``return "a,b" + "\uFEFF" + n + `${n}\uFEFF` `` (reported) | the string | the string | Promise → the string |
| rich arguments, `f(o, o)`, `Object.prototype.valueOf` replaced to write: `if (b > 1) return 0; return [a]` (silent) | the value | the value | rejects |
| ``return `${"\uFEFF"}x` ``, ``return `a${"\uD800"}` ``, `return "" + (n ? "\uFEFF" : "") + "x"`, `return "a" + (n && "\uD800")`, `return ["\uFEFF"] + "x"` (silent) | the string | the string | Promise → another string |
| ``return `a${"\uFEFF"}` ``, `return "a" + (n ? "\uFEFF" : "") + ["\uFEFF", 1]` (reported) | the string | the string | Promise → the string |
| a class's static `toString`, an assignment's value or an assigned object's `toString` in a top-level string (silent) | the string | the string | Promise → another string |
| `Array.prototype.join` replaced, `return ["q7", n] + "x"`; `Array.prototype.toJSON` defined, `return [4242]`; `toJSON` through `Reflect.get`, `return [x]` (silent) | the value | the value | Promise → another value |
| `toString` replaced through `Reflect.get(Array, "prototype")`, `valueOf` through `__lookupGetter__("__proto__")` (rich), a parameter read by `>` (silent) | the value | the value | rejects |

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
  pass (`serverDirective`).
- In a module-level `"use server"` file (RASF-1, #93), the functions its exports register
  (`CheckCx::server_module`, the pass's own export trace): a top-level function declaration,
  exported in place or by a specifier (renamed too), and a top-level declarator's initializer
  that is a function written directly, traced through an alias (`const g = () => {…}; export
  const f = g`). The pass registers each export's traced value in the server build and makes
  the client build a reference per export, the same `createServerReference` whose call
  fetches as a function-level site's (probed: `return n + 1` and `return typeof n` give the
  value on the server and a Promise of it on the client). The rest of this list applies as
  is. Nothing in such a file:
  - where the analysis options' directive is not the host's (the export trace is found under
    the former);
  - where the pass rejects the file (a re-export, a destructured export, …): the compile
    fails and nothing registers;
  - unless every export is proven a function (a function declaration, or an arrow or
    function expression, through TS wrappers and aliases): the server build registers every
    export when it loads the module, and `registerServerReference` throws on any other value,
    so every client call rejects. That covers `export const x = 1` (`solid/valid-use-server`)
    and an export the syntax does not settle: `export const db = createDb()`, a wrapper's
    call, `new`, a member, a class (probed: a call giving an object throws at load);
  - for a function no export reaches, one nested in an export, or one passed to a wrapper
    (`export const f = wrap(() => …)` registers what the wrapper returns, and makes the file
    silent).
- The function must not be `async`, must not be a generator, and must have at least one
  `return <value>`.
- Every `return` of its own body must give a value that is never a Promise, whatever the
  program has replaced, and that the runtime can send to the client (#287 P-1). Solid's runtime
  encodes the result with seroval, which rejects a function, a symbol or a class instance
  anywhere in the value. The client's call then *rejects* ("could not be encoded"), so it never
  gives the Promise of the value the message describes. These values qualify
  (`solid_semantic::serializable`, by syntax):
  - literals, except regular expressions;
  - templates;
  - but at the top (not inside an array or object), a string literal, template or `+` chain
    is read part by part, in order: a template's quasis and substitutions, `+`, both branches
    of `? :` and both sides of `&&`/`||`/`??` (each from the same point), the last item of `,`,
    an array literal's elements (`join`, each from the same point), and wrappers. No literal
    text may hold a lone surrogate. None may start with U+FEFF while every part before it may
    be empty (an empty text, a branch, an operand that is no literal): `"\uFEFF" + csv`,
    `` `${""}\uFEFFx` ``, `` `${"\uFEFF"}x` ``, `"" + (n ? "\uFEFF" : "") + "x"` and
    `["\uFEFF"] + "x"` are silent. The parts are an allow-list: those, string, number,
    bigint, boolean and `null` literals, operators' primitive results, and the residual kinds
    (an identifier, a call, a member). Any other kind is refused: an assignment, a class (its
    static `toString`), a function, an object literal, `new`, a tagged template, `this`, a
    regular expression, a spread. A top-level string goes out as a `text/plain` body that the
    client reads as UTF-8, which drops a leading U+FEFF and turns a lone surrogate into
    U+FFFD. The residual is an identifier, a call or a member that brings one in, such as a
    parameter's string that starts with U+FEFF;
  - the results of unary, binary and update operators;
  - unbound `undefined`, `NaN` and `Infinity`;
  - array literals whose every element qualifies (holes too, no spread);
  - object literals whose every property is a data property with a literal key (no method,
    getter, setter, spread or computed key, and no `__proto__` key) and a value that
    qualifies. At the top, no `then` key either: that is the never-a-Promise check's condition
    (a thenable), not `serializable`'s, which accepts a nested `then`;
  - `&&`, `||`, `??`, `? :` and `,` over values of these kinds;
  - inside an array or object literal, a parameter of the function that the module cannot have
    changed. The module must be strict (a sloppy function's `f.arguments` lets any callee
    change it) with no direct `eval`. The parameter must be a plain binding with no default, of
    a function that does not read `arguments` and whose parameter list holds no pattern or
    rest. Rich arguments keep identity across the arguments (`f(o, o)` decodes into
    `a === b`), so once one parameter is returned, every parameter of the list must be never
    written or redeclared, and every reference to each must be a part of a returned value or an operand of a primitive operator or a test: a
    binary operator but `instanceof`, a unary operator, an untagged template, the test of an
    `if`, a loop, a `switch` or a `? :`, or a discarded expression statement. A client call's
    argument is a value the client encoded and the server decoded, and the runtime encodes it
    again. The residual is an unseen caller that hands it a `Blob`, a `File` or, under rich
    arguments, an async iterable: the server decodes these into values it does not encode
    back (probed). A user codec's plugin that decodes objects carrying their own methods is
    residual too.
- **The module's own conversions**, for every report: an inert read runs a built-in
  prototype's `valueOf`, `toString` or `Symbol.toPrimitive` on an argument (`x > 1`,
  `` `${x}` ``, `k in x`), a top-level string an array's `join`, and the encoder `toJSON`.
  So nothing is reported where the module writes through a built-in prototype, writes a
  `join`, or writes a member named `toString`, `valueOf` or `toJSON` on any receiver or a key
  it does not spell (`CheckCx::intrinsics`, F4: `ObjectStatics` and `ArrayProto` intact,
  `conversions_written` false). A prototype reached through reflection
  (`Reflect.get(Array, "prototype")`, `__lookupGetter__("__proto__")`) touches every F4
  group (#290), so a write through it of any name is seen. F4 also leaves nothing intact in an opaque module, such as one holding a
  string with a lone surrogate. A replacement in another module is the unseen caller's
  premise.

  Anything else is silent: a function, a class, a call, `new`, a member, `this`, a regular
  expression, any other binding (a local or an import may hold a function), and a getter
  (`guardFailures` calls it and sends what it gives, which may be a function).

  A bare `return;` counts as `undefined`.
- **Not TypeScript's:** TypeScript rejects `return 1` against an expected `Promise` return type
  (TS2322). So the rule reads only functions that have no expected return type. That means a
  function declaration, or a variable's direct initializer, with no written return type, no
  variable type, no overload signatures, and no JSDoc type tag (`@type`, `@return`,
  `@satisfies`, `@overload`) anywhere in the module. TypeScript then infers the return type
  from the same `return`s the rule read.
- **Silent where the client never creates the reference** (ruling M on the client build,
  #265): only the client's call returns the Promise, so a function whose head is in code that
  never runs in the client build (`CheckCx::dead` at the head: `if (false)`, after a `return`
  or a certain throw, in a function nothing calls or only dead code calls, in an empty array's
  callback, under `if (isServer)`) is silent, and so is one created in a helper only server code
  references (`ServerOnly`, #287 P-2: the client build drops the helper with the server code).
  `crates/solid_equiv/tests/server_functions_dead.rs` runs each dead form and its twin in both
  builds: no client call in the dead forms, a client Promise in every twin. Silent too in the
  closed world on function values (M10): a generator whose result is discarded (its body never
  starts), a function value replaced before its call, and a function handed to a `forEach` or a
  `call` the module replaced with one that ignores its arguments; each beside a twin that runs
  (iterated, not replaced), reported.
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
  arguments (`query(() => …)`), object properties, `export default () => …` (in a module-level
  file too: the generated default binding), overloads, and JSDoc.
- In a module-level `"use server"` file, an arrow whose body is an expression
  (`export const f = () => 1`): it has no `return` statement, which is what the rule reads.
- Functions with no `return <value>`, such as `void` actions.
- Values the runtime encodes but the syntax does not settle: a getter giving a plain value, a
  local `const` of a literal, `new Date()`, a member of a parameter.

## Results

- **Corpus** (the delta gate's compile pass): 7 reports, all true (ledger), all in
  solid-start's `apps/tests`:
  - `return typeof getServerFunctionMeta()?.id`, function-level (`server-function-meta-nested.tsx`)
    and module-level (`functions/use-server-function-meta.ts`, RASF-1);
  - `return isServer` (`solid-js/web`), function-level (`is-server-nested.tsx`,
    `use-is-server-with-anon-default-export.ts`) and module-level (`functions/use-is-server.ts`);
  - `return false` after a loop;
  - `return false` in a `catch`.

  Each one's only caller `await`s it, so these apps work. The reports show the contract
  mismatch, not a crash.
- **Cost:** one substring search per module, then one walk of the module only when the
  directive's text appears. Operands are read through a worklist (no recursion). The unit test
  `linear` checks many sites and many `return`s with the work counter.
