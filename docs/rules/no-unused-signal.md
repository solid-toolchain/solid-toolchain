# `no-unused-signal`

Added 2026-12-02 (`crates/solid_check/src/rules/no_unused_signal.rs`), eslint-plugin-solid
0.20.1's rule of the same name, **narrowed** after PR #18's merge gate to what the facts settle
exactly: a `createSignal` tuple over a primitive literal (a string, number, bigint, boolean,
`null`, a template with no expression) or nothing, with no options, that is

- **never written**: there is no setter, or nothing references it, so a plain value would do;
- **never read**: its writes have no effect.

Report only: no fix. The facts layer decides both (`solid_semantic::signal_tuples`, on the
call-graph facts `solid_semantic::calls`: see "Rebuilt on call-graph facts" below).

## What it reports

- **Never written** (`const [count] = createSignal(0)` with `count()` read): no setter, or one
  with no value use (a type-only reference, `typeof setCount` in a type, writes nothing).
- **Never read**: only when the setter has a value use. Every one must be a call whose
  result is dropped and whose arguments cannot let the value out: a value that is never a
  function, or an updater (one plain parameter at most, an expression body or a lone `return`)
  whose result is a primitive expression of its parameter. The getter must be absent
  (`const [, setOpen] = createSignal(false)`) or have no value use: **every use of the getter
  is a read**, `setCount(count() + 1)` included (final check). No module-local analysis proves
  code untracked: an event handler may be dispatched synchronously from a computation (merge
  gate 3), and a module first evaluated synchronously inside one runs its body in its
  tracking scope (final check). An updater's parameter counts as inert only while every value
  written is a primitive that is not a bigint: an object's getter or `valueOf` would run, and
  bigint arithmetic may throw.
- **TypeScript's TS6133** (a destructured binding nothing references, unless it is named
  `_...`): left to TypeScript wherever it checks the file. That covers every TypeScript dialect
  and `// @ts-check`, whether `noUnusedLocals` makes it an error or the editor shows it as an
  unused-binding hint. In JavaScript with no pragma it depends on the coverage fact
  (`TypeScope`, as `solid/no-unassigned-vars` reads it): reported only where the host knows no
  checking program holds the file. `solid_project`'s store answers it per file, and the Vite
  plugin passes it per module (`checkJs`). A host that cannot tell counts as checking, so the
  case is left to TypeScript. Under `// @ts-nocheck` it is always reported. The rule reads no
  `tsconfig.json` option.

Checked against `tsc` 7.0.2 (`noUnusedLocals`, `allowJs`, `checkJs` off and on): in each file
TypeScript reported TS6133 or TS6198 at bindings, and `solid-check` reported none of them.
Files: `.ts`, `.js` with `// @ts-check`, and `.js` under `checkJs`. The `.js` with no pragma
and `checkJs` off gets the report.

## What it leaves out, and why

| Left out | Why |
| --- | --- |
| Stores (`createStore`) | Solid 2 keeps a store's state on the object it wraps: another store over the same object, or a draft written with an object another binding holds, reads and writes it (review finding 1; the gate's blocker 2: "fresh" was decided from spellings, and a parameter named `undefined` passed). Draft keys also made the analysis exponential (blocker 6). |
| Optimistic values (`createOptimistic`) | In no real-code report; left with stores. |
| An initial value that is not a primitive literal (arrays, objects, identifiers, `undefined`, calls, `new`) | An object's getter runs on a read the rule took as its own (blocker 3); a function or a value that may be one is a derived signal. |
| Any options (`{ name }`, `{ equals }`, `{ __proto__: { equals } }`, a variable) | Options call back with the value, through a prototype too (blocker 4), or name the signal for the dev tools. |
| A module importing Solid's `DEV` or `getOwner`, binding a Solid module as a whole (`import * as S`, a default import, a dynamic `import()` or `require` of anything but a string naming a module that is not Solid's), or reading an owner's `sourceMap` | The dev tools read and write any signal of an owner (`DEV.getSignals(owner)`, `DEV.setSignal`), and an owner handle passed to another module reaches them (blocker 5). A module object reaches `DEV` by member (`S.DEV`), which no import name shows. Both "never written" and "never read". |
| A read of the value while some written value is not a primitive, or is a bigint | `setN({ get value() {...} }); setN(+n().value)` runs the getter (a variant of blocker 3 through the setter). |
| An exported declaration | Another module may read or write it. |

