# `prefer-for`

A performance rule (`crates/solid_check/src/rules/prefer_for.rs`), eslint-plugin-solid's id,
`error` in every preset. It reports `{items.map(item => <li />)}` as a JSX child the compiler
re-evaluates, and offers `<For each={items}>{item => <li />}</For>` where the facts prove the
rewrite keeps the program's behaviour. Where they do not, the report stays, with the same
message and no fix.

## Lists that read nothing reactive are not reported

`.map` makes its rows again only when the child re-runs, and the child re-runs only when its
list's expression reads a reactive source. A list proven to read none is not reported, typed or
not: `<For>` would keep nothing `.map` makes again. Such a **plain list** is a literal of
constants or a `const` holding one (`SIZES.map(…)`); a fresh array the built-ins make from
values that read nothing (`Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`);
a `const` array literal, or another fresh array made there (`["a", "b"].map((label) => ({
label, state: create() }))`), that only `.map` callbacks reach; a `const` snapshot of a plain
signal (silence). And, since #386 (the corpus audit's P1, fourteen reports in ark, kobalte,
solid-primitives and TanStack; runtime pair `crates/solid_equiv/pairs/prefer-for-nothing-reactive`:
`.map` and `<For>` differ there only in `<For>`'s own body and its rows' hydration keys):

- **The module's own data**: a `const` (not exported in any form, never written) holding a
  data literal of primitives (object and array literals of primitive literals, no getter,
  method, spread or hole), a row of one (`item` in `items.map((item) => …)`, nested rows
  included), and their members: `Array.from({ length: item.lines })`,
  `[...Array(item.lines)]`, `Array.from({ length: section.lines ?? 5 })`.
