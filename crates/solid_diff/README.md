# solid_diff

## Purpose

The snapshot harness (`solid-diff`): runs the compiler over every input (Babel-plugin fixtures,
probes, pass fixtures, `conformance/solid/`, the fetched corpus) and every task, and compares
each outcome field by field (code, map, CSS, metadata, error) with a snapshot.

## Layer

Harness (dev-only). Above the host; nothing in the compiler depends on it.

## Depends on / Used by

- **Depends on:** `solidjs-compiler` (host), `solid_compile`, `solid_syntax`, `solid_kernel`,
  `solid_tsrx_typecheck`; dev: `solid_plan`, `solid_semantic`.
- **Used by:** `solid_fuzz` (feature `harness`).

## Key types and entry points

- Binary `solid-diff`: `src/main.rs` (`--record`, `--against`, `--dump`, `--canonical`,
  `--coverage`, `--try`, `--passes`, `--repeat`, `--filter`, `--task`). `--repeat` turns the
  host's analysis cache on and compiles every outcome twice in a row: none may differ
  (ARCHITECTURE.md D3); `SOLID_COMPILER_CACHE=1 solid-diff` compares the cached run with the
  snapshot.
- `Compiler` trait, `Rebuilt`, `Outcome`, `Difference`, `coverage`: `src/lib.rs`.
- `tasks` (every public function under every option that changes its output, `all_tasks`):
  `src/tasks.rs`; `inputs` (`Input`, `InputKind`): `src/inputs.rs`; `snapshot`:
  `src/snapshot.rs`; `canonical` (numbering-free outcomes): `src/canonical.rs`; `passes`:
  `src/passes.rs`.
