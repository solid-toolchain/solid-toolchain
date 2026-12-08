# Corpus false-negative audit probes (scratch, not for merge)

Report: `/Users/thomas/dev/reviews/opus-corpus-fn-audit.md`.

- `twins/`: one reproducer per missed shape, each beside a twin main reports (see each file's
  header). `pf1-*` prefer-for, `rasf-*` require-async-server-function, `w4-*` the project host's
  unattested static marker, `c1`–`c3` contract-excluded shapes (TRUE-P or premise-bound, not
  counted as misses).
- `../../crates/solid_equiv/pairs/audit-fn-list-signal`: runtime pair for PF-1 (`.map` remakes a
  kept row, `<For>` keeps it).
- `rows/`: main's corpus reports in each pass (`compile-host.tsv`: checks.rs
  `rules_over_every_input`; `project-untyped.tsv`, `project-typed.tsv`: `tools/project-pass.sh`).
- `tools/`: the candidate scanners (Babel parser from the workspace's node_modules:
  `BABEL_PARSER=<.../@babel/parser/lib/index.js> node tools/scan.cjs <corpus cache> > cand.tsv`;
  the others take `<corpus cache> cand.tsv`).
