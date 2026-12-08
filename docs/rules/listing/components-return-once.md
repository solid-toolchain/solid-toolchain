<!-- solid/components-return-once: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/components-return-once` | an early `return` in a component, or a final `return` of a ternary or logical expression (TypeScript's wrappers aside), decided by a condition that changes, proven or under the props premise (an `if`'s test, a `switch`'s discriminant against a `case`, a loop's test or iterated value but a `do … while`'s or a literal's; a ternary's first test, a logical's left): it reads, whenever it is evaluated, a source that changes (`CheckCx::reruns` `Yes`, an `untrack`ed read too), or a derived accessor's call or a signal's that fact F2 proves flips and moves the run to another `return` or another branch of the final one (`CheckCx::flips_choice`, the two rendering different output), a member of the props not constant at every render site (the props premise; `CheckCx::props_member_constant`), a snapshot of such a read (`Captures::snapshot`, or a `const` the component initializes from such a condition, `const ok = u !== undefined` over `const u = props.user`, #149), or a local the props pattern binds; not an unknown condition (`matchMedia`, `localStorage`, a module `let`, an imported context: they may never change), a truthiness settled whatever the rest holds (`x && false`, `x \|\| FORCE`, `[s()]`, `typeof`), a branch the constants never take or an `if`'s test never takes (a signal proven never to change holding a literal, or every value it can take of one truthiness, #237), a return a finalizer overrides, a function only ever called with primitives, or used only as the rows of a `const` list of constants (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`: per-prop constancy, #159), or code after a statement that always returns (an `if` whose test is proven to take a branch that does, too, #326). A changing choice returned in a branch an `if`'s test is proven to take is reported (#327). Reported unless the facts prove the return never runs in either build (`CheckCx::dead`) | `<Show>` (`!(test)` for an empty consequent; for `a && b` only where `a` renders nothing whenever falsy: a boolean, or a source none of whose literals is `0` or `""`, `Range::blank`, since `{0 && x}` renders `0`; or, with the type layer, a type grant, `CheckCx::never_blank_renders`: `props.open` typed `boolean` in a component the module never renders, a `createSignal<boolean>` every write of which is honest; the residual: a caller passing `any`, a `0`/`1` database boolean, or unchecked JavaScript), `<Switch>`/`<Match>` for a chain, when they can be the built-ins there (imported in the same fix when the file does not import them, so TypeScript resolves them; under the file's own alias when it has one) and no branch, nor a later `<Match>` test, reads what the condition narrows (TypeScript types a child outside the condition, #124: through a `const` alias of the condition too, a `this is` method's object, a destructured union's other locals; the props object itself unless its type is proven not a union); always a fragment around the condition; no fix at all where the condition reads a binding holding a snapshot (`const ok = !props.user`, `({ on }) => …`: moved into JSX it reads the same snapshot, #149). A guard (`if (c) return a;` directly before the final `return b;`, the only early return) becomes `<Show when={c} fallback={b}>a</Show>` or `<>{c ? a : b}</>` |

## check-readme-decisions

