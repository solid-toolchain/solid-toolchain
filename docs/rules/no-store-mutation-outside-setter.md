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
<button onClick={() => state.count++} />;                    // reported where no setter's callback
                                                             // may dispatch (see Handlers)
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
    never to run, not a native element's listener for a user's input the module never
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
(`setState(() => button.click())`, `form.requestSubmit()`), and that run's write lands. Ruling
HI + OD reports a listener's write only where no draft of the store can be open when it runs
(`handlers.rs` in the rule's directory has the conditions):

- **The listener**: an `onX` attribute of a native element (a lower-case tag without a dash,
  not a universal renderer's), written in place as a function literal or a `const`/function
  declaration never written; not the array form, not a component's prop.
- **Invoked**: executes proves the element's tag runs in the client build (and, for a
  delegated event, that the module loads); not a disabled control's click or JSX nothing mounts
  (fact M2). The steps before the write complete, the event's own reads among them: a member
  of the event (`e.key`), `e.preventDefault()` and the other methods every event has, a member
  of `e.target` or `e.currentTarget`. A condition on the event's data stays silent.
- **No draft open** (OD): no site of the module calls the listener; every call of the store's
  setter passes a callback (in place, or a `const`) whose code, and every local function it
  may call, does only draft reads and writes, `reconcile`, array methods on draft values,
  `Math`, `Object.keys`/`values`/`entries`, `Array.isArray` and arithmetic, and reads no
  binding declared outside it but a primitive `const`; the module defines no accessor,
  conversion hook (`valueOf`, `toString`, `toJSON`), `Proxy` or definer, and its store seeds are
  literal data (another module's value in the store runs its getter inside the draft); the
  store is never nested into a store and its setter never escapes; a proxy handed on only where
  no code may reach the element; no projection in the module (a projection's draft reads run
  getters under its write override, P-H6e). A member of the proxy (`state.user`) is a child
  proxy, and another store's draft serving it opens this store: it counts as the proxy itself
  unless its value is consumed where it stands (an operand, a test, a template, a native
  element's child or attribute, a write's target); a callback assigns no outer binding and
  throws only a primitive; `createStore`, `createProjection` and `createOptimisticStore`
  imported under another name, named by a string (`S["createProjection"]`) or destructured
  under another name count as a projection, and a namespace's `S.createStore` is read as the
  plain name.
- **Nothing else fires it** (the second review): another module's open draft (its setter's,
  serving a child proxy it was given, or any projection's: Solid's write override is global)
  may fire the listener without touching this module's element. So: not an event that focus
  moving elsewhere, another popover or a form around it validated fires (`blur`, `focusout`,
  `change`, `beforetoggle`, `invalid`); the
  element's subtree holds only native elements, text and expression children that cannot be
  nodes (a primitive, or a member of a proxy never handed on), no component, `ref` or spread (a
  node of other code there bubbles its events up); and no code of the module may reach an
  element (it may be called back from that draft).

`solid_equiv/tests/store_writes_handlers.rs` runs the ruling's probes and every guard's twin:
each report a write the runtime ignored, each twin's write landing.

## Not reported (missed, on purpose)

Deeper paths (`state.user.name = 1`, `state.list.push(1)`), aliases (`const s = state`),
`Object.assign`/`Reflect.set`/destructuring targets, `as` casts on the receiver, every event
handler but a native listener where no draft can be open, a root that is not a fresh literal, every compile host's module, functions a timer
calls (but a `const` passed by name only to it), named function expressions, nested callbacks,
microtasks, effects, cleanups, component bodies, the module body, timers outside a known client
build, a store reached through props or an import, and every write in a checked file with no
type layer.

With executes (research F1): a registration after another one, or after anything else not in
`completes`' list (a call, a member read; a store created with a `name` or other option than
`shallow`, `key` and `seedLoadingValue`, a derive that is not a function literal written in
place, a seed that is not a literal, or a `shallow` store's seed holding a value that is not a
literal; a tuple pattern other than `[store, setStore]` where the
module may replace the array iterator (F4)); in a
function executes does not prove invoked (an event handler but a native listener, `onMount`, an exported function that
is not component-shaped, a component of a module that may throw first); a second write in the
same callback (a store write is a proxy's trap); `requestAnimationFrame` and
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
- `crates/solid_equiv/tests/store_writes_handlers.rs` (Node, `--include-ignored`): ruling HI +
  OD's probes P-H1 to P-H12 and every guard's runtime twin.
- `crates/solid_check/tests/dead_paths.rs`: every reporting literal of the rule's tests, each
  reported statement moved where it never runs, silent.
