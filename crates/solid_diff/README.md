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
