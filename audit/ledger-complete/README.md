# Ledger-complete audit probes (2026-12-09, main 18b3652fb)

Scratch branch, not for merge. The write-up is /Users/thomas/dev/reviews/opus-ledger-complete.md.

- `twins/`: minimal reproducers, each reported by main's `solid/no-destructure`
  (`SOLID_DIFF_CHECKS_ONLY_INPUTS=1 SOLID_DIFF_CHECKS_INPUTS=$PWD/audit/ledger-complete/twins
  SOLID_DIFF_CHECKS_REPORT=<file> cargo test -p solid_diff --release --test checks -- --exact
  rules_over_every_input`):
  - `r4-static-children.tsx`: R4, a module-local component whose every site passes static JSX
    children (tanstack start `__root.tsx` `RootDocument` x10);
  - `s1-setup-member.tsx`: S1, every read of the local in setup, through members and module
    class methods (serialization-adapters `RenderNestedData`; start `_authed.tsx` x3);
  - `r3-entries-spread.tsx`: R3, `<Test {...testCase} />` over `Object.entries` of a module
    `const` literal (server-functions `function-method/index.tsx`).
- `crates/solid_equiv/pairs/audit-{r4-static-children,s1-setup-member,r3-entries-spread}`: the
  runtime pairs (A the corpus form, B property access); `cargo nextest run -p solid_equiv
  --release --test runtime --run-ignored all -E 'test(/pair/)'`, or `solid-equiv --set pairs
  --filter audit-`.
- `tools/keyed.mjs <report dir> <verdicts.tsv> <corpus>`: keys the four
  `SOLID_DIFF_CHECKS_*_REPORT` files as `delta-gate.mjs` does, compares the passes, and lists
  the reports with no ledger row (`unledgered.tsv`). `tools/self-closing.mjs`: checks that each
  self-closing-comp fix removes only `></tag>` with nothing between the tags.
  `tools/rows.mjs`: the verdicts given to the unledgered reports.
