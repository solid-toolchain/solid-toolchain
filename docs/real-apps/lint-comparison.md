# Real apps: `solid-check` against eslint-plugin-solid on oxlint and ESLint

`solid-check` (`crates/solid_check_cli`, ARCHITECTURE.md D10) compared on [codeimage](codeimage.md)
and [smail](smail.md) with eslint-plugin-solid run two ways: on oxlint, through its
ESLint-compatible JS plugins (`jsPlugins`), and on ESLint. oxlint's native rules, with no JS
plugin, are included as a baseline. Tested 2026-12-01 at toolchain `c12a184`.

**Result.** On codeimage, `solid-check` takes 0.41 s of CPU, oxlint with the plugin's same-named
rules 0.74 s (1.8×), and ESLint 4.4 s (11×). In wall time the gap is wider, because oxlint's JS
side barely runs in parallel: 0.06 s, 0.35 s (6×) and 2.1 s (35×). Peak memory is 35 MB, 174 MB
and 524 MB. oxlint with the plugin costs about 2.6× the CPU of oxlint's own native rules (0.28 s).
Per edit, `solid-check --watch` takes 0.4 ms. Re-running oxlint on the one changed file takes
90 ms, and ESLint's `--cache` re-run of the project takes 260 ms. On both hosts the plugin reports
exactly the same findings, so oxlint's JS plugin support is faithful for this plugin. The two rule
sets do differ, and by design: the plugin's `reactivity` reports 54 findings on codeimage against
`solid-check`'s 7. Most of the extra reports are analysis-limit notices or reads that are harmless
in this code (samples below).

**After** (the section of that name below): a check-only analysis and a walk that reads on four
threads bring `solid-check` on codeimage to 0.12 s of CPU, 0.03 s wall and 29 MB, under
oxlint's native pass (0.28 s), with the same output byte for byte.

## Setup

- **Apps** (the checkouts from their pages): codeimage `bba0b86` (the whole monorepo) and smail
  `bcd543d`, cloned fresh. No dependencies were installed in either app.
- **Files**: the same list for every tool. That is `rg --files -g '*.{js,jsx,ts,tsx}' -g
  '!*.d.ts'`, which respects `.gitignore` and hidden files the way `solid-check`'s walk does:
  1,222 files in codeimage and 92 in smail. The list was passed explicitly to oxlint and
  ESLint, and `solid-check` walked the directory itself. Each tool reported exactly these
  counts (`checked`, oxlint's `number_of_files`, and ESLint's result count).
- **`solid-check`**: release build of `origin/main` (`c12a184`) with every rule on as a warning.
  It has six rules: `components-return-once`, `no-destructure`, `no-react-specific-props`,
  `prefer-for`, `reactivity` and `no-accessor-as-prop`.
- **eslint-plugin-solid** 0.20.1, in two rule sets:
  - *six*: the six same-named rules. The plugin's `no-accessor-as-prop` is broader than
    solid-check's: any uncalled accessor or function as a value-typed DOM attribute, not only
    a signal.
  - *recommended*: the plugin's `recommended` config, which has 18 `solid/` rules on. Every rule
    is set to `warn`.
- **oxlint** 1.96.0 (the latest stable release), with `--disable-nested-config`. Both apps ship
  their own `.oxlintrc.json` files, and this flag keeps them out of the runs. The plugin runs
  used this config:

  ```json
  {
    "plugins": [],
    "categories": { "correctness": "off", "suspicious": "off", "pedantic": "off", "perf": "off",
                    "style": "off", "restriction": "off", "nursery": "off" },
    "jsPlugins": ["eslint-plugin-solid"],
    "rules": { "solid/reactivity": "warn", "solid/components-return-once": "warn", "...": "warn" }
  }
  ```

  The native baseline used `{}`, which means oxlint's default plugins and the `correctness`
  category: 96 rules, no JS.
- **ESLint** 10.16.0 with a flat config: `@typescript-eslint/parser` 8.74.0 with
  `ecmaFeatures.jsx`, no type information, and the same rule objects. It ran in two modes: the
  default (one thread), and `--concurrency=auto`, which gives 7 workers on codeimage and 2 on
  smail. ESLint caps the worker count at half the cores, with one worker per 50 files.
- **Machine**: Apple silicon with 14 cores, Node 26.13.0. Other agents were compiling at the same
  time, and the 1-minute load average was **12.9–23.2** during the runs. CPU time (user + sys)
  is therefore the fairer comparison. Wall time is shown as well.
- **Method**: 7 rounds. In each round, every tool ran once on each app, and the starting tool
  rotated between rounds. Each run was a fresh process under `/usr/bin/time -l`, so the times
  include start-up, but the OS file cache was warm. Output was JSON written to `/dev/null`.

## Whole-project run

Medians of 7 runs (best in parentheses). The *par.* column is CPU divided by wall time, the
number of cores the run effectively used.

**codeimage** (1,222 files):

