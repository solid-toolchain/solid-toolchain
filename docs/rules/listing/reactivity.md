<!-- solid/reactivity: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/reactivity` | a top-level `const` (or a `let` nothing writes) of a component holding a value read once (`CheckCx::captures`, `solid_semantic::snapshots`), at a path the module shows can change: a prop (`props.a`, on the props, Solid's `merge`/`omit` of them or an alias of either, `const p = props`: the props premise), a signal's call whose setter is used, a store's member chain at a path the module writes, a memo's call whose function re-runs on a read its result is computed from, a store's member destructured, or a value computed from such reads with operators only (`props.size ?? "md"`, `count() * 2`), unless every read is a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags (its binding's, member tags `<o.k />` of a `const` object, or the tags of a lookup `const C = o[k]` of a private `const` object holding it, #385), direct calls with an object literal of constants (`Card({ title: "x" })`) and row callbacks over a `const` array of such literals (`ROWS.map(Row)`), each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread (but of a literal, of a `const` object of constants only this component's tags spread, of a keyed `<For>` item over a `const` list of data literals (one given to a local identity function included) or over `Object.entries`/`Object.values` of a `const` object literal of them, only this component's tag spreads, or of the props object of a component whose own code only reads it, every key no attribute after the spread writes again that component's prop, #385 R3), the props never written; a read two keys deep, `props.data.type`, when the prop is so and every value it holds is a `<For>` row's nested data literal holding a constant there, which no component reaching it writes into or hands on: `PropConstancy::nested`); also the top-level `const`s of a function the body calls in place at its top level (an IIFE, a `.tsrx` setup code block) and `const x = (() => expression)()`, used as a whole value: in a tracked JSX position; in the own code of a computation or a native element's function child; in code that runs after the body (a native event handler and its helpers, a timer, an observer, `onCleanup`, an effect or a computation that re-runs). Not a member of a value (`props.user.name`, `user().name`), an array pattern, a use marked `/*@static*/`, a cleanup or computation under a `createRoot` callback. Not a value handed whole to a component of this module that never reads that prop where its code runs (#385 R2, `CheckCx::never_read_by_receiver`: `<B key={x} />`, `B` rendered only by this module's tags and direct calls, every render site seen; its plain props parameter used only as `p.k` reads, never written, its `arguments` unread; `p.key` read only in the callback of `onMount` from `solid-js`, which Solid 2.0.4 does not export, so it never runs; a method called on `p` where it runs inert at every site; a read once per instance, in setup or `onSettled`, is still reported: a component created after an update reads the old value). Also a signal read after an `await` in an async computation (the in-place `async` compute function of a proven `createMemo`, `createEffect` or `createRenderEffect` created by a top-level statement of a component's body): in its own code, in a top-level statement after one that awaits whenever it completes, a call of the accessor of a signal a top-level `const [s, setS] = createSignal(literal)` of the same body creates before it (no options), its getter handed to no one (`CheckCx::escaped`, every use a direct call outside a component's props) and its setter only called, in a native element's event handler, with a primitive literal other than the initial one (not a prop's, a store's or a memo's read: a tracker outside the component may recreate it), run in the client build whenever the body runs to it (`CheckCx::reach`: not after an unconditional `return`, `throw` or `break`, nor in a branch the mode facts rule out or do not decide), when the code before the `await` reads nothing tracked (the compute function's parameters plain names): the effects oracle (`CheckCx::effects`, every build) follows it to the `await` and accepts only a read of a binding it does not prove initialized (named, with its plain alias: `Calls::canonical`; a read rooted at either is silent), any other step (an accessor's call, a member read, any call, code the module does not see, a conversion, an `await` of another value) silencing the computation, and main's walk of it too (nested functions included, at most 256 nodes, no code of the module's run, the accessor never named: every report is one `main` makes), and when the module cannot run the computation again by hand (it imports neither Solid's `refresh` nor `Errored` nor a Solid namespace, names no unbound `Errored`, and the memo's binding is plain and does not escape: `CheckCx::escaped`), and only where the stale value shows (#246: an async memo returning the read, shown as `{m()}` in the returned template of a component kept mounted, written by an `onClick` before it on an element nothing makes inert, in a module that reaches no element) (no fix) Also a member of a rendered component's props object (the parameter, `merge`/`omit` of it, an alias: the props premise) assigned or updated (`props.label = …`, `props.n++`, `p[key] ??= …`), not a member of a member, `delete` or a destructuring target, nor a write that never runs in either build (`CheckCx::reach` is `Reach::NEVER`: `if (false)`, a `const` the constants fold, after a `return`), where TypeScript accepts the write (`report_where_accepted`: TS2540 on a `readonly` prop is TypeScript's) (no fix). Every kind: reported unless the facts prove its site never runs in either build (`CheckCx::dead`, ruling M: a component never rendered, code after a certain throw, a function never called, a part of the JSX never read) | read the source there, when the value is one proven source's read (never a computed value), every name means the same at the use, the use is not in an effect's callback or a helper the setup or an effect also calls, and the update the fix makes live changes only a native element's text, by a whitelist (`CheckCx::update_reach`, #241): the use is the whole expression of an allowed attribute (`title`, `class`, `lang`, `dir`, `role`, `aria-*`, `data-*`; `alt` on `<img>`, `placeholder` on `<input>`/`<textarea>`, `colspan`/`rowspan` on `<td>`/`<th>`) or text child of an allowed native element in the JSX the component returns, no component, `?:`, `&&` or child expression on the way, each other attribute and child of the element and each tracked attribute of its template a literal or a read of a name nothing writes, in a closed module (no unbound name but `Math`, `JSON`, `Number`, `String`, `console`, `Array.isArray`, a few functions and constructors, none written; no `toString`, `valueOf`, `toJSON`, `toPrimitive`, `prototype`, `constructor`, `createElement`, `children`, `this`, `import()`, `delete`, computed key that is no literal, `Observer`; no `ref`, directive, spread, custom element or `<style>`; handlers functions whose parameters only read the event's key or `checked` (never `value`: an `<output>`'s is its text), listening to what a person does; no style naming a transition or an animation), of a calm source (the component's own props parameter's member, the component rendered only by tags passing a literal, a name or a `createSignal` accessor's call; or such a call; a child or `class` needs a primitive: literals written to the signal). Never in a function: a handler, a timer, a cleanup or a computation |

## check-readme-decisions

| `reactivity` | the props objects; a value read once | its own syntax over the initializer (`source`, `derived`), `Origins::primitive` | `solid_semantic::snapshots::Captures` (the props premise with its hidden keys; `Calls::changes` for a signal, `snapshots::Stores` for a store's path, `Timing::changes` for a memo; `Inline` for the fix; `Unproven` with the reason otherwise), kept by component |
| `reactivity` | code that runs after the body; a tracked computation | — (JSX only) | `Calls::runs` roles (S, with `Microtask`, `Observer`, handlers bound by name, `Inserted`), `snapshots::Settled` and `Timing` (the module's re-runs under the props premise, `After` with its anchor, `strict`, `detached`) |
| `reactivity`, `no-destructure` | where a binding is read (tracked JSX, marked static, whole or through) | a walk of each component's subtree | `solid_semantic::snapshots::Placements`, one walk of the module, by reference (`CheckCx::placements`) |
| `reactivity` | a value handed to a component that never reads it (#385 R2) | — | `CheckCx::never_read_by_receiver` (`cx/once_reads.rs`): one walk of the module (component tags' whole-identifier attributes; each function's plain first parameter, its reads by key where they may run: never in an `onMount` callback of `solid-js` under a resolving host), with `Calls::bound`, `CheckCx::renders_alone`, `CheckCx::prop_values` (every site seen), `PropConstancy::inert_method` (a method's `this`) |
| `reactivity` | a zero-argument call of a `const`/import is an accessor read | always the type layer (`Ask::Accessor` at the callee) | `Origins::accessor` first: anything imported from Solid (`createUniqueId`, `createSignal` destructured), a function, class or value of its own type is no accessor (nothing asked); an imported callee carries its import (`ImportedToken`) and `solid_project` settles it from the summaries (D8 `plain`); the type layer only for the rest |
| `reactivity` | `initial*`/`default*`/`static*` names, `props.children` | names | kept: eslint-plugin-solid's conventions |
| `reactivity` | a read after an `await` in an async computation | — | `Calls::primitive` (proven, the in-place first argument; the signal's `createSignal` call), `Calls::tracked`, `Calls::changes`, `Calls::uses` (the getter's and the setter's), `Calls::runs` (`Scheduled::Handler`), `Calls::canonical`, `Calls::escaped_sources` (`CheckCx::escaped`), the effects oracle (`CheckCx::effects`, its accepted step: no cap) and main's walk of the code before the `await` (256 nodes), mode reach (`CheckCx::reach`), the module's imports; the component's top-level statements (the signal's, then the computation's) and the statements' order (a top-level statement after one that awaits); #246: F1 (`CheckCx::executes`), M6 P1 and P2 (`CheckCx::template`, `CheckCx::survives`), `CheckCx::returned_root`, `CheckCx::may_reach_elements` (M2's `Delivery::reached`, F4) |
| `reactivity` | a write to a prop | — | `Calls::tracked` (`Props`: the parameter of a rendered component, never reassigned), `CheckCx::captures` (its props objects), `Calls::uses` (`UseKind::Member { write: true }`: the candidates, before any walk); the modes fact for a write that never runs (`CheckCx::reach`, asked of the writes found), then the dead-code fact (`CheckCx::dead`, both builds); TypeScript's rejection codes at the written member |

## check-readme-facts

- `reactivity`: components, imports, origins (primitives, accessors), scoping, the JSX facts; summaries and types for an unknown callee; the dead-code fact (`CheckCx::dead`, ruling M), asked of a report only.

## compiler-readme

| `solid/reactivity` | a prop, store or signal read once into a `const` in a component's body, then shown in JSX (which never updates), read in a computation (which never tracks it) or read by code that runs later (an event handler, a timer, a cleanup, an effect: it reads the old value); fix: read it there, where that is the same program but for the read and the update changes only the text of a native element's attribute or child, in a module that can neither reach the element nor run code because of it (never in a handler, a timer or a computation). Also a source read after an `await` in an async memo's compute function, which Solid does not track, where the memo is shown and a click writes the source (#246), and a prop assigned or updated (`props.label = …`): a getter the parent passed throws, a `merge`/`omit` result ignores the write, and nothing that read the prop updates. None in code the facts prove never runs; no fix |

## architecture

- `solid/reactivity` (a narrow subset): a top-level `const` (or a `let` no reference writes)
  of a component holding a value read once (`solid_semantic::snapshots::Captures`), at a path the module shows can change: a prop
  (`props.a`, on the props, Solid's `merge`/`omit` of them or an alias of either, `const p =
  props`: the props premise, a component's
  props may change; not a key `omit` removes or a later argument of `merge` defines; not when
  every read is a prop the per-prop constancy fact, `CheckCx::prop_constancy`, proves constant
  at every render site: a component only this module's tags (its binding's, member tags of a
  `const` object, or the tags of a lookup `const C = o[k]` of a private `const` object
  holding it), direct calls with an object literal of constants and row callbacks over a
  `const` array of such literals run, each passing a constant, a
  value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>`
  parameter, a forwarded identifier) or nothing, the props never written, `merge`'s default a
  literal; a tag spreading a keyed `<For>` item over a `const` list of data literals (or
  `Object.entries`/`Object.values` of a `const` object literal of them), or the
  props object of a component whose own code only reads it, each forwarded key that
  component's prop unless an attribute after the spread writes it again, #385 R3; a read two
  keys deep, `props.data.type`, when the prop is so and every value it holds is a `<For>`
  row's nested data literal holding a constant there that no component reaching it writes
  into or hands on, `PropConstancy::nested`), a
  signal's call whose setter is used, a store's member chain at a path the module writes
  (`snapshots::Stores`), a memo's or a derived signal's call whose function re-runs on a read
  its result is computed from (`Settled`/`Timing`), a store's member destructured, or a value
  computed from such reads with operators, literals and constants only (`props.size ?? "md"`,
  `count() * 2`); the same for the top-level `const`s of a function the body calls in place at
  its top level (an IIFE, a `.tsrx` code block in setup; not one in JSX or in a closure) and for
  `const x = (() => expression)()`. Reported where it is stale: used as a whole value in a tracked JSX position
  (not in a function there, an event handler, a `ref`, a spread), in the own code of a
  computation (a compute function, a derived signal's function, a native element's function
  child: `Settled::tracking`), or in code that runs after the body (`Timing::after`: a native
  event handler and the helpers it calls, a timer, an observer, `onCleanup`, an effect half or
  the untracked code of a computation that re-runs, with what they hold). Fixed by reading the
  source there, only where that is the same program but for the read: the value is one proven
  source's read (`Inline::Exact`; a computed value is reported and never inlined), every name
  it reads is the same binding at the use, and the use is in no function that may run where a
  read is not a plain read (`Timing::strict`: an effect's callback, a helper the setup or an
  effect also calls), and the update the fix makes live changes only the text of a native
  element (`CheckCx::update_reach`, #241, a whitelist: the use is the whole expression of an
  allowed attribute or text child of an allowed native element in the JSX the component
  returns, its element and template calm, in a closed module, of a calm source; never in a
  handler, a timer, a cleanup or a computation; module documentation of `cx/update_reach.rs`). Not
  reported: `initial*`/`default*`/`static[A-Z]*` names,
  `props.children`, a `let` written anywhere (a JSX `ref={x}` the compiler assigns included), a `var`, a computation with a call, an object or a function, a member of a
  value (`props.user.name`, `user().name`, `const { name } = user()`: the object may stay the
  same while the source is replaced, `Unproven::Field`), an array pattern, a store path nothing
  writes, a memo that returns the same value, uses that read through the value (`node.kind`),
  a JSX tag, a use inside an expression marked `/*@static*/` (at any depth), a cleanup or a
  computation under an owner the module does not show to outlive it (`Timing::detached`:
  a `createRoot` callback and what it calls), code whose timing the facts do not show (a
  callback passed to a component or a function, `queueMicrotask`, `promise.then`), a
  module that may be a classic script, and a value handed whole (`<B key={x} />`) to a
  component of this module that never reads that prop where its code runs (#385 R2,
  `CheckCx::never_read_by_receiver`: `B` rendered only by this module's tags and direct calls,
  every render site seen; its plain props parameter used only as `p.k` reads, never written,
  its `arguments` unread; `p.key` read only inside the callback of `onMount` from `solid-js`,
  which Solid 2.0.4 does not export, so it never runs; a method called on `p` where it runs is
  inert at every site): a getter there would show nothing new either. A read once per instance
  (setup, `onSettled`) is not enough: a component created after an update, under `<Show>`,
  reads the parent's first value from a snapshot and the current one from a getter.
  A second kind: a signal read after an `await` in an async computation (the `async` compute
  function written in place in a proven `createMemo`, `createEffect` or `createRenderEffect`
  created by a top-level statement of a component's body): in its own code (not a callback, a
  nested function or JSX), in a top-level statement after one that awaits whenever it completes
  (`await x;`, `const v = await x;`), a call of the accessor of a signal the same body creates
  before it (`const [s, setS] = createSignal(literal);`, a top-level statement, no options), its
  getter handed to no one (`CheckCx::escaped`; every use a direct call outside a component's
  props) and its setter only called, in a native element's event handler's own code, with a
  primitive literal other than the initial one. Not a prop's member, a store's or a memo's: a
  tracker outside the component may recreate it. Not when the code before the `await` reads
  anything tracked (a source read there may be written with the one read after it): the effects
  oracle (`CheckCx::effects`, every build) follows that code to the `await` and accepts only a
  read of a binding it does not prove initialized, which names it (with its plain alias:
  `Calls::canonical`; a read rooted at either is silent); any other step (an accessor's call, a
  member read, any call, code the module does not see, a conversion, JSX, a class, a loop,
  `try`, an undecided branch, an `await` of another value; also a compute function whose
  parameters are not plain names) silences the computation. Only a read the client build runs
  whenever the body runs to it (`CheckCx::reach`: not after an unconditional `return`, nor in a
  branch the mode facts rule out or do not decide); never in a module that may rerun the
  computation by hand (Solid's `refresh` or `Errored` imported under any name, `Errored`
  unbound, a Solid namespace, the memo's binding escaped or not plain). And main's walk of the
  code before the `await` (nested functions included, at most 256 nodes, no code of the
  module's run, the accessor never named): every report is one `main` makes. And only where
  the stale value shows (#246): an async memo (not an effect, given no options) returning the
  read whole (not a boolean: Solid renders none), joined to a string literal or as a
  template's only substitution, in the first statement after the `await`'s but for local
  signal reads, each write of the initial value's type; F1 proving the memo created in a component kept mounted (an exported entry, or a local
  component an entry returns whole); `{m()}` the whole child of a native element of the
  component's returned template (F1 creates it, M6 P1 and P2: computed at creation, kept); a
  setter call that an `onClick` handler on an element of that template before the read runs
  first whenever it fires (its expression body, or its first statement; not a generator; one
  `onClick` only), no `disabled`, `inert`, `hidden`, `popover`, `style`, `ref` or spread on the
  writer, the read's element or their ancestors, plain flow tags only), in a module that reaches no element (`CheckCx::may_reach_elements`). The writer
  never mounted, the memo never read, the writer `disabled`, a `ref` that stops the click, a
  read that does not change the value: silent. Solid 2.0.4 tracks an async function's reads
  only until it awaits. No fix.
  A third kind: a member of a rendered component's props object (the parameter, `merge`/`omit`
  of it, an alias) assigned or updated, the object itself the target's object (not a member of a
  member, `delete` or a destructuring target, nor a write the modes fact proves never runs in
  either build, `CheckCx::reach`), where TypeScript accepts the write. In Solid
  2.0.4 a prop passed as an expression is a getter without a setter (the write throws in strict
  code), a `merge`/`omit` result ignores it, and a write that lands notifies nothing. No fix.
  A plain signal proven never to change (`Calls::held`) selects the branches of an initializer
  it decides (`a() || props.x`, `a` holding `false`): when `main`'s walk, which keeps every
  branch conditional, finds no snapshot, a stricter walk whose only source is a props member
  does (`Snapshot::folded`), in a component the module does not render alone
  (`CheckCx::renders_alone`). Where only memos are read, the first one decides whether the
  snapshot waits on a change (`Snapshot::waits_on_a_change`), or that grant does.
  A snapshot every leaf of which is invariant or a read of a plain signal no write of which can change it (fact M1, `CheckCx::unchanging`: every use of its setter may not run, is dead in both builds, `CheckCx::dead`, a branch the constants never take, after a certain throw, a literal `<Show when={false}>`'s children, a slot a local component never reads, an empty array's callback, or writes the value held, the initial literal, `set(s())`, `set((p) => p)`; a setter passed on, exported or aliased is a premise: whoever receives it may write another value) reads no
  change; nor does a read after an `await` of such a signal (#246: its only writer under
  `<Show when={false}>`, or after a call of a helper that always throws).
  A product that is `+0` whatever its sources hold reads no change (`Calls::range`: one factor
  only ever `0`, the other only ever a finite literal at least `+0`; `0 * b()`, `n() * m()`
  with `m` always `0`, #207); one that may be `NaN` or `-0` (`Infinity`, a negative or unknown
  write) is a snapshot as before.
  Every kind is silent where the dead-code fact proves its site never runs in either build
  (`CheckCx::dead`, ruling M, #259).
  The lifetime premise: every report assumes the component may still be mounted when the
  source changes. A component its parent unmounts before the source changes is reported too;
  a caller the module does not see may render it conditionally.

## lint-design-status

✅ shipped (narrow subset; nothing the facts prove never runs)

## lint-design-plan

widen within zero-false-positive bar
