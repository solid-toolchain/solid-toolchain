# `no-unused-signal`

Added 2026-12-02 (`crates/solid_check/src/rules/no_unused_signal.rs`), eslint-plugin-solid
0.20.1's rule of the same name. It reports two things:

- a signal or optimistic value that is **never written**: there is no setter, or nothing
  references it, so a plain value would do;
- a signal, optimistic value or store that is **never read**: its writes have no effect.

The facts layer decides both (`solid_semantic::signal_tuples`).

## What it reports

- **Never written**: signals and optimistic values only (`const [count] = createSignal(0)` with
  `count()` read). A literal is fixed to `const count = () => 0`. Stores are never reported:
  `createStore(state)` (or `createStore(state.child)`) returns the same proxy plus a setter that
  writes it. That can happen in this module or in any module the proxy reaches, such as a child
  component that receives it as a prop.
- **Never read**: only when the setter is referenced. Every reference must be a call whose
  result is dropped and whose arguments cannot let the value out. The getter must be absent, or
  read only by its own writes in code that does not track (`setCount(count() + 1)` in an event
  handler, or at the module's top level). JSX expression containers and class field initializers
  count as tracking, even at the top level.
- **Skipped**: an initial value or options that may be a function or hold one (a writable memo,
  a derived store, `equals`, a logical assignment such as `f ??= () => x`). Also skipped: an
  exported declaration, and state the dev tools may read (a named signal, a module reading
  `getOwner().sourceMap` or `DEV`).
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

## Review fixes (2026-12-02)

The rule was narrowed after an independent review. Each finding has a test in
`crates/solid_check/tests/no_unused_signal.rs`.

| Finding | Fix | Test |
| --- | --- | --- |
| A store reported "never written" can be written through `createStore(proxy)`, a member, or a child (FP) | Stores are never reported "never written" | `a_store_is_never_reported_never_written` |
| TS6133 duplicated when the setter is the unused half (`[, setOpen]`, `[_n, setN]`) | "Never read" requires a referenced setter. TS6133 is left to TypeScript in every file it checks (`solid_semantic::pragmas::type_checked` with the host's `AnalysisOptions::checks_js`); no `noUnusedLocals` reading, no host gate | `never_read_needs_a_referenced_setter`, `a_binding_typescript_reports_unused_is_left_to_it_where_it_checks`, `solid_project`'s `check_js_from_the_resolver` |
| `??=`/`\|\|=`/`&&=` treated as never a function | A logical assignment is unknown, so the tuple or the write is skipped | `a_logical_assignment_may_be_a_function`, `solid_semantic`'s `initial_values` |
| The module's top level treated as untracked inside JSX containers and class fields | Both now count as tracking | `top_level_jsx_and_class_fields_track`, `solid_semantic`'s `getter_reads` |
| Docs said a half that is "passed or exported" is never reported | Corrected: a getter that leaves the module does not stop a signal from being "never written", since only the setter writes it | the module docs and this page |

## Real code

Re-measured after the narrowing. `solid-check` ran with only this rule on codeimage `bba0b86`,
smail `bcd543d`, and the corpus. The plugin column is from before the narrowing, which changed
nothing on the plugin side: its rule alone, on ESLint 9.39 with `@typescript-eslint/parser`.

| | `solid-check` | the plugin | both |
| --- | ---: | ---: | ---: |
| codeimage (1,222 files) | 2 | 4 | 2 |
| smail (92) | 0 | 0 | 0 |
| the corpus (5,384) | 64 | 82 | 64 |

Every `solid-check` report is a never-written signal, and each is also one of the plugin's.
Almost all are `const [x] = createSignal(literal)` with no setter, in tests and stories. Two are
in codeimage: `SettingsDialog` (`const [page] = createSignal('general')`) and the website's
`MainPage` (`const [loading] = createSignal(false)`, fixed to `() => false`). Before the
narrowing the corpus count was 71. The 7 that dropped were never-written stores, which are no
longer reported (finding 1).

The plugin's other reports:

| Where | The plugin | Why `solid-check` is silent |
| --- | --- | --- |
| codeimage `apps/website/src/ui.ts:11`, `:13` | never written (`[auth, setAuth]`, `setAuth` unreferenced) | TypeScript's TS6133 on `setAuth` in a `.ts` file |
| the 7 corpus stores above, solid-primitives `deep/test/track.test.ts:475`, solid-devtools `Recursive.tsx:41`, `serialize.test.ts:238` | never written (stores) | a store is never reported never written |
| solid-devtools `debugger/src/main/update.test.ts:76` | never read | the test reads the signal through Solid's dev registry (`getOwner().sourceMap`) |
| kobalte `checkbox-indicator.tsx:53`, `radio-group-item-indicator.tsx:56`, `toast-root.tsx:174` | never read (`[_ref, setRef]`, `ref={[setRef, ...]}`) | false negative by design: the setter is passed, as a ref callback |
| solid-primitives `keyed/test/index.test.tsx:246`, `:478`, tanstack `TanStackRouterDevtools.tsx:64`, `…Panel.tsx:57` | never written (`createSignal(new Map(...))`, `createSignal(new Core(...))`) | false negative by design: a `new` expression's value is not known not to be a function |

In-repo inputs (`crates/solid_diff/checks.golden`): 133 lines. Before the narrowing there were
143. The narrowing removed 14 lines, all never-written stores. Four lines are new: Solid's
babel-plugin `lowerShow/code.js` fixtures (`const [user, setUser] = createSignal()`, `setUser`
never referenced). The compile channel used to leave every JavaScript case like this to a host.
Now it reports it, because the file has no pragma and no `checkJs`.

## False positives, false negatives, limits

- **False positives**: none known after the review fixes.
- **False negatives by design**:
  - every never-written store;
  - a tuple whose setter nothing references (no "never read");
  - every TS6133-shaped case in a file TypeScript checks, even with `noUnusedLocals` off;
  - setters that are passed, stored, or called for their result;
  - initial values or written values that may be functions (`new`, a call, a parameter, a
    logical assignment);
  - own reads inside JSX containers and class field initializers, which count as reads.
- **Limits**: the module must import the primitive from Solid (no `moduleSources` setting). A
  module with a direct `eval` is skipped. A host that does not pass `checkJs` (napi `check`
  without the option) reads JavaScript with no pragma as unchecked: on a `checkJs` project such
  a caller gets TS6133's cases too.

## Against the runtime (before the narrowing)

A local fuzzer (not committed) checked each claim with `solid_equiv`: this compiler, jsdom,
Solid 2.0.4's production builds, comparing the DOM after render, updates and clicks, SSR,
hydration, and the call log. It compared:

- "never written" against the tuple replaced by its plain value;
- "never read" against the state removed, with every write's arguments still evaluated;
- each fix against its own output.

These are the numbers from before the narrowing, which only removes reports. The narrowing
was not re-fuzzed. The generator never put a second `createStore` over a store's proxy, which
is how finding 1 got through.

| Set | Reported | Behaviour the same | Differs |
| --- | ---: | ---: | ---: |
| generated (6,000 programs: creation forms × options × 14 getter uses × 18 setter uses × module or component scope × one or two modules × `.tsx`/`.jsx`/`.tsrx`) | 3,660 claims, 295 fixes | all | **0** |
| injected into real components (codeimage, smail, the corpus: 1,800 injections) | 885 | all (521 of the modules rendered) | **0** |

The fuzzer was also run against the plugin on 1,200 of the generated `.tsx`/`.jsx` programs,
before the narrowing:

- both tools report 468;
- `solid-check` alone reports 44, all own reads;
- the plugin alone reports 506. Of these, 231 behave the same. The other **275 change
  behaviour**: an initial value that is or may be a function (130), options that call back
  (38), a derived signal's computation dropped (34), an updater observing the previous value
  (31), the setter's result used (22), a store setter given a value (15), a store over a shared
  object (3), other (2).

## Cost (before the narrowing)

Measured over 6,607 files (the corpus and codeimage), one analysis per file, median of 11
rounds. The other five rules took 23.7 ms and all six took 25.3 ms: about 1.6 ms, or 0.24 µs per
file (the analysis itself is 65 ms). The rule adds one walk per module that imports a
primitive. The narrowing adds no walk: it pushes a frame per JSX container and class field.
Compiled output is unchanged (`solid-diff`: 0 moved).
