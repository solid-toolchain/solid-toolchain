# `solid/no-destructure`

What the rule reports, and when it fixes, is in its module documentation
(`crates/solid_check/src/rules/no_destructure.rs`) and its listing
([`listing/no-destructure.md`](listing/no-destructure.md)). This page holds what is the rule's
alone.

## Code that never runs (ruling M, #262)

The report says the destructuring reads each prop once, when the component runs. That is true
whenever it runs, so the rule is silent only where the facts prove it never does: reported
unless the facts prove the component, or the destructuring, never runs (`CheckCx::dead`,
research D0–D4). Then there is no report and no fix:

```tsx
<Show when={false}><C label={n()} /></Show>   // Solid's control flow, a literal condition
{false && <C label={n()} />}                  // a path the build folds away
const C = (props) => { return; const { label } = props; … };    // after `return`
const C = (props) => { null.x; const { label } = props; … };    // after a certain throw
const C = ({ label }) => …;  // rendered by no one, by a wrapper that drops its children,
                             // in an empty `<For>`, in a function never called
```

Not "proven to run": a component handed to a router or a third-party component is rendered
there, and requiring proof that it runs would lose those reports (97 of 168 in the corpus, all
live). Silent only where **neither** build runs the destructuring: one the server alone runs
(`{isServer ? <C label={n()} /> : null}`) still reads each prop once there, and Solid 2.0.4's
server build runs a computation again when async data it read settles (`resetOwnerForRerun`),
where `props.label` would read the settled value and the local keeps the first; one the client
alone runs is the case the report describes.

Each dead form beside its twin a token apart (`<Show when={true}>`, `if (false) return;`,
`void null;`, a wrapper inserting `props.children`, `each={[1]}`, …) runs under Solid 2.0.4 in
`crates/solid_equiv/tests/no_destructure.rs` (`dead_forms_never_destructure`), with the bank's
reach markers, in the client DOM, SSR, hydratable SSR and hydration, production and
development: the dead form's destructuring never runs, the twin's runs in every run and is
reported.

