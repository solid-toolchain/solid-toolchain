# `no-store-mutation-outside-setter`

A correctness rule (`crates/solid_check/src/rules/no_store_mutation_outside_setter.rs`),
eslint-plugin-solid's id, `error` in `solid/v2` and `solid/v2-strict`. Built on the call
graph's facts; report only.

Solid 2.0.4's store proxy accepts a write only while the store's family is in the open setter's
write scopes (`storeSetter` opens them around its callback) or while a projection's draft
operation runs. Anywhere else the `set`, `deleteProperty` and `defineProperty` traps return
`true` and do nothing; the development build warns `STORE_WRITE_OUTSIDE_SETTER` once per
property. Nothing throws and nothing updates.

```jsx
import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, flag: true });

setTimeout(() => { state.count = 0; }, 100);                 // reported in the client build
queueMicrotask(() => { delete state.flag; });                // silent: a microtask (#83)

setTimeout(() => setState((s) => { s.count++; }));           // fine: the draft
setTimeout(() => setState(() => { state.count++; }));        // fine: inside the setter
setTimeout(() => { state.user.name = "b"; });                // silent: below the root
const tick = () => { state.count = 1; };
setTimeout(tick);                                            // silent here: a second registration
setTimeout(function again() { state.count = 2; });           // silent: `again` may hand itself on
setTimeout(() => helper());                                  // silent: helper may run anywhere
<button onClick={() => state.count++} />;                    // silent: a dispatch may be synchronous
```

```jsx
import { createStore as makeStore } from "solid-js";
const [store, setStore] = makeStore({ count: 0, nested: { deep: { value: 0 } } });
store.count = 5;                                             // reported: the module body
```

```jsx
import { createStore } from "solid-js";
const [store] = createStore({ nested: { deep: { value: 0 } } });
store.nested.deep.value = 1;                                 // reported: every level a proxy
```

Only the first registration of a module (or of a component's body) is reported: reading a
global timer is not in executes' list of steps that complete, so what follows it may not run
(research F1).

## What decides a report

- **The host**: a project host (the CLI, the language server: `Host::ask_redirects`, whose
  resolver the facts read) in a proven client build (`CheckCx::module_build`): `solid-js`'s
  server entry makes a store a plain object. A compile (the Vite plugin, the compiler's
  `checks`) reports nothing: it infers its build from its output, and its bundler may resolve
  the server entry (`resolve.conditions: ["worker"]`) or redirect `solid-js` (a plugin's
  `resolveId`).
- **The store**: the binding `Calls::tracked` says holds a store (`Tracked::Store`): the first
  element of a proven `createStore` or `createOptimisticStore` tuple (the derived form
  `createStore(fn, seed)` included), or a proven `createProjection`'s result. Proven means the
  import binding itself or a namespace member, of `solid-js` or `@solidjs/signals`, with no
  bundler alias and no redirect of the project's own resolver (`CheckCx::solid_host`); nothing
  in an opaque module. Its root is one Solid wraps: a fresh object literal (no `__proto__` key)
  or array literal, or no seed. Solid serves a `markRaw`'d root (or one a shallow store
  ingested, or of an unwrappable class) as is, where the write works.
- **The write**: an assignment (any operator), an update or a `delete` whose target is a member
  of that binding itself, one level deep. The root is always the proxy (a shallow store's
  too); below it a value may be raw (`{ shallow: true }`, a `Date`, `markRaw`), where a write
  works, so deeper paths are not reported.
