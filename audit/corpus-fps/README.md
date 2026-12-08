# Corpus false-positive audit probes (2026-12-08, main 8d89f054a)

Scratch branch: not for merge. The write-up is /Users/thomas/dev/reviews/opus-corpus-fp-audit.md.

- `twins/`: minimal reproducers; each is reported on main. Run the rules over them with
  `crates/solid_diff/tests/checks.rs` (`SOLID_DIFF_CHECKS_ONLY_INPUTS=1 SOLID_DIFF_CHECKS_INPUTS=audit/corpus-fps/twins SOLID_DIFF_CHECKS_REPORT=<file>`).
- `crates/solid_equiv/pairs/audit-*`: runtime pairs (`solid-equiv --set pairs --filter audit-`):
  - `audit-cro-call-branch`: components-return-once's fragment fix re-runs a called branch (Hydrate.tsx), UNSAFE;
  - `audit-prefer-for-tanstack-rows`: prefer-for's fix over the tanstack lists keeps a stale row and runs the row component once (#232 (a)/(b));
  - `audit-style-svg-child`: style-prop's object fix on popper-arrow's <svg>, equal;
  - `audit-r1-fixed-prop`, `audit-r2-once-reader`, `audit-r3-spread-const`, `audit-p1-nothing-reactive`: the reported snapshot / `.map` never differs from the reactive form.
- `tools/parse.py <dir>`: parses the four `SOLID_DIFF_CHECKS_*_REPORT` files into `all.json` and diffs the passes; `tools/dump.py <rules>`: prints a rule's corpus rows.