Still reported though it never runs, where no fact proves it (the bank audit's probes): a TDZ
read before the destructuring (Vite's default build deletes it, so it may not throw), a sibling
component that always throws (solid-refresh may register it and catch the throw in
development), an event that is never delivered (a `disabled` button's handler), a component
binding replaced before its render at the module's top level (S8: solid-refresh may register
it; in a function's body the replaced component is dead), and a method the module replaces on
the array that renders it (S9). A component a module only exports, in a module whose body certainly throws at
load, unless nothing can read the module's bindings once it fails (Vite attested with Solid's
own renderer, and no import cycle: the module-load paragraph of `no-innerhtml.md`).

## Reads made once in setup (#389)

The report says the destructuring reads each prop once, when the component runs. Where the
component reads each local once too, right then, the report is true and changes nothing:
`props.key` read at the same moment returns what the local holds. Owner decision (#389, after
the corpus audit's ark `hotkeys-options.test.tsx:10`): no report there.

```tsx
const Form = ({ onPlain, onModifier }) => {
  useHotkeys({ commands: [{ id: "p", action: onPlain }, { id: "m", action: onModifier }] });
  return <input />;
};                                                   // not reported
function Counter({ initial }) { const [n] = createSignal(initial); /* … */ }   // not reported
```

**The criterion** (`crates/solid_check/src/rules/setup_reads.rs`). The question is only *when*
each read runs, not where its value goes: a value handed to a call that keeps it is the value
`props.key` returned at that moment either way. So the rule walks the component's code in
evaluation order from just after the destructuring (the body's start for the parameter; the
next declarator, then the next statements, for `const { a } = props` at the body's top level),
through steps that run no code but the engine's own: a binding's read (not a global's: it may be
a getter of the global object), a literal (an object literal with plain keys, no spread, no
method or accessor, no `__proto__`; an array literal with no spread), a function created (a read
inside it is not reached), a branch's test and its branches, `===`, `!==`, `!`, `void`,
`typeof`, a declaration binding a plain name, and a call's callee (a binding) and arguments.
It stops at the first step that may run other code: the call itself, a member read, a
conversion (a template's part, `+`, `<`…), an assignment, JSX (a child component's code), a
loop, an `if`, `await`, a pattern bound by a declaration (getters, iterators), a `return`. The
pattern is not reported when every local:

- is read at most once (two reads of `props.key` may return two objects where the local is
  one), and never written;
- is read only where the walk reaches before it stops, as a call's callee or argument (inside
  an object or array literal too).

Every key of the pattern is a plain local at a static key: no nested pattern, no rest (a
snapshot object later code may read member by member, where `omit(props, …)` tracks). A default
runs while the pattern binds, between two getters' reads: it must be one of the steps above and
read no local of the pattern (`= 1`, `= () => {}`). Not a generator (its body runs after the
parameter binds) nor an async function, and not in an opaque module (`Values::opaque`: a classic
script or an `eval`, where `with` may turn a binding's read into a getter's).

**Why only a call's arguments.** A read bound or computed into a local
(`const label = name`, `const x = a ? 1 : 2`) runs once in setup too, but its property-access
twin (`const label = props.name`) is what `solid/reactivity` reports where JSX shows it ("holds
the prop's value when the component ran"). That rule does not see a destructured local as a
prop, so the destructuring stays this rule's report.

**The intervening write.** Between the destructuring and the read, a call may change what the
parent's getter returns: `<Child label={BOX.v} />` with `bump()` writing `BOX.v` before
`keep(label)`. The local holds `"before"`, `props.label` would read `"after"`: the walk stops at
`bump()`, and the pattern stays reported. A signal's setter stops it the same way.

**Premises.** A prop's getter that the destructuring runs changes nothing another getter of the
same pattern reads (the rule's stance for an unused local already: the destructuring runs its
getter, `props.key` would not). An import binding's read runs no code (a bundler's namespace
object returns the binding).

**Checked at runtime.** `crates/solid_equiv/tests/no_destructure.rs`
(`setup_only_reads_render_the_same`): the corpus shape, a signal's initial value and the body
form render and log the same as their property-access twins, before and after the parent's
signal changes, in the client DOM, SSR, hydratable SSR and hydration; the intervening-write twin
differs on the first render in each and stays reported. The rule's twins a step apart are
`reads_only_in_setup_are_not_reported` in `crates/solid_check/tests/no_destructure.rs`.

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

## Fixes withheld where the parent's value is not proven the same at every read (#192, #195)

**The principle.** Both fixes move a read from the destructuring, which runs once, to every
use, where the parent's expression (`props.inbox` is the parent's getter) runs again. A fix may
change what renders only by following a reactive write: the update the destructuring missed.
Any other difference makes it unsafe: a new object or a new JSX node at each read, a getter or
a proxy trap with effects run once per read, plain data a call changed in between. The report
stays everywhere; only the fix is withheld.

Handing on is not the only way the moved read and the local part:

- **A getter building a new value at each read** (#192): `inbox={{ value: { text: t() } }}`,
  `items={list().filter(…)}`, `item={{ id: ROW.id }}`, `icon={<b>x</b>}`. The local holds the
  first; each moved read gets another, so a mutation of the local's is lost (`items.sort()`),
  an alias is no longer the same object (`const initial = item; item === initial` turns
  `false`), a getter or trap counting its reads restarts (`v1|v2` becomes `v1|v1`, a proxy's
  `has`), and a JSX node inserted twice is two nodes where the source moved one.
- **An object the parent shares** (#195): `<Mailbox inbox={BOX} target={BOX} />`, then
  `mutate(props.target)`; or a closure of the parent, `bump={() => { BOX.value = "after"; }}`,
  then `const bump = props.bump; bump();`. In the parameter form, a getter reading plain data a
  call of the component's changes (`inbox={BOX.inner}`, then `swap()`): `before` becomes
  `after` with no reactive write.
- **Code of the value's own** (#195, from the #200 review): a getter writing `this.value` while
  a copy is spread (`const copy = { ...props.inbox };`, handed on nowhere), a proxy's `ownKeys`
  trap writing, a member closing over its parent (`reset() { BOX.value = … }` called through a
  spread copy), a getter returning `this` (`mutate(props.inbox.self)`).

Each shape is a probe in `crates/solid_equiv/tests/no_destructure.rs`: main's fix renders
differently (in the client DOM, SSR, hydratable SSR and hydration, or for a new node inserted
twice in the client), and the rule now offers no fix (`the_runtime_probes_withhold_the_fix` in
the rule's tests). The probes compare as every lint fix is compared (`solid_fuzz::fixes`): a
build's server and client come from one source. Hydrating one build's markup with the other's
client is printed but not held to: it breaks with any change to a template, and the parameter
fix makes one wherever a local inserted as it is (`{icon}`) becomes a member read inserted in an
effect (`{props.icon}`).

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

**The parameter fix needs every key the same at every read until a reactive write.** It is
offered only where the component is rendered by this module's tags alone, neither writes nor
hands on its props, and every tag passes every key the pattern takes one of
(`PropConstancy::stable`):

- nothing, or a string;
- a value the compiler passes plain: evaluated once when the tag runs, a data property of the
  props (`items={LIST}`, `inbox={{ value: v }}`, a function child);
- a constant the evaluation fact proves that builds no object (`n={1}`, `label={LABELS.save}`);
- a bare read of a signal holding a value (`inbox={box()}`, with `const [box, setBox] =
  createSignal(…)` imported from Solid, never written, its initial value not a function:
  `Origins::value_signal`). It returns the same value, the same object, until its setter runs:
  the reactive write the fix is meant to follow.

Not stable: `ref`, JSX, a child that is not text or plain, a call, a member read of plain data,
a memo or a derived signal (computed, and possibly pending where the destructuring read was
not), a signal read inside a larger expression (`box() ?? {}`), a prop the parent forwards (its
own parent may compute it at each read), a literal spread at the tag that computes any of its
values anew (the compiler passes it as a function source, evaluated again at the read of every
key), and any key a spread of a binding gives (`<A {...P} />`: the moved read runs `P.inbox`
again, after a call may have written it; probe `site-spread-binding`).

**A key that follows a signal gets no parameter fix either (#247).** The bare read of a signal is
the same until its setter runs, but after that write the effects the compiler writes for the
moved read run again, and what they do is more than the attribute or text following the prop
(`solid_equiv/tests/no_destructure.rs`, `later_reads_the_fix_would_change`, checked at
runtime):

- a falsy `style` (`""`, `0`): Solid's `style()` removes the attribute, and the next truthy
  value puts it back last, so the attribute order is no longer the first render's;
- a `children` attribute on a native element: an empty string removes the text node, the next
  value inserts a new one (a node held from the first render is gone);
- a `MutationObserver`, named by a computed key or made by an imported helper, records the
  writes and runs its callback;
- a DOM method or built-in patched in this module or another (`Element.prototype.setAttribute`,
  the `CharacterData.prototype.data` setter, `CSSStyleDeclaration.prototype.setProperty`,
  `Array.prototype.push` and `Array.isArray`, which Solid's scheduler calls) runs at each update;
- a sibling attribute's call, a conversion's `valueOf`, `Math.random()` in the same effect run
  again (the C1 reproductions).

Which of these a module holds is not decidable from the module (another module may patch a
built-in), and no premise grants it. Where every key is constant the pattern is not reported
at all (the constancy exception), so the parameter fix is in effect never offered: the report
stays, and the rewrite is the author's. The way back is a narrow, proven-quiet effect (the
`rules/no-destructure-c1` branch's whitelist) together with a stated premise for patches made
in other modules.

**Rendered the same first, checked at runtime** (`solid_equiv`, every same-build mode the
same), and withheld since #247 all the same: a value passed plain whose getter counts its
reads, read twice and compared by identity; a signal holding such an object; a function child
called twice; one node, passed plain or held by a signal, inserted once, twice, through an
alias, inside a function, or at two render sites; a primitive signal inserted twice at two
sites; a literal spread of a signal's read and a constant; a hand-off of a plain array or of a
signal's object.

**Recall lost.** Measured with the delta gate (`crates/solid_diff/scripts/delta-gate.sh`) over
the corpus, the in-repo fixtures with every rule-test literal, and the matrix, against main
at `84cec70a`. The reports are the same on both sides (793), and only fixes go (424 rows, every
one a lost `no-destructure` fix):

| inputs | reports | parameter fixes | member fixes |
|---|---:|---:|---:|
| corpus (`packages/compiler/corpus`) | 168 | 145 → 0 | 0 → 0 |
| Solid's conformance sources | 6 | 2 → 0 | 1 → 0 |
| `crates/solid_fuzz/fixes` | 34 | 3 → 1 | 2 → 0 |
| rule-test literals | 577 | 219 → 0 | 63 → 10 |

The parameter fix is gone from the corpus: its components are exported or rendered from
another module, so no render site is seen, and where one is, every key is constant and the
pattern is not reported. It remained where a module renders its own component and passes some
key a signal's read (`crates/solid_fuzz/fixes/no-destructure-call.tsx`), until #247 withheld
that too. That is the cost of the principle, accepted: the report still names every
destructuring.

## The member fix withheld where the module patches a built-in (#350)

With constant props the member fix renders the same DOM, but not by the same calls. A local used
in the JSX is written when the element is built (`title={title}`, `{value}`); the member read the
fix puts there (`title={props.inbox.title}`) is an effect. The first render then sets `title`
after a sibling attribute's effect (`data-a={props.label}`) instead of before it, and an
inserted text adds an effect whose scheduling pushes onto the runtime's arrays. A patch of
`Element.prototype.setAttribute` or `Array.prototype.push` sees the difference, with no prop
changing (`crates/solid_equiv/tests/no_destructure.rs`, `a_patched_built_in_sees_the_member_fix`).

The fix is withheld wherever fact F4 finds any built-in replaced or observed in the module
(`CheckCx::builtins_intact`: every group intact, so no global object reached, no code from a
string, no untold computed key). The report stays. The same holds for
`components-return-once`'s fixes, which build the returned branch in a computation
(`<Show>`, a fragment's conditional). A patch in another module is not seen: whether a premise
("other modules patch no DOM method") may grant the fix there awaits a ruling (#350's part 2).
Observed from another module, the attribute's calls come in another order; a text's, and
`member-kept`'s update, in the same.

## Fixes withheld where a local is read after the render, or assigned by a `ref` (#224)

A key that follows a signal (`open={closed()}`) is read once by the destructuring. A local
read in a function written in the component (an event handler, a timer, a callback) holds that
first value when the function runs later; the moved read (`props.open`) holds what the signal
holds then. The parameter fix is withheld for such a key
(`crates/solid_fuzz/fixes/no-destructure-handler-bare.tsx`). Since #247 it is withheld for any
key that follows a signal, wherever its local is read (above).

A local that is a `ref`'s whole value (`ref={r}`) is assigned the element when it is no
function: the compiler writes `r = el` (on a component, `ref(r$) { … r = r$ }`). After the fix
that is `props.r = el`, a write to the getter the compiler defines, which drops it. Any such
`ref` withholds the fix (`-ref-bare-null.tsx`).

## Static component children (ledger-complete audit R4)

```tsx
function RootDocument({ children }) {
  return <html><body>{children}</body></html>;
}
const RootComponent = () => <RootDocument><Outlet /></RootDocument>;
const errorComponent = (props) => <RootDocument><DefaultCatchBoundary {...props} /></RootDocument>;
// not reported: RootDocument is module-local, and no update of `children` can be lost
```

The compiler passes one component child as a getter, `get children() { return
createComponent(Outlet, {}); }` (`createComponent(Boundary, props)` for a lone spread; the server
builds call `Outlet({})`; @solidjs/babel-plugin 2.0.4, every mode). Solid 2.0.4's
`createComponent` runs the component under `untrack` (production, development and observe
builds), so evaluating the getter subscribes to nothing. `{props.children}` would compile to an
insert whose effect reads only that getter: it runs once and never again, and builds what the
destructuring built. So the destructured local loses no update.

That holds only where the local is read once, at a place the compiler evaluates once. The rule
asks (`Scan::untracked_children`, `PropConstancy::untracked`):

- the component is rendered only by its module's tags, its props never written nor handed on
  (as for constant props);
- every site passes `children` constant, plain, or as **one bare component tag**: an identifier
  starting with an uppercase letter that resolves to a binding, with no attribute or exactly one
  spread of a binding's identifier, and no kept child. Anything else may track in the getter:
  an attribute's value evaluated there (a conversion, an object spread's getters, a store's
  traps), `merge`'s sources beside a spread, a member tag's object (its getter), a global tag,
  a nested child, a signal read as the child, a conditional, a prop's value;
- the parameter binds `children` directly (no default), and its one reference is the whole
  expression of a child (`{children}`) of native elements, inside native elements only, up to
  the JSX a top-level `return` of the body gives (or an arrow's expression body). Read twice,
  in a closure, inside `<Show>` or another component's children, beside a signal
  (`{s() && children}`), as an attribute, under an `if` or a loop, `props.children` would build
  new nodes at each evaluation where the local inserts the one it holds: still reported.

Only the creation order moves (the local builds `<Outlet />` before the component's template,
`props.children` inside its insert), so the hydration keys shift between the two forms; each
build hydrates its own HTML the same (`crates/solid_equiv/pairs/audit-r4-static-children`).
`solid/components-return-once` and `solid/reactivity` do not ask this weaker answer: for them
the value is not the same at every read.