| `components-return-once`, `prefer-for` | `<Show>`/`<Switch>`/`<For>` is the built-in in a scope (a fix's condition), and how the fix writes and imports it | a lookup with its own copy of the compiler's shadowing flags | `solid_semantic::shadowing::shadowing_at`: the rule the compiler's `BuiltinShadowing` answers each tag with; `CheckCx::built_ins_for_fix` on the import facts (an alias of Solid's export, a type of that name at the top level, the declaration to join) |
| `components-return-once` | early, final and guard returns; what renders nothing | statements and literals | kept: control flow is the tree's (no fact orders returns) |
| `components-return-once` | a branch reads what the condition narrows (no `<Show>`/`<Match>`) | references: an identifier or `this` and its static members, by symbol | kept: TypeScript's narrowing is syntactic too (a test's references, a call's arguments, a method's object, the object of a member tested, except on the props objects unless compared with a literal or the props' type may be a union; a `const` the test reads followed to its initializer, TS 4.4's aliased conditions, one not found withholding the fix; a later `<Match>` test as a branch; the other locals of a destructuring, by their shared declaration: `solid_semantic::snapshots::props_objects`, the parameter's written type an object type literal, an interface or a top-level alias of these, or a plain parameter of a `function` with no default); no type is asked; a trie of the narrowed paths, linear in what is read |
| `components-return-once` | a condition that changes (reported) | everything not proven constant | the evaluation fact's `Reruns::Yes` (`CheckCx::reruns`; a memo's call only where `Timing::changes` shows its value changes, #149), at any part evaluated whenever the condition is, and through a proven `untrack(fn)`; else, through the operators, members, calls and literals evaluated whenever the condition is (not a logical's right or a conditional's branch the constants do not select, nothing after a `?.`), a props member (the props premise, unless `CheckCx::props_member_constant`), a snapshot (`CheckCx::captures`: not a candidate's, of a computed source that changes, not `CheckCx::snapshot_constant`), a `const` of the component's whose initializer is such a condition (the rule's own walk, once per `const` in source order, where the captures hold no snapshot of it; #149), a local the props pattern binds (unless `CheckCx::prop_constant`); none under the props premise when every use calls the function with primitives (`FunctionUse::primitive_calls_only`), or a member constant at every site counting rows of a `const` list of constants (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`, `CheckCx::prop_constancy`); a truthiness settled whatever the unknown parts hold is no change, and a branch it never takes is not walked; a derived accessor's call (fact C7) only through fact F2 (`CheckCx::flips_choice`: the run's `return`, or the final conditional's branch, `Choice::other_value`, changes after the write) |

## check-readme-facts

- `components-return-once`: components, server code, shadowing, the dead-code fact (`CheckCx::dead`, ruling M).

## compiler-readme

| `solid/components-return-once` | an early `return`, or a final conditional `return`, in a component (it runs once), unless the facts prove it never runs; fixes: `<Show>`, `<Switch>`/`<Match>` or a fragment |

## architecture

