# Corpus gate

Real-world Solid code that every compiler change runs against. It catches what the hand-written
fixtures miss, and it is the contract for rebuilding the compiler: the rebuilt compiler must
produce the outputs recorded here.

## Pieces

| Path                          | What it holds                                                             |
| ----------------------------- | ------------------------------------------------------------------------- |
| `sources.json`                | Repositories under permissive licenses, each pinned to a commit           |
| `.cache/`                     | The fetched sources (ignored by git; third-party code is never committed) |
| `ledger/<source>.json`        | One line per file: a hash of each task's output, and the Babel verdicts   |
| `lib.js`                      | The tasks, hashing and comparison                                         |
| `../scripts/corpus.mjs`       | The command line                                                          |
| `../__tests__/corpus.test.js` | The native half of the gate inside `vitest`                               |
| `../benches/compile.rs`       | The performance gate, which also reads a sample of the corpus             |

## Commands

```sh
node scripts/corpus.mjs fetch                 # clone every source at its pinned commit
node scripts/corpus.mjs run                   # compare with the ledger; exit 1 when anything moved
node scripts/corpus.mjs run --no-babel        # native outputs only (seconds instead of minutes)
node scripts/corpus.mjs run --update          # accept the current outputs as the new ledger
node scripts/corpus.mjs show <source> <file> <task>
cargo bench --bench compile                   # wall time locally; CodSpeed counts instructions in CI
```

`run` needs a built binding (`pnpm run build`); the Babel verdicts use the published
`@solidjs/babel-plugin` from devDependencies.

## Tasks

| Task                          | What it runs                                                                                          |
| ----------------------------- | ----------------------------------------------------------------------------------------------------- |
| `jsx/<mode>`                  | `transform()` alone: dom, dom-hydratable, dom-hydratable-dev, ssr, ssr-hydratable, universal, dynamic |
| `lazy`, `refresh`             | One napi pass alone                                                                                   |
| `server-fn/server`, `/client` | `transformDirectives()` on files that contain `"use server"`                                          |
| `vite/client-dev`, `vite/ssr` | The chain `@solidjs/vite-plugin` runs today: lazy → refresh → transform, with source maps             |

## Reading the ledger

Each file maps to `"<cell> <cell> … | <babel verdicts>"`, one cell per task in the order of the
ledger's `tasks` list:

- `-`: the task does not apply to the file.
- `<hash>`: the output's hash. `vite/*` cells add `/<hash>` for the source maps.
- `E:<hash>`: the compiler threw; the hash covers the message.

The Babel verdicts are one character per `jsx/*` task, comparing with `@solidjs/babel-plugin`
under the same options:

| Verdict | Meaning                                            |
| ------- | -------------------------------------------------- |
| `=`     | identical output                                   |
| `~`     | identical after the parity harness's normalization |
| `D`     | different                                          |
| `O`     | only the native compiler throws                    |
| `B`     | only Babel throws                                  |
| `E`     | both throw                                         |

A changed hash or verdict fails the gate. When the change is intended, run with `--update` and
review the ledger diff: a verdict that moves from `D` to `~` is progress; the reverse is a
regression.

## A cache, not part of the project

