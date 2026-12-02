# `no-write-in-pure-computation`

Added 2026-12-03 (`crates/solid_check/src/rules/no_write_in_pure_computation.rs`),
eslint-plugin-solid 0.20.1's rule of the same name, **rebuilt on the call-graph facts**
(`solid_semantic::calls`, PR #36) after PR #10's review: a signal's or store's setter called in
a pure owned scope, where Solid 2.0.4's development build throws
`REACTIVE_WRITE_IN_OWNED_SCOPE` (`setSignal` and `storeSetter` reject a write while an owner
runs, outside a ref callback or a disposal). Report only: where the write belongs (the initial
value, a derivation, the effect half, a handler) is the author's choice.

It reports only what the facts' confident core proves: the scope, the setter and `Reach::Yes`
from the scope to the write. Anything they leave unknown is silent.

## What it reports

```tsx
import { createSignal, createStore, createMemo, createEffect } from "solid-js";

function Counter() {
  const [count, setCount] = createSignal(0);
  const [state, setState] = createStore({ ready: false });
  setCount(1);                                                // reported: component setup
  const double = createMemo(() => { setCount(2); return count() * 2; }); // reported: memo
  createEffect(() => { setState("ready", true); return count(); }, (v) => setCount(v));
  //                   ^ reported: compute half            the effect half: not reported
  return <button onClick={() => setCount(count() + 1)}>{double()}</button>;
}
export const App = () => <Counter />;
```

- **The scope is proven.** A function literal given in place (parentheses aside) to a proven
  `createMemo` (`Role::Compute`); or to a proven `createEffect` or `createRenderEffect` whose
  effect half is a function literal written in place too (the compute half). Or a component: a
  function rendered by a tag naming its own binding (`Rendered::Written`: a function
  declaration or a `const`, under Solid's JSX), that does not escape and that no site runs but
  those tags. In development every tag's `createComponent` runs the setup in a new root
  (`observedComponent` → `createRoot`), whatever runs the tag, so the setup always has an owner.
- **The setter is proven.** The second element of the standard `const [x, setX] = …` tuple
  (`PrimitiveCall::setter`) of a proven `createStore` (`storeSetter`'s guard has no exemption);
  or of a proven `createSignal` whose first argument is provably not a function
  (`PrimitiveCall::value_first`: a derived signal's setter is `setMemo`) with no options, or an
  object literal of plain, statically named properties that leaves `ownedWrite` off
  (`ownedWrite: false` written as the literal is allowed). Called directly by that name.
- **The write is reached in the scope.** The call is in the scope's own body: `Calls::region`
  answers `Reach::Yes` for the scope itself ("runs whenever execution reaches the site"; never
  for an `async` function, a generator or a function in a derived class's constructor), and
  the call is not inside JSX the scope holds (the compiler defers it: a component's prop is a
  getter the child may read in a handler). A conditional write (`if (props.eager) setStore(…)`)
  is reported: whenever it runs, it runs in the scope.

## What it leaves out, and why

| Left out | Why |
| --- | --- |
| A write in a function the scope holds: an IIFE, `untrack(() => …)`, an array callback, a local helper (`reset()`), a compute function passed by name | The call graph gives no call site `Reach::Yes` (only `runWithOwner(null, fn)`, which runs with no owner, where a write is allowed: checked in the runtime). The old engine's helper fixed point, `await` ordering and array-origin callbacks are gone with it. |
| `createDeferred`, `createProjection`, a derived signal's or store's function, `createOptimistic`, `createOptimisticStore` | No verified role (or setter) in the facts. |
| `createEffect(fn)`, `createEffect(fn, init)`, an effect half by name or as `{ effect }` | The one-argument form throws `MISSING_EFFECT_FN` before computing; Solid 1's `createEffect(fn, initialValue)` is TypeScript's error (review finding 5); a half by name is not proven. |
| A component that is exported, passed, stored, rendered through an alias or `<Dynamic>`, also called directly, a `let`, or declared in a block | It may run outside `createComponent` (another module, a handler) where no owner is open (review findings 1a, 1b, 3). Type-only references (`typeof Toast`) are no uses. |
| An anonymous component-shaped function (object property, array element, return value, `new` argument, ternary branch, `export default`, a HOC's argument) | Same: not rendered by a tag naming its own binding (review finding 1a). |
| Options through a binding, a spread, a computed key, `__proto__`, a getter, or `ownedWrite` set to anything but the literal `false` | `ownedWrite` may be set (the runtime skips its guard). |
| A setter through an alias, a member, a parameter, an import, a `let` tuple | Not the standard tuple's binding called by name. |
| Writes in JSX the scope holds (`<div title={set(1)}>`, `ref={bind()}`) | Deferred by the compiler; a native element's are in a render effect, a component's are its own to read. |
| A module that mentions `isServer` or `import.meta.env.SSR` | A write under such a guard (`if (isServer)`, `if (!isServer) return`, `isServer && …`, an alias of it) runs only on the server, whose build never throws this error (review finding 2). Skipped, not modelled. |
| Server-only code (`"use server"`) | `CheckCx::report`. |
| An opaque module (`eval`, `with`, a classic script) | The facts prove nothing there. |

## Review fixes

PR #10's review (`pr10.md`, at `ca0e2bb`) and the triage (`TRIAGE.md` #10). Every reproducer is
a test in `crates/solid_check/tests/no_write_in_pure_computation.rs`, now silent:

| Finding | Now | Test |
| --- | --- | --- |
| 1a. Anonymous component-shaped functions (object values, array elements, returns, `new` args, ternary branches) reported as setup | Components only from `Rendered::Written` with no escape and only render sites | `anonymous_component_shapes_are_silent` |
| 1b. A type reference blocked the "only called" demotion | The facts count value uses only; a function only called is no component | `type_references_do_not_make_a_component` |
| 2. Writes under `if (isServer)` / after `if (!isServer) return` | Nothing in a module mentioning `isServer` | `server_guards_silence_the_module` |
| 3. Exported PascalCase function called imperatively from another module | An exported component escapes: silent | `components_that_escape_or_are_called_are_silent` |
| 4. Maintainability (`Declared`, dead `KNOWN` entries, duplicated component logic, `closures` re-derived) | `solid_semantic::purity` (841 lines) is gone: the rule reads `calls` | — |
| 5. `createEffect(fn, initIdent)` reported though TypeScript rejects it | Only a literal effect half | `effect_half_not_written_in_place` |
| The review's other cases (`d_ref`, `j_sw`, `i_effect_ident`, `q.jsx`, `r.tsx`) | Silent | `review_reproducers`, `anonymous_component_shapes_are_silent` |

## Rebuilt on call-graph facts

| Question | Before (PR #10's `solid_semantic::purity`) | Now |
| --- | --- | --- |
| Is this a pure scope? | Its own table of Solid imports and component shapes (`components`), with a demotion for functions "only called by name" | `Calls::callbacks` (`Role::Compute` of a proven primitive) and `Calls::rendered` / `escape` / `sites` |
| Is this Solid's primitive, and its setter? | Import names; `const` aliases followed | `PrimitiveCall::proven`, `setter`, `value_first` (added here) |
| Does the write run in the scope? | Its own synchronous-frame model: IIFEs, `untrack`, array callbacks, helpers to a fixed point, `await` order | `Calls::region`: `Reach::Yes` for the scope itself only |
| Server code | `ServerOnly` extended with `isServer` branches (uncommitted fix) | The module is skipped when it mentions `isServer`; `ServerOnly` unchanged |

## Real code

`solid-check` with the default preset (release build, `--no-cache --no-types`) on codeimage
`bba0b86` (1,222 files), smail `bcd543d` (92) and the corpus (5,384), against the old PR's
branch with its review fixes (`bf225f3b`) on the same inputs:

| | codeimage | smail | corpus | in-repo inputs (`checks.golden`) |
| --- | ---: | ---: | ---: | ---: |
| PR #10 (`bf225f3b`) | 0 | 0 | 6 | 1 |
| rebuilt | 0 | 0 | **0** | **0** |

The old reports, each now silent by design:

| Where | Old report | Why silent now |
| --- | --- | --- |
| corvu `solid-presence/src/presence.ts:62`, `:67`, `:72`, `:74` | `setPresentState(…)` through a helper, inside `untrack(() => …)` in a `createMemo` compute | Through a helper and `untrack`: never `Reach::Yes` |
| solid-devtools `extension/src/panel.tsx:98` | `connect_port()` in a component's body, whose body calls `setPort(…)` | Through a helper |
| solid-start `apps/tests/src/routes/client-only/_component.tsx:7` | `setOutput(…)` in an `export default` component's body | Exported (rendered by another module, which the facts do not see); the module also mentions `isServer` |
| `checks.golden`: solid's `web/test/server/diagnostics-server-scenario.spec.tsx:120` | `setCount(1)` in a component's body, in a server render | A function declared in a block (`try`): never a plain binding |

The six corpus reports were genuine under Solid 2's semantics (the old fuzzer's runtime
agreement); they are the price of reporting only what the facts prove. They return when the
call graph proves `Reach::Yes` through calls and cross-module render sites (FACTS.md G).

**Against the runtime** (Solid 2.0.4, `solid-js`/`@solidjs/signals` browser development build,
Node with `--conditions=browser,development`): a write in a memo compute, a store write in a
memo, `ownedWrite: false`, a render effect's compute half and a component's setup through
`createComponent` (with and without an owner) throw `REACTIVE_WRITE_IN_OWNED_SCOPE`; a user
effect's compute half reports the same error through the effect's error path. A write in the
effect half and in `runWithOwner(null, …)` inside a memo does not. The server build never
throws (it warns `SERVER_WRITE` on any write).

## Cost

In process, release build, every source file under the directory (parsing and analysis
outside the timer; the best of 9 rounds, the order of the three runs rotated each round):

| | all rules | all but this one | this rule alone |
| --- | ---: | ---: | ---: |
| the corpus (5,477 files) | 21.8 ms | 17.3 ms | 5.6 ms |
| codeimage (1,227 files) | 4.2 ms | 3.6 ms | 1.0 ms |

A light walk of each module importing `createSignal` or `createStore` (a necessary condition:
a call by name, directly in a function that may be a scope, of a name some `[…, set] = …`
pattern binds) gates building the call graph; without it the rule alone cost 13.5 ms on the
corpus. Whole process (`solid-check <dir> --no-cache --no-types`, the default preset, CPU time,
median of 21 alternating runs): the corpus 607.1 ms on `main` and 606.2 ms with the rule;
codeimage 155.9 and 154.0 ms, within the run-to-run spread (interquartile ranges 59 to 80 ms and
about 10 ms). Nothing changes in compiled output (`crates/solid_diff/tests/checks.rs`).