- **The module body** (owner ruling O7: an ES module body never runs inside a setter, and a
  projection's draft operation runs no user code): a write in the module's own code (not in a
  function it calls), after the call creating the store (before it, the read throws in its
  temporal dead zone), proven to run by executes' module entry: in a block or a branch that
  provably runs, past earlier store writes (`set` and `deleteProperty` outside a setter return
  `true`; the dev build's warning runs only `WeakMap`, `Set`, `RegExp#test`, `String`,
  `JSON.stringify` and `console.warn`; the F4 groups `ArrayProto`, `ObjectProto` and
  `Conversions` are asked, so a module that may patch one stays silent past the write;
  `console` and the collections are the realm's own in an ordinary program, the owner's ruling
  of 2026-12-10),
  and in a loop entered at once (a counted `for` whose test holds for its literals, a `for(;;)`
  or `while` with a truthy literal test, a `do … while`, a `for … of` over a non-empty array
  literal without spread while `Array.prototype` is intact); a loop that may run zero times
  stays silent, as does dead code. `delete store.length` is never a store write on an array
  store (the proxy invariant throws). A logical assignment (`||=`, `&&=`, `??=`) only where
  it provably writes: the store a one-argument `createStore` over an object literal (not
  exported), the key holding a boolean, `null`, number or string literal that makes the
  operator write (`??=` on `null`, `||=` on a falsy literal, `&&=` on a truthy one), the setter
  never referenced, the store never called through, every other reference a write root or a
  member read; a write the store's other code may have changed first stays silent. Deeper paths too (`store.a.b.key = 1`), where every level is a proxy
  and nothing can have made one raw: a `createStore` over an object literal with no options (no
  `shallow`), each key of the path naming, once, a plain object literal of the seed (no spread,
  accessor, method, unknown or `__proto__` key on the way), the setter never read, the store
  read only as such writes' roots (no `unwrap`, alias or export), its declaration not exported.
  The executes filter asks at the root identifier: each level's read is an own data key of a
  plain literal, which the proxy's `get` trap serves without user code. `solid-js/store` does
  not exist in Solid 2.0.4 (`removed-api` reports the import).

  **Updates, compound writes and reads** (`store.n++`, `store.n += 1`, `store.f ||= true`,
  `const v = store.n`): the write itself is reported, and so is what follows it, where the read
  is proven to complete. The store is a closed seed: a one-argument `createStore` over an object
  literal of static keys (no spread, accessor or method), not exported; its setter never
  referenced; every reference of the store a static member read or write in the module's own
  code (outside JSX, classes, calls through it and `?.`), or anywhere in a function of the
  module's top level only an importer runs (exported, no site in the module: nothing of it runs
  during the module's evaluation, where any read of an import already stops the proof). The read
  is then an untracked read with no node, which Solid 2.0.4's `get` trap serves from the seed
  (development: `checkForeignRead`, and the post-await check while an async flight is open); it
  completes where the module may patch none of the F4 groups `ArrayProto`, `ObjectProto`,
  `FunctionProto`, `Error`, `Timer`, `Diagnostics` and `StoreRead` (`Map`, `WeakRef`,
  `copies`, `running`, `deref`, `getFunctionName`). The key holds a primitive literal (a
  compound write's right-hand side a literal too, never a `BigInt`: `1n + 1` throws).
- **What reaches the trap** (review B1): a write is reported only where its value and key are
  evaluated without a throw first, the executes filter asked at the whole assignment (its
  right-hand side, computed key and, for an update, a compound or a logical write, its read). A
  deeper path's right-hand side must be a literal.
- **A diagnostics listener** (review B2): the development warning for a write outside its setter
  calls every `OBSERVE.diagnostics.subscribe` listener synchronously, and one may throw. Past a
  write (and a read), nothing is proven in a module that may reach `OBSERVE` by its own code:
  imported under any name (decoded, `OBSERVE as O`, a facade's re-export the host's summaries
  prove), through a namespace, `require` or `import()`. Another module's own listener is the
  premise no longer (second re-review of B): another module may install a subscriber first (a
  side-effect import, a sibling, a facade, a same-module `setConsoleFooter`, a dependency, a
  native ESM cycle), and no per-module proof excludes it. Past the first write (or a first read
  of a logical write, whose read precedes it), something is proven only where the host attests
  the Warn premise of `RenderConfig::uninstrumented` (lane B, part 6: no module of the program
  and nothing the development server injects installs a diagnostics listener or a console
  footer; `solid_project::instrumentation::program`), and this module reaches no hook itself
  (`reaches_instrumentation`). Since the owner's ruling of 2026-12-10 the host refutes the
  premise only where a module statically reaches such a hook; what it could not read (no
  `node_modules`, no page) holds it, as an ordinary package installs none. Twins:
  `solid_equiv::instrumentation::premises_under_every_prelude` (two writes, two warnings under
  every development-server prelude; none after a throwing diagnostics listener).
- **Operations** (review 4 of lane B, R4-B2): a compound assignment or an update reads the key and
  converts it before the trap; where the conversion throws (`1n + 1`, `0n / 0n`, `>>>` over a
  bigint) nothing is written, nothing is reported and nothing after it runs. The rule and the
  completion walk evaluate the operation exactly over the seed's literal and a literal right-hand
  side (`solid_semantic::operation`: `"a" + 1n` concatenates, an object literal converts through
  built-ins; a bigint result past the engine's size bound is not modelled, the owner's ruling of
  2026-12-10: `2n ** 2n ** 100n` is no ordinary program); the value is the seed's only where nothing may change it before the write (the
  setter, the store handed out, a member called only after it; never an exported store or setter,
  which an importer in a cycle may reach). A deeper write (`s.a.b.v = 1`) completes where each
  level is a seed object literal nothing handed out before it. Twins:
  `solid_equiv::store_writes::review4_twins`.
- **Seeds** (second re-review of B): a `BigInt` (`0n` falsy, any other truthy), a template
  literal without substitutions (truthy where its cooked text is not empty), a negated number or
  `BigInt` literal (`-0` falsy), and a numeric key (`{ 0: 1 }` read as `state[0]`, the key
  formatted as JavaScript does) decide a logical write and a key's read as a literal does
  (`seeds_of_bigints_templates_negatives_and_number_keys_rereview_b`; twins
  `store-proven-misses`, `store-numeric-key`).
- **No setter can be open**: the write is in the own code of a global timer's callback, of a
  registration the rule reads, in a module that may neither replace nor cancel a timer.
  - **The registration**: `setTimeout(cb)`, `setTimeout(cb, 10)`, `setInterval(cb, 10)`, a whole
    expression statement directly in its function's body or the module's; not optional; the
    timer an unshadowed global (not a local, a parameter, a hoisted `var` or `function`, an
    import); the delay, if any, a number literal up to 2^31 - 1 (past it the host wraps it).
    `requestAnimationFrame` (a worker lacks it) and `requestIdleCallback` (Safari lacks it) are
    not read: reading either may throw.
  - **The callback**: written in place, or (fact C4, #83) a `const` function used nowhere but
    as that registration's first argument, declared before it in the same function (no
    temporal dead zone). Nothing of the module calls it (`Calls::sites` empty), not `async` nor
    a generator, and never a function that may reach itself (`Calls::reaches_itself`): a named
    function expression, whose own code may hand it to a setter by its name
    (`setState(() => tick())`), or a function expression in a module that reads `arguments`.
  - **Executes** (research F1, `Needs::executes`): the write is proven to run in the client
    build. The rule opts in to fact F1-Q's entries (`CheckCx::opt_in`, `Entry::Timer`): a
    callback is entered from the event loop where its registration (F1-T's) runs and returns,
    in a function executes proves invoked (the module body, an exported component once the
    module completes, a local component it renders, a memo's compute function, another
    entered timer's or microtask's callback), with nothing up to it that may complete
    abruptly, outside loops and `catch` clauses, where F4 vouches for the timers, the code in
    the registration's window ends (below) and no kept route reaches a canceller (the declines below, now F1-Q's); then the
    write must run in the callback's own code, with nothing before it there that may complete
    abruptly.
  - **The declines**, each silencing the whole rule in the module (a replaced timer may run the
    callback synchronously inside a setter, or never; a cancelled one never runs it): a member,
    key or string naming a timer or a canceller (`setTimeout`, `setInterval`,
    `requestAnimationFrame`, `requestIdleCallback`, `queueMicrotask`, `setImmediate`,
    `clearTimeout`, `clearInterval`, `cancelAnimationFrame`, `cancelIdleCallback`,
    `clearImmediate`), whatever the receiver; a write to such a global; any read of a
    canceller; a key the module computes (`w[k]`, `{ [k]: c } = w`), but on a store's proxy; a
    way to the global object or to code in a string (`globalThis`, `window`, `self`, `global`,
    `frames`, `top`, `parent`, `opener`, `defaultView`, `Function`, `eval`, `Reflect`,
    `.constructor`); `assign`, `defineProperty`, `defineProperties`, `setPrototypeOf`,
    `getOwnPropertyDescriptor(s)`, `values`, `entries`; markup, a script's text or an inline
    handler (`innerHTML`, `outerHTML`, `insertAdjacentHTML`, `srcdoc`,
    `createContextualFragment`, `setHTMLUnsafe`, `write`, `writeln`, `setAttribute`,
    `textContent`, `innerText`, `text`, `createElement`, a string mentioning `script`, a JSX
    `on…` attribute given a string, `import()`).
  - **The event loop gets to the callback** (#274, fact Starvation): the timer's task runs only
    once the registering task and its microtasks end. Silent wherever the code in the timer's
    window may not end (#329: the code that may run between its registration and its task: the
    rest of the registering task, every function on the stack at the registration, a user's
    listener included, the microtasks queued and every other timer's code; not code proven
    never to run in every build (#390, `CheckCx::dead_in_every_build`: a read in a temporal
    dead zone, or of `null` where the host does not attest the build keeps it, proves no code
    dead here, since some build deletes it), not a native element's listener for a user's input the module never
    dispatches, not the timer's own code after the write, not the module's code before a
    registration in its body). F1-Q asks it per registration, so starving code elsewhere
    silences only the timers whose window holds it: a
    loop it does not prove ends (only a counted `for`, a `for … in`, a `for … of` over an array
    literal do), a `Set`'s or `Map`'s `forEach` (or `Array.from(s, f)`, an iterator's helpers)
    where the module may `add`/`set`, recursion or a microtask chain (through bindings, member
    names, or a function stored in an array, a container, a later assignment or an argument:
    `const f = (g) => queueMicrotask(() => g(g)); f(f)`), a setter production's flush may
    re-run, an implicit call (`then`, `next`, an accessor), `MutationObserver`, `Proxy`, a
    stream, `Atomics`.
  - **The premise** left is main's, named by the owner: a timer the module does not replace is
    the host's own, and runs its callback (another module may replace or cancel it, or never
    end; nothing here can tell), and **the page stays loaded** until it fires: a navigation the
    module spells (`location.href = "/x"`, `location.reload()`, `history.go(0)`) may or may
    not unload the page first, depending on the network, so it is not provable and the write
    is reported; likewise a modal dialog (`alert`) the user answers.

  A setter's callback, a projection's function, a draft parameter, and every helper a callback
  may call are never these: **the draft write stays silent**.
- **TypeScript**: Solid 2.0.4's `Store<T>` is `T`, so TypeScript accepts a store write unless
  the user's own types reject it. Reported at once where the coverage fact proves the file
  unchecked; in a checked file only where the type layer answers that TypeScript reports none
  of TS2339, TS2540, TS2542, TS2551, TS2704, TS2790 or TS7053 at the target; nothing without a
  type layer. Nothing in server-only code.

## Handlers

A browser's dispatch (user input) starts on an empty stack, where a handler's write is
ignored. But code may dispatch synchronously inside a setter's callback
(`setState(() => button.click())`, `form.requestSubmit()`), and that run's write lands; the
call facts do not know every such call (another module's, a library's), so handlers are not
reported. `solid_equiv/tests/store_writes.rs` runs both.

## Not reported (missed, on purpose)

Deeper paths outside the module body (`state.user.name = 1`) and any through an array or a
seed something else reaches, calls (`state.list.push(1)`), aliases (`const s = state`),
`Object.assign`/`Reflect.set`/destructuring targets, `as` casts on the receiver, every event
handler, a root that is not a fresh literal, every compile host's module, functions a timer
calls (but a `const` passed by name only to it), named function expressions, nested callbacks,
microtasks, effects, cleanups, component bodies, a logical assignment in the module body whose
seed does not prove the write (or a store whose setter or a member call may have changed the
key), an update, compound or logical write in a timer (review B1: its read runs first, after
code that may have read the store tracked: a node, whose core `read()` runs devtools hooks not
proven), timers outside a known client
build, a store reached through props or an import, and every write in a checked file with no
type layer.

With executes (research F1): a registration after another one, or after anything else not in
`completes`' list (a call, a member read; a store created with a `name` or other option than
`shallow`, `key` and `seedLoadingValue`, a derive that is not a function literal written in
place, a seed that is not a literal, or a `shallow` store's seed holding a value that is not a
literal; a tuple pattern other than `[store, setStore]` where the
module may replace the array iterator (F4)); in a
function executes does not prove invoked (an event handler, `onMount`, an exported function that
is not component-shaped, a component of a module that may throw first); a second write in the
same timer callback (a store write is a proxy's trap; the module body's writes complete, see
above); in the module body, a step after a read of a store that is not a closed seed (a
reference in a function the module may run, in JSX or a class, the setter referenced: a node
may exist, and core's `read()` runs hooks no fact proves), or past a write in a module that may
reach `OBSERVE`; `requestAnimationFrame` and
`requestIdleCallback`; a registration not written as a whole statement (`const id =
setTimeout(…)`), or with a delay that is not a number literal; and every module the declines
silence.

## Evidence

- `crates/solid_check/tests/no_store_mutation_outside_setter.rs`: the stores, the write forms,
  the draft writes, nested functions, roots, hosts, builds, redirects, replaced timers,
  TypeScript, the reviews' reproducers (`reviews/pr9.md`, `reviews/sol-pr9.md`), and a linear
  scaling check.
- `crates/solid_equiv/tests/store_writes.rs` (Node, `--include-ignored`): every reported shape
  ignored by Solid 2.0.4 in development (with its warning) and production, and the silent
  shapes' writes landing.
- `crates/solid_equiv/tests/store_writes_timers.rs` (Node, `--include-ignored`): the C4 review's
  40 probes and the revival's self-review: every report a write the runtime ignored, so every
  write that never ran or landed silent.
- `crates/solid_check/tests/dead_paths.rs`: every reporting literal of the rule's tests, each
  reported statement moved where it never runs, silent.
