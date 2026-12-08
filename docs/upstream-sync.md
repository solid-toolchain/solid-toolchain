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

**Behaviour.** `solid-diff --official` compares text. Whether an intended difference is also a
behaviour difference (or none) is `solid-equiv`'s question (`crates/solid_equiv/README.md`):

```sh
cargo run -p solid_equiv --release -- --official /tmp/official            # conformance + probes
cargo run -p solid_equiv --release -- --official /tmp/official --set corpus
```

It reports, per allowlist reason, how many of its inputs behave the same. Against 2.0.3 every
behaviour difference is on an allowlisted input and matches its reason (the README's table);
CI checks the list of them (`crates/solid_equiv/official-expected.tsv`). A new allowlist entry
should say whether behaviour changes; after re-recording the official run, review the new lines
of that file (`--record-expected`) before committing them.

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

## Sync point

Upstream reviewed through **solidjs/solid `caba92afb`** (`main`, 2026-12-01; previous sync point
5420b4a, the `@solidjs/compiler@2.0.3` release) and **solidjs/solid-vite-plugin `cbc6ce2`**
(`main`, unchanged since the 3.0.1 release this fork starts from). npm `latest` is still
`@solidjs/compiler` 2.0.3 and `@solidjs/vite-plugin` 3.0.1.

The 17 solidjs/solid commits since 5420b4a, each against what this compiler relies on (compile
output, diagnostics, options, the napi API and types, the Vite plugin, the runtime helpers the
output imports):

| commit | change | decision |
| --- | --- | --- |
| 46e665b, 162d46a, 50a4bfd, cc4b6cf, e0f2ad4, f7b6b9c, a3df43a, 510bb8d | `@solidjs/signals` internals (thin store engine, cleanup/transaction phases, hydration ref reads, keyed reconcile) | nothing to port: no compiler-facing export changes |
| 0b703b4 | `solid-js` exports the `NoFn` type | nothing to port: a type export; neither the output nor the typecheck projection names it |
| 01ecce0 | `dynamic()` with a string tag passes the tag to `spread()` as its `name` | already equivalent: the runtime now labels it as compiled `<tag {...props}>` already is; `spread`'s signature is unchanged |
| 91260dc, 8fa0476, caba92a | `@solidjs/web` server/client internals (Errored fallback in the shell, deferred-hydration node retention, entry `Link` headers) | nothing to port: no helper the output imports is renamed or re-signed |
| ad1f561, 395d24e, 3448597, bcbb86f | size caps, bench lane, a flaky-test gate | not compiler-facing |

`packages/compiler`, `packages/babel-plugin` and the root Cargo/pnpm manifests are byte-identical
between 5420b4a and caba92afb, so the official compiler at `main` is the published 2.0.3; nothing
was ported and the allowlist is unchanged.

**Inputs at `main`.** Nine `packages/web/test` specs changed and four were added
(`hydration/errored-nested-preflush-4287.spec.tsx`, `hydration/ref-snapshot-read-5232.spec.tsx`,
`server/entry-link-headers.spec.tsx`, `server/ssr-errored-nested-preflush-4287.spec.tsx`): the 13
paths the fork had ahead of the release. They are runtime suites that are compile inputs here, not
compiler fixtures. Re-vendored from caba92afb for a check only: 362,235 outcomes against the
official compiler, 40,818 different, **0 new** (34 more allowlisted differences, all on the four
new specs and under existing reasons: 18 oxc maps, 8 batch 2 step 9, 6 batch 1 step 18, 2 batch 4
step 19); `solid-diff` moved 884 of 98,500 snapshot outcomes, all on those 13 paths (their source
changed), and 0 corpus outcomes. They were **not** committed: `conformance/solid/` stays vendored
from the release the weekly job compares with, which would otherwise report the 13 paths as
changed inputs until the next release brings them in through the normal re-vendor.

## Behaviour notes (no upstream action)

- **`lowerShow` after a halted flush** (solid-equiv, 2026-12-01). In `dom-show-nested.tsx` a
  lowered `<Show>` in a `<For>` row updates its label on tick 1 where the kept component does
  not, once each build has hydrated its own HTML. Not a `<Show>` semantics difference: the same
  flush's root insert throws (a stub object inserted as a node), Solid 2.0.4 halts the reactive
  system (`REACTIVITY_HALTED`, "treat this as a crash") and drops the rest of the effect queue;
  the lowered rows' label inserts are queued before that insert, the component's after it.
  Without the throw both are equal, `when` going from one truthy value to another included (the
  lowering memoizes `!!when`, as the non-keyed component does). Upstream is the same: the
  official 2.0.3 compiler behaves exactly as this one with `lowerShow` on and off, and the Babel
  plugin (`@solidjs/babel-plugin` 2.0.3, `lower-show`) emits the same `memo(() => !!when)`
  ternary. Nothing to report or allowlist; pinned by the pairs `show-halt-effect-order` and
  `show-truthy-swap` (`crates/solid_equiv/README.md`).
- **An element inside `<template>` crashes the client build** (#286, 2026-12-08). The HTML parser
  puts a `<template>` element's children in its inert `content`, so the walk the compiler emits
  into them (`_el$.firstChild`) finds `null`, and the first property set, insert or event
  binding on such an element throws (`Cannot set properties of null (setting 'innerHTML')`,
  `… 'textContent'`); a hydrating client fails at the flush (`Cannot read properties of null
  (reading 'nodeName')`). SSR renders the markup. Upstream emits the same walk byte for byte:
  `@solidjs/babel-plugin` 2.0.3 and 2.0.4 and `@solidjs/compiler` 2.0.3 and 2.0.4, and
  solid-equiv finds 0 differences against both official compilers on Solid 2.0.4 (the same
  throws, in every scenario). This compiler matches it; a fix would be upstream's (walk
  `.content` instead). Pinned by the probe `crates/solid_diff/probes/dom-template-content-walk.tsx`
  (snapshot and the official solid-equiv run) and the parity case "elements inside a template
  element" (`packages/compiler/__tests__/parity-probes.test.js`).

## Recorded result

2026-12-01, `@solidjs/compiler` 2.0.3 (npm `latest`, solidjs/solid 5420b4a, the release whose
tag the conformance sync defaults to; its compiler is unchanged on `main` through caba92afb)
against this compiler (`main` after the solid-equiv fixes: the module-level `this` capture, the
allowlist's precise reasons) with `conformance/solid/` vendored from that release, on macOS arm64
(the official darwin-arm64 binding), in about 10 s:

| | outcomes |
| --- | ---: |
| compared (98,208 in-repo + 263,735 corpus) | 361,943 |
| identical in canonical form | 320,686 |
| different, all intended (allowlist) | 41,257 |
| **new divergence** | **0** |

By kind: 28,226 `map`, 11,941 `code`, 663 `our-error`, 371 `error-message`, 56
`upstream-error`. By input: 26,870 corpus (mostly maps), 8,134 `conformance/solid`, 6,062
probes, 191 refresh pass fixtures. `solid-diff` on the repo and corpus: 0 of 98,208 and 0 of
263,735 outcomes moved. (Against the result at 3a636e3, 40,784 different: the module-level
`this` capture fix accounts for 555 outcomes under its own entry, across 11 inputs, some of
which were identical before; the rest of the change comes from compiler commits in between,
not from upstream. The allowlist fix moved reasons only: the hex-integer entry no longer
matches the fuzz findings' comments, the TSRX built-in shadowing and unknown-`generate` entries
come before the TSRX-spans catch-all.)

By reason:

| outcomes | reason |
| ---: | --- |
| 28,226 | oxc 0.160 source maps |
| 7,014 | batch 4 step 19: dynamic dev output's DOM half as `generate: "dom"` |
| 895 | batch 1 step 18: dynamic mode suffixes only the helpers the DOM shares a name with |
| 687 | batch 1 step 1: TSRX keeps its spans without a source map |
| 555 | solid-equiv finding: a module-level `this` capture before the setup that reads it |
| 521 | oxc 0.160: integers as hex |
| 371 | batch 4 follow-up A: optional component refs Babel drops are a compile error |
| 265 | batch 1 step 2: TSRX built-in shadowing |
| 220 | batch 4 step 13: `import`/`export` outside the module top |
| 186 | batch 6 step 2: kept as written |
| 183 | batch 3 step 2: member tags that are not values; operand parentheses |
| 176 | batch 1 step 5 / batch 5: the first compile error in source order |
| 164 | batch 4: `<Show>` callbacks keep the component |
| 155 | batch 1 step 16: SSR statement temps |
| 142 | batch 4: `&&` with JSX in its left is not memoized |
| 130 | batch 4: objects with methods or accessors; handler objects |
| 126 | batch 7: static values by one rule in every mode |
| 102 | batch 5: `this` captures for roots in parameters |
| 101 | batch 4: static values follow scoping and source order |
| 99 | batch 2 step 7: bare `this` refs |
| 98 | batch 2 step 8: hole markers |
| 80 | batch 4: an unknown `generate` on TSRX |
| 66 | batch 3 step 3: folded text ends a run of holes |
| 62 | oxc 0.160: lone surrogates |
| 59 | oxc 0.160: a comment after a `case` label |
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
| 16 | batch 2 step 10: `hoistProps` generated globals |
| 11 | batch 4: an SSR `children` object written as it is |
| 11 | batch 5 C4: universal-this-tags.tsx in SSR |
| 11 | batch 5 C5a-b: JSX in a declaration pattern (SSR) |
| 10 | oxc 0.160: a comment before a conditional's alternate |
| 6 | a bare TSRX `@catch` binding's generated name |
| 3 | typecheck projection: the dynamic tag's helper from `dynamic()` |
| 2 | D9: a TSRX dynamic tag's SSR props through a shared constructor |
| 1 | batch 7: a component refresh hoist sees a later `const` |

Two classes were attributed by inspection rather than by a recorded comparison, because their
probes postdate the oxc bump: the comment after a `case` label (`refresh-signature-comments.tsx`;
reproduced: `transform` prints `case 1:` and the comment on the next line, `transformLazy` keeps
it on the line, so it is the printer) and the lone-surrogate probes
(`dom-attrs-lone-surrogate.tsx`, `source-names-prefixes.tsx`, and `lazy-edges.tsx`'s `lazy()`
module id).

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