| Tool | Rules | Threads | Wall | CPU (user+sys) | Peak RSS | Par. |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| `solid-check` | 6 | 14 | **0.06 s** (0.06) | 0.41 s (0.39) | **35 MB** | 6.8 |
| `solid-check`, `SOLID_PROJECT_THREADS=1` | 6 | 1 for loading (the walk stays parallel) | 0.11 s (0.11) | **0.37 s** (0.35) | 31 MB | 3.4 |
| `solid-check` **after** (`light-check`, see below) | 6 | 14 (the walk 4) | **0.03 s** (0.03) | **0.12 s** (0.11) | **29 MB** | 4.0 |
| `solid-check` **after**, `SOLID_PROJECT_THREADS=1` | 6 | 1 for loading (the walk 4) | 0.07 s (0.06) | **0.08 s** (0.08) | 24 MB | 1.1 |
| oxlint, native rules only | 96 | 14 | 0.07 s (0.07) | 0.28 s (0.24) | 101 MB | 4.0 |
| oxlint + plugin, six | 6 | 14 (reported) | 0.35 s (0.34) | 0.74 s (0.72) | 174 MB | 2.1 |
| oxlint + plugin, six, `--threads=1` | 6 | 1 | 0.40 s (0.38) | 0.66 s (0.64) | 136 MB | 1.6 |
| oxlint + plugin, recommended | 18 | 14 (reported) | 0.41 s (0.40) | 0.86 s (0.81) | 173 MB | 2.1 |
| ESLint + plugin, six | 6 | 1 | 2.08 s (2.02) | 4.40 s (4.27) | 524 MB | 2.1 |
| ESLint + plugin, six, `--concurrency=auto` | 6 | 7 workers | 1.21 s (1.14) | 9.85 s (9.37) | 2,158 MB | 8.1 |
| ESLint + plugin, recommended | 18 | 1 | 2.16 s (2.12) | 4.50 s (4.44) | 517 MB | 2.1 |
| ESLint + plugin, recommended, `--concurrency=auto` | 18 | 7 workers | 1.25 s (1.22) | 10.26 s (10.06) | 2,232 MB | 8.2 |

**smail** (92 files):

| Tool | Rules | Wall | CPU | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| `solid-check` | 6 | **0.01 s** | **0.02 s** | **15 MB** |
| oxlint, native rules only | 96 | 0.03 s | 0.05 s | 78 MB |
| oxlint + plugin, six | 6 | 0.15 s | 0.26 s | 112 MB |
| oxlint + plugin, recommended | 18 | 0.15 s | 0.27 s | 113 MB |
| ESLint + plugin, six | 6 | 0.36 s | 0.72 s | 255 MB |
| ESLint + plugin, six, `--concurrency=auto` (2 workers) | 6 | 0.44 s | 1.27 s | 470 MB |
| ESLint + plugin, recommended | 18 | 0.36 s | 0.72 s | 253 MB |

What the numbers show:

- **oxlint with the plugin is mostly JS time.** Its native pass over codeimage costs 0.28 s of CPU
  for 96 rules. Adding six JS rules raises that to 0.74 s, and the run uses only about 2 cores
  although oxlint reports 14 threads. With `--threads=1` the wall time barely moves (0.35 → 0.40 s).
  So the plugin's rules appear to run on a single JS thread while the Rust side parses in
  parallel. The docs do not say how JS plugins are threaded, so this is inferred from the
  measurements. The rest of the cost is the Node start-up, loading the plugin and transferring
  the AST to JS. These fixed costs dominate on smail, where 0.15 s of wall time is spent on 92
  files.
- **ESLint is about 6× oxlint+plugin in CPU and 3× in memory.** `--concurrency=auto` cuts the wall
  time by 42% but more than doubles the CPU, and memory grows to 2.2 GB because every worker
  loads its own parser and plugin. On a small project like smail, the workers make it slower.
- **`solid-check` is the cheapest in every column except one.** oxlint's native pass uses 0.28 s of
  CPU against `solid-check`'s 0.41, so it does more rules per CPU-second. The comparison is not
  like for like, though: `solid-check` runs the compiler's analysis (D4) on every module and
  builds the cross-module graph, while oxlint's native rules are per-file syntactic checks.
  Under this load, `solid-check`'s parallel loading costs more CPU than one thread does (0.41 s
  against 0.37 s). D10 measured 21 ms to load on all cores and 81 ms on one, with a quieter
  machine. The cause turned out to be the walk's parallel file reads, not the loading (see *After*).

## After: a check-only analysis and a walk on four threads

The rows marked *after* are `solid-check` once its cold CPU was taken apart (ARCHITECTURE.md
D10, "Only what a consumer reads"). Measured 2026-12-01 against the release build above (`f05a3b6`),
7 interleaved rounds of both builds, load average 10.8–11.6; medians (best).

Where the 0.37 s went, codeimage, *before*:

- **Walk and read: 0.27 s of the CPU, nearly all of it system time.** Walking and reading the
  1,222 files on 14 threads took 28 ms of wall time and 0.25–0.27 s of system time; on 4 threads
  it takes 12–14 ms and 0.03 s. The traversal alone is cheap (9 ms, 0.05 s on 14 threads): the
  contention is reading many small files from many threads at once, in the kernel. This, not the
  analysis, was why the parallel load "cost more than one thread" above: `SOLID_PROJECT_THREADS`
  limits the load and never the walk.
- **The analysis: about 0.07 s of user time**, one thread, per pass: parse 11.5 ms, import scan
  1.9, scoping 7.8, the facts the rules and the summary read 9.5, the transform's other facts,
  the precheck and the render plans 11.4, D4's tables 8.6, summary 2.4, rules 3.0, cross-module
  uses 2.3. No consumer of the store reads the plans or the tables (about a third).

What changed, with diagnostics, suggestions and summaries byte-identical (every repository and
corpus input, and `solid-check`'s own output on codeimage, the corpus, the repository and
`conformance/`, JSON and human, default and non-default configuration):

- the store runs `analyze_for_checks`: no render plans unless a rule declares them, no D4
  tables; D4's analysis is computed for a file only when asked (`Project::analysis`, the LSP's
  hover);
