# `no-unused-signal`

Added 2026-12-02 (`crates/solid_check/src/rules/no_unused_signal.rs`), eslint-plugin-solid
0.20.1's rule of the same name, **narrowed** after PR #18's merge gate to what the facts settle
exactly: a `createSignal` tuple over a primitive literal (a string, number, bigint, boolean,
`null`, a template with no expression) or nothing, with no options, that is

- **never written**: there is no setter, or nothing references it, so a plain value would do;
- **never read**: its writes have no effect.

Report only: no fix. The facts layer decides both (`solid_semantic::signal_tuples`).

## What it reports

- **Never written** (`const [count] = createSignal(0)` with `count()` read).
- **Never read**: only when the setter is referenced. Every reference must be a call whose
  result is dropped and whose arguments cannot let the value out: a value that is never a
  function, or an updater (one plain parameter at most, an expression body or a lone `return`)
  whose result is a primitive expression of its parameter. The getter must be absent, or read
  only by its own writes (`count()` inside a primitive expression: operators, templates,
  literals) in code that does not track (`setCount(count() + 1)` in an event handler, or at the
  module's top level). JSX expression containers and class field initializers count as
  tracking, even at the top level. A read of the value (an own read, an updater's parameter)
  counts as inert only while every value written is a primitive that is not a bigint: an
  object's getter or `valueOf` would run, and bigint arithmetic may throw.
- **TypeScript's TS6133** (a destructured binding nothing references, unless it is named
  `_...`): left to TypeScript wherever it checks the file. That covers every TypeScript dialect
  and `// @ts-check`, whether `noUnusedLocals` makes it an error or the editor shows it as an
  unused-binding hint. In JavaScript with no pragma it depends on the host's `checkJs`
  (`AnalysisOptions::checks_js`, as `solid/no-unassigned-vars` reads it). `solid_project`'s
  store sets it per file, and the Vite plugin passes it per module. A host that does not pass
  it reads the file as unchecked. Under `// @ts-nocheck` it is always reported. The rule reads
  no `tsconfig.json` option.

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
| A module importing Solid's `DEV` or `getOwner`, or reading an owner's `sourceMap` | The dev tools read and write any signal of an owner (`DEV.getSignals(owner)`, `DEV.setSignal`), and an owner handle passed to another module reaches them (blocker 5). Both "never written" and "never read". |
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
| TS6133 duplicated when the setter is the unused half (`[, setOpen]`, `[_n, setN]`) | "Never read" requires a referenced setter. TS6133 is left to TypeScript in every file it checks (`solid_semantic::pragmas::type_checked` with the host's `AnalysisOptions::checks_js`); no `noUnusedLocals` reading, no host gate | `never_read_needs_a_referenced_setter`, `a_binding_typescript_reports_unused_is_left_to_it_where_it_checks`, `solid_project`'s `check_js_from_the_resolver` |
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

## Real code

`solid-check` with only this rule (release build, `--no-types`) on codeimage `bba0b86`, smail
`bcd543d` and the corpus. The plugin column is its rule alone, on ESLint 9.39 with
`@typescript-eslint/parser`.

| | `solid-check` | before the gate | first version | the plugin |
| --- | ---: | ---: | ---: | ---: |
| codeimage (1,222 files) | 2 | 2 | 2 | 4 |
| smail (92) | 0 | 0 | 0 | 0 |
| the corpus (5,384) | 48 | 64 | 71 | 82 |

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

In-repo inputs (`crates/solid_diff/checks.golden`): 101 lines (133 before the gate), every one
read and of the same shape. One is a never-read `[, setCount]` in
`conformance/.../server/diagnostics-server-scenario.spec.tsx`, where the development server
runtime records a `SERVER_WRITE` diagnostic for the write itself: removing the dead write removes
that warning too, and nothing reads the state.

## False positives, false negatives, limits

- **False positives**: none known after the gate fixes.
- **False negatives by design**: everything in "What it leaves out"; a tuple whose setter
  nothing references (no "never read"); every TS6133-shaped case in a file TypeScript checks,
  even with `noUnusedLocals` off; setters that are passed, stored, or called for their result;
  written values that may be functions (a call, a parameter, a logical assignment); own reads
  inside JSX containers, class field initializers or tracked code, which count as reads.
- **Limits**: the module must import `createSignal` from Solid (no `moduleSources` setting). A
  module with a direct `eval` is skipped. A host that does not pass `checkJs` (napi `check`
  without the option) reads JavaScript with no pragma as unchecked: on a `checkJs` project such
  a caller gets TS6133's cases too. **Development-only graph access the module does not show**:
  a helper in another module that calls `getOwner()` itself while running under the tuple's
  owner (called synchronously from the component) can reach the signal through `DEV`; the rule
  only sees `DEV` and `getOwner` imported by the tuple's own module. The claims hold for the
  production runtime, where `DEV` is not defined.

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
no options, stricter own reads and updaters, more modules excluded), and each finding's
reproducer and its variants is a test.

Against the plugin on 1,200 of the generated `.tsx`/`.jsx` programs (first version): both
report 468; `solid-check` alone 44, all own reads; the plugin alone 506, of which **275 change
behaviour** (an initial value that is or may be a function 130, options that call back 38, a
derived signal's computation dropped 34, an updater observing the previous value 31, the setter's
result used 22, a store setter given a value 15, a store over a shared object 3, other 2).

## Cost

The corpus, whole process, release build, `--no-types`, six runs each with `prefer-for` on in
both: median 246 ms with the rule against 233 ms without, within the run-to-run spread (213 to
267 ms). The first version measured about 1.6 ms over 6,607 files on one analysis per file (the
analysis itself 65 ms). One extra walk of a module importing `createSignal`; value origins only
when an identifier written by a setter needs them. A check only: `transform` prints the same with
checks on (`crates/solid_diff/tests/checks.rs`).
