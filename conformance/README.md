# Conformance inputs

`solid/` holds compile inputs copied from upstream Solid (MIT, `solid/LICENSE`) at the commit
named in `solid/UPSTREAM`, by `scripts/sync-conformance.mjs` (which replaces the whole directory;
do not edit files in it by hand):

- `solid/packages/babel-plugin/test/__*_fixtures__/`: Solid's compiler fixtures, sources and
  expected outputs. The vitest fixture and Babel-parity suites and `solid_diff` read them.
- `solid/packages/web/test/`, `solid/examples/`: the JSX/TSX (and the scripts that mention
  `"use server"`, `solid-js` or `lazy(`) of Solid's runtime tests and examples, which
  `solid_diff` and the fuzzer's seeds compile. They are inputs only: Solid's runtime suites do not
  run here (see the root README, "Verified in the Solid monorepo").

Snapshot keys in `crates/solid_diff/snapshot.tsv` are these paths, so a sync shows every changed
input as moved or new outcomes.
