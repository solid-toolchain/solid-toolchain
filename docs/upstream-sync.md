# Upstream sync

How this repository keeps track of upstream Solid (`ARCHITECTURE.md` §3.2): what runs, how to
read its report, and the last recorded result.

## What runs

`.github/workflows/upstream-sync.yml`, weekly (Monday 05:17 UTC) and on demand
(`gh workflow run upstream-sync.yml`):

1. **This compiler against the official one.** The latest `@solidjs/compiler` is installed from
   npm and `solid-diff --official <dir> --compare` runs every `solid-diff` task on every in-repo
   input (`conformance/solid/`, the probes, the pass fixtures) and every corpus input, on both
   compilers, and compares the outcomes in canonical form (`--canonical`: generated names
   renamed by first use, hoisted declarations and delegated events sorted, source maps as
   multisets of mappings).
   - The official compiler runs in Node workers (`crates/solid_diff/official-worker.cjs`) that
     load the package's napi binding (its platform package, or the WASI one) and call its
     exports directly, as the harness calls this compiler's (`crates/solid_diff/src/official.rs`).
     The JS wrappers' option validation is bypassed on both sides, so the harness's own option
     sets (`bundler: "esm"`, …) compare like for like.
   - Each difference gets a kind (`code`, `map`, `css`, `meta`, `our-error`, `upstream-error`,
     `error-message`) and a signature (the first differing line, or the error). The
     `tsrx-projection` task compares code, map and CSS (its mappings are a Rust `Debug` string
     natively).
   - `crates/solid_diff/official-allowlist.tsv` names the intended differences, each with its
     reason (the format is in its header). Everything it does not name is **new divergence**.
2. **Solid's compile inputs at the latest release.** `node scripts/sync-conformance.mjs --github`
   downloads the tree of the latest `@solidjs/compiler` release (`@solidjs/compiler@<version>`
   tag of solidjs/solid) and re-vendors `conformance/solid/` in the runner's checkout;
   `git status` then lists the inputs that are new, changed or gone, and `solid-diff` against the
   committed snapshot shows what they move.

When there is new divergence or a changed input, the report goes to the open issue titled
**Upstream sync report** (created if there is none; its body is replaced and a comment notes each
update). When both are clean the issue is closed with a note. The run's `upstream-sync` artifact
holds the full report, the difference list (`official-differences.tsv`: task, path, kind, reason
or `NEW`, signature) and the input changes. Nothing is committed by the workflow.

Locally:

```sh
mkdir -p /tmp/official && cd /tmp/official && npm init -y && npm install @solidjs/compiler@latest && cd -
node packages/compiler/scripts/corpus.mjs fetch
cargo run -p solid_diff --release -- --official /tmp/official --compare --report report.md --tsv diffs.tsv
cargo run -p solid_diff --release -- --official /tmp/official --dump <task> <path> --canonical   # one outcome
node scripts/sync-conformance.mjs --github [<ref>]          # or: <path-to-solid-checkout> [<ref>]
```

## Acting on the report

Each new divergence is one of:

- **An upstream fix or change to port.** Port it as its own commit with its fixture; the
  snapshot and ledger change ride in that commit (`README.md`, "Upstream sync").
- **An intended difference** (a simplification-batch change, a newer oxc): add an allowlist
  entry with the reason, as narrow as the change (task scope, path, signature text).
- **A regression here.** Fix it.

New upstream inputs: re-vendor them in a commit of their own (`sync-conformance.mjs`), with the
snapshot's new outcomes re-recorded (`solid-diff --record`), after checking each moved outcome.

## The allowlist today

The entries come from four sources:

- **oxc 0.160.** Upstream 2.0.3 builds on oxc 0.144; this compiler moved to 0.160 in 1aef65f,
  whose message lists the codegen changes and their counts: source-map mappings (a later
  mapping at the same source position names the previous token, one at the same generated
  position replaces the earlier, JSX spread braces, private names), integers printed as hex when
  no longer than decimal, JSX expression containers at comma precedence, a line comment before a
  conditional's alternate on its own line. A lone surrogate is read as WTF-8, so a string
  holding one is written at runtime (batch 6 step 2a) where upstream folds its U+FFFD encoding.
  The `map` entry covers every map-only difference: it is the one coarse entry, and should be
  narrowed (or dropped) once upstream moves to oxc 0.160 or later.
- **The simplification batches** (`docs/simplification-batch-*.md`, batch 5 in
  `docs/batch-5-numbering-design.md`). The probe entries are the rebuild's `intended_change`
  list against legacy (`crates/solid_diff/tests/control.rs` before a4e81ad), with the same task
  scopes; the error entries match the new compile errors by message (optional component refs,
  `import`/`export` outside the module top, member tags that are not values, JSX in an
  `<option>` value).
- **Dynamic mode** (batch 1 step 18, batch 4 step 19): helper suffixes, and the DOM half of
  dynamic dev output compiled as `generate: "dom"`.
- **The typecheck projection** (`tsrx-projection`): a dynamic tag's helper is declared from
  `dynamic()` instead of imported as the deprecated `Dynamic` (`docs/typecheck-design.md` §8.3).
  The entry names the import line, so it covers the inputs whose first difference is that line;
  where an earlier authored comment differs first, the TSRX-spans entry still gives the reason.

## Recorded result

