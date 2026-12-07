# Recall map (seeded-bug benchmark)

Measures where the rules fail to prove a real bug, and why. Measurement only: nothing here
changes a rule. Results and analysis: `reviews/recall-map.md` (outside the repository).

```sh
source .worktree.env                      # or a target dir with the release build
cargo build --release -p solid_check_cli  # or the typed build (tools/types) for the cli pass
scripts/recall-map/run.sh <out> --per-rule 10 [--seed 7]
python3 scripts/recall-map/explain.py <out> .   # F1's blocker at each F1-rule seed
python3 scripts/recall-map/matrix.py <out>      # rule x position recall table
scripts/recall-map/probe.sh <dir> [rule]        # check a directory of reductions (bisecting)
```

- `snippets.mjs`: the bug library (one minimal instance per rule's bug class) and the
  positions (component top, after a call, after a module-level await, in a hook, a local child
  under a plain child / `<Show>` / `&&` / `<For>` / an imported wrapper / a context provider /
  `!isServer ?`, an exported unrendered component, timer / microtask / handler callbacks).
- `seed.mjs`: copies real corpus components (`packages/compiler/corpus/.cache`), injects each
  seed at each position (10 hosts each, deterministic), plus two minimal control hosts, each
  as a typed file and an `// @ts-nocheck` twin, plus the unseeded originals.
- `run.sh`: the passes — `dom` (compile API), `client` (checks.rs's client-host pass), `ssr`
  (SSR compile) via `crates/solid_diff/tests/recall_map.rs`; `cli` (`solid-check` over one
  project with git, tsconfig, Solid 2.0.4 linked; `RECALL_MAP_SOLID_CHECK` names the binary);
  `tsc` (TypeScript 6, kept apart).
- `score.py`: a seed is reported in a pass when its rule reports more there than in the
  original. `score.tsv`, tables per rule/snippet/variant/host and per position.
- `explain.py` + `crates/solid_check/tests/recall_map_explain.rs`: asks `executes` (F1) at the
  seeded node, walks up `Invoked` chains to the sites, asks whether the module completes, and
  classifies the deepest unknown (`explain-blockers.tsv`).