- `solid/components-return-once`: an early `return` in a component, or a final `return` of
  a ternary or logical expression, decided by a condition that changes (an enclosing `if`'s
  test, a `switch`'s discriminant against a `case`, a loop's test or iterated value, not a
  `do … while`'s nor an array literal's; a ternary's first test, a logical's left): it reads,
  whenever it is evaluated, a source that changes (the evaluation fact's `Reruns::Yes`, an
  `untrack`ed read too), or, under the props premise, a member of the props at a key not
  constant at every render site (`CheckCx::props_member_constant`), a snapshot of such a read
  (`Captures::snapshot`, or a `const` of the component's initialized from such a condition,
  #149), or a local the props parameter's pattern binds; not a read in a discarded part of a
  sequence (`(s(), x)` is `x`, #240; a write before the read, `(setS(1), s())`, keeps the
  report: Solid stages it, the read returns the committed value). Unknown conditions
  (`matchMedia`, `localStorage`, a module `let`, an imported context or flag) are not reported:
  they may never change. Nor a truthiness settled whatever the rest holds (`x && false`,
  `x || FORCE`, `[s()]`, `typeof x`; through a `const` of the component's too, #149) or by
  every value its signals can take (`Calls::range`: `a() && b()`, `a` only ever written `1` or
  `2`, is always truthy, #207), nor a memo
  that re-runs to the same value (`Timing::changes`, #149), a branch the constants never take, nor
  one an `if`'s test never takes (a signal proven never to change holding a literal, or every
  value it can take of one truthiness: `Evidence::taken`, #237), a return a
  finalizer overrides, a function only ever called with primitives
  (`FunctionUse::primitive_calls_only`) or used only as the rows of a `const` list of constants
  (`ROWS.map(Row)`, `<For each={ROWS}>{Row}</For>`: per-prop constancy, #159), or code after a statement that always returns (the
  first such statement at the top of the body, or in a block or a `case`; an `if` whose test
  is proven to take a branch that always does is one, #326). A return in a branch an `if`'s
  test is proven to take, reached through such branches alone, runs as the final return does:
  a choice it returns whose first test changes is reported (#327). A test that reads a source
  that changes but decides the same way on every run (narrowed, or its truthiness never flips)
  runs its branch as plain code: a return there is reported only where its own reach or choice
  changes (#332), and whether a statement always leaves is followed 32 statements deep (past
  that, what follows it is not walked). Fixed with `<Show>` (`<Show
  when={!(t)}>` for an empty
  consequent; for `a && b` only where `a` renders nothing whenever it is falsy: a boolean,
  `!`, a comparison, `Boolean(x)`, or a source none of whose literals is `0` or `""`,
  `Range::blank`, directly or through a derived accessor, since `{0 && x}` renders `0` where
  `<Show when={0}>` renders nothing; or where a type grant proves `a` never `0`, `-0`, `0n`,
  `""` or `NaN`, below), `<Switch>`/`<Match>` for a chain, when those names are
  the built-ins there
  (unbound and in `builtIns`, or Solid's own import: the compiler's shadowing rule; an unbound
  one is imported by the same fix, so TypeScript resolves it, and an alias of Solid's export,
  `import { Show as When }`, is written instead: `CheckCx::built_ins_for_fix`) and every
  branch they make a child is never a function (a function child is a render callback; #61) and
  no branch, nor a later `<Match>` test, reads what the condition narrows (`x`, `x.y`, a
  member's object, a `this is` method's object, what a `const` alias of the condition reads,
  another local of the same destructuring, the props object unless its written type is proven
  not a union: TypeScript types a child outside the condition, so
  `<Show when={x}>{x.y}</Show>` loses the narrowing; #124), and always
  with a fragment around the condition. A guard, the only early return written as `if (c)
  return a;` directly before the final `return b;`, is fixed the same way (`<Show when={c}
  fallback={b}>a</Show>`, `<>{c ? a : b}</>`): nothing runs between the two. No fix where the
  condition reads a binding holding a snapshot (`const ok = !props.user`, `({ on }) => …`):
  moved into JSX it reads the same snapshot, so the fix would change nothing (#149). No fix
  where a branch runs code of its own while it is built (#384: `props.when._h(props)`,
  `render()`, a listener or `ref` made by a call, a spread merged where the element is made):
  the fix builds it in a computation, which a source that code reads would re-run though the
  condition did not change. A branch is JSX the renderer builds on its own (what the compiler
  wraps, a component, its props) or reads values whose change it renders (a prop, a store
  member, a signal's or memo's accessor). No fix
  where code that may run before the first render settles may write what the test reads
  (`CheckCx::settle_writes`, #318, #343: a timer, a microtask, either half of an effect, a
  render effect, a memo, `onSettled`, a ref, an inserted child, a component's setup, the
  component's own run, the module body, a callback given to a component's props, a setter
  passed on or exported, a writer exported (an importer may call it before `render()`, #345),
  a listener the module may dispatch to (`click()`, `dispatchEvent`, a synthetic event,
  `requestSubmit`, `execCommand`, a computed call) or for an event the browser may fire on
  its own (any but a pointer's, a key's, a touch's, a drag's, a wheel's, the clipboard's or a
  `submit`: `load`, `error`, `focus`, `toggle`, `input`, `change`, `scroll`…; #345), a
  listener code the module does not see may dispatch to (#346, `CheckCx::exposure`: on an
  element whose subtree holds a component's tag, a custom element, `{props.children}` or any
  child that may be an element made elsewhere, or that a component or a custom element holds
  in its children or props (an element inserted into one it holds too), on a custom element,
  or inside a `<label>` such code may click (its activation clicks its control); every
  listener where the module may hand an element on: a `ref` other than a `let` or a
  one-parameter arrow, a spread on a native element, an element-valued binding or a JSX value
  passed (a tagged template's substitution too), stored, exported (`export let`, an exported
  function returning such a binding) or returned to code the module does not follow, a
  `for`/`form` attribute naming an element elsewhere on an element such code may click; code
  that finds an element in the document on its own is the lifetime premise's); not a user's listener, an `onCleanup` callback, nor a signal proven never to change): the write
  commits at the first flush, after
  the run read the value, and the fix would change what the render settles to. A test made of
  plain signals' reads (through derived accessors, `!`, `===`, logicals) asks only their
  setters; any other asks every setter of the module. A write or a dispatch counts as none
  only where it never runs in every build (`CheckCx::dead_in_every_build`, #390): a certain
  throw resting on a premise about the build (a member read in a temporal dead zone, or of
  `null` or `undefined` where the host does not attest that the build keeps it,
  `RenderConfig::property_reads_kept`) rules out nothing there, since a fix must never change
  behaviour.
  Components:
  functions holding JSX of their own, not lowercase-named (a declarator's name, or an object
  literal property's key: `{ control: () => <b /> }`, unless the key names a component or the
  object is passed directly to a call, `createFileRoute(…)({ errorComponent })`), render props, callbacks of a
  non-PascalCase call, IIFEs, methods or class fields (eslint counts the last three), nor
  functions only ever called directly at the top of a JSX child the compiler re-evaluates
  (`components::ReRendered`: their body runs again with every change it reads).
  A plain signal proven never to change (`Calls::held`: setterless, or every write the
  primitive literal it was given) decides the branches it selects: when nothing else is found,
  a test whose deciding position (through `!`, and a logical or conditional such a signal
  decides, into the branch it selects) is a member, or a member's call, of the props under the
  props premise is reported (`const [a] = createSignal(false); if (a() || props.f()) return …`,
  #198), in a component the module does not render alone (`CheckCx::renders_alone`: exported,
  or handed on, so a caller it does not see may pass a getter; rendered alone, the per-prop
  constancy decides and what it cannot prove constant is no grant). A signal's read there is
  not evidence: nothing local proves it changes after the component read it.
  A test every leaf of which is invariant or a read of a plain signal no write of which can change it (fact M1, `CheckCx::unchanging`: every use of its setter may not run, is dead in both builds, `CheckCx::dead`, a branch the constants never take, after a certain throw, a literal `<Show when={false}>`'s children, a slot a local component never reads, an empty array's callback, or writes the value held, the initial literal, `set(s())`, `set((p) => p)`; a setter passed on, exported or aliased is a premise: whoever receives it may write another value) is no change,
  as one only a setterless signal reads. A write before the read in the same run is no
  exception (`if ((setS(1), s())) return …`, #240): Solid 2.0.4 stages it, the read returns the
  committed value, and the flush then changes it. Of a sequence only the last expression is the
  value, so a test whose signal no write changes is narrowed whatever the discarded parts
  write: `(setS((p) => p), s())`, or a run of literal writes netting to the value held,
  `(setS(1), setS(0), s())` (no code runs between two parts, as between two statements); a
  run ending at another value, or a `flush()` before the read, stays reported (#240).
  A derived accessor's call in an `if`'s test (`const on = () => open(); if (on()) return …`,
  fact C7's `Slots::derived`) is evidence only through fact F2 (`CheckCx::flips_choice`): the
  plain signal it reads is created by the exported component with a literal (a component
  creating at most 16 signals, `writes::SIGNALS`: F2 reads it once per signal), a write of the
  other truthiness provably commits after the run read it (a lone pointer listener of the calm
  template the run returns, or a timer it registers right before that `return`, nothing in the
  module able to stop it; a write in code no run of the component reaches does not count: a
  branch the run skips, an `if` whose test is a literal, a function nothing names), and the
  run would then take another `return`; each of the two that is an early return is reported
  where both render different output (single native elements of different tags, C8's
  `same_tree`; of one tag where both are all static markup, `writes::static_markup`: text,
  plain attributes, listeners written in place; a class compared as its set of tokens, text
  without its edge space, a value with other white space than single spaces between words
  declined; or one such element and a primitive that
  renders none: `return null;`, `return;`; the other's markup static). A final `return` of a
  `?:`, `&&`, `||` or `??` whose first test (the logical's left) calls such an accessor, or
  the signal, through `!` (TypeScript's wrappers aside; for `??` none, and a literal of each
  nullishness) is reported where F2 proves the run would then return the other branch from it
  (`Choice::other_value`, F2-a: the compiler leaves a `return`'s conditional plain JavaScript
  in every build, and only the selected branch runs), the two rendering different output the
  same way (`open() && <b>yes</b>` returns `false` first; `open() || <b>no</b>` returns the
  setter's literal once written, never a string the server would insert as markup); fixed as
  any final conditional, but not where only a timer's write is proven (it commits as the first
  render settles: the fix would change what that render settles to).
  The type grant (adviser rulings 2026-12-07 §4, gates T0 to T7;
  `CheckCx::never_blank_renders`): with the type layer, the `<Show>` of `a && b` is also offered
  where the facts cannot prove `a` blank-free but TypeScript does, and only where every
  question of the grant answers yes (none without a type layer: the fragment alone). The shapes:
  `props.name`, the component's props parameter (a plain identifier never written, read only by
  static members and spreads), in a component the module never renders or calls, exported as
  itself so what importers see is that parameter's own declared type (`export function A`,
  `export default function`, `export const A = (props) => …`, `export default (props) => …`:
  no cast, `satisfies`, wrapper or alias around it, no other reference to it, `export { A }`
  and `export default A` included, no overload signature, and an annotated binding only over an
  unannotated parameter, which it then types exactly; no error anywhere in the exporting
  statement); and `get()` of a proven `createSignal` destructured into `const`s that no `export`
  names (an importer may write it), whose first argument is absent, a literal none of the blank
  values, or a boolean operator, and whose setter is only ever called directly with one value
  (an arrow updater's expression body counts). The gates:
  the file is checked (`Ask::Checked`, or a canonical `// @ts-check`; never under
  `@ts-nocheck`, nor a pragma TypeScript versions read apart); the checker proves the value at
  each producer never blank, and a prop as its props type declares it, never as narrowed where
  it is read (`if (props.open === 0) return null;` narrows the one read, and the props are read
  again on every change) (`Ask::NeverBlank`, `Ask::NeverBlankCalled`, `Ask::NeverBlankMember`:
  `number`, `string` and `bigint` not assignable to it, no `any` or `unknown`, no member a
  blank literal, a primitive or an intersection, a type parameter only through its
  constraint); no error at the value nor at a producer (`Ask::Unreported`), and no
  `@ts-ignore` or `@ts-expect-error` comment on or right above a line of the chain; each
  producer honest to its roots (no `as` but `as const` on a literal, `<T>` or `!`; its binding
  a native element's handler's or `ref`'s first parameter or the setter's updater's, with no
  default and no annotation (typed by its context alone: with `strictFunctionTypes` off an
  annotation is compared bivariantly, an unchecked claim), or a `const` whose initializer is itself honest: never a `let`, a default, a later
  parameter, an import (its producer is in a module not read here) or a local function's
  return), declared where TypeScript checks it (`Ask::Declared`), and not passed,
  in its function or an enclosing one, to any call nor the object of a method call (a
  user-defined `x is T`, `asserts x` or `this is T` guard is one; so, conservatively, is
  `String(props.n)`); and the fix gate (`Ask::Verify`; the fix check's
  `type_granted_fixes_keep_their_contract`: TypeScript 6 and 7, `strictNullChecks` on and off).
  The premise (T6): a props type is a contract every caller is checked against. Its residual,
  where the `<Show>` renders differently from the original: a caller in unchecked JavaScript,
  a caller passing `any` (`<Modal open={row.is_open} />` over a database driver's `0`/`1`
  boolean or `await res.json()`: `{0 && …}` renders `0`, the `<Show>` nothing;
  `solid_equiv`'s `tests/type_grants.rs`, `residual-any-caller`), a sparse array typed `T[]`
  read by an unseen caller, and TypeScript's own unsoundness at an unseen caller: aliased
  writable props (`const q: { open: boolean | number } = p; q.open = 0; <A {...p} />`, covariant
  property writes) and method bivariance.
  The lifetime premise: every report assumes the component may still be mounted when the
  source changes (Solid's contract: a component lives while its sources change). A component
  its parent unmounts before the source changes (a `<Show>` closed first) is reported too;
  whether a caller the module does not see renders it conditionally is not decidable from the
  module.
  Reported unless the dead-code fact proves the return never runs in either build.

## lint-design-status

✅ shipped (nothing the facts prove never runs)

## lint-design-plan

—
