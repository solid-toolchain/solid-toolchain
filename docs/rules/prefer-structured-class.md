# `prefer-structured-class`

Added 2026-12-02; rebuilt on facts waves 1 and 2 (#50, #68) on 2026-12-04
(`crates/solid_check/src/rules/prefer_structured_class.rs`). eslint-plugin-solid 0.20.1's rule
of the same name and message, `error` in `v2-strict`, report only. It flags a class list built
as a string: Solid 2's `class` takes arrays and objects and toggles only the classes that
change, while a string is written again whole on every change.

```jsx
const [active, setActive] = createSignal(false);
<div class={"btn " + (active() ? "active" : "")} />                // reported
<div class={`btn ${active() ? "active" : ""}`} />                  // reported
<div class={"comment" + (active() ? " collapsed" : "")} />         // reported (the branch carries the space)
<div class={["base", active() && "on"].filter(Boolean).join(" ")} /> // reported
<div class={`btn-${active() ? "a" : "b"}`} />                      // not reported: one class name built
<div class={`btn ${props.kind}`} />                                // not reported: neither the text nor a re-run is proven
```

## What it reads

The plugin's trigger is the one syntactic question: a `class` whose value is a template literal
or a `+` chain holding a conditional, a logical expression or a call, or `.join(…)`. Every other
answer is a fact. The rule reports only what the facts prove; an `Unknown` is silent.

| Question | Fact |
| --- | --- |
| The attribute is the element's only class writer | writers (FACTS2 W): `Render::writers(node, Mode::Dom).of(&Sink::Class).sole() == Sole::Yes(i)`: one planned writer and no reason (no spread before or after, no `ref` in any form, no other spelling such as `className`, no refused `classList`/`attr:class`, not a custom element, not a universal renderer's prop). No `Sink::ClassToken` written apart. |
| It writes this value, not once | render facts: attribute `i`'s one write targets `class` with `WriteValue::Dynamic { source: this expression, reactive: true, marked: false }`. `marked` is new in this PR (below). |
| It re-runs | evaluation (FACTS2 E): `CheckCx::reruns(expression) == Reruns::Yes(evidence)`: a proven accessor's, memo's or store's read that runs whenever the expression does. |
| Each piece's printed texts | constants (FACTS2 P): `Values::leaves(piece)`. Every leaf's value is known (`Known`/`OneOf`), except a leaf whose `Admits` both forms print as nothing: a join's nullish leaf, a filtered join's falsy leaf. |
| The same classes in a class array | printed text (FACTS2 P): for every outcome, `print::tokens(text)` is `clean` and not `quirky`, and `print::print(&Sink::Class, mode, [value])` prints the same tokens in `Mode::Dom` and `Mode::Ssr`. |
| A `+` chain is a string concatenation | constants: from its first operand known to be a string; the operands before it are one piece, valued by `Values` (`1 + n + " btn"`). |
| A join's separator | constants: known, non-empty, HTML white space only. |

The pieces are a template's quasis and parts, a `+` chain's operands, or a join's items with
its separator. The structured form the rule claims renders the same is the array of those
pieces. For a join, it is the receiver, with `.filter(Boolean)` kept. Two checks remain the
rule's own, over the pieces' outcomes:

- **Whole class names.** No outcome that prints something starts with a name character where
  the text before it may end with one. A piece that prints nothing passes on what is before it.
  One pass over the pieces.
- **A list.** One piece whose classes may change and that may print a class, beside another
  piece that always prints one.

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

`crates/solid_equiv/tests/structured_class.rs` runs 62 probes under Solid 2.0.4. Each is the
original value and the structured form above, from five initial states. The fresh client, the
server (read back through the parser) and the hydrating client then go through ten writes of
three signals and a store. The class tokens are compared at every state (7,750 states):

- **34 reported shapes**, each reported and identical everywhere. They cover the plugin's
  shapes, filtered joins over booleans and numbers, holes, `null` and `undefined` items, memo
  and store reads, `const` text and separators, tab/LF/FF separators, a number prefix, two
  changing parts, SVG, glued empties, numbers and `0`, duplicates, multi-token and escaped text,
  `String(const)` and `.trim()`.
- **21 declines with a witness**: silent, and the two forms differ somewhere. They cover NBSP
  (direct, nested quasi, `String("…")`, `String(alias)`), VT, the tokens `undefined` and
  `__proto__`, glued `un`+`defined`, a converted `&&`, `false`/`true`/`null`/`NaN` printed by a
  string, a name glued to a part, a nested array, an array-returning call, a spread of
  `"undefined"`, and a `ref` (inline or by name) adding a class.
- **7 silent, no witness**: `untrack`, closed data, a correlated pair, an unreachable leaf, one
  class, a spread after, a carriage return. These are missed reports or declines whose forms
  agree here.