- **A plain object's member compared or tested**: `...(auth.status === "loggedOut" ? [login] :
  [])`, `auth` a `const` object literal of data properties (methods as arrow values included)
  whose members the module writes at static keys.
- **A relative namespace import's entries**: `Object.entries(platform)` with `import * as
  platform from "../src/index.js"` (an ES module's namespace object; not a package's, not a
  `.cjs` module's, not through `Array.from`).
- **A list chosen by a test that reads nothing**, each list it may give being plain.

**The premise (silence only, never a fix):** no code makes the module's own literals reactive.
The data may be handed to a component (`<Toc.Root items={items}>`), a hook, a call, an importer
or a local alias; what that code does is premised: that it installs no accessor on the literal,
changes no prototype, and stores in it no reactive value (a store, an object with a getter or a
conversion of its own). What the module itself does through the binding or its rows is checked,
and declines the whole literal: a member written with a value not proven primitive, at a
computed key or at `__proto__`, or as a destructuring or loop target; a mutating method
(`push`, `sort`, `splice`, …); a member `Object.prototype` gives (`valueOf`, `__proto__`,
`__defineGetter__`); a chain of it given to `Object.defineProperty` or any method of `Object` or
`Reflect` but `keys`, `values` and `entries`; a callback taking the array itself (a third
parameter, a rest, a `function` reading `arguments`). The walk follows the data past a method's or a
built-in's result (`items.at(0)`, `items.filter(f)`, `Object.values(conf)`), into a `for … of`
variable, a local alias (`const first = items[0]`, `const c = conf`) and any name a callback given
it binds: a write or a getter through these declines it too, and so does exporting a record or
an alias. A plain object's member is only compared
or tested: converted (`Array.from({ length: auth.n })`, `auth.n > 1`) or read deeper, it stays
reported. Where the premise fails, the cost is a missed report, never a wrong one.

Still reported: a list built from records reached through local functions and collections
(solid-router's `claims.spec.tsx:1071`, `uniqueLinks.filter((link) => !link.end)` over a spread
of a `Map`'s values): proving its records plain needs dataflow the rule does not follow (a
follow-up of #386).

## The fix's premise: `<For>` keeps each row

`.map` runs the callback again for every item whenever the list changes, and the compiler
replaces every row's DOM. `<For>` runs it once per item and keeps the row of every item that
stays. So after an update, a row `<For>` keeps is the **same DOM node**, where `.map` made a new
one:

- an uncontrolled `<input>` keeps what the user typed, its selection and its focus;
- a running CSS transition or animation continues;
- a `ref` keeps pointing to the node it was given (no new `ref` call for a kept row);
- under hydration, the node the server rendered is kept (`.map` replaces it at the first
  update).

That difference is **the fix's purpose**, not a behaviour change it introduces: it is what
the rule reports. The runtime twins (`crates/solid_equiv/tests/prefer_for_fix.rs`) leave out
exactly this (the runtime's own trace, `order`, and the nodes a hydration reuses,
`hydration`) and compare everything else: the DOM after each step, the console, every call.
"A fix never changes behaviour" means: nothing but the rows' identity.

## Where the fix is withheld

Everything else a row shows after an update must be the same under both forms, so the fix is
withheld wherever the row's code can tell them apart (#146, #232):

- **The callback's shape:** a rest, a third parameter, an index that is a pattern, has a
  default, is written or is typed, `arguments`, `this` in a `function`, a pattern or default
  for the item (but names over plain data the list makes).
- **The callback's own code** runs user code, or reads a binding that may hold another value on
  the next run (the effects oracle; `.map` runs it again, `<For>` once).
- **(a) A tracked slot runs user code:** a call that is no Solid accessor nor a pure built-in
  given primitives, a member read that may run a getter, `new`, a write, a user component, a
  `ref`.
- **(b) A slot's value is not proven a primitive** (an object's `toString`, a `using`
  resource's `Symbol.toPrimitive`): `.map` converts it again on every run. The facts prove
  literals, operators' results, the index, the items of a literal list of primitives,
  `Object.keys`, a `typeof` test's binding; the type layer may prove the item (below).
- **A row divides by its item** (`1 / n`, `n ** -1`, or an alias the callback declares):
  `<For>` keeps a row whose new item is `===` its own, so the row made for `0` stays for `-0`,
  which only `/` and `**` tell apart (`1 / -0` is `-Infinity`).
- **The receiver** is not a dense array the facts prove made where it is written (`<For>`
  renders a row for each hole `.map` skips, and nothing over a custom collection).
- **Inside JSX a user component is handed**, unless the component is proven to insert it in
  place (the rows are created at another time during hydration, #61).
- **A module that patches or observes a built-in** (fact F4): `<For>` stops calling
  `Array.prototype.map` and makes other runtime calls.

### The item proven a primitive by its type (#232 (b))

With the type layer (the project host with types, `solid_typed`), the item counts as a
primitive over `Array.from(props.items)` (one argument, the global `Array`) or
`[...props.items]` (one spread, nothing else) where TypeScript proves the props member
**declared** an array of primitives: `Array<T>` or `ReadonlyArray<T>` (or a union of such
arrays) whose element type is `string`, `number`, `bigint`, `boolean`, a literal of those,
`null` or `undefined`, or a union of these (`Ask::PrimitiveItemsMember`). The fix is then
offered only where every question of the grant answers yes (`CheckCx::primitive_items_grant`,
the T-gates `components-return-once`'s `<Show>` grant uses): a project checks the file (no
`// @ts-nocheck`, no unchecked JavaScript), the member's declaration is checked (not in a
`.d.ts`), TypeScript reports nothing over the receiver or the exporting statement, no
`@ts-ignore`/`@ts-expect-error` covers them, no call may narrow the props where they are read,
the fixed text type-checks as the original (`Ask::Verify`), and the props are those of a
function the module exports as itself and never calls or renders (its callers are unseen).

```tsx
// Fix offered with the type layer (hydratable: false):
export function List(props: { items: string[] }) {
  return <ul>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;
}
```