- Data: `snapshot.tsv` (in-repo outcomes), `facts.golden`, `facts_api.golden` (the public
  facts API's answers per probe), `probes/`, `tests/checks/` (inputs of the checks test
  alone: a rule's report no other in-repo input holds, in `checks.golden`).

## Invariants

- Dev-only: never a dependency of the shipped host; builds `napi` and `napi-derive` with
  their `noop` features, so the napi layer is plain Rust and the binaries reference no Node-API
  symbol (they link and load on Linux, macOS and Windows alike).
- 0 moved against `snapshot.tsv` and the corpus snapshot is the output contract; a snapshot
  update is its own commit, one kind of change.

## Tests

`tests/control.rs` (real-world inputs: run `node packages/compiler/scripts/corpus.mjs fetch`
first), `tests/canonical.rs`, `tests/facts.rs`, `tests/facts_api.rs` (the public facts agree
with the DOM output), `tests/passes.rs`, `tests/transform_options.rs`: `cargo test -p
solid_diff`. The gate: `cargo run -p solid_diff --release`.

## The delta gate

`scripts/delta-gate.sh` prints every diagnostic and every suggestion that changes between a
base and a head (IMPLEMENTER-CHECKLIST J). Every PR that changes a fact or a fix lists its rows,
each with a runtime verdict, in its body. It reports, and fails on one kind of change only: a
corpus report the verdict ledger forbids (**Corpus verdicts**, below). It is not a
required check; `.github/workflows/delta-gate.yml` runs it by hand.

```sh
crates/solid_diff/scripts/delta-gate.sh                       # HEAD against its merge base with origin/main
crates/solid_diff/scripts/delta-gate.sh --base <rev> --head <rev> --only matrix --rule solid/reactivity
crates/solid_diff/scripts/delta-gate.sh --no-client-host --no-hydration  # the compile pass alone
crates/solid_diff/scripts/delta-gate.sh --only typed           # the typed corpus pass alone
```

- **Inputs** (`--only`, default all five):
  - `corpus`: the fetched corpus (`node packages/compiler/scripts/corpus.mjs fetch`; the main
    worktree's when this checkout has none): its JSX and script modules (`.ts`/`.js`/`.mts`/
    `.mjs`/`.cts`/`.cjs`, no declaration file; `inputs::discover_checked`, #334);
  - `fixtures`: the in-repo inputs `inputs::discover_checked` reads, every string literal of both
    sides' `crates/solid_check/tests` (as `solid_fuzz::fixes::rule_test_cases` reads them: as
    TSX, as TSX under `// @ts-nocheck`, as JSX), with each literal that is a `format!`
    template over its test file's string constants (`format!("{STORE}…")`) also expanded
    into the module it builds, and both sides' `crates/solid_fuzz/fixes`;
  - `matrix`: the composition matrix, 480 generated modules (`scripts/delta-gate.mjs`). It
    puts a leaf beside a sibling, in both operand orders. The leaves are a signal with a
    reachable setter, one with an unreachable setter, a setterless signal, a memo and a
    constant. The siblings are a changing signal, a setterless one, a function-form
    `createSignal` and an unknown call. The places are: JSX under `&&`, `||`, `??`, `?:`, `+`
    and a template; a memo; an early return; a snapshot; after a folded `return` whose
    setters only a hoisted function after it calls; beside a dead `false ?` branch, in JSX and
    in a memo;
  - `projects`: the fixture projects (`projects/`, the head's on both sides), the `project`
    pass below;
  - `typed`: the fetched corpus again, each checkout checked whole as a project with the type
    layer: the `typed-project` pass below.
- **Sides.** One worktree (`<dir>/worktree`, default `target/delta-gate`) is checked out at
  each side in turn, as the corpus gate checks out its base. Both sides share one target
  directory, so cargo rebuilds only the crates the change touches. Each side runs
  `tests/checks.rs`'s `rules_over_every_input` with `SOLID_DIFF_CHECKS_REPORT` (every
  diagnostic, its span, message, and each suggestion's message and edits) and
  `SOLID_DIFF_CHECKS_INPUTS` (the materialized inputs), and with `SOLID_DIFF_CHECKS_CLIENT_REPORT`
  (the client-host pass, below), and the hydration passes' reports. A side whose checks.rs
  predates that format (no `SOLID_DIFF_CHECKS_CLIENT_REPORT`) runs this checkout's checks.rs
  instead; where that does not build on the side, the gate cannot measure it and fails
  (`--no-client-host` does not help there: the reporter is the same file). A side whose
  checks.rs writes the client-host report but predates the hydration passes (no
  `SOLID_DIFF_CHECKS_HYDRATABLE_REPORT`) keeps its own: the run leaves the hydration passes out,
  with a warning, so the first section is byte for byte what `--no-hydration` prints
  (`tests/delta_gate.rs`). Where a side writes no report and the hydration passes were on, the
  message names `--no-hydration`. A side's report is kept per commit and
  inputs, so a second run against the same base builds and runs only the head. `--fresh` runs
  both sides again.
- **Passes.** Each side checks its inputs four times, in one run of the checks test:
  - `compile`: the compile API's `check`, as the Vite plugin's checks run, with no project
    host;
  - `client-host` (on by default; `--no-client-host` leaves it out): every set asked
    (`--no-client-host-corpus` leaves the corpus out), under a project host of a Vite
    project's client build (`checks.rs`'s `client_host_diagnostics`). It states the client
    build, answers its resolver's question about the module's Solid specifiers (none
    redirected: Solid 2.0.4, `Host::ask_redirects`), attests Vite (`RenderConfig::vite_env`,
    as #208's Vite-config attestation does) and that no DOM shim is installed on the server
    (`server_installs_dom: false`), and says from the input's path whether a test runner's
    module it is. A rule that reports only where a project host says so has rows only here:
    `solid/no-store-mutation-outside-setter` (silent without `ask_redirects`) and
    `solid/no-browser-globals-in-server-function` (silent without `server_installs_dom`);
    the mode facts that read `import.meta.env` (`vite_env`) fold more. Still invisible to
    both passes: what a project host answers only from its module graph (the imports rules'
    `Ask::MissingExport`, `Ask::Loaded` where the build is unknown), the server build
    (`solid/no-module-scope-reactive-primitive` reports in an SSR compile or a host that
    proves a server render), and the type layer's questions (neither pass has one: a rule
    gated on `Ask::Rejected` reports only in a file TypeScript does not check). The pass
    costs one more check of each input, in the same run: under a second on this repository's
    fixtures, matrix and pinned corpus, against the minutes of the two builds.
  - `project` (#337; set `projects`): `solid-check` (the command line's code,
    `solid_check_cli::main_with`, without a type layer) over whole projects, so what only a
    project host reads moves rows here: a Vite config read whole (M4's attested defaults,
    `hydratable`, the server-function pass, M13's options), a workspace's apps,
    `solid-check.json`, the module graph. `tests/projects.rs`'s `projects_over_fixtures`
    copies each project of `projects/fixtures.json` to a fresh directory outside any
    repository, gives it a `.git` of its own, and installs it: each `package.json`'s
    dependencies linked from the repository's pnpm store (`pnpm install --frozen-lockfile` at
    the root; `--store` or `SOLID_DIFF_PROJECTS_STORE` names another), `workspace:` ones to
    the project's own package, as pnpm lays them out; a version the store lacks fails. The
    projects: `vite-app` (`@solidjs/vite-plugin` 3.0.1, defaults), `vite-app-options`
    (`staticMarker: "@once"`, a custom `builtIns`), `workspace` (a pnpm workspace: an app and
    a library), `ssr-app` (`ssr: true`, `serverFunctions: true`) and `no-vite`
    (`solid-check.json` only), each with `_shared/`'s components. Its report keys each
    diagnostic `projects/<project>/<path>`, and counts per project the files left unchecked for
    an unattested `staticMarker` or `builtIns` (the pseudo-rule `(unchecked-files)`, a
    `changed message` row when it moves). A side without tests/projects.rs runs this
    checkout's (with its two dev-dependencies added). Locally the test is ignored (the Rust
    CI shards install no node packages): `cargo nextest run -p solid_diff --test projects
    --run-ignored all` compares `projects.golden` (`<project>/<path>:<line>:<column> <rule>
    m:<message hash> f:<fixes hash>`), `SOLID_DIFF_UPDATE_PROJECTS=1` rewrites it. The pass
    costs a second or so, plus building `solid_check_cli` into the test.
  - `typed-project` (set `typed`): the corpus under the typed project host. Every other pass
    runs without a type layer, so a rule gated on what TypeScript accepts or grants is silent
    there: no-innerhtml's TS2322 gate, prefer-for's granted receivers. On the pinned corpus
    this pass reports 15 corpus sites no other pass does (no-innerhtml 10, prefer-for 5; all
    `TRUE` in the ledger, from the corpus false-negative audit of main 84021153a), so a change
    that loses them is measured. Each side builds the types workspace's `solid-check`
    (`tools/types`, `solid_typed`: tsrs in process; `cargo build --locked` with that
    workspace's own `Cargo.lock`, into `<target dir>-types`). `delta-gate.mjs typed-projects`
    copies each complete corpus checkout once, outside any repository (`--typed-projects`,
    default `$RUNNER_TEMP` or the system's temporary directory, `/delta-gate-typed`), without
    `.git` and `node_modules`, with an empty `.git` of its own and Solid 2.0.4's `solid-js`,
    `@solidjs/web` and `@solidjs/signals` linked from this checkout's
    `packages/compiler/node_modules` (`pnpm install`); no other package is installed, on
    either side. `delta-gate.mjs typed` runs the side's binary in each (`--format json
    --no-cache`, `solid/v2-strict` with `serverDirective: "use server"`, and every rule
    `--list-rules` shows shipped but off in the preset turned on) and writes the checks
    test's report format, keyed as the corpus (`packages/compiler/corpus/.cache/<source>@<commit>/
    <path>`, byte columns), so the summary and the verdict ledger read its reports as corpus
    reports. It keeps the files under the source's `include` prefixes (the head's
    `sources.json`) outside the directories the corpus discovery skips, and adds one
    `(unchecked-files)` line per checkout (`<n> of <m> files left unchecked`), or
    `(unchecked)` where the binary failed. What the project host withholds that the compile
    host reports stays out of this pass: style-prop (the host does not know the output mode),
    3 no-destructure rows (W4, the unattested static marker) and 1
    no-write-in-pure-computation row (D1): those are the `compile` pass's to measure. A side
    without `tools/types/solid_typed` turns the pass off, with a warning (a head without it
    whose base has it stops the gate: the pass would vanish unseen); a side whose build fails
    stops it. A kept project copy has Solid linked again on each run, and Solid's packages are
    part of the reports' fingerprint. The verdict section checks the pass itself on the head
    alone (a base equal to the head hides nothing): it fails when the head reports none of the
    ledger's typed-only rows (`typed pass only` in the note: the type layer resolved nothing),
    or leaves a checkout `(unchecked)` that the base checked. The pass checks the
    corpus in about a second per side; its cost is the two builds of tsrs (about 3 minutes cold
    on a laptop; the second side rebuilds only the touched crates). The workflow runs it in a
    job of its own, in parallel with the others (`tests/typed_pass.rs` holds the conversion).
  - the hydration passes (#364; on by default, `--no-hydration` leaves them out,
    `--no-hydration-corpus` leaves the corpus out of them): every set the checks test reads,
    checked again with hydration unknown (`hydration-unknown`) and with `hydratable: true`
    (`hydratable`), `checks.rs`'s `hydration_diagnostics`. The `compile` pass's compile is
    `hydratable: false`, so a report or a withholding that depends on hydration (a rule
    silent where a hydrating client may adopt the server's markup, prefer-for's
    build-independence) moves rows only here. `hydratable` is the compile API's `check` with
    `hydratable: true`. A compile always knows whether it hydrates, so `hydration-unknown` is
    a host's check instead (`host_rule_diagnostics`: the session, `analyze_for_checks`, then
    the rules, as `solid_project`'s store runs them), of the same DOM compile with only
    `hydratable` unknown; `host_path_is_the_compile_check` holds that path, hydration left
    known, to the compile API's `check` over every in-repo input and every extra input of the
    `fixtures` and `matrix` sets (the rules' tests, the fuzz fixes, the matrix, generated by
    `delta-gate.mjs inputs`: about 20,000 modules, 3 s). Their rows are a section of
    their own, after the rest (below). The two passes cost about 1.1 s of wall time and as
    much CPU per side on this repository's inputs and the pinned corpus (26,673 modules:
    2.7 s without them, 3.8 s with), against the minutes of the two builds.
- **Output.** One row per change, with columns file, rule, base, head, kind and pass. The kinds
  are `lost report`, `gained report`, `changed message`, `changed span`, `lost fix`,
  `gained fix` and `changed fix` (a fix with the same message and different edits). The
  output is a table per rule, kind and pass, then every row: on stdout, in
  `<dir>/delta-<base>-<head>.md`, and untruncated in `.tsv`.
- **The hydration section.** The hydration passes' rows and summary follow, on stdout under
  the heading `### Hydration passes`, and in `<dir>/delta-<base>-<head>.hydration.md`,
  `.hydration.tsv` and `.hydration.summary.{md,tsv,json}`, in the same format. Everything
  before that heading, and the files above, are byte for byte what they are without the
  hydration passes (`hydration_passes_show_what_only_hydration_changes` holds that).
- **The summary per rule**, last on stdout before the hydration section, and in `<dir>/delta-<base>-<head>.summary.tsv` and
  `.summary.json` (machine-readable) and `.summary.md` (a PR body's: the rows that changed,
  then every row in a `<details>`). One line per rule, set and pass that has a report on
  either side: the base's and the head's reports and fixes, the reports and fixes lost and
  gained, and the rows changed (`changed message`, `changed span`, `changed fix`). A line
  always holds `head = base − lost + gained`, for reports and for fixes; the gate fails (it
  cannot measure) where one does not. How the counts read a change:
  - a report is matched across the sides by its file, its start's line and column, and its
    rule. A report whose start moves is lost at the old place and gained at the new one; one
    whose end alone moves is a `changed span`, as one whose message alone changes is a
    `changed message` (neither is lost nor gained);
  - a renamed rule is the old id's reports lost and the new id's gained: the gate knows no
    rename;
  - a fix is matched by its message and edits: a fix whose edits change but whose message
    stays is a `changed fix` (still a fix: neither lost nor gained); one whose message
    changes is lost and gained. A lost or gained report's fixes are lost or gained with it;
  - identical reports (and identical fixes on one report) are a multiset: two on one side and
    one on the other is one lost or gained;
  - an input the check refuses (a parse or analysis error) is a report of the pseudo-rule
    `(unchecked)` at 1:1. An input one side refuses and the other checks is that report
    lost or gained, beside every report of the side that checks it.
- **A shared machine.** `--rule` filters the rows, `--only` the inputs. `--dir` and
  `--target-dir` reuse a directory across runs. Give the gate a target directory no other
  checkout builds into: cargo takes two checkouts of the same crates in one target directory
  for one, and keeps the other's stale artifacts. `CARGO_BUILD_JOBS` applies as usual, and one
  side builds at a time. A cold run (two release builds) takes about 3 minutes; a warm run
  takes seconds per side plus the rebuild of the touched crates.
- **Why here.** The reporter is this crate's checks test, and its in-repo inputs are this
  crate's discovery. The base and head checkout follows `crates/solid_scaling/scripts/corpus-gate.sh`,
  which measures cost rather than diagnostics.
- **Corpus verdicts** (#391; `--no-verdicts` leaves them out). When the corpus is checked, the
  last section, `### Corpus verdicts`, reads every corpus report lost or gained against the
  head's `packages/compiler/corpus/verdicts.tsv`, or this checkout's when the head has none.
  That ledger is the audited verdict per report; its format and how to add a row are in
  `packages/compiler/corpus/README.md`, "Verdicts". Reports are counted by site (rule, file
  without the source's commit, anchor text), as a multiset, so a report that moves along its
  line nets out. The section prints:
  - how many ledger rows the base reports on the first pass (one it does not was fixed, or a
    corpus bump moved its text; in a run of the typed pass alone, the rows only the compile
    host reports are listed too);
  - per pass, how many of the base's corpus reports have no ledger row (what no audit judged:
    a gain of one fails in a rule with `FALSE` rows);
  - per rule and pass, how many `FALSE`, `TRUE`, `TRUE-P`, `UNSURE` and unaudited reports were
    lost and gained (`<dir>/delta-<base>-<head>.verdicts.tsv`): a lost `FALSE` is precision
    gained, a lost `TRUE` recall lost;
  - the rows the head's ledger removes or gives another verdict, against the base's (the gate
    reads the head's ledger: a change that edits it shows it next to what it gains);
  - every report the ledger forbids;
  - with the typed pass: how many of the ledger's typed-only rows each side reports, the
    checkouts the head left unchecked, and the pass's own failures (above).

  The gate exits 3 when a pass gains a report at a `FALSE` site, or a report with no verdict
  in a rule that has `FALSE` rows. The workflow writes its summary and artifact first, then
  fails the job. A lost report, a fix, a changed message or span, and a gain at an audited
  non-`FALSE` site or in a rule without `FALSE` rows never fail it (`tests/verdicts.rs`).
- **A row's verdict** (research-recurring-failures.md 2.1):
  - a lost report must be runtime-equal in `solid_equiv`, or it is a blocker;
  - a gained report must be stale at runtime, and the brief must name it as intended;
  - a gained fix must pass the fix gate (`solid_fuzz`, under TypeScript 6 and 7).

