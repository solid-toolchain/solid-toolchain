# Rule pages

One file per rule: `docs/rules/<rule-id>.md`, named by the eslint-plugin-solid id without
`solid/` (`self-closing-comp.md`, `prefer-onSettled-for-side-effects.md`). A page holds what is
the rule's alone: its comparison with eslint-plugin-solid on the real apps and the corpus, the
fuzzer, the cost, or why it is not shipped. What the rules share (the setup, the whole-project
totals, the method) stays in [`../real-apps/lint-comparison.md`](../real-apps/lint-comparison.md)
and [`../lint-design.md`](../lint-design.md).

**A rule PR adds `docs/rules/<id>.md` and one sorted row in each table**, so two rule PRs touch
different files, or different lines of the shared ones:

- its page, `docs/rules/<id>.md` (a new file);
- one line, sorted by id, in each shared list:
  - the index in `docs/real-apps/lint-comparison.md` ("Per rule");
  - the rule map in `docs/lint-design.md` (the rule's row is already there: change it in place);
  - the rule tables in `crates/solid_check/README.md` and `packages/compiler/README.md`;
  - the rule lists in `packages/vite-plugin/README.md` and `packages/vscode-solid/README.md`;
- its bullet, at its sorted place, in ARCHITECTURE.md D6's rule list (and D12's per-rule list
  when it asks the type layer).

Sorted means by id, case-insensitive (`prefer-onSettled-…` between `prefer-for` and
`prefer-show`).