**No fix** (blockers 1 and 5): the plugin's constant accessor (`const count = () => 0`) captured a
local `undefined` for an absent argument (`function f(undefined) { ... createSignal() }`), and
changed what the dev tools see.

## Review fixes (2026-12-02)

An independent review first; each finding has a test in
`crates/solid_check/tests/no_unused_signal.rs`.

| Finding | Fix | Test |
| --- | --- | --- |
| A store reported "never written" can be written through `createStore(proxy)`, a member, or a child (FP) | Stores are never reported "never written" | `a_store_is_never_reported_never_written` |
| TS6133 duplicated when the setter is the unused half (`[, setOpen]`, `[_n, setN]`) | "Never read" requires a referenced setter. TS6133 is left to TypeScript in every file it may check (the coverage fact, `TypeScope::may_be_checked`); no `noUnusedLocals` reading, no host gate | `never_read_needs_a_referenced_setter`, `a_binding_typescript_reports_unused_is_left_to_it_where_it_checks`, `solid_project`'s `check_js_from_the_resolver` |
| `??=`/`\|\|=`/`&&=` treated as never a function | A logical assignment is unknown, so the tuple or the write is skipped | `a_logical_assignment_may_be_a_function`, `solid_semantic`'s `initial_values` |
| The module's top level treated as untracked inside JSX containers and class fields | Both now count as tracking | `top_level_jsx_and_class_fields_track`, `solid_semantic`'s `getter_reads` |
| Docs said a half that is "passed or exported" is never reported | Corrected: a getter that leaves the module does not stop a signal from being "never written", since only the setter writes it | the module docs and this page |

## Merge gate fixes (2026-12-02)

| Blocker | Fix | Test |
| --- | --- | --- |
| 1. The zero-argument fix captures a local `undefined` | No fix at all; the report itself is true and stays | `never_written_has_no_fix`, `real_code_shapes_are_reported` |
| 2. A store classified as fresh shares state | Stores are not checked; the freshness and draft code is gone | `merge_gate_blockers_are_silent`, `a_store_is_never_reported_never_written` |
| 3. A property getter makes an own read observable | Only primitive literal initial values; own reads and updater parameters only inside primitive expressions (no member reads, no `in`/`instanceof`), and only while every value written is a non-bigint primitive | `merge_gate_blockers_are_silent` (the reproducer, written-getter, `valueOf`, updater and bigint variants), `solid_semantic`'s `setter_uses` |
| 4. A prototype-provided comparator | No options at all | `merge_gate_blockers_are_silent` |
| 5. Devtools read and write registered signals | `dev_visible` gates "never written" too; importing `getOwner` counts (an owner handle passed on) | `merge_gate_blockers_are_silent`, `solid_semantic`'s `the_dev_tools` |
| 6. Exponential analysis on computed draft keys | Stores are not analysed; every walk is linear (`primitive` visits each node once) | `merge_gate_blockers_are_silent` |

## Final check fixes: getter uses are reads (2026-12-03)

