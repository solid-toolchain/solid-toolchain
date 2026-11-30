# solid_fuzz

## Purpose

Property fuzzing (`solid-fuzz`): generates JSX modules or mutates known inputs, and checks every
outcome under every task for properties that need no second compiler: no panic, the same outcome
twice and on another thread, output that parses and prints back the same, declared names, and
span independence.

## Layer

Harness (dev-only). Above `solid_diff`; nothing depends on it.

## Depends on / Used by

- **Depends on** (all behind the default `harness` feature): `solid_diff`, `solid_compile`,
  `solid_kernel`, `solid_syntax`. Without `harness` only the generator builds.
- **Used by:** none.

## Key types and entry points

- Binary `solid-fuzz` (`required-features = ["harness"]`): `src/main.rs` (`--seed`,
  `--iterations`, `--start`, `--threads`, `--mode`, `--all-tasks`, `--out`, `--print`).
- `generate::module`, `generate::mutate`: `src/generate.rs`; `properties`:
  `src/properties.rs`; `run`, `Config`, `Mode`, `gate_tasks`, `seeds`: `src/check.rs`.

## Invariants

- Dev-only: never a dependency of the shipped host.
- Deterministic: a seed and an iteration index name an input exactly, so a finding replays
  with `--seed <n> --start <i> --iterations 1`.
- The gate's `KNOWN` list is exact: a new violation fails, and so does a listed one that no
  longer violates.

## Tests

The gate: `cargo test -p solid_fuzz --release --test short` (seed `0x5eed`, 2,000 iterations,
generated and mutated).
`tests/fixed.rs`: the properties of fixed findings' probes (in `solid_diff/probes`), which the
gate's iterations need not reach.