That the reported values re-run is the evaluation fact's own agreement
(`solid_equiv/tests/evaluation.rs`); the print table's is `solid_equiv/tests/printed.rs`.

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
| rev6 notes O6–O12, TS6/TS13/TS14 (`let`, `export const`, `{...store}`, freeze of an alias, shorthand, quoted key, passed on) | `Reruns` is not `Yes`: silent |

## False negatives (documented)

- Any text the constants do not know: a prop, a call, an import, a CSS-module member
  (`` `btn ${kind()}` ``, `[base, on() && "x"]`). Also any file that may be a classic script
  (no `import`/`export`: the constants are opaque).
- A re-run the evaluation fact does not prove: a component's props (`Undecided::Props`), a
  derived accessor (`const on = () => read()`), an imported hook, a read on an undecided branch.
- An element with a spread or a `ref`, a custom element, or a repeated or second spelling of
  `class`.
- A join with a spread item, an object item, or a receiver that is not an array literal.
- A piece whose text is longer than 1 KiB (the cost bound below).
- A value whose classes never change, or with no list.

These are follow-ups in yumemi-thomas/solid-toolchain#70 (the rule), #65 (evaluation), #66
(printed text) and #52 (scaling).

## Cost

- **Linear by design.** One pass over the element's attributes. The trigger walks each `class`
  value once, iteratively. The analysis runs only for an element with exactly one candidate:
  each piece's leaves once, and each outcome's text once, at most 1 KiB. The facts keep their
  answers by node. The render facts are planned on first use, after the cheaper checks.
- **Unit tests** (`solid_kernel::work`, n/2n/4n, all at ratio ≤ 2.0): repeated class
  attributes, a long `+` chain, a long template, a long number prefix, a join and a filtered
  join of conditional tokens, sibling candidates, one-element components, const objects, reads
  of one const object, one stylesheet declaration with many bindings and a long specifier, and
  reads of one 8 KiB `const`.
- **Scaling catalog**, six new constructs (49 shapes × 7 workloads):
  - `siblings/class-plus-tokens` and `siblings/class-filtered-join` (expressions);
  - `siblings/class-join-candidates` (children);
  - `siblings/repeated-class-templates` (attributes);
  - `siblings/class-const-objects` and `references/one-const-object` (module).

  The counter and allocation baselines are recorded with `--off-ci-platform` (macOS). Existing
  shapes that now reach the rule in the `check` workload were re-recorded: `left-plus@class`,
  `template-parts@class`, `class-join@class`, `class-candidates@*`. Their curvature moved by
  +650 (an item's name gains a digit at item 100, and the rule reads each name's text) or fell
  (the depth gate at 4n). The gate reports 0 new super-linear, 0 rose and 0 missing; the corpus
  sample is +0.34%.
- **The 1 KiB cap.** Without it, `check size/long-joined-string@class` showed a cliff: the
  rule read the 8 KiB literal at n, while the constants answer `Unknown` past their `MAX_TEXT`
  (8 KiB, the catalog's n) at 2n and 4n. That reads as super-linear by curvature, and by
  instructions in the weekly run.

## Results

Corpus (`--no-cache --no-types`, 5,384 files): **2** reports. Both were checked by hand and are
genuine:

- solid-start `apps/fixtures/todomvc/src/routes/index.tsx:88`:
  `` `toggle-all ${!remainingCount() ? "checked" : ""}` ``, where `remainingCount` is a
  `createMemo`.
- tanstack `start-convex-better-auth/.../login-signup-form.tsx:136`: a template choosing between
  two class groups on `loading()`, a `createSignal`.

The other 552 diagnostics are byte-identical with the rule on and off. Round 6 had 9 reports.
Seven are now silent because a fact answers `Unknown`:

| Reports | Why |
| --- | --- |
| bento, nested-grid, two Spinners | `props.*` reads and `getAccent(…)` text |
| element-overlay | `placeOnTop()`, a derived accessor |
| with-trpc `__root` | `isFetching()`, an imported hook |
| SearchField | `[…, isSearching() && "…"].join(" ")` prints `false`: a correct decline |

`checks.golden` gains 2 entries, both signal reads in the conformance tests:
`frames-occlusion-client.spec.tsx:86` (`"comment" + (collapsed() ? " collapsed" : "")`) and
`color-picker.bench.tsx:60` (`"color" + (selectedColorIndex() === i() ? " selected" : "")`).

`solid-diff --against`: 0 of 99,166 in-repo and 0 of 263,735 corpus outcomes moved.

No fix: the string form rewrites the whole attribute and wipes classes that code outside the
element adds (a library, another element's `ref`, an effect: the writers do not see those). The
array form keeps them, and no fact proves which one the page sees.