`fetch` writes `.cache/CACHEDIR.TAG` ([the cache directory tag](https://bford.info/cachedir/)).
The lint rules' TypeScript coverage reads every JSON config of this repository to prove a
JavaScript file unchecked (`solid_resolve`'s `programs.rs`), and skips cache directories, a link
to one included: the corpus's configs (some set `checkJs`) are third-party test input, not this
repository's. Without the tag, `cargo test -p solid_diff --test checks` loses the coverage of the
repository's own `.js` fixtures (it writes the tag itself when the corpus is present). A `.cache`
fetched before the tag existed gets it on the next `fetch`.

## Adding a source

Add it to `sources.json` with its license and a pinned commit (`gh api repos/<owner>/<repo>`
gives both), then `fetch` and `run --update`. Only MIT, Apache-2.0, ISC, BSD or Unlicense code.

## Verdicts

`verdicts.tsv` is the ledger of audited verdicts on the lint rules' corpus reports (#391). The
delta gate (`crates/solid_diff/scripts/delta-gate.sh`, `crates/solid_diff/README.md`, "The delta
gate") reads every corpus report a change loses or gains against it:

- it **fails** when a change gains a report at a site the ledger marks `FALSE`, or gains a
  report the ledger has no row for in a rule that has `FALSE` rows (audit it first);
- it never fails on a lost report, a fix, or any other row;
- it prints, per rule and pass, how many `FALSE`, `TRUE`, `TRUE-P`, `UNSURE` and unaudited
  reports were lost and gained: a lost `FALSE` row is precision gained, a lost `TRUE` row is
  recall lost.

Every pass that checks the corpus is read against it: the compile host's passes and the typed
project pass (`typed-project`, `delta-gate.sh --only typed`: the corpus checked as projects with
the type layer, a job of its own in the workflow). One ledger serves them all: a key names a
site, not a pass. The section also counts, per pass, the base's reports that have no row.

Tab-separated, `#` lines are comments, then a header and one row per audited report:

| Column    | What it holds                                                                                   |
| --------- | ----------------------------------------------------------------------------------------------- |
| `rule`    | The rule's id (`solid/reactivity`)                                                             |
| `file`    | The source's name from `sources.json`, without the pinned commit, then the path in it          |
| `anchor`  | The report's text from its line's start to its span's end; white space normalized; 160 chars    |
| `verdict` | `FALSE`, `TRUE`, `TRUE-P` (true only under the props premise) or `UNSURE`                      |
| `fix`     | The offered fix's verdict: `SAFE`, `UNSAFE`, or empty (no fix, or not audited)                 |
| `cause`   | The root cause's tag of the audit (`R1`, `P1`, ...), or empty                                  |
| `note`    | Why, in a few words                                                                            |

**Why this key.** A line number moves on every corpus bump, and a source's commit is in every
path. The key is the rule, the file without the commit, and the anchor. The anchor starts at
the line, so it holds the report's context (`const Foo = ({ id }`, not `{ id }`). It ends at
the span's end, so it tells apart reports on lines with the same text: `SerovalViewer.tsx` has
25 `return (` reports with two verdicts. Two rows with one key are two reports of the same
text in one file. They must share a verdict, and every report at that key gets it. After a
corpus bump, the gate's section says how many rows the base still reports. A row it does not
report has been fixed (keep it: a change that brings the report back meets it), or the bump
changed its text (re-anchor it).

**Adding a verdict.** The gate's `### Corpus verdicts` section names each report it refuses
(`<source>@<commit>/<path>:<line>:<column>`). Find the report in the delta gate's artifact
(`delta-*.tsv`), or in a side's report (`SOLID_DIFF_CHECKS_REPORT`, `crates/solid_diff/tests/checks.rs`;
the typed pass's: `<dir>/reports/<commit>-<fingerprint>.typed.txt`).
Copy the text from the start of its line to the end of its `span`, collapse each run of white
space to one space, trim it, and keep the first 160 characters. Then add the row with its
verdict and evidence: a runtime pair in `solid_equiv` for a `FALSE`, as in the audit. The
gate refuses a ledger with a malformed row, or with two verdicts for one key.

The first rows come from the corpus false-positive audit of main 8d89f054a (2026-12-08):
every report of reactivity, components-return-once, prefer-for, style-prop and the small rules,
plus samples of no-destructure (with all 22 of devtools `icons.tsx`), no-unused-signal and
self-closing-comp. That is 242 rows, 78 of them `FALSE`. The reproducers are on branch
`audit/corpus-fps` (efcf72e36).

The ledger-complete audit of main 18b3652fb (2026-12-09) gave every corpus report of main a
row: 185 more (the rest of no-destructure, no-unused-signal and self-closing-comp, and a row for
each extra report of a key), 427 in all, 93 of them `FALSE`. Its reproducers and runtime pairs
are on branch `audit/ledger-complete` (`audit/ledger-complete/twins/`,
`crates/solid_equiv/pairs/audit-*`).

The corpus false-negative audit of main 84021153a (2026-12-09) ran the typed project pass. It
adds the 15 reports only that pass makes, all `TRUE`: no-innerhtml ×10 (its TS2322 gate needs
the type layer) and prefer-for ×5 (receivers the type layer grants). Their notes end in
`(FN audit 84021153a)`; the write-up is `reviews/opus-corpus-fn-audit.md`. 442 rows in all.
