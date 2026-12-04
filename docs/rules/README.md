# Rule pages

One file per rule: `docs/rules/<rule-id>.md`, named by the eslint-plugin-solid id without
`solid/` (`self-closing-comp.md`, `prefer-onSettled-for-side-effects.md`). A page holds what is
the rule's alone: its comparison with eslint-plugin-solid on the real apps and the corpus, the
fuzzer, the cost, or why it is not shipped. What the rules share (the setup, the whole-project
totals, the method) stays in [`../real-apps/lint-comparison.md`](../real-apps/lint-comparison.md)
and [`../lint-design.md`](../lint-design.md).

## Adding a rule

**A rule PR adds files and edits none that another rule PR edits.** Nothing lists the rules by
hand: two rule PRs merge without a conflict, in either order.

- **The rule:** `crates/solid_check/src/rules/<id with _>.rs` (or `<id with _>/mod.rs`), with its
  registration on a line of its own:

  ```rust
  pub(crate) const RULE: crate::RuleMeta =
      crate::RuleMeta::new(&MyRule, crate::Presets::v2(2, 2)); // eslint-plugin-solid's levels
  ```

  `build.rs` declares the module and adds it to `solid_check::REGISTRY`/`RULES` (module name
  order, which `tests/registry.rs` holds to be id order). The presets (`solid_project::presets`)
  read the levels from there, and the options it reads (`.with_options(&["..."])`); a plugin
  rule's levels must be the plugin's (`PLUGIN_RULES`, already there for every plugin rule).
  `cargo fmt` does not reach the rule modules: `SOLID_FORMAT_RULES=1 cargo test -p solid_check
  --test registry` formats them (CI checks it).
- **Its tests:** `crates/solid_check/tests/<id with _>.rs`; JavaScript tests in
  `packages/compiler/__tests__/checks/<id>.test.js` (not in the shared `checks.test.js`, which
  reads the rule list from `checkRules()`); scaling constructs in
  `crates/solid_scaling/src/shapes/<name>.rs` (see the README there).
- **Its page:** `docs/rules/<id>.md`, what is the rule's alone (results, fuzzing, cost, a
  comparison section).
- **Its listing:** `docs/rules/listing/<id>.md` (already there for every plugin rule: change it
  in place), the rule's rows in the generated rule lists, one `## <section>` each:

  | Section | Where it goes |
  | --- | --- |
  | `check-readme` | `crates/solid_check/README.md`'s rule table (one row) |
  | `check-readme-decisions` | its audit table ("What the rules decide from"; rows) |
  | `check-readme-facts` | its "Facts the rules read, per rule" (one bullet) |
  | `compiler-readme` | `packages/compiler/README.md`'s rule table (one row) |
  | `architecture` | ARCHITECTURE.md D6's rule bullets (one bullet) |
  | `lint-design-status`, `lint-design-plan` (`lint-design-level` to override the level the presets give) | `docs/lint-design.md`'s rule map |
  | `lint-comparison` | the index of `docs/real-apps/lint-comparison.md` (one bullet) |

  The id-only lists (`packages/vite-plugin/README.md`, `packages/vscode-solid/README.md`,
  `CheckRuleId` in `packages/compiler/types.d.ts`) come from the registry itself.

### Rule lists

Every list above is generated between `rule-list:<name> begin` and `rule-list:<name> end`,
sorted by id (case-insensitive: `prefer-onSettled-…` between `prefer-for` and `prefer-show`),
and committed. One command regenerates them all:

```sh
SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists
```

Without the variable the test fails on a stale list. Two rules whose ids are neighbours add
rows to the same place of a generated list, which git can report as a conflict there: the same
command resolves it (it rewrites everything between the markers, conflict markers included).

**A rule with a fix passes the fix check** (`crates/solid_fuzz/tests/fixes.rs`, FACTS.md X): it
runs every rule on its own tests' sources, the in-repo inputs and a fixed fuzz run, applies each
fix, and requires the same code in every mode. A fix that changes what renders on purpose
declares it, with the rule's own words, in `solid_fuzz::fixes::DECLARED` (what renders first is
the same; or these `solid-equiv` categories change; or these props are renamed, and nothing else
differs), and is then run under Solid 2.0.4. The rule
fuzzer for a PR is `solid-fuzz --fixes --rule solid/<id> --iterations 50000` (`--minimize`
shrinks what it finds); see `crates/solid_fuzz/README.md`.