- the walk reads on at most 4 threads;
- the texts move into the store instead of being copied (`update_many_owned`);
- printing indexes the lines of a file only when it has a diagnostic, into a buffered stdout.

| Input | Build | Wall | CPU (user + sys) | Walk and read | Load and check | Peak RSS |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| codeimage (1,222 files) | before | 0.05 s (0.04) | 0.37 s (0.24): 0.10 + 0.27 | 28.5 ms | 15.4 ms | 35 MB |
| | after | **0.03 s** (0.03) | **0.12 s** (0.11): 0.08 + 0.04 | 14.0 ms | 13.3 ms | **29 MB** |
| | before, 1 load thread | 0.10 s | 0.35 s | 29.5 ms | 67.7 ms | 31 MB |
| | after, 1 load thread | 0.07 s | 0.08 s | 13.2 ms | 53.0 ms | 24 MB |
| the corpus (5,384 files) | before | 0.18 s (0.18) | 1.65 s (1.61): 0.40 + 1.25 | 118.5 ms | 51.1 ms | 97 MB |
| | after | **0.10 s** (0.10) | **0.45 s** (0.45): 0.27 + 0.18 | 55.2 ms | 41.6 ms | **66 MB** |
| | before, 1 load thread | 0.38 s | 1.54 s | 119.6 ms | 243.4 ms | 90 MB |
| | after, 1 load thread | 0.25 s | 0.39 s | 54.5 ms | 180.5 ms | 58 MB |

On codeimage `solid-check` now uses 0.12 s of CPU against oxlint's 0.28 s for its 96 native
rules (and 0.74 s with the plugin): about 2.3× less than oxlint's own pass, 6× less than oxlint
with the plugin. Its parallel load still costs a little more CPU than one thread (0.12 s
against 0.08 s, thread start-up and the shared memory allocator), for less than half the wall
time. Per edit, `--watch` on the same `ControlRow.tsx` comment edit (10 edits, 3 runs, load
average about 20): store `update` 0.70 → **0.40 ms** median, total 0.86 → **0.55 ms**.

## Edit loop

The edit loop was measured on codeimage. Each of 10 edits was a comment change in
`apps/codeimage/src/pages/UnifiedEditor/controls/ControlRow.tsx`, which is a component with
diagnostics. The load average was 9–11. Medians are shown.

| Tool | What reruns | Time per edit | CPU | RSS |
| --- | --- | ---: | ---: | ---: |
| `solid-check --watch` | the edit's dirty set (2 files) in the loaded store | **0.38 ms** total (store `update` 0.29 ms) | – | 35 MB (resident) |
| oxlint + plugin, six | that one file, as a new process | 90 ms | 0.09 s | 92 MB |
| ESLint + plugin, six | that one file, as a new process | 190 ms | 0.27 s | 169 MB |
| ESLint + plugin, six, `--cache` | the whole project, with every other file a cache hit | 260 ms | 0.39 s | 205 MB |
| oxlint + plugin, six | the whole project (there is no cache) | 350 ms (the cold run above) | 0.74 s | 174 MB |

oxlint 1.96 has no `--cache` and no `--watch`. Its only persistent mode is `--lsp`, an editor
server that keeps state per open file and was not measured here. Re-linting just the changed file
is enough for eslint-plugin-solid, because all of its rules work within one file. A cross-module
rule such as `no-accessor-as-prop`, which reads an import's summary, would also need the changed
file's importers rechecked. `solid-check` gets those from the dirty set, and none of the other
tools has an equivalent. ESLint's `--cache` is keyed per file too, so it would miss the same
invalidations.

## Findings

Counts by rule. "Plugin" means eslint-plugin-solid, and the plugin's numbers are identical on
both hosts (see below).

| Rule | codeimage: `solid-check` | codeimage: plugin (oxlint / ESLint) | smail: `solid-check` | smail: plugin |
| --- | ---: | ---: | ---: | ---: |
| `components-return-once` | 8 | 8 / 8 | 0 | 0 |
| `reactivity` | 7 | 51 / 54 | 0 | 3 |
| `prefer-for` | 0 | 0 | 1 | 1 |
| `no-destructure`, `no-react-specific-props` | 0 | 0 | 0 | 0 |
| `no-accessor-as-prop` | 0 | 0 | 0 | 0 |
| *recommended only:* `style-prop` | – | 5 / 5 | – | 0 |
| *recommended only:* `no-innerhtml` | – | 0 / 1 | – | 2 / 2 |
| Parse failures | 0 | 0 / 0 | 0 | 0 |

**oxlint and ESLint agree exactly.** Their positions are identical, and their messages too. The
only differences are 4 reports that ESLint makes and oxlint does not: 3 `reactivity` and 1
`no-innerhtml`. Each of the 4 lines carries an `// oxlint-disable-next-line solid/...` comment.
codeimage already runs eslint-plugin-solid's recommended set through oxlint in its own
`.oxlintrc.json`, and ESLint does not honor oxlint's directives. Once those comments are
discounted, the plugin's results do not depend on the host.

**`components-return-once`**: the same 8 reports at the same positions. **`prefer-for`**: the same
single report in smail.

