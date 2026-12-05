# `solid/no-destructure`

What the rule reports, and when it fixes, is in its module documentation
(`crates/solid_check/src/rules/no_destructure.rs`) and its listing
([`listing/no-destructure.md`](listing/no-destructure.md)). This page holds what is the rule's
alone.

## Fixes withheld where an object above a local is handed on (#181)

The member fix moves a read from the destructuring, which runs once when the component runs, to
each use: `value` becomes `props.inbox.value`. Code that mutates an object that read goes
through, between the two, changes what the moved read sees:

```tsx
function Mailbox(props) {
  const { value } = props.inbox;
  Object.assign(props.inbox, { value: "after" });
  return <p>{value}</p>; // "before"; main's fix rendered "after"
}
```

`crates/solid_equiv/tests/no_destructure.rs` runs this shape under Solid 2.0.4, along with a
helper, a method and the props object handed on. Main's fix renders differently in the client
DOM, in SSR, in hydratable SSR and when hydrating.

**The rule.** Each local has a path below the props: `const { value } = props.inbox` gives
`value` the path `inbox.value`. The fix is withheld when the component may hand on a value at
a path strictly above some local's path:
- `props.inbox` is above `inbox.value`.
- The props object itself is the empty path, above every local. So are Solid's `merge`, `omit`
  and `splitProps` of it, a method of it called (`props.onPick()`, whose `this` is the props),
  and a rest of it.
- A value is mapped to its path through aliases and the body's top-level destructuring.
  Through a computed key, a private field or an array or object literal, the path stops at the
  keys it shows, so it is above more paths. An object literal's spread (`{ ...props.inbox }`)
  copies the value's members, not the value: handing the literal on hands on what is below
  `inbox`, as a native element's spread does (`mutate({ ...props.inbox })` withholds the fix
  of `inbox.value.text`, not of `inbox.value`).

These positions count as handing a value on:
- an argument of a call or `new`, including spreads, `.call`, `.apply` and `Reflect.apply`;
- the receiver of a method call at any depth;
- a tagged template's part or receiver;
- the object of a member tag (`<props.inbox.View />`, `<props.View />`): the server build calls
  the tag as a method of that object;
- an attribute, spread or child of a component tag, including Solid's `<For>` and `<Show>`;
- an attribute of a custom element;
- a `ref`, `use:` or `prop:` attribute, or any `on…`, `on:` or `oncapture:` handler (an object's
  `handleEvent` runs with `this` the object);
- each member of a native element's spread, which sets it as a handler, a `ref` or an
  attribute: `<button {...props.inbox} />` hands on what is below `inbox` (above
  `inbox.value.text`, not `inbox.value`), as does `<button {...{ ...props.inbox }} />`, and
  `<button {...{ onClick: props.inbox }} />` hands on `inbox`;