2026-12-01, `@solidjs/compiler` 2.0.3 (npm `latest`, solidjs/solid 5420b4a, the release whose
tag the conformance sync defaults to) against this compiler with `conformance/solid/`
re-vendored from that release and the typecheck projection off `Dynamic`, on macOS arm64 (the official darwin-arm64 binding), in
about 10 s:

| | outcomes |
| --- | ---: |
| compared (98,148 in-repo + 263,735 corpus) | 361,883 |
| identical in canonical form | 321,197 |
| different, all intended (allowlist) | 40,686 |
| **new divergence** | **0** |

By kind: 28,320 `map`, 11,279 `code`, 661 `our-error`, 370 `error-message`, 56
`upstream-error`. By input: 26,870 corpus (mostly maps), 8,044 `conformance/solid`, 5,581
probes, 191 refresh pass fixtures. (Re-run for batch 7, `docs/simplification-batch-7.md`. Against
`main` before it, 40,506 different, every change is on its four probes: 125 more differences,
8 that were `map` only now differ in `code`; 127 are batch 7's entries, 2 maps of its new probe
the oxc entry. The probe `dom-export-in-block-spans.tsx`, a fixed fuzz panic, adds 73
outcomes and 55 `our-error` differences under batch 4 step 13.)

By reason:

| outcomes | reason |
| ---: | --- |
| 28,320 | oxc 0.160 source maps |
| 7,026 | batch 4 step 19: dynamic dev output's DOM half as `generate: "dom"` |
| 912 | batch 1 step 1: TSRX keeps its spans without a source map |
| 901 | batch 1 step 18: dynamic mode suffixes only the helpers the DOM shares a name with |
| 555 | oxc 0.160: integers as hex |
| 371 | batch 4 follow-up A: optional component refs Babel drops are a compile error |
| 186 | batch 6 step 2: kept as written |
| 183 | batch 3 step 2: member tags that are not values; operand parentheses |
| 176 | batch 1 step 5 / batch 5: the first compile error in source order |
| 220 | batch 4 step 13: `import`/`export` outside the module top |
| 164 | batch 4: `<Show>` callbacks keep the component |
| 142 | batch 4: `&&` with JSX in its left is not memoized |
| 136 | batch 1 step 16: SSR statement temps |
| 130 | batch 4: objects with methods or accessors; handler objects |
| 127 | batch 7: static values by one rule in every mode |
| 102 | batch 5: `this` captures for roots in parameters |
| 101 | batch 4: static values follow scoping and source order |
| 99 | batch 2 step 7: bare `this` refs |
| 98 | batch 2 step 8: hole markers |
| 66 | batch 3 step 3: folded text ends a run of holes |
| 59 | oxc 0.160: a comment after a `case` label |
| 58 | oxc 0.160: lone surrogates |
| 54 | batch 1 step 6: fragment class arrow `this` |
| 53 | batch 4: a JSX element as an attribute value |
| 49 | batch 4 follow-up B: ref targets holding JSX |
| 49 | batch 5 C5d: a class inside a root |
| 42 | batch 4: textarea boolean value |
| 42 | oxc 0.160: comma precedence in JSX containers |
| 38 | batch 6 step 1: empty folded values |
| 33 | `solid/option-value-jsx` |
| 33 | batch 3 step 1: dashed `prop:` names |
| 24 | batch 2 step 9: nested SSR ref temps |
| 22 | batch 4 step 12: several option/select values |
| 22 | batch 5 C2: universal `this` tags |
| 22 | batch 6 step 2b: SSR written values |
| 20 | batch 5: universal fragment branch values |
| 11 | batch 5 C4: universal-this-tags.tsx in SSR |
| 11 | batch 5 C5a-b: JSX in a declaration pattern (SSR) |
| 10 | oxc 0.160: a comment before a conditional's alternate |
| 8 | batch 2 step 10: `hoistProps` generated globals |
| 6 | batch 1 step 2: TSRX built-in shadowing |
| 2 | typecheck projection: the dynamic tag's helper from `dynamic()` |

Two classes were attributed by inspection rather than by a recorded comparison, because their
probes postdate the oxc bump: the comment after a `case` label (`refresh-signature-comments.tsx`;
reproduced: `transform` prints `case 1:` and the comment on the next line, `transformLazy` keeps
it on the line, so it is the printer) and the lone-surrogate probes
(`dom-attrs-lone-surrogate.tsx`, `source-names-prefixes.tsx`).

**Inputs.** `conformance/solid/` is vendored from the `@solidjs/compiler@2.0.3` release
(`conformance/solid/UPSTREAM`: 5420b4a). Until 2026-12-01 it came from the fork the rebuild was
developed on (4b8b92ab, `rebuild-22-legacy-deleted`), which differed from the release in 13
paths: 9 changed `packages/web/test` specs and 4 present only in the fork
(`hydration/errored-nested-preflush-4287.spec.tsx`, `hydration/ref-snapshot-read-5232.spec.tsx`,
`server/entry-link-headers.spec.tsx`, `server/ssr-errored-nested-preflush-4287.spec.tsx`).
Re-vendoring moved only those inputs' outcomes in `crates/solid_diff/snapshot.tsv` (592 changed,
292 gone). Against the official compiler it removed 34 allowlisted differences, all on the 4
deleted files, and changed nothing else. The rest of the change from the 2026-11-30 result
(48 more allowlisted differences: TSRX spans, source maps) comes from compiler commits in
between, not from the inputs.