Never granted: `any`, `unknown`, a type parameter (constrained or not), `object`, `{}`,
`String`, a branded `string & { … }` (a primitive at runtime, but not one the checker's flags
state), an enum, `symbol`, a template literal type, a tuple, a `Set`, an optional member
(`Array.from(undefined)` throws), a cast or a map function in the receiver, a component the
module renders, a list the module uses other than by copying it (`props.items.push(v)` in a
handler, `props.items[0] = v`, `use(props.items)`, `props.items.length`: it may put there what
the type does not state). Without a type layer (`--no-types`, a file no program holds, an unknown
answer) the report stands without the fix.

**The premise: TypeScript's soundness.** The type is a claim about what the callers pass, and
TypeScript does not check every way a value gets there. Accepted, not checked (as for
`components-return-once`'s grant): a caller passing `any` (`JSON.parse(text)` assigned to a
`string[]`, a `fetch` response's `.json()`), a cast in a caller (`rows as string[]`), an
unchecked JavaScript caller, an array a covariant alias wrote an object into
(`const w: (string | object)[] = items; w.push({})`), an array instance with an own
`Symbol.iterator`. Where such a caller hands objects, `.map` converts each again on every run
and `<For>` once per row (runtime twin `typed-residual-any`). The grant never reads through
`any` itself: a member typed `any`, `any[]` or `unknown[]` answers no.

### Under hydration (#232 (c))

Unless the host attests `hydratable: false` or that no server render exists, the client
hydrates rows the server rendered: the client's item at an index adopts the server's row for
its own item there. `<For>` keeps that row after an update, with the **server's** values;
`.map` makes it again with the client's. So the fix is withheld unless the facts prove the
server's build and the client's render the same rows:

- **The module reads its environment** (`isServer` or a namespace of Solid's modules,
  `import.meta`, a host global such as `window`, `fetch` or `Symbol`) anywhere but inside an
  event handler written in place on a native element (`<button onClick={() => fetch(…)}>`):
  such a handler runs on an event, in the client only, after hydration.
- **The row reads a name the builds may hold apart:** an import other than Solid's, a global
  (but `undefined`, `NaN`, `Infinity` and the pure built-ins called), or a binding declared
  outside the callback that is not a value the constants know, a plain signal holding a
  literal for good, a function, a class or a Solid import. A native element's event handlers
  aside.
- **The list's items may differ between the builds.** The receiver (with its own callbacks,
  `.filter(f)`) may read only literals, values the constants know, Solid's imports, the
  globals' dense-array makers (`Array.from`, `Array.of`, `Array(…)`, `Object.keys` / `values`
  / `entries`), plain signals holding a literal for good, and **list signals**: a plain
  `createSignal` whose first argument passes the same test, and every use of whose setter sits
  in an event handler written in place on a native element. A prop (`props.rows()`), an import
  (`createSignal(LIST)`), a local function, or a signal written anywhere else (a timer, an
  effect, a promise, an export) is not proven: such a write may commit before the hydration in
  one build and not in the other, whatever value it writes.

```jsx
// Fix offered under hydration:
const [rows, setRows] = createSignal(["a", "b"]);
<button onClick={() => setRows([...rows(), "c"])} />
<ul>{[...rows()].map((x) => <li title={typeof x === "string" ? x : ""}>-</li>)}</ul>

// Reported without a fix under hydration (with the fix where `hydratable: false`):
const [rows] = createSignal(LIST);                 // LIST imported
<ul>{[...props.rows()].map((x) => <li>…</li>)}</ul> // a prop
setTimeout(() => setRows(["b"]));                  // a write outside a handler
const key = Symbol("k");                           // an environment read outside a handler
```

A handler written in place can run before the rows hydrate, in the client only: a `ref`
calling `el.click()` while the client hydrates, or an element made at module scope and
dispatched to. Under Solid 2.0.4 such a write does not tell the forms apart: a write pending
at the hydration commits after it, and one committed before it makes both forms create their
rows anew (runtime twins `review-ref-click` and `review-module-click`). No twin covers an
event replayed or dispatched while a streamed `<Loading>` boundary holding the list is still
pending: the harness renders no streamed boundary.