**`reactivity`**: no report lands on the same position. `solid-check`'s 7 reports are one bug
that the plugin reports once, at another line (#1 below). Apart from that, the plugin's 54 + 3
reports are its own. Twelve samples follow:

| # | Where | Reported by | What it is | Verdict |
| ---: | --- | --- | --- | --- |
| 1 | codeimage `controls/ControlRow.tsx:59` against `:83`–`:150` | both | `const control = props.control`, then `control.*` read in JSX. The plugin reports the capture once, at 59, and `solid-check` reports each of the 7 JSX reads that will not update. | Both are right about the same snapshot. The code comment says it is intended ("the kind of a control never changes"). The 7 against 1 explains most of the 7 `solid-check`-only count. |
| 2 | codeimage `controls/PickerContent.tsx:43` | plugin | `createListedModel(props.model)` called once in the body | Technically a read outside a tracked scope, but the model is created once for the component's lifetime. A false positive in practice. |
| 3 | codeimage `controls/PickerContent.tsx:49` | plugin | `onEsc: props.close`, a callback prop passed on by value | Harmless unless the parent swaps the callback. A false positive in practice. |
| 4 | codeimage `shell/sections.tsx:480` (6 sites) | plugin | "For proper analysis, a variable should be used to capture the result of this function call", on `createMemo(() => [...])` written inline in an object | This is an analysis-limit notice, not a bug. A false positive. |
| 5 | codeimage `packages/ui/.../Box.tsx:51` (8 sites in `ui`) | plugin | The same notice, on `omit(props, ...)` spread into JSX | A false positive. |
| 6 | codeimage `state/editor/createEditorSync.ts:208`–`211` | plugin | `current`, a plain function that calls `persist`, passed to `onPersistedChange` subscriptions | These are subscription callbacks and nothing reactive is lost. A false positive. |
| 7 | codeimage `agent-tools/ToolActivity.tsx:192` | plugin | `nudgeClearance(shown)`: an accessor passed **uncalled** to a helper | Passing the accessor keeps it reactive. A false positive. |
| 8 | codeimage `agent-tools/AgentTools.tsx:13` | plugin | `props.tools` read once to register tools, in a component that renders nothing | A true read-once: it would not follow a new `tools` array, but it is evidently intended. A true positive, low value. |
| 9 | codeimage `components/Frame/PreviewFrame.test.ts:54` (and 5 others in tests) | plugin | `vi.mock` components `(props) => props.children` | Test mocks of pass-through components. A false positive. |
| 10 | smail `app/ui/Button.tsx:107` | plugin | `props.size` read in `shape(props)`, a lowercase helper the component calls from JSX | The read happens inside the caller's tracked expression. A false positive. |
| 11 | smail `app/components/mailbox.tsx:268` | plugin | `const { inbox, address, ... } = props.inbox`, destructuring an object of accessors once | This is right in principle: a new `inbox` object would be missed. The parent passes one object for its lifetime. A plugin true positive that `solid-check` misses: its `no-destructure` covers `props` itself, not a prop's members. |
| 12 | codeimage `ProjectItem.tsx:103` | plugin | `openDialog(RenameContentDialog, () => ({ ...props.item.name }))`: a function that reads props, passed to an untracked call | The getter is passed so that the dialog can read it later. Whether that read is tracked depends on `openDialog`, which no per-file rule can see. Most likely a false positive. |

Summary: of the plugin's 54 `reactivity` reports on codeimage, 21 are "for proper analysis …"
notices, 9 are in test files, and most of the rest are reads that are deliberate or harmless. In
the 12 samples there is one true positive that `solid-check` misses (#11; reported since, see
*Rules improved*) and one low-value true positive (#8). `solid-check`'s 7 reports are the same snapshot as the plugin's
report at `ControlRow.tsx:59`, only finer-grained. This is the trade D6 chose: `solid-check`'s
`reactivity` is narrow (a prop or signal read once in the body and shown in JSX) and aims for no
false positives, so it misses some read-once patterns that the plugin catches noisily.

## Rules improved

The six rules were improved without adding one (2026-12-01, against `6195877`): fewer misses,
more fixes, the same zero-false-positive bar. Every number above stays as measured; this section
gives the new counts beside the old ones.

**What changed, per rule** (details in each rule's module documentation and in
ARCHITECTURE.md D6):

- **`no-destructure`** now owns destructuring props wherever it happens. Besides the parameter
  and `const { a } = props`, it reports a prop's value destructured in the body
  (`const { inbox, address } = props.inbox`, `const [first] = props.items`) when one of its
  locals is read in a JSX position the compiler tracks, a read through it included
  (`address()`). Handler-only, effect-only and setup-only uses are not reported. The fix reads
  each member at its uses (`props.inbox.address()`) and removes the declaration. "Props" now
  also covers Solid's `merge`/`mergeProps`/`omit`/`splitProps` of them. The parameter fix
  covers a local named `props` (`({ props })` becomes `(props)` and `props.props`), `({})` and
  `['a']` keys. This is sample #11 above (smail `mailbox.tsx:268`), now reported with a fix.
  Why this rule and not `reactivity`: destructuring is what loses the reads (each member is
  read once, even of a store), and props are this rule's subject; `reactivity` keeps the
  reads bound whole, where a read through the value (`node.kind`) may still be reactive.
- **`reactivity`** tracks more sources of a read made once: stores (`state.user.name`,
  `const { count } = state`), members of signal and memo results (`user().name`), destructured
  signal values (`const { name } = user()`, `const [a, b] = pair()`), Solid 2's
  `createOptimistic`, `createDeferred` and `createResource`, and values computed from reads
  with operators only (`const size = props.size ?? "md"`, `const doubled = count() * 2`). The
  fix inlines the read, in parentheses when it is computed. A computation with a call, an
  object, an array or a function is left alone, because inlining it would not give the same
  value.
- **`components-return-once`**: a guard (`if (c) return a;` directly before the final
  `return b;`, the only early return) is fixed to `<Show when={c} fallback={b}>a</Show>` or
  `<>{c ? a : b}</>`.
- **`prefer-for`**: fixed for a callback with no parameter, and for one with an index
  (`(item, i)`: each read of `i` becomes `i()`, `<For>`'s accessor).
- **`no-accessor-as-prop`**: also a signal the file declares itself (`const [count] =
  createSignal(0); <div title={count} />`), decided from the file alone and fixed to
  `count()`.
- **`no-react-specific-props`**: unchanged. eslint-plugin-solid's suite showed nothing to add.

**Counts** (codeimage `bba0b86`, smail `bcd543d`, the repository's inputs and the corpus,
release builds of `6195877` and of this change):

| Rule | codeimage | smail | in-repo inputs | corpus |
| --- | ---: | ---: | ---: | ---: |
| `components-return-once` | 8 → 8 (fixes 0 → 2) | 0 → 0 | 35 → 35 | 73 → 73 |
| `no-destructure` | 0 → 0 | **0 → 1** | | 171 → 173 |
| `no-react-specific-props` | 0 → 0 | 0 → 0 | | |
| `prefer-for` | 0 → 0 | 1 → 1 | | 148 → 148 |
| `reactivity` | 7 → 7 | 0 → 0 | | 52 → 59 |
| `no-accessor-as-prop` | 0 → 0 | 0 → 0 | (not run there) | (not run there) |
| all, in-repo and corpus | | | 97 → **101** | 444 → **453** |
| fixes offered (each compiles and removes its diagnostic) | 7 → 11 | 1 → 2 | 386 → **462** (both, together) | |

Every new diagnostic was reviewed by hand, and all are genuine by the rules' definitions:

- smail `mailbox.tsx:268`: sample #11, `const { inbox, address, live, refreshing, pending,
  failed } = props.inbox`, read in `<Show when={address()}>` and 15 other JSX positions. Its
  fix (20 edits) was applied to a copy of the app: the file checks clean and nothing else moved.
- The repository: `projection-body-read.spec.tsx:66, 90, 110` (a store's `state.label` and
  `state.n * 2` read in the body and shown, on purpose: these tests check exactly that), and
  `search-results.bench.tsx:41` (`const { id, title, image, price } = props.item`).
- The corpus: solid-devtools `dgraph.tsx:142` and `structure.tsx:926` (`const { name, type } =
  props.node` shown in JSX); kobalte `steps.test.tsx:21, 31, 42` (`const count = props.count ??
  3`); solid-start `NoteEditor.tsx:72` (`const isDraft = props.noteId == null`); tanstack
  `primitives/index.tsx:71, 76` (`` `${props.method}-${props.data.type}` ``) and
  `GenericHydrate.tsx:360` (an id computed from `props.h` once, probably intended, like #1).

codeimage gains no diagnostic. Its two new fixes are guards: `UmamiScript.tsx:7`
(`if (!websiteId || !scriptSrc) return null;`) and a render function in `sections.tsx:928`.
Destructuring and computed reads do occur in codeimage, but outside tracked JSX: in handlers,
in effects, or read through a store.

**eslint-plugin-solid's own tests** (0.20.1, `d3e946c`, MIT) are ported to
`crates/solid_check/tests/eslint_plugin_solid.rs` and `crates/solid_project/tests/checks.rs`.
That is 184 valid and 141 invalid cases for the five shared rules, plus `no-accessor-as-prop`'s
7 and 4.

- **Valid**: none is reported by the same-named rule, with one exception: `let { a } = props`
  in a body, which the plugin's own comment leaves to its `reactivity`, where it is invalid.
  Here it is `no-destructure`'s.
- **Invalid, reported**: `no-destructure` 41 of 42, all of `components-return-once` (10)
  and `prefer-for` (8); `no-react-specific-props` 8 of 10; `no-accessor-as-prop` 2 of 4 (as
  `no-accessor-as-prop`); `reactivity` 3 of 71, two of them through `no-destructure`. A third
  becomes reported once its `createSignal` comes from Solid rather than "my-solid-renderer"
  and its setter is destructured (as written it has none: nothing can write the signal).
- **Invalid, not reported on purpose** (each listed in the test with its reason):
  - `no-react-specific-props` on a component (2): its props are its own.
  - `no-destructure`'s `({})` (1): it binds nothing, so nothing is read once (since a runtime
    oracle's hunt; a pattern whose locals are read only where Solid binds a value once, a
    native element's handler or `ref`, is not reported either).
  - `no-accessor-as-prop` on a plain function or an inline arrow (2): not a signal.
  - `reactivity`'s other 68:
    - untracked reads outside JSX (`console.log(signal())`, `createSignal(props.value)`, a
      custom hook's argument);
    - a capture read through (`value()`) or used in a memo;
    - derived functions (`derived()`);
    - uncalled signals as a JSX child (the compiler calls a function child), in arithmetic
      or in template literals;
    - a native element's handler passed as is (bound once by design);
    - provider values, `runWithOwner`, async tracked scopes, reads after `await`,
      `mapArray`/`indexArray`, unused primitives;
    - stale captures in returned functions and handlers.

    These are Solid's runtime semantics or reads outside the compiler's tracked positions, and
    handlers are left alone on purpose. eslint-plugin-solid reports them from its own model,
    which is where its false positives come from (samples 2–10 above).
- **Fixes the plugin offers and the rules here do not**:
  - defaults (`({ a = 5 })` to `mergeProps({ a: 5 }, props)`): Solid's `merge` takes an
    explicit `a={undefined}`, a default does not;
  - rests (`splitProps`/`omit`, and their import, depend on the Solid version);
  - computed keys that are not string literals (the key would be evaluated at every read).

**Cost.** None of the rules declares `Needs::PLANS`: the check-only store still builds no render
plans. Measured on the same machine (load average 9–18), interleaved runs of both builds:

- codeimage: CPU median 138.1 ms before, 136.5 ms after (31 runs each; user 84.8 and 87.0 ms).
- The corpus, one load thread: load and check 184.5 ms before, 185.7 ms after (25 pairs,
  paired median +0.7 ms, best runs 180.2 and 179.9 ms).

A first version cost +4.8 ms there (+2.7%). Two changes recovered it:

- primitives are looked up only for `const` bindings;
- `no-destructure` skips a component whose body destructures nothing.

The same-file signals of `no-accessor-as-prop` are found in the walk it already makes, not in a
second one.

Rebased onto `ba209e1`, where `solid-check` resolves modules and loads packages, and measured
again against that build:

- codeimage: CPU median 196.8 ms before, 196.6 ms after (31 runs each);
- the corpus, one load thread: paired median difference 0.0 ms (21 pairs; best runs 278.2 and
  280.0 ms).

The findings are the same as on `6195877`.

## The type layer

Since ARCHITECTURE.md D12 (2026-12-01) `solid-check` and `solid-lsp` ask tsrs's API, in process,
what the compiler's facts cannot decide: `no-accessor-as-prop` (is this binding one of Solid's
accessors), `prefer-for` (is this `.map` an array's), `reactivity` (is this callee an
accessor). On by default; `--no-types` gives the facts alone. Counts with and without it
(codeimage `bba0b86`, smail `bcd543d`, the corpus with no packages installed; JSON output
compared rule by rule, diagnostics and fixes):

| Rule | codeimage | smail | corpus |
| --- | ---: | ---: | ---: |
| `components-return-once` | 8 → 8 (fixes 2 → 2) | 0 → 0 | 73 → 73 |
| `no-destructure` | 0 → 0 | 1 → 1 | 173 → 173 |
| `no-react-specific-props` | 0 → 0 | 0 → 0 | 0 → 0 |
| `prefer-for` | 0 → 0 | 1 → 1 | 148 → 148 |
| `reactivity` | 7 → 7 | 0 → 0 | 59 → 59 |
| `no-accessor-as-prop` | 0 → 0 | 0 → 0 | 0 → 0 |
| all (fixes) | 15 (9) → 15 (9) | 2 (2) → 2 (2) | 453 (389) → 453 (389) |
| questions asked (files) | 745 (137) | 17 (6) | 320 (196) |
| answers: yes / no / unknown | 0 / 742 / 3 | 1 / 16 / 0 | 112 / 137 / 71 |

No new diagnostic, so none to review, and none lost. Why nothing moves on these apps: they
are typed TypeScript, where an accessor in a `string` attribute does not compile (the 745
codeimage questions are class names, ids, hooks shown whole: all no); their `.map`s in JSX
are arrays' (smail's `GHOST_ROWS`, the corpus's 112 yes); and their reads made once are of
Solid's own primitives, which the facts already see. The corpus's 71 unknown are values its
uninstalled packages type `any`: their cases keep the fast-facts result (a `.map` over one
stays reported), as the zero-false-positive bar requires of an unproven case. A first version
answered no for `any` and dropped 37 `prefer-for` reports on such receivers; untyped is now
unknown, not disproven. The rules' new reach shows where the facts stop: a custom primitive's
or a library's accessor (`const count = useCounter(); <div data-title={count} />`, reported
with the `count()` fix; read once into a `const` and shown, reported by `reactivity`), a memo passed
as a prop (`const n = props.count()`), a `.map` of a custom collection (no longer reported),
in the editor as the code is written and in untyped attributes (`attr:`, `data-*`). The tests
(`crates/solid_check/tests/types.rs`, `crates/solid_project/tests/types.rs`,
`tools/types/solid_types_tsrs/tests/tsrs.rs`) hold each case.

Cost: codeimage cold 217–250 ms and 244 MB against 37–40 ms and 42 MB (tsrs builds the
project's programs), warm 22.7 ms against 18.3 ms (answers from the cache, no file read, the session never
started); smail 31 ms against 6 ms cold. Details in ARCHITECTURE.md D12.

## Facts first: fewer type questions

The rules now decide from compiler facts before they ask the type layer (ARCHITECTURE.md D12,
*Facts first*; the audit in `crates/solid_check/README.md`). `prefer-for` reports a `.map`
whose receiver the value origins prove an array (a literal, `Array.from`, `Object.entries`,
array methods of an array, a `const` holding one, `as const`) without asking. `reactivity`
asks nothing about a callee that is imported from Solid (`createUniqueId()`,
`const [host] = createSignal()`), or that is a local function or value of its own type. For an
imported callee it asks only when the callee's summary is not `plain` (D8 1.1: a function or
literal of its own type). `no-accessor-as-prop` does the same for local bindings and imports.
Before (`a10ff23d`) against after, codeimage `bba0b86` and smail `bcd543d` with their
dependencies installed, the corpus without. JSON output compared, diagnostics and fixes,
with types and with `--no-types`:

| | codeimage | smail | corpus |
| --- | ---: | ---: | ---: |
| diagnostics (fixes), types and `--no-types` | identical | identical | identical |
| questions asked (files), cold | 24 (21) → 3 (2) | 6 (5) → 0 | 209 (157) → 55 (42) |
| of them `accessor` / `array-map` | 24/0 → 3/0 | 5/1 → 0/0 | 61/148 → 11/44 |
| answers: yes / no / unknown | 0/22/2 → 0/2/1 | 1/5/0 → – | 112/55/42 → 8/5/42 |
| tsrs session, cold | started → started | started → **not started** | started → started |
| questions asked, warm | 0 → 0 | 0 → 0 | 13 → **0** (session no longer starts) |

No diagnostic moved, so none to review. Every question that is gone was settled by a fact
with the answer the type layer had given, or where its answer reported the same: the corpus's
104 `.map`s it had proven arrays (smail's `GHOST_ROWS` too) are proven by their origins, and
the accessor questions dropped (corpus 50, codeimage 21, smail 5) had all been answered no,
but codeimage's `useI18n` (unknown, which reports what no does here): Solid's own
`createUniqueId`/`createSignal`, the apps' hooks declared as functions (`useModality`,
`createId`, `useInbox`, ark's `useDialog`, ...), local arrows. The questions left
cannot be settled from the facts: a `<For>` callback's parameter set as `data-*` (codeimage's
`editorId`), `import.meta.env` (typed `any`), props, a loader's data, a call's result. So
codeimage's cold run still starts tsrs, for 3 questions.

`solid-check` time (release, 7 interleaved rounds, best / median wall time, median peak RSS;
the machine shared, load average 16–25):

| | cold before | cold after | warm before | warm after |
| --- | ---: | ---: | ---: | ---: |
| smail | 39 / 43 ms, 89 MB | 13 / 15 ms, 17 MB | 10 / 13 ms, 12 MB | 10 / 13 ms, 12 MB |
| codeimage | 161 / 170 ms, 227 MB | 157 / 177 ms, 224 MB | 26 / 29 ms, 24 MB | 27 / 31 ms, 25 MB |
| corpus | 550 / 598 ms, 314 MB | 342 / 389 ms, 232 MB | 189 / 211 ms, 139 MB | 113 / 128 ms, 66 MB |

The facts cost nothing measurable. With `--no-types`, CPU time on one load thread over 21
interleaved pairs: codeimage 104.5 → 106.2 ms median (paired median +0.9 ms, inside the
noise), the corpus 440.5 → 427.4 ms (−3.0 ms).

## Per rule

Each rule's own results (the plugin against `solid-check` on the real apps and the corpus,
fuzzing, cost, or why it is not shipped) are its page in [`docs/rules/`](../rules/README.md):

<!-- One line per rule, sorted by id. -->
- [`no-accessor-as-prop`](../rules/no-accessor-as-prop.md): the rename and the TypeScript scope
- [`no-invalid-server-capture`](../rules/no-invalid-server-capture.md): agreement with the server-function pass
- [`no-unknown-namespaces`](../rules/no-unknown-namespaces.md): not shipped
- [`prefer-onSettled-for-side-effects`](../rules/prefer-onSettled-for-side-effects.md): not shipped
- [`self-closing-comp`](../rules/self-closing-comp.md)

## `no-unassigned-vars`

<!-- no-unassigned-vars:begin -->

Added 2026-12-02 (`crates/solid_check/src/rules/no_unassigned_vars.rs`). A `let`/`var` read but
never assigned is always `undefined`. As in the plugin, `ref={el}` counts as an assignment. Here
it counts only where the compiler writes the element: `solid_plan::assigned_ref`, the plans' own
rule, checked against the DOM and universal output. On an element that means through `!`/`as`; on
a component, `satisfies` too. A read whose value only becomes a ref (`ref={c ? el : f}`,
`ref={[el]}`, `ref={el ?? f}`) does not count: `undefined` is no ref there, or the fallback.

Since review round 5, solid-check reports only where TypeScript checks nothing: under
`// @ts-nocheck`, and in JavaScript with no `// @ts-check` (checked only under `checkJs`, which a
single-file rule does not see; there it still leaves what `checkJs` would report: a JSDoc
`@type`, an exported `let`/`var`, a script global read in a function). In a file TypeScript
checks, its control-flow typing reports a never-assigned variable wherever a read can go wrong:
TS2454 (a type that excludes `undefined`), TS2722 (a call), TS18048 (a member read), TS7005 and
TS7034 (no type: exported, or a script global). Each earlier round chased one more of these
overlaps in checked files; the rule is now silent there instead. The cost is a documented false
negative: a variable TypeScript accepts (`let x; console.log(x);`, a `T | undefined` read as
such, `let x!: T`) is not reported in a `.ts`/`.tsx`/`.tsrx` file or under `// @ts-check`.

| Input | eslint-plugin-solid | solid-check |
| --- | ---: | ---: |
| codeimage `bba0b86` | 0 | 0 |
| smail `bcd543d` | 0 | 0 |
| corpus (5,384 files) | 1 | 0 |

The plugin's one report was solid-check's too before round 5. `solid-router/src/routing.ts:141`,
`let TempRoute: RouteContext | undefined;`, is assigned nowhere in the package, so `useRoute()`'s
`TempRoute ||` never takes it: a leftover. It is in a `.ts` file whose type admits `undefined`,
which TypeScript accepts: since round 5, one of the documented false negatives (derived, not
re-run: the rule returns before any work in a TypeScript file). Injected: the 1,066 files of the three inputs that
declare a `let`/`var`, types stripped to `.jsx` (each `ref!: HTMLDivElement` becomes `let ref;`,
371 `ref={…}` attributes), report nothing more. With every single-line `let x = …;`
initializer then dropped (2,032), both tools report the same 193. The plugin's one more is in a
function only `"use server"` code calls, where no solid-check rule reports.

A local fuzzer (3,780 cases: `let`/`var` × 9 annotations × 23 ways of writing it or not (plain,
compound and destructuring writes, `for`-`of`, `??=`, a setter called later, `eval`, a
redeclaration, refs on elements, custom elements and components through `!`/`as`/`satisfies`,
arrays, conditionals, callbacks, spreads, `<For>`) × 5 reads × component or module scope). A is
the declaration as written; R initializes it to a sentinel. Both are rendered with this compiler
and Solid 2.0.4 in jsdom (DOM development and production, SSR → hydration; after mount and three
updates; two worlds). It gave:

| Kind | | TP | FP | FN | TN |
| --- | --- | ---: | ---: | ---: | ---: |
| `.jsx` (`checkJs` off, on, `// @ts-check`: each) | solid-check | 84 | **0** | 103 | 178 |
| `.tsx` (before round 5) | solid-check | 450 | **0** | 1,277 | 2,053 |
| `.tsx` (round 5: TypeScript's) | solid-check | 0 | **0** | 1,727 | 2,053 |
| `.tsx` + `// @ts-nocheck` | solid-check | 850 | **0** | 877 | 2,053 |
| `.jsx` | eslint-plugin-solid | 91 | 21 | 96 | 157 |
| `.tsx` | eslint-plugin-solid | 1,023 | 439 | 704 | 1,614 |

`tsc` reports TS2454 (or TS7034/TS7005) at no reported variable. The first round found 82: `let x:
string | void` is reported by TypeScript, so `void` no longer counts as admitting `undefined`.
The review rounds found two more shapes, both now left to TypeScript: a JSDoc `@type` before
`export` (TS2454), and, in a `.jsx`/`.tsx` file with no import or export (a script global to
TypeScript), a top-level variable with no type that a function reads (TS7034). Round 4 added
the rest of TypeScript's flow containers for TS7034 (a class property, a method's computed key,
a namespace) and an exported `let`/`var` with no type (TS7005, under `noImplicitAny`), and
skips two sloppy-script shapes the runtime assigns (an Annex B block function, `var arguments`).
The table was not re-run: each of these only silences a report, so it can only move a TP to
an FN. Round 5's `.tsx` row is derived the same way (no report in a file TypeScript checks), and
its `.jsx` changes (a ref's `??`/`||`/`&&` operands and a conditional testing the ref it applies
count as refs; CommonJS's module function parameters and sloppy shapes; a padded line comment no
longer hides a JSDoc `@type`) are shapes the fuzzer does not generate.
solid-check's FNs:
- variables that are assigned, where R's sentinel is seen before the write (936 in `.tsx`);
- variables read only as a ref (37);
- in `.tsx`, the annotations TypeScript reports (400), and since round 5 every `.tsx` case.

The plugin's 460 FPs:
- `ref={el as any}` (102) and a component's `ref={el satisfies T}` (102), which the compiler
  assigns but the plugin does not look through;
- a direct `eval` that writes the variable (152);
- a native `satisfies` (34), a conditional (32) or a spread (38) whose ref is the only read.

Cost: CPU over 61 interleaved runs (`--no-cache --no-types`), the same binary with the rule on and
off: codeimage −2.7 ms and +1.6 ms (two series), smail +0.0 ms, the corpus −0.8 ms (paired
medians, inside the noise). The candidates come from the scopes, plus a look at the binding's
text that keeps parameters and `let x = …` out. Only a module with one is walked, and that walk
enters only the statements and expressions holding a candidate's declaration or JSX (the JSX
facts' `Extents`). The first version walked every module with a candidate: +7.4 ms on the corpus.
Whether a script global's read is in a function is found once per scope (round 5): N globals
read at the bottom of N nested blocks walked N² scopes, 157 ms of rule time at N = 3,072 in a
debug build, 6 ms now.

<!-- no-unassigned-vars:end -->

## Caveats

- **Rule coverage is not equal.** The plugin's recommended set has 18 rules and `solid-check`
  has 6. The "recommended" rows cost the plugin hosts little more than the six-rule rows (oxlint
  +16% CPU, ESLint +2%), so the rule count is not what drives the gap. The plugin's
  `no-accessor-as-prop` is broader than solid-check's, which is cross-module. Neither reported anything here.
- **oxlint's JS plugins are alpha** (the oxc docs: "not subject to semver"). Custom parsers and
  type-aware rules are not supported. eslint-plugin-solid needs neither, and it ran without a
  single error or difference from ESLint. Its threading is not documented, and the measurements
  suggest the JS rules run on about one thread. The docs announce a faster `createOnce` API that
  the plugin does not use. If oxlint parallelizes the JS side or the plugin adopts `createOnce`,
  the oxlint numbers would come down.
- **ESLint parse failures: 0.** D10 reported 30 files that ESLint failed to parse on the same
  checkout. With `@typescript-eslint/parser` 8.74 and `ecmaFeatures.jsx`, none fail. The
  difference is probably D10's parser setup, which was not re-investigated.
- **Times include process start-up**, which is most of the single-file times. That is how the tools run in CI and pre-commit. In an
  editor they would be long-lived processes: oxlint `--lsp`, or ESLint's server. Those were not
  measured.
- **The machine was shared**, with a load average of 13–23. Wall times are noisy, CPU times less
  so. In every one of the 7 rounds, the CPU times on codeimage stayed within ±5% of their medians
  (`solid-check` 0.39–0.42 s, oxlint+plugin 0.72–0.76 s, ESLint 4.27–4.55 s).
