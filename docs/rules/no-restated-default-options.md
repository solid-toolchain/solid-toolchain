# `no-restated-default-options`

A style rule (`crates/solid_check/src/rules/no_restated_default_options.rs`), eslint-plugin-solid's
id, `error` in `solid/v2-strict` only. Rebuilt on the facts of #50 and #68 and #25's keys: it
decides from Solid 2.0.4's defaults table, the call graph's identities, the constants' keys, the
component props, the `<Show>` lowering, the comments and TypeScript's answers, and reads no
syntax a fact answers.

The plugin reports `keyed` on `<For>` (`true`) and `<Show>`/`<Match>` (`false`). This rule reports
what restates a default for Solid 2.0.4, with a fix that removes it and changes nothing at run
time: the same two props (not `<Match>`), and the primitives' options the same table lists.

```tsx
<For each={rows()} keyed>{(row) => <li>{row}</li>}</For>      // fix: <For each={rows()}>
<A><Show when={user()} keyed={false}><b /></Show><i /></A>    // fix: <Show when={user()}>
createMemo(() => n() * 2, { lazy: false })                     // fix: createMemo(() => n() * 2)
createMemo(() => n() * 2, { name: "d", sync: false })          // fix: { name: "d" }
createEffect(() => n(), (v) => log(v), { defer: false })       // fix: createEffect(() => n(), (v) => log(v))
createSignal(0, { ownedWrite: false })                         // fix: createSignal(0)
mapArray(rows, (row) => row, { keyed: true })                  // fix: mapArray(rows, (row) => row)

<div><Show when={user()} keyed={false}><b /></Show></div>     // silent: without it, lowerShow makes it a ternary
<Match when={a()} keyed={false}>…</Match>                      // silent: Match hands its props out
<For keyed={true as boolean} each={rows()}>…</For>             // silent: TypeScript's (TS2769)
createMemo(fn, { ...base, lazy: false })                       // silent: the spread's `lazy` would show
createMemo(fn, { loadingValue: undefined })                    // silent: read by presence
createMemo(fn, { lazy: false, get name() { return Object.keys(this).join(); } })
                                                               // silent: the getter sees the object
mapArray(rows, fn, { keyed: true, fallback() { return "keyed" in this; } })
                                                               // silent: the server calls options.fallback()
```

## Solid 2.0.4's defaults

`solid_semantic::defaults` (new): what passing the value does exactly what leaving it out does,
read off every build of 2.0.4 (`@solidjs/signals` `prod`, `dev`, `observe`; `solid-js` `solid.js`,
`solid.dev.js`, `solid.observe.js`, `server.js`, `server.dev.js`, `server.observe.js`):