- an array spread, a `for…of`, an array pattern (each runs the value's iterator), an `await`
  (its `then`), a `using` declaration (its disposer);
- a conversion: a template literal's part, an operand of `+`, `-`, `<`, `==` and the other
  arithmetic, relational, bitwise and loose-equality operators (not `===`, nor `==` against
  `null` or `undefined`), a unary `+`, `-` or `~`, `++` or `--` of a binding, the left of
  `in`, both sides of `instanceof` (`C[Symbol.hasInstance](x)` runs with `this` `C`, given
  `x`), either side of a compound assignment, and a computed key: a member's
  (`table[props.inbox]`), an object literal's or method's (`{ [props.inbox]: 1 }`), a
  pattern's (`const { [props.inbox]: x } = t`), a class member's, and a dynamic `import()`'s
  specifier (`import(props.inbox)` runs `inbox.toString` with `this` `inbox`; its options are
  only read: `with`, then the attributes' own members, each a string or the import rejects);
- a value returned (from a function of the component's own), yielded, thrown, stored, or bound
  anywhere but the body's own top-level declarations.

A direct `eval` in the component withholds every member fix. So does any member written or
deleted (`props.inbox.value = …`, `const box = props.inbox; box.value = …`, `delete box.value`),
by the write check of #170 that the rule runs first.

No call is proven to leave its arguments alone. `PURE_GLOBALS` in `solid_semantic::retained`
lists what bundlers may drop, and `Object.assign` is on it. So `String(props.inbox)` withholds
the fix too. The report never changes; only the fix goes.

**What keeps the fix.** Handing on the local's own value (`mutate(value)`,
`<Editor value={value} />`, `` `${value}` ``), a value below it
(`mutate(value.deep)`) or one beside it (`mutate(props.other)`, `props.list.sort()`). The code
then gets the object that the moved read returns as well, so it sees the same mutation either
way. A conversion counts only above a local: `` `${props.inbox.value}` `` keeps the fix,
`` `${props.inbox}` `` does not. In the parameter form, the only path above a local's
(`props.key`) is the props object, which the component can name only through `arguments`, and
that already refuses the fix; what withholds it there is below.

**Recall lost.** Measured with `solid_diff`'s `rules_over_every_input` over the corpus and the
in-repo inputs, with the check off and on (on #182's base). The reports stay at 175 and the
fixes go from 150 to 148. The two withheld fixes are both in solid-devtools:
- `OwnerNode` (`structure.tsx`): `toggleCollapsed(props.owner)` hands on the object above
  `owner.name`.
- `dgraph.tsx`: `props.listenToUpdate(pingUpdated)` hands on the props themselves as `this`.

Counting the member tags, handlers, native spreads, iterators, `await`, conversions and `eval`
(#181's third and fourth rounds) withholds no further fix there: the counts are the same.

So a component loses the fix when it passes the destructured member's object, or the props, to a
call, a method, a child component or a `ref`, or converts it.

## Fixes withheld where the parent's value is not proven plain data (#192, #195)

Handing on is not the only way the moved read and the local part. What the parent passes may
change between them without the component handing anything on:

- **A getter building a new object at each read** (#192): `inbox={{ value: { text: t() } }}`,
  `items={list().filter(…)}`. The local holds the first object; each moved read gets a fresh
  one, so a mutation of the local's (`mutate(value)`, `items.sort()`) is lost.
- **An object the parent shares** (#195): `<Mailbox inbox={BOX} target={BOX} />`, then
  `mutate(props.target)`; or a closure of the parent, `bump={() => { BOX.value = "after"; }}`,
  then `const bump = props.bump; bump();`.
- **Code of the value's own** (#195, from the #200 review): a getter writing `this.value` while
  a copy is spread (`const copy = { ...props.inbox };`, handed on nowhere), a proxy's `ownKeys`
  trap writing, a member closing over its parent (`reset() { BOX.value = … }` called through a
  spread copy), a getter returning `this` (`mutate(props.inbox.self)`).

Each shape is a probe in `crates/solid_equiv/tests/no_destructure.rs`: main's fix renders
differently in the client DOM, in SSR, in hydratable SSR and when hydrating, and the rule now
offers no fix (`the_runtime_probes_withhold_the_fix` in the rule's tests).

**The member fix needs provenance.** It is offered only where the props are the component's
parameter itself, the component is rendered by this module's tags alone
(`PropConstancy::qualifies`: no export, no direct call, no row callback, no spread or
namespaced attribute at a tag), it neither writes nor hands on its props object
(`CheckCx::props_unwritten`), and every tag passes, along each local's path, object literals of
data properties down to a stable value (`PropConstancy::literal`):

- every key but the last names an object literal of data properties at static keys: no getter,
  setter, method, spread, computed key or `__proto__`, and the key given once at the tag;
- the last key's value is stable: the compiler passes the attribute plain (evaluated once when
  the tag runs), or the value is a constant the evaluation fact proves that builds no object
  (not a literal, a call, `new`, a function or JSX).

The objects the moved read goes through are then built by the parent's JSX and held by no code
but the component's own, which the hand-off and write checks above already watch. They run no
code of their own, and the value at the end is the same at every read. A value the parent names
(`inbox={BOX}`), computes (`inbox={make()}`) or spreads, and any parent outside the module, is
not proven: no fix. This is a choice for safety over recall: a type (`inbox: { value: string }`)
proves nothing about sharing or getters, so no type grants the member fix.

**The parameter form needs a stable value where a local is handed on.** Its moved read
(`props.items`) crosses only the props object, so sharing cannot part it from the local: the
local is the object the parent passed. A getter building a new object at each read can. So
where a local, or a value below it, is handed on (the positions above), or its own members are
enumerated (an object spread or rest of it, a `for…in`: they run its getters and traps, the
copy bound or not), the fix is offered only where every render site is this module's tag
passing that key a value read once or a constant that builds no object
(`PropConstancy::stable`). `<A items={LIST} />` keeps it, `<A items={LIST.filter(f)} />` and an
exported `A` do not.

**Residuals.**
- In the parameter form, a plain member read (`inbox.value`) runs the value's getter or proxy
  `get` trap, which may write the object; with a parent building it anew at each read, a write
  on one read is lost to the next. The destructuring reads the same members; not counted.
- In the parameter form, a getter of the parent reading state that a call of the component
  changes (`inbox={BOX.inner}`, then a closure of the parent replacing `BOX.inner`): the moved
  read follows the parent's expression, which is what the fix is for, whether a signal or a
  plain write changed it.
- A literal's value that is a constant proven by the evaluation fact (`value: CONFIG.box`) is
  trusted as the same object at every read.

**Recall lost.** The delta gate against `121f0709` (corpus, in-repo inputs and rule-test
literals, composition matrix) changes 234 rows, every one a lost `solid/no-destructure` fix: no
report changes, no fix is gained or changed.
- The corpus: 92 parameter fixes (tanstack-solid 67, solid-devtools 22, solid-start 2,
  ark-solid 1), all components rendered from outside their module whose locals are converted
  or handed on (`` `sdt_icon_${id}` ``, `<ErrorComponent error={error} />`,
  `children + ";…"`). Most of these values are strings, but no fact proves it, and a type does
  not count here. No member fix in the corpus.
- The in-repo inputs: 1 member fix in the conformance suite (`search-results.bench.tsx`) and
  2 in `crates/solid_fuzz/fixes`, each a component whose render sites are not this module's
  literal tags.
- The rule-test literals: 139 rows (53 member, 86 parameter, each source as `.tsx`,
  `.nocheck.tsx` and `.jsx`), the runtime probes above among them.