| Blocker | Fix | Test |
| --- | --- | --- |
| 4. The module body is not provably untracked: a module first evaluated synchronously inside a computation (Node's `require(esm)` from a memo, a bundler's CommonJS `require` of an ES module in a JSX child, a test runner's CommonJS registry) runs its top-level `setN(n() + 1)` in that computation's tracking scope. The read subscribes the memo and the write re-runs it (production DOM: `runs = 2`, against 1 without the read) | Own reads are gone: every value use of the getter is a read, so "never read" needs a getter that is not destructured (or has no value use). The own-read bookkeeping, the JSX depth, the "untracked" test and the pre-check's binary search over write spans are removed; the pre-check now asks for a getter with no value reference and every setter reference a call | `final_check_getter_uses_are_reads` (B4's module, and gate 4's Q01, Q02, Q13, Q18, Q26, Q29 shapes), `never_read`, `solid_semantic`'s `getter_reads` |

What this gives up: `setN(n() + 1)` at the top level with no other read of `n` is no longer
reported. It was only ever a test shape: the corpus, codeimage, smail and `checks.golden` have
no never-read report but `[, setCount]`-shaped ones, before or after (48, 2, 0; the golden
unchanged). Merge gate 3's handler and JSX cases below now follow from the same rule.

## Merge gate 3 fixes (2026-12-03)

The gate ran each reproducer compiled by this compiler against Solid 2.0.4's production
builds (jsdom for DOM, node for SSR).

| Blocker | Fix | Test |
| --- | --- | --- |
| 1. JSX written inside a native handler (`host.append(<p>{(setN(n() + 1), "x")}</p>)`, an attribute, a component prop) compiles into a tracked effect, but counted as untracked: production DOM never terminated | Handler bodies are no longer untracked (below) | `merge_gate_3_handler_own_reads_are_reads` (N13, N13b, P10) |
| 2. Solid 2 calls a handler with no `untrack`, so a handler dispatched synchronously from a computation (`btn.click()` in a memo, in a JSX child expression, or on an element created as a value) runs in its tracking scope: the own read subscribes the memo and the write re-runs it (`runs = 6` against 2) | An own read counts only in code that provably never runs tracked: the module body outside any JSX. No local analysis can prove that no computation dispatches to an element. `untrack(() => …)` has no role in the call graph, so its callback is not proven untracked either | `merge_gate_3_handler_own_reads_are_reads` (N01, N29, P18, and the module-level and function-expression variants), `never_read`, `top_level_jsx_and_class_fields_track`, `solid_semantic`'s `getter_reads` |
| 3. The pre-check `may_report` scanned every write span for each getter reference: quadratic (one tuple and 64,000 `setN(n() + 1);` lines: 605 ms with the rule, 17 ms without) | The write spans were sorted once and each getter reference found its write by binary search (36 ms against 19 ms off). Since the final check the pre-check matches no getter reference to a write at all (a getter with a value use rules out "never read") | `merge_gate_3_many_writes_are_linear` (64,000 writes; rule time against the analysis) |

What this gives up: `onClick={() => setCount(count() + 1)}` with no other read of `count` is
no longer reported "never read" (it was a test case, not a real-code report: the corpus,
codeimage, smail and `checks.golden` have no never-read report at all, before or after).
`[, setOpen]` with `setOpen(true)` in a handler is still reported: with no getter there is
nothing a computation could subscribe to.

Non-blocking N1 (production `setWriteHook`) is named under "Limits" below.

## Rebuilt on call-graph facts (2026-12-03)

Rebuilt on `solid_semantic::calls` (PR #36), so that the rule decides from shared facts. What
the call graph answers moved there; what it does not describe stayed in `signal_tuples`.

| Question | Before | Now |
| --- | --- | --- |
| Is the callee Solid's `createSignal`? | `Imports::is_solid` on the callee identifier | `PrimitiveCall::proven` (the import binding itself, of `solid-js`, `@solidjs/signals` or `@solidjs/web`; a namespace member too) |
| Is the declarator a tuple, and which bindings are its halves? | the rule's own pattern check | `PrimitiveCall::{getter, setter}` (the standard `const` shape); `Calls` now reads it through type assertions too (`createSignal(0) as any`), as it did for a single binding |
| What is each reference of a half? | a reference id set, filled by the rule's walk; a reference the walk met before the declaration counted as an escape | `Calls::uses` with its `UseKind` (call, argument, alias, export, JSX, member, `typeof`, ...), for every value reference wherever it is; type-only references are not uses |
| Is the declaration exported? | the walk's `export` flag | an `Export` use at the binding itself |
| Can code reach bindings by name? | a direct `eval` | `Calls::opaque` (`eval`, `with`, a classic script) |
| Which function holds a call? | the walk's own frame stack | `Calls::enclosing` (`Calls::function` for a handler literal until merge gate 3, which stopped treating handlers as untracked); not asked since the final check, which drops own reads |

Stayed in `signal_tuples` (what a call's value does, which the call graph does not describe):
which results are dropped, contained setter arguments and updaters, whether every written value
is a non-bigint primitive (with `Origins::holds`), and the dev tools.

A light pre-check, `SignalTuples::may_report` (one walk of the declarators and identifier
callees, then the scopes' references), proves a module has no reportable tuple before the call
graph is built. It is linear: a "never written" needs a getter value reference and no setter
one, a "never read" a getter with no value reference and every setter reference a callee. Each condition is necessary under the facts; `tests/signal_tuples.rs` asserts it
on every body that has a reportable tuple, and the corpus, codeimage and smail give the same
lines with and without it.

**Behaviour changes**, each a test (`decided_from_call_graph_facts`), each checked against the
release binary of the head before the rebuild:

- **Silent now** (reported before; each a possible false positive):
  - an own read in a module-level JSX spread (`<p {...(setN(n() + 1), {})} />`): any JSX
    tracks, not only expression containers;
  - a module with `import * as S from "solid-js"` or a default import of a Solid module
    (`S.DEV` reaches the dev tools), or with a dynamic `import()` or a `require` that may load
    Solid (`import(entry)`, `require("solid-js")`).
- **Reported now**, where the facts prove it:
  - a contained write in a function declared above the tuple
    (`function f() { setN(1) } const [, setN] = createSignal(0)`), which the old walk could not
    classify before the declaration;
  - a half whose only references are type-only (`typeof setN` in a type): it writes and reads
    nothing (TypeScript counts it as referenced, so this is no TS6133 case).
- **Unchanged**, now from the facts: a tuple through a type assertion
  (`createSignal(0) as any`, for which `Calls` was extended), an optional, `new` or tagged call
  of the setter, a call through a local alias of `createSignal`, a fragment at the top level.
  Through a namespace (`S.createSignal(0)`) the call is now a proven tuple, but the namespace
  import makes the module dev visible: still silent.

## Real code

`solid-check` with only this rule (release build, `--no-types`) on codeimage `bba0b86`, smail
`bcd543d` and the corpus. The plugin column is its rule alone, on ESLint 9.39 with
`@typescript-eslint/parser`.

| | `solid-check` | before the rebuild | before the gate | first version | the plugin |
| --- | ---: | ---: | ---: | ---: | ---: |
| codeimage (1,222 files) | 2 | 2 | 2 | 2 | 4 |
| smail (92) | 0 | 0 | 0 | 0 | 0 |
| the corpus (5,384) | 48 | 48 | 64 | 71 | 82 |

The rebuild gives the same lines as before it on all three (diffed). Merge gate 3's fixes
change none (re-counted: 48, 2, 0; no never-read report exists in any of them).

Every report is a never-written `const [x] = createSignal(<literal or nothing>)` with no setter
destructured, almost all in tests and stories, plus codeimage's `SettingsDialog`
(`const [page] = createSignal('general')`) and its website's `MainPage`
(`const [loading] = createSignal(false)`). Each is also one of the plugin's, with the same claim,
and each was one before the gate (no new report). The 16 the gate's narrowing drops are signals
whose initial value is not a primitive literal: kobalte's `createSignal<…>(undefined)`, and
solid-primitives tests over arrays, objects and bindings (`createSignal([1, 2, 3, 4])`,
`createSignal({ progress: 0 })`, `createSignal(original)`). The review's narrowing before it
dropped 7 never-written stores.

The plugin's other reports:

| Where | The plugin | Why `solid-check` is silent |
| --- | --- | --- |
| codeimage `apps/website/src/ui.ts:11`, `:13` | never written (`[auth, setAuth]`, `setAuth` unreferenced) | TypeScript's TS6133 on `setAuth` in a `.ts` file |
| the 16 signals above; solid-primitives `keyed/test/index.test.tsx:246`, `:478`, tanstack `TanStackRouterDevtools.tsx:64`, `…Panel.tsx:57` (`new Map(...)`, `new Core(...)`) | never written | not a primitive literal |
| the 7 corpus stores above, solid-primitives `deep/test/track.test.ts:475`, solid-devtools `Recursive.tsx:41`, `serialize.test.ts:238` | never written (stores) | stores are not checked |
| solid-devtools `debugger/src/main/update.test.ts:76` | never read | the module reads Solid's dev registry (`getOwner().sourceMap`) |
| kobalte `checkbox-indicator.tsx:53`, `radio-group-item-indicator.tsx:56`, `toast-root.tsx:174` | never read (`[_ref, setRef]`, `ref={[setRef, ...]}`) | false negative by design: the setter is passed, as a ref callback |

In-repo inputs (`crates/solid_diff/checks.golden`): 100 lines (101 before the rebuild on
call-graph facts, 133 before the gate), every one read and of the same shape. Merge gate 3 leaves
all 100 unchanged (each read again: every one a never-written tuple, none a never-read). The rebuild drops
one: a never-read `[, setCount]` in
`conformance/.../server/diagnostics-server-scenario.spec.tsx`, a module that also runs
`await import(entry)` with a variable specifier, which may load Solid as a whole (and its
`DEV`).

## False positives, false negatives, limits

- **False positives**: none known after the final check's fixes.
- **False negatives by design**: everything in "What it leaves out"; a tuple whose setter
  nothing references (no "never read"); every TS6133-shaped case in a file TypeScript checks,
  even with `noUnusedLocals` off; setters that are passed, stored, or called for their result;
  written values that may be functions (a call, a parameter, a logical assignment); a getter
  read only by its own writes (`setN(n() + 1)`, anywhere, the module body included: the read
  is real wherever a computation runs the code); every tuple of a module that binds a Solid module as a whole or may load one
  dynamically.
- **Limits**: the module must import `createSignal` from Solid (no `moduleSources` setting). An
  opaque module (an `eval` call, a `with` statement, a classic script: `Calls::opaque`) is
  skipped. A host that cannot tell whether a program checks the file (napi `check` without
  `checkJs`) leaves TS6133's cases in JavaScript with no pragma to TypeScript. **Development-only graph access the module does not show**:
  a helper in another module that calls `getOwner()` itself while running under the tuple's
  owner (called synchronously from the component) can reach the signal through `DEV`; the rule
  only sees `DEV` and `getOwner` imported by the tuple's own module. The claims hold for the
  production runtime, where `DEV` is not defined. **Production `setWriteHook`**: `solid-js`'s
  production entry exports `setWriteHook` (internal, typed in `solid-js/internal`, for the
  server-components client's deferred hydration), called before every signal write. A hook
  another module installs observes the writes of a "never read" signal (gate 3, N1: one
  counted write in production DOM, none in SSR). Like the dev tools it is cross-module, so no
  local analysis sees it; gating a module-local `setWriteHook` import would be incomplete.
  (`setReadWatch` is a no-op in production, and `onFlush` observes no write.)

## Against the runtime

A local fuzzer (not committed) checked each claim of the first version with `solid_equiv`: this
compiler, jsdom, Solid 2.0.4's production builds, comparing the DOM after render, updates and
clicks, SSR, hydration, and the call log ("never written" against the tuple replaced by its plain
value; "never read" against the state removed, with every write's arguments still evaluated;
each fix against its own output). 6,000 generated programs (3,660 claims, 295 fixes) and 1,800
injections into real components (885 claims): **0** differences. Its generators never produced
what the review and the gate then found (a second `createStore` over a proxy, a shadowed
`undefined`, getters on the state, prototype options, development-only graph access). It was not
re-run: the narrowed rule's claims are a subset of the first version's (a literal initial value,
no options, no own reads, stricter updaters, more modules excluded), and each finding's
reproducer and its variants is a test.

Against the plugin on 1,200 of the generated `.tsx`/`.jsx` programs (first version): both
report 468; `solid-check` alone 44, all own reads; the plugin alone 506, of which **275 change
behaviour** (an initial value that is or may be a function 130, options that call back 38, a
derived signal's computation dropped 34, an updater observing the previous value 31, the setter's
result used 22, a store setter given a value 15, a store over a shared object 3, other 2).

## Cost

Measured on the rebuild. In process, release build, the rule alone timed over every file
(parsing and analysis outside the timer; the best of 8 rounds; every source file under the
directory, ignore files not applied):

| | the rule on the call graph (now) | before the rebuild |
| --- | ---: | ---: |
| the corpus (5,452 files) | 6.2 ms | 7.7 ms |
| codeimage (1,380 files) | 1.2 ms | 1.65 ms |

Without the pre-check, building the call graph in every module importing `createSignal` cost
22.3 ms on the corpus. Whole process (`solid-check <dir> --no-cache --no-types`, the default
preset, CPU time, median of 28 runs): the corpus 524 ms on `main`, 535 ms with the rule, 531 ms
with it off; codeimage 131.3, 131.5 and 130.4 ms: within the run-to-run spread (the corpus's
interquartile range is about 70 ms). A check only: `transform` prints the same with checks on
(`crates/solid_diff/tests/checks.rs`).
