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
  facts API's answers per probe), `probes/`.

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
each with a runtime verdict, in its body. It reports and never fails on a change. It is not a
required check; `.github/workflows/delta-gate.yml` runs it by hand.

```sh
crates/solid_diff/scripts/delta-gate.sh                       # HEAD against its merge base with origin/main
crates/solid_diff/scripts/delta-gate.sh --base <rev> --head <rev> --only matrix --rule solid/reactivity
```

- **Inputs** (`--only`, default all three):
  - `corpus`: the fetched corpus (`node packages/compiler/scripts/corpus.mjs fetch`; the main
    worktree's when this checkout has none);
  - `fixtures`: the in-repo inputs `inputs::discover` reads, every string literal of both
    sides' `crates/solid_check/tests` (as `solid_fuzz::fixes::rule_test_cases` reads them: as
    TSX, as TSX under `// @ts-nocheck`, as JSX), and both sides' `crates/solid_fuzz/fixes`;
  - `matrix`: the composition matrix, 480 generated modules (`scripts/delta-gate.mjs`). It
    puts a leaf beside a sibling, in both operand orders. The leaves are a signal with a
    reachable setter, one with an unreachable setter, a setterless signal, a memo and a
    constant. The siblings are a changing signal, a setterless one, a function-form
    `createSignal` and an unknown call. The places are: JSX under `&&`, `||`, `??`, `?:`, `+`
    and a template; a memo; an early return; a snapshot; after a folded `return` whose
    setters only a hoisted function after it calls; beside a dead `false ?` branch, in JSX and
    in a memo.
- **Sides.** One worktree (`<dir>/worktree`, default `target/delta-gate`) is checked out at
  each side in turn, as the corpus gate checks out its base. Both sides share one target
  directory, so cargo rebuilds only the crates the change touches. Each side runs
  `tests/checks.rs`'s `rules_over_every_input` with `SOLID_DIFF_CHECKS_REPORT` (every
  diagnostic, its span, message, and each suggestion's message and edits) and
  `SOLID_DIFF_CHECKS_INPUTS` (the materialized inputs). A side whose checks.rs predates that
  format runs this checkout's checks.rs instead. A side's report is kept per commit and
  inputs, so a second run against the same base builds and runs only the head. `--fresh` runs
  both sides again.
- **Output.** One row per change, with columns file, rule, base, head and kind. The kinds are
  `lost report`, `gained report`, `changed message`, `changed span`, `lost fix`, `gained fix`
  and `changed fix` (a fix with the same message and different edits). The output is a table
  per rule and kind, then every row: on stdout, in `<dir>/delta-<base>-<head>.md`, and
  untruncated in `.tsv`.
- **A shared machine.** `--rule` filters the rows, `--only` the inputs. `--dir` and
  `--target-dir` reuse a directory across runs. Give the gate a target directory no other
  checkout builds into: cargo takes two checkouts of the same crates in one target directory
  for one, and keeps the other's stale artifacts. `CARGO_BUILD_JOBS` applies as usual, and one
  side builds at a time. A cold run (two release builds) takes about 3 minutes; a warm run
  takes seconds per side plus the rebuild of the touched crates.
- **Why here.** The reporter is this crate's checks test, and its in-repo inputs are this
  crate's discovery. The base and head checkout follows `crates/solid_scaling/scripts/corpus-gate.sh`,
  which measures cost rather than diagnostics.
- **A row's verdict** (research-recurring-failures.md 2.1):
  - a lost report must be runtime-equal in `solid_equiv`, or it is a blocker;
  - a gained report must be stale at runtime, and the brief must name it as intended;
  - a gained fix must pass the fix gate (`solid_fuzz`, under TypeScript 6 and 7).

