# `prefer-structured-class`

Added 2026-12-02; rebuilt on facts waves 1 and 2 (#50, #68) on 2026-12-04
(`crates/solid_check/src/rules/prefer_structured_class.rs`). eslint-plugin-solid 0.20.1's rule
of the same name and message, `error` in `v2-strict`, report only. It flags a class list built
as a string: Solid 2's `class` takes arrays and objects and toggles only the classes that
change, while a string is written again whole on every change.

```jsx
const [active, setActive] = createSignal(false);
<div class={"btn " + (active() ? "active" : "")} />                // reported
<div class={`btn ${active() ? "on" : "off"}`} />                   // reported
<div class={"comment" + (active() ? " collapsed" : "")} />         // reported (the branch carries the space)
<div class={["base", active() && "on"].filter(Boolean).join(" ")} /> // reported
<div class={`btn-${active() ? "a" : "b"}`} />                      // not reported: one class name built
<div class={`btn ${props.kind}`} />                                // not reported: neither the text nor a re-run is proven
<div class={`${active() ? "on" : ""} btn`} />                      // not reported: the array leaves `btn on`
<div class={`btn ${active() ? "toString" : ""}`} />                // not reported: the array never removes `toString`
```

## What a report promises

The same parts written as a class array (a join's receiver, `.filter(Boolean)` kept) leave
**the same class tokens in the same order** as the string, after every write, under Solid
2.0.4: on a fresh client, on the server, and on a hydrating client, whatever state the server
rendered. That is what `classList`, a class selector and `[class~=…]` read.

The white space around the tokens is not part of it. The string leaves `"btn "` where the array
leaves `"btn"`, so a selector on the attribute's exact text (`[class="btn"]`, `[class$="btn"]`,
`[class|="btn"]`) and code comparing `className` see a difference in most reports. Checked in
Chrome 158 (headless): over six writes of nine shapes, the reported ones differ only on those
exact-text selectors, in the states where the string ends in white space.

## What it reads

The plugin's trigger is the one syntactic question: a `class` whose value is a template literal
or a `+` chain holding a conditional, a logical expression or a call, or `.join(…)`. Every other
answer is a fact. The rule reports only what the facts prove; an `Unknown` is silent.

| Question | Fact |
| --- | --- |
| The attribute is the element's only class writer | writers (FACTS2 W): `Render::writers(node, Mode::Dom).of(&Sink::Class).sole() == Sole::Yes(i)`: one planned writer and no reason (no spread before or after, no `ref` in any form, no other spelling such as `className`, no refused `classList`/`attr:class`, not a custom element, not a universal renderer's prop). No `Sink::ClassToken` written apart. |
| It writes this value | render facts: attribute `i`'s one write targets `class` with `WriteValue::Dynamic { source: this expression, reactive: true, marked: false }`. |
| In an effect | render facts: the write's path is `WritePath::Dom { effect: true }`, or `WritePath::Unknown { effect: Some(true) }` when only the effect wrapper is known. The host says whether `effectWrapper` is on (`RenderConfig::effect_wrapper`: a compile's own option; a project's `render.effectWrapper`; a Vite config read whole, `true` when its `solid` object leaves it out, the compiler's default, which Solid's plugin keeps). Left out with no Vite config read, it is unknown, not the compiler's default (W4, #202: a build the host cannot read may pass `effectWrapper: false`). Off or unknown: silent. |
| The marker, if any, is the build's | host (W4): a project host that does not attest the build's `staticMarker` (`solid-check.json`'s, or a Vite config read whole) checks no module with a comment in or right before its JSX (`/*@once*/` may be the marker: the value is then written once). |
| The output runs on a client | host: `RenderConfig::generate` is not `ssr` (a compile for the server runs nothing again). |
| The element is created | executes (research F1, #264): the rule declares `Needs::executes(Build::Client)` and reports through `CheckCx::report_ran_at` at the element's tag: `CheckCx::executes(tag, Client) == Exec::Proven`. The value itself sits in a native element's attribute, which the renderer applies in an effect created with the element (`Completion::deferred`: `executes` proves nothing there), so the filter asks about the tag. |
| Every other part of its template completes | fact M6, piece P1 (#277): `CheckCx::template(element, Some(value))` is `None`, under a host that attests the DOM output (`RenderConfig::generate` the DOM's or the web's; unknown, universal or dynamic: silent). Solid 2.0.4's client compilers (`@solidjs/babel-plugin` 2.0.3 and this one, hydratable or not) bind a template's eager parts (event handlers, static-marked attributes, `ref`, spreads) and run its inserts first, then create one effect computing every other attribute of every element of the template: a throw in any of them, or in an apply converting a value, stops the class (computed never, or once and never again). Every other part must be proven, in any order: its own steps complete (the completion list, a plain signal's read, a derived accessor whose steps do, a comparison or string building over primitives), and its value is one the renderer takes without running code (an attribute's a primitive; an insert's a primitive or a native element: never a function, an array or another object, which the insert calls, walks or reads `nodeType` of); an event handler a function literal, `null`, a string or number, or a function of the module. A component child is an insert of its value: proven only for a local component (fact M6, pieces P3a and P3b: a plain binding never written that does not escape, neither `async` nor a generator, no `arguments`, no spread at the tag; its parameters unread, or its first one read only as `props.k` or destructured into plain names, no default, no rest, each read in its own code running the tag's getter for `k`, judged at the tag; a key the tag does not pass reads `undefined` where F4 vouches for `Object.prototype`; a key passed twice has each of its attributes judged; `children` the tag passes or a `__proto__` attribute is not proven) whose body completes and returns what the renderer takes as is, its props' eager values completing. Not proven: a `ref`, a spread on any element of the template, any other component, a fragment, a custom element, a namespaced attribute; a template the HTML parser may rebuild, or under `<template>`, `script`, `style`, `noscript`, `textarea` or `title`. |
| Its template's owner lives on | fact M6, piece P2 (#277): `CheckCx::survives(element)` is `None`, under the same host. A throw after the template, before the render that created it returns, disposes its effect after one computation: a later item of an array, a statement after it, a `finally`, a later part of the parent's template (its attributes are computed after its inserts, so every part of it counts), a later component (a local one P3a or P3b proves, whose body completes with that tag's props and returns what the renderer takes, counts as complete: fact M6). Every step from the start of the JSX holding the template, its own parts aside, must be proven to complete (the completion list; a `return` is how the function completes), and so must every step from the JSX holding each site of each function on the way up to the module or an exported component (whose importer is the lifetime premise): every site, a component rendered twice surviving only where both renders do (a site in a function that never runs aside). Each function on the way returns what the renderer takes as is: a primitive, `undefined`, a JSX element, a binding every write of which is one, and `?:`, `&&`, `\|\|`, `??` over those; never an array, a fragment, a function or another object. An insert of such a binding counts as complete. Every `createEffect` of the module has both halves proven to return (its effect half runs at the flush, after the render; its compute half's throw goes to the error handler, which an unseen `<Errored>` answers with its fallback). Not followed: an `async` function or generator, a compute function or other callback, a site in a component's props or children, a function that escapes otherwise. A visible `<Errored>` or `try` changes nothing: completion is required either way. |
| It re-runs | evaluation (FACTS2 E): `CheckCx::reruns(expression) == Reruns::Yes(evidence)`: a proven accessor's, memo's or store's read that runs whenever the expression does, of a source the module shows can change (`Calls::changes`: a signal or store whose setter is used, a memo whose function reads one whenever it runs). |
| Each piece's printed texts | constants (FACTS2 P): `Values::leaves(piece)`. Every leaf's value is known (`Known`/`OneOf`), except a leaf whose `Admits` both forms print as nothing: a join's nullish leaf, a filtered join's falsy leaf. |
| An outcome prints the same tokens as an array's item | printed text (FACTS2 P): `print::class_item(value)`: the string's token sequence, the same as `[value]` prints in `Mode::Dom` and `Mode::Ssr`, every token clean, not quirky (`undefined`, or a name a plain object inherits: `print::INHERITED`), not an array index, not repeated. |
| The array keeps that order after every write | printed text: `print::class_array(pieces, hydrates)`: one piece changes, the last that prints, its outcomes share no token, after pieces that always print the same. `hydrates` unless the host says `hydratable: false`: then that piece has at most two outcomes. |
| A `+` chain is a string concatenation | constants: from its first operand known to be a string; the operands before it are one piece, valued by `Values` (`1.5 + n + " btn"`). |
| A join's separator | constants: known, non-empty, HTML white space only. |

The pieces are a template's quasis and parts, a `+` chain's operands, or a join's items with
its separator. The structured form the rule claims renders the same is the array of those
pieces. For a join, it is the receiver, with `.filter(Boolean)` kept. Two checks remain the
rule's own, over the pieces' outcomes:

- **Whole class names.** No outcome that prints something starts with a name character where
  the text before it may end with one. A piece that prints nothing passes on what is before it.
  One pass over the pieces.
- **A list.** A class always there before the piece that changes (`ClassArray::fixed > 0`,
  `ClassArray::outcomes > 1`).

## Why the order needs a shape

Solid 2.0.4's client applies a class array as a difference against the previous one
(`className` in `@solidjs/web`): a name still wanted stays where it is, a name gone is removed
through `classList`, a new name is appended. A string replaces the attribute. So an array
leaves the string's order only when no write appends a name that belongs before one that stays:

| Shape | String | Array, after a toggle |
| --- | --- | --- |
| `` `${on() ? "on" : "off"} btn` `` | `off btn` | `btn off` |
| `` `base ${on() ? "on shared" : "shared"}` `` | `base on shared` | `base shared on` |
| `["base", a() && "a", b() && "b"]` joined | `base a b` | `base b a` (when `a` turns on after `b`) |
| `` `base ${on() ? "1" : "0"}` `` | `base 0` | `0 base` (`Object.keys` lists indexes first) |
| `` `base ${on() ? "base" : ""}` `` | `base base` | `base` |
| `` `base ${on() ? "toString" : ""}` `` | `base ` | `base toString`, for good (`({}).toString` is truthy when the client asks whether the name is still wanted) |

`print::class_array` answers by a sufficient shape, assuming nothing about which outcomes
follow each other: no token in two pieces or in two different outcomes of one, and every piece
before the last printing one prints a single sequence.

**Hydration.** A hydrating client keeps the server's attribute and records its own first value
as what it applied. Where the server and the client compute different values (an environment
test, storage), a string's next changed write replaces the attribute, and an array removes only
the names of the client's values: a class only the server's value held stays. With two outcomes
of the changing piece this cannot show (the first value that differs from the client's is the
server's, already in place); with three it does (`server` / `later` / `client`: the array
leaves `base server later`). So a third outcome is reported only where the host says
`hydratable: false`.

## The fact added: `WriteValue::Dynamic { marked }`

`class={/*@static*/ "btn " + (active() ? "on" : "")}` is written once: the compiler binds no
effect for a marked value (`dom::bound_in_effect`). The render facts said `reactive: true`, and
without the host's output options the write's path is `WritePath::Unknown`, so the marker was
lost. The plan already holds it (`AttrSlot::Write::marked`, `ObjectProperty::marked`), so the
fact now carries it on every dynamic write. It is set for an attribute's value and a class or
style object's property, the values the emitters read the marker on, and `false` for handlers,
refs, spread sources and content. Tests: `solid_plan/tests/writers.rs`
(`a_static_marker_is_carried_by_the_write`, with and without options, every web mode),
`solid_equiv/tests/render_facts.rs` (expected writes carry it).

## Runtime agreement

`crates/solid_equiv/tests/structured_class.rs` runs 93 probes under Solid 2.0.4. Each is the
original value and the structured form above, from five pairs of initial states: the server's
and the client's, two agreeing and three not (`isServer` picks), so a hydrating client meets
markup of a state it does not compute. The fresh client, the server (read back through the
parser) and the hydrating client then go through twelve writes of three signals and a store,
each signal on its own schedule. The class tokens are compared at every state as a sequence
(order and repeats kept; 13,485 states). No run may throw, both forms log every state, and a
hydration must have adopted the server's element.

- **26 reported shapes**, each reported where the element may hydrate, and identical
  everywhere, the mismatched hydrations included.
- **3 reported only under `hydratable: false`** (a third outcome): identical on the fresh
  client and on the server, different in a hydration (the server's class stays).
- **53 declines with a witness**: silent under either host, and the two forms differ
  somewhere. Beside the earlier ones (NBSP, VT, `undefined`, glue, converted `&&`, booleans,
  nested arrays, a `ref`): the twelve inherited names, a token shared by two outcomes, a
  changing part first or in the middle, two toggles, reordered branches, index keys, a repeat
  of a class already there, and the reviewed server-only reproducer.
- **11 silent, no witness**: `untrack`, closed data, a correlated pair, an unreachable leaf,
  one class, a spread after, a carriage return, a memo over `untrack` or a constant, a signal
  nothing writes.

Two more tests there: with `effectWrapper` off every reported shape is written once (the class
never moves; with it on it does), and the reported shapes hold in other placements (JSX outside
a component, an effect shared with other attributes, under `Show`, in a `For` row) and in dev
output.

A third counts the class's computations (#277, fact M6): 101 probes of an element whose
template's other parts, or the code after it, throw, beside twins that do not and positive
controls, compiled by this compiler and by `@solidjs/babel-plugin` 2.0.3, rendered in the client
and the hydratable builds, production and development, then three writes. The 35 reported
probes compute their class four times in every build; the 43 dead ones (an attribute before or after the class that throws or
converts an object whose `toString` throws, a throwing insert or later sibling, a child the
insert calls or walks or whose `nodeType` throws, a throwing component or one reading a throwing prop (a getter's own throw, its parameter destructured too) or returning a function, a nested element's
attribute, a later element's class, an eager handler or `ref` that throws, a static-marked
attribute, `<template>`, markup the parser rebuilds, a primitive whose own steps throw; P2's:
a later array item, a statement after the template, a parent's later component or insert, a
`finally`, a component rendered first whose later code throws, a returned object whose
`nodeType` throws or array holding a function, an insert of a binding holding one, an effect
half that throws at the flush) at most once, and are silent; 23 are silent though they re-run
(recall losses: a `ref`, a spread, a custom element ancestor, a component, a signal read in a
getter a component reads, a throwing getter it never reads, a props member, a
template under `<textarea>`, an `<Errored>` boundary, a generator or `onCleanup` call after the
template, an effect whose compute half throws, a binding one branch writes a function to).

That the reported values re-run is the evaluation fact's own agreement
(`solid_equiv/tests/evaluation.rs`: nine probes of sources nothing changes must be `Unknown`
and evaluate once); the print table's is `solid_equiv/tests/printed.rs`.

## Every earlier finding

Each is a test in `crates/solid_check/tests/prefer_structured_class.rs`, most also a probe
above.

| Finding | Now |
| --- | --- |
| opus #1, gate: NBSP and other non-HTML white space | `tokens().clean`, and the class print compared per mode |
| opus #2, sol #2, sol2 #2, rev5 B3: a `ref` writing classes (inline, rest, spread array, by name) | writers: `REF_MAY_WRITE` on any `ref` |
| opus #4: an empty operand glues | whole-names pass: an empty outcome passes on what is before it |
| opus #5, sol #1, rev5 G1–G20: `undefined`, glued `un`+`defined`, nested quasis | outcomes are the facts' texts (`Values` folds nested templates, `String`, `trim`); `tokens().quirky`; glue checked |
| opus #6, gate #1/#2, rev1 B2: no list | a varying piece beside one that always prints a class |
| gate #3: a later spread makes it dead | writers: `SPREAD_AFTER` |
| rev1 B1, sol #3, sol2 #3, rev5 B1/B2, rev6 B1/B2: values read once (EditButton, `untrack`, the Card join, `as const`, `satisfies`, `Object.freeze`, a method, a primitive write, `delete`) | `Reruns::Yes` only; closed data is `Calls::data` |
| rev1 B3, rev2 N1, sol #5, sol2 #1, sol3 #4: quadratic chains, per-element gates, repeated `class`, stylesheet per read | linear by design (below); a repeated `class` is not `Sole::Yes` |
| rev3 N2: overflow before the gate | every fact read is behind `CheckCx::depth` |
| rev1 note 6: `classList` / `attr:class` beside `class` | writers: `REFUSED` |
| sol #4: TS2731, TS2365, TS17001 | a symbol or a bigint is not a known text; a repeated `class` is not `Sole::Yes` |
| sol2 #4/#5, sol3 #2/#3, rev6 T1/T2: empty or array join fields, `String(literal)`, `String(alias)`, a typed array-returning call | every leaf known (`Values::leaves`); a known array declined |
| sol3 #1: an unreachable `&&` leaf | `Values::leaves` drops a leaf the operators select away |
| sol-pr33 #1: `toString` and the other inherited names stick | `print::tokens().quirky` holds every name of `print::INHERITED`; `print::class_item` declines |
| sol-pr33 #2: a server-only class survives hydration | `print::class_array(…, hydrates)`: at most two outcomes unless the host says `hydratable: false` |
| sol-pr33 #3: stable tokens move against toggled ones | the promise is the token sequence; `print::class_array`'s shape, `Tokens::indexed` |
| sol-pr33 #4: `effectWrapper: false` | `WritePath::Unknown { effect }` under `RenderConfig::effect_wrapper`; silent when off or unknown, and under `generate: "ssr"` |
| sol-pr33 #5: a memo with no dependencies | `Calls::changes`; `Reruns::Unknown(Undecided::Unchanging)` |
| sol-pr33 #6: a repeat of the anchor | `print::class_item` declines a repeat; `print::class_array` a token in two pieces |
| rev6 notes O6–O12, TS6/TS13/TS14 (`let`, `export const`, `{...store}`, freeze of an alias, shorthand, quoted key, passed on) | `Reruns` is not `Yes`: silent |

## False negatives (documented)

- Any text the constants do not know: a prop, a call, an import, a CSS-module member
  (`` `btn ${kind()}` ``, `[base, on() && "x"]`). Also any file that may be a classic script
  (no `import`/`export`: the constants are opaque).
- A re-run the evaluation fact does not prove: a component's props (`Undecided::Props`), a
  derived accessor (`const on = () => read()`), an imported hook, a read on an undecided branch,
  a memo over a store's member, a prop or another module's accessor, a memo given its function
  by name, a deferred value, a projection (`Undecided::Unchanging`).
- More than one part that changes, a part that changes before a fixed class, outcomes that
  share a class: the array's order differs (above). These are most hand-built class lists.
- A class that is an array index (`"0"`, `"42"`) or a name a plain object inherits.
- A third outcome where the host does not say `hydratable: false`.
- A host that does not know its effect wrapper (a bare `solid_check::run`), or a compile for
  the server.
- An element with a spread or a `ref`, a custom element, or a repeated or second spelling of
  `class`.
- A join with a spread item, an object item, or a receiver that is not an array literal.
- A piece whose text is longer than 1 KiB (the cost bound below).
- An element `executes` does not prove the client build creates (research F1, #264): in a
  function no entry reaches (a direct call, a callback such as `<For>`'s or `forEach`'s, an
  `async` function), under a component's children (`<Show when={true}>`), in a component whose
  tag passes a prop `executes` does not prove completes (`<C v={on()} />`: it judges the
  props before the component runs), after a step it does not prove completes (a sibling's
  dynamic attribute or child, a loop, a call, a member read, an operator), or in a module
  whose top level it does not prove completes.
- Another part of the element's template not proven to complete (#277, fact M6:
  `CheckCx::template`): a call other than a plain signal's read or a derived accessor's whose
  steps complete (`title={fmt(x)}`, `title={String(read())}`), a member read (`props.t`), a
  value that may be an object or a function (`title={props.t}`, `{props.children}`, a signal
  something writes an object to), a `ref`, a spread, a component but a local one P3a or P3b proves (a
  signal read in a getter it reads is not vouched for there), a fragment, a namespaced
  attribute, a custom element, `<template>` or a raw text element in or above the template, a
  module that may install Solid's read hook (its reads are not vouched for), an output the
  host does not attest the DOM's.
- A step after the template, up to the entry, not proven to complete (#277, fact M6, P2:
  `CheckCx::survives`): a later component or array item, a call F1 does not prove, a member
  read, a later dynamic part of the parent's template; a returned array, fragment, function or
  object; a second site of the component whose later code may throw; a `createEffect` in the
  module whose halves are not both proven to return; an `async` function or a compute function
  on the way.
- A value whose classes never change, or with no list.

Not seen by any fact: code that writes the element's classes from outside the render (an event
handler of the element's own calling `classList.add`, a library, an effect). The string wipes
what it adds on the next change and the array keeps it; this is why there is no fix.

These are follow-ups in solid-toolchain/solid-toolchain#70 (the rule), #65 (evaluation), #66
(printed text) and #52 (scaling).

## Cost

- **Linear by design.** One pass over the element's attributes. The trigger walks each `class`
  value once, iteratively. The analysis runs only for an element with exactly one candidate:
  each piece's leaves once, and each outcome's text once, at most 1 KiB. The facts keep their
  answers by node. The render facts are planned on first use, after the cheaper checks.
- **Unit tests** (`solid_kernel::work`, n/2n/4n, all at ratio ≤ 2.0): repeated class
  attributes, a long `+` chain and a long template (of changing parts, and of fixed classes
  before one), a long number prefix, joins and filtered joins of conditional tokens, a join of
  fixed tokens and one conditional, one conditional of many branches, sibling candidates,
  one-element components, const objects, reads of one const object, one stylesheet declaration
  with many bindings and a long specifier, and reads of one 8 KiB `const`.
- **Scaling catalog**, ten constructs:
  - `siblings/class-plus-tokens`, `siblings/class-filtered-join` and
    `siblings/class-fixed-tokens` (expressions);
  - `siblings/class-join-candidates` (children);
  - `siblings/repeated-class-templates` (attributes);
  - `siblings/class-const-objects`, `siblings/class-written-signal` and
    `references/one-const-object` (module);
  - `references/memo-chain` and `siblings/memo-readers` (statements: `Calls::changes`, each
    edge followed once).

  The catalog's shared signal has no used setter, so on the other shapes the rule stops at the
  evaluation fact; `class-written-signal` declares one that is written and goes on to the
  render facts and the report. The counter and allocation baselines are recorded with
  `--off-ci-platform` (macOS), by `--filter` (`class-`, `memo-`, `one-const-object`,
  `left-plus@class`, `template-parts@class`). The gate reports 0 new super-linear, 0 rose,
  0 fell and 0 missing over 4,739 cases; the corpus sample is +0.14%.
- **The 1 KiB cap.** Without it, `check size/long-joined-string@class` showed a cliff: the
  rule read the 8 KiB literal at n, while the constants answer `Unknown` past their `MAX_TEXT`
  (8 KiB, the catalog's n) at 2n and 4n. That reads as super-linear by curvature, and by
  instructions in the weekly run.

## Results

Corpus (`--no-cache --no-types`, 5,384 files): **1** report, checked by hand and genuine:

- tanstack `start-convex-better-auth/.../login-signup-form.tsx:136`: a template of eight fixed
  classes, then one of two class groups on `loading()`, a `createSignal` whose setter is
  called. The groups share no class with each other or with the fixed ones.

The other 552 diagnostics are byte-identical with the rule on and off.

Earlier rounds reported more; each is now silent because a fact answers `Unknown`:

| Reports | Why |
| --- | --- |
| solid-start todomvc `index.tsx:88` | `remainingCount` is a memo over `todos()`, a router store's accessor: not shown to change (`Undecided::Unchanging`) |
| bento, nested-grid, two Spinners | `props.*` reads and `getAccent(…)` text |
| element-overlay | `placeOnTop()`, a derived accessor |
| with-trpc `__root` | `isFetching()`, an imported hook |
| SearchField | `[…, isSearching() && "…"].join(" ")` prints `false`: a correct decline |

`checks.golden` holds 1 entry, `frames-occlusion-client.spec.tsx:86`
(`"comment" + (collapsed() ? " collapsed" : "")`). `color-picker.bench.tsx:60` left it: its
`const [selectedColorIndex] = createSignal(0)` binds no setter, so the class never re-runs.

`solid-diff --against`: 0 of 99,166 in-repo and 0 of 263,735 corpus outcomes moved.

No fix: the string form rewrites the whole attribute and wipes classes that code outside the
element adds (a library, another element's `ref`, an effect: the writers do not see those). The
array form keeps them, and no fact proves which one the page sees.