| Primitive or component | Option or prop | Default | How every build reads it |
| --- | --- | --- | --- |
| `createSignal`, `createOptimistic` (argument 1) | `ownedWrite` | `false` | truthiness (`signal()`, `computed()`); the server never reads it |
| `createMemo` (argument 1) | `lazy`, `sync` | `false` | truthiness (`computed()`, `setupComputedNode()`; the server's `createMemo`/`createSyncMemo`) |
| `createMemo` | `transparent` | `false` | `options?.transparent ?? false`; the hydrating client's `options?.transparent \|\|` |
| `createEffect`, `createRenderEffect` (argument 2) | `defer`, `schedule`, `sync`, `transparent` | `false` | truthiness (`effect()`, `createEffectNode()`; the server's `!options?.defer`), `transparent` as above |
| `mapArray` (argument 2) | `keyed` | `true` | `typeof keyed === "function"`, `keyed === false`, `keyed !== false` (client and server) |
| `<For>` | `keyed` | `true` | copied into `mapArray`'s options |
| `<Show>` | `keyed` | `false` | `const keyed = props.keyed`, its truth only; but `lowerShow` reads its presence |

Every reader reads the options through `options?.`, a `!= null` guard or a default parameter,
and copies them only by spreading, so an options object whose only option restates its default
is the same as none: the fix then removes the whole argument. Not listed: `loadingValue`
(`"loadingValue" in options`: `undefined` is a real first value), defaults of `undefined`
(`equals: undefined`), `<Match>`'s props (returned to whatever holds the value), every option
whose default is not read by truth alone or not verified in every build.

## Who else can tell

The table says how Solid reads an option. Two more things can tell a value from its absence
(sol-pr28-r2), and the rule is silent on both:

- **The object's other properties.** A getter or setter runs with the options object as `this`
  (`createEffect` spreads its options; the others read them by name), and so does a function
  Solid calls on the object (the server's `mapArray` calls `options.fallback()`). The options
  fact (`defaults::restated`) lists an option only when every other property is `key: value`
  with a value that can observe no receiver: a literal, a template or an arrow function. A
  method, a shorthand, a name, a call or a `function` expression refuses the whole object.
  This asks what a value *is*, not what evaluating it runs, so the effects oracle (research C5)
  does not decide it: reading `fallback` runs nothing, and the function it holds sees `keyed`
  (the runtime test's `maparray-fallback-by-name` and `maparray-fallback-by-name-folded`).
  A sibling prop's expression cannot do the same to a props object: the compiler hoists the
  enclosing `this` out of the getters it writes (held by the runtime test's
  `for-this-in-sibling-prop`).
- **`Object.prototype`.** The options object without the option, the props object without the
  prop and the `{}` a server build defaults its options to all inherit from it, so a `keyed`
  or `lazy` defined there is what the runtime reads after the fix. No module can prove its
  program leaves `Object.prototype` alone: that is the premise every fact rests on
  (`solid_semantic::calls`, `values`), and the rule's too. The rule declines where the module
  itself may write it (F4's `Builtin::ObjectProto`, `solid_semantic::intrinsics`, M11: the
  prototype held, written through or reached by reflection, a key writer on anything but a
  fresh literal, one of its own methods written on any receiver, a string holding `prototype`
  or `__proto__`, an opaque module). Until M11 this was a search of the source text, a comment
  included.

## Which fact answers what

| Question | Fact |
| --- | --- |
| Is this call Solid's primitive, this tag Solid's component? | The call graph: `Calls::primitive` (proven: the callee is the import binding itself or a namespace member, from `solid-js`, `@solidjs/signals` or `@solidjs/web`; no spread argument) and `Calls::component` (new: a value import of the component from `solid-js` or `@solidjs/web` under any local name, or a namespace member; never an unbound built-in, which the compiler imports from the configured `moduleName`, gate-pr28). Both are built with the host's aliases (`CheckCx::solid_host`, one cell, `Host::of_bundler`), read once per document: a string alias that is, holds or is under a Solid specifier (Vite matches `find` or `find/…`, so `@` and `~` touch nothing), a regular expression that may match one (read off its source: no flags, a `^`, then literal text; anything else is unbounded), or an entry the host cannot describe (a `customResolver`: `Alias::Opaque`) leaves no identity proven. Vite's own `/^\/?@vite\/env/` and `/^\/?@vite\/client/` keep the premise, so an ordinary Vite config reports. Without a bundler (the command line) the premise stands alone. Held to Vite 8.3.5's own resolver by `packages/vite-plugin/src/lint-render.test.ts`. Not seen: a plugin's `resolveId`, `tsconfig` paths applied by a plugin (#71). |
| What is its default? | `SolidPrimitive::defaults`, `SolidComponent::default_of` (new, above). |
| Is the value the default, written so that TypeScript accepts it and removing it runs nothing? | `defaults::literal` (new): a boolean literal, that literal `as const`, or `!0`/`!1`, in any parentheses, read as the boolean it writes. Anything wider has a TypeScript diagnostic of its own or widens the type (rev-facts-pr28 B2, sol-facts-pr28 #1: `1 > 0`, `true as boolean`, `satisfies`, `!null`, `??`, ...), so another form (#71 item 5) needs three facts: the constants fold it to the default (`CheckCx::value`), the effects oracle proves its evaluation runs no user code and completes in every build, a suspension counted (`CheckCx::effects`), and TypeScript is known to report nothing in its span (`report_where_unreported`: a file it does not check, or the type layer's answer). `keyed={K}` with `const K = true` stays silent: the oracle does not prove `K` initialized where it is read (rendered before the `const`, the read throws: the runtime test's `for-keyed-const-before-init`). |
| Does anything else supply the prop? | The component's props (`Render::component_props(node).sole(name)`: the one entry of its name, no spread before or after it, no `__proto__` entry: sol-facts-pr28 #2, gate-pr28's TS2783 overlap). Asked last, for a reportable prop only: the module is planned once, on the first such prop. |
| Does anything else supply the option, or see it? | The options fact (`defaults::restated`, new, over `CheckCx::keys`, #25), asked of the object literal written as the primitive's options argument (`createSignal({ lazy: false }, { ownedWrite: false })` reports the second object): no spread, no `__proto__`, every key's name known, the option defined once with a value (not a getter, a method, a shorthand or a computed key), and no other property that can observe the object (above); `Err(Observes)` says which. |
| Does a prototype supply it once it is gone? | `CheckCx::intrinsics().intact(Builtin::ObjectProto)` (F4, M11): `false` when the module may write `Object.prototype` (above). A write in another module is the premise. |
| Does removing `<Show keyed>` change what `lowerShow` does? | `CheckCx::show_lowering` (new: `ShowFacts::as_if_lowered`, as if `lowerShow` were on, its production default; one walk per module, or the analysis's own facts when the host lowers) and `ShowFacts::lowered_without`: reported only on `Some(false)`. Unknown when the options carry no runtime module and the module imports `Show` or a primitive the lowering reads from a module that may be the configured one. |
| Does TypeScript report the span itself? | `Ask::Rejected` in the non-gate form (`report_unless_rejected`: the forms are accepted, so without a type layer it reports): not reported where TypeScript reports TS2322, TS2353 or TS2769 starting in the prop or property. TypeScript elaborates an overload failure elsewhere on a `<For>` (a bad `each` or child) onto `keyed` itself. Held to `typescript@7.0.2` by `tools/types/solid_types_tsrs/tests/no_restated_default_options.rs` (19 rows). |
| Can the text be removed? | The comments fact's removals (`fix::remove_attribute`, `fix::remove_property` (new), `fix::remove_argument`): no line break that ends a `//` comment is deleted, two tokens never meet, a comment that means something inside the removed text (`@jsxImportSource`, `@refresh`, ...: rev2-facts-pr28 B3) or right before it refuses the fix; the report stays. |

## Fixes and the fix check

Declared to the fix check as `Contract::SAME_BEHAVIOUR` (`solid_fuzz::fixes::DECLARED`): the
code changes (the props or options object loses a property), and the two sources must run the
same under Solid 2.0.4 in every mode, updates included. The gate runs the rule's tests' whole
modules (`MODULES` in `crates/solid_check/tests/no_restated_default_options.rs`, one per fix
shape), the in-repo inputs and a fuzz run; `solid-fuzz --fixes --rule
solid/no-restated-default-options --iterations 50000`: 72 fixes checked, 68 rendered, 0 failing.

Runtime agreement, `crates/solid_equiv/tests/no_restated_default_options.rs`:

- 8 reported probes (`For keyed` with a reorder, aliases and namespaces, `Show keyed={false}`
  with an escaped accessor, every primitive option), each against its fix as a pair in the DOM,
  SSR and hydration, `lowerShow` on and off: no difference; each probe logs no error.
- 9 silent ones against the same source with the option or prop removed by hand: `<Match>`,
  a lowerable `<Show>` (only with `lowerShow` on), `__proto__`, a spread before, a value that is
  not the default (`For keyed={false}`, `lazy: true`, `defer: true`), a spread supplying the
  option, `loadingValue: undefined`: each differs.
- The development build (`runner/dev_writes.cjs`): the options and their fixes log the same runs,
  writes and errors (`ownedWrite: false` refuses the owned write on both sides); `ownedWrite:
  true` removed by hand does not.

## Reports

| Input | eslint-plugin-solid | solid-check |
| --- | ---: | ---: |
| codeimage `bba0b866` (1,222 files) | 2 | 0 |
| smail (92 files) | 0 | 0 |
| corpus (5,384 files) | 0 | 0 |
| conformance (`checks.golden`) | — | 1 |

The plugin's two on codeimage are `<Show … keyed={false}>` children of a `<div>`
(`ThemeBox.tsx:32`, `Showcase.tsx:119`): without `keyed`, `lowerShow` turns both into ternaries,
so removing it changes the output, and the rule is silent. The corpus's `keyed` props are all
non-defaults (`<For keyed={false}>`, `keyed={(item) => …}`, `<Show keyed>`), and its options
`true`. The conformance one is `<For each={rows} keyed>` in `flow.type-tests.tsx`.

## Cost

The trigger is syntax, one pass: an attribute of a listed name with a literal value (or a name or
an operator), or an object literal argument holding one. Only then are the facts asked (the
constants and the effects oracle only for a value not a literal form): the call graph (once per module,
the host's aliases read once with it: `aliases_are_read_once` holds n candidates under n aliases
to linear time), a hash lookup per candidate, the object's keys and the options fact (one pass
each), the prototype evidence (one search of the source per module), the `<Show>` lowering (once per module)
and, last, for a reportable prop, the render facts (the module planned once). Linear: the scaling
catalog's `siblings/restated-options`, `siblings/commented-options`, `size/long-options`,
`size/long-commented-options` and `siblings/restated-props` (27 shapes, 189 cases) are linear by
counters and allocations; no other case moved past its baseline; the corpus gate's counters
+0.059%.
