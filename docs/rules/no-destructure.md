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
`` `${props.inbox}` `` does not. The parameter form is
never withheld: the only path above a local's (`props.key`) is the props object, which the
component can name only through `arguments`, and that already refuses the fix.

**Not covered.** A parent whose getter builds a new object at each read
(`inbox={{ value: v() }}`, `items={list().filter(…)}`). Here a mutation of the local's own
object (`mutate(inbox)`, `items.sort()`) is lost to the moved reads, which each get a fresh
object, so main's fix renders differently (a member write, `inbox.value = …`, withholds the
fix by #170's check). Nothing in this rule tells such a getter from a stable value: that needs
the render sites (`CheckCx::prop_constancy`).

Not covered either: a value beside the local that is an alias of an object above it, which
only the parent knows (`<Mailbox inbox={box} bump={() => box.value++} />`, then
`props.bump()`); that is filed apart. Not counted: a member read and an object spread, which
may run a getter: the destructuring reads the same members.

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
