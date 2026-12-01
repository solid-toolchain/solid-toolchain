# solid_lsp

`solid-lsp`: a Solid language server that runs **beside** the TypeScript server (tsgo, tsrs or
tsserver do the types; this server never does). It reports what the Solid compiler knows: its
rules (D6) and the cross-module rules with their fixes (D5), compile errors and warnings, and
hovers saying what the compiler decided about a JSX expression or an imported binding (D4's
facts, D8's summaries). It is the second consumer of the project host (`solid_project`,
ARCHITECTURE.md D10), after `solid-check`. The VS Code extension is
[`packages/vscode-solid`](../../packages/vscode-solid/README.md).

**Layer.** A binary (and a library for its tests) above the project layer: `solid_project` (the
store, the graph, the queries, `config`), `solid_resolve` (module resolution, packages'
summaries), `solid_compile` (the facts API, `.tsrx` analysis),
`solid_kernel` (diagnostics), `solid_syntax` and oxc's AST and scopes (per-request syntax
questions). Protocol: `lsp-server` and `lsp-types`; `ignore` for the walk; `crossbeam-channel`.
Nothing depends on it. Feature `tsrx` (default): `.tsrx` documents.

```text
client ── stdio ── lsp-server (reader/writer threads)
                        │
                main loop (server.rs): one thread owns
                  ├─ Project<NodeResolver> with Checks (solid_project, solid_resolve)
                  ├─ Packages: the packages' modules loaded for their summaries
                  ├─ open documents: the overlay over the disk state
                  ├─ last published diagnostics per file
                  └─ open .tsrx analyses (solid_compile::analyze, tsrx)
                        ▲ batches
                loader thread (loader.rs): walk + read the workspace
```

## Why `lsp-server`

`lsp-server` (rust-analyzer's scaffold, maintained in the rust-lang org) is a synchronous
message loop over crossbeam channels, with `lsp-types` for the protocol's types. The server's
state is one `Project` that every request reads and every edit mutates, and each operation is
well under a millisecond, so a single owner thread with no locks is the simplest correct
model: edits apply in order and a request always sees the edits before it. `tower-lsp-server`
(async, tokio) would put that state behind a mutex and add a runtime for no gain; its
concurrency only helps servers whose requests are slow, which is what the background loader
thread handles here.

## Usage

```sh
cargo build --release -p solid_lsp     # target/release/solid-lsp, speaks LSP over stdio
```

Settings (`initializationOptions` and `workspace/didChangeConfiguration`, the `solid` section or
an object holding it):

```json
{
  "rules": { "solid/prefer-for": "off", "solid/uncalled-signal": "error" },
  "diagnostics": { "workspace": false },
  "inlayHints": { "reactivity": false },
  "resolve": { "conditions": ["solid", "browser", "import", "module", "default"] }
}
```

Rules: the first workspace folder's `solid-check.json` (read by `solid_project::config`, as
`solid-check` reads it; watched and reread on change), then `rules` from the settings, which win
per rule. A configuration problem is shown as a warning and the defaults stand in. Resolution
(`solid_resolve`): the file's `resolve` section, then the settings' `resolve` fields over it
(`enabled`, `platform`, `conditions`, `packages`, `workspaceSources`; `"resolve": false` for
relative imports only); a change rebuilds the resolver and re-resolves every import.

## Features

- **Diagnostics** (`textDocument/publishDiagnostics`): every D6 rule, the cross-module rules
  (`solid/uncalled-signal`), compile errors and analysis warnings, with the rule id as the
  `code`, `source: "solid"`, positions in UTF-16, and for a cross-module rule the declaration
  it read in the other module as `relatedInformation` (`count` in `export const [count,
  setCount] = createSignal(0)`: "`count` is declared here as a signal"). Open documents by
  default; `diagnostics.workspace` publishes every project file's.
- **Code actions** from D5 suggestions: each suggestion of a diagnostic under the cursor as a
  `quickfix` (the first preferred); "Fix all `<rule>` problems in this file" when a rule has
  two or more fixable diagnostics there; `source.fixAll.solid` (for `editor.codeActionsOnSave`)
  applying the first fix of every diagnostic. Fixes are merged without overlap (a suggestion
  that clashes with an earlier one is left for the next round) and sent against the document's
  version.
- **Hover**, from the compiler's facts:
  - on a JSX expression: where it sits (`class` attribute of `<div>`, `when` prop of
    `<Show>`, child, spread, handler, ref), whether it is reactive and why (its reads:
    `props.kind` (member), `count()` (call)), how the compiled code evaluates it
    (`Static`, `Once`, `Effect`, `Getter`, `Memo`, `Handler`, `Ref`), and its folded value;
    "reactive, but evaluated once" flags the untracked case;
  - on a JSX tag: native element, component, built-in or fragment, its layout and the render
    plan's counts;
  - on an imported binding (a reference, the import itself, `ns.member`, a JSX tag): its D8
    kind at the end of its re-export chain (`total`: **signal**, exported as `count` by
    `./state.ts`, through `./index.ts`; `Button`: **component** through `./index.ts (export
    *)`), or why it has none (a package, unresolved, missing, ambiguous, a cycle);
  - on a top-level binding the module exports: its kind.
- **Inlay hints** (off by default, `inlayHints.reactivity`): `effect`, `getter`, `memo` or
  `once` after each reactive JSX expression.
- **`.tsrx`** documents (feature `tsrx`): compile errors and warnings and the same expression
  hovers, from the TSRX frontend's analysis. They are not in the store (no rules, no
  cross-module answers: the project host reads TSX/JSX/TS/JS).
- `solid/status` (a custom request): the store's size (`files`, and `packageModules` held for
  their summaries) and the server's timings.

## How it works

- **Overlay.** Open documents' texts are the store's texts; a closed document goes back to the
  disk state (its text on disk, or no file). Incremental sync (`TextDocumentSyncKind::
  INCREMENTAL`), UTF-16 positions (`document.rs`; lines end at `\n`, `\r\n`, `\r`).
- **Flush.** Edits land in the overlay as they arrive and reach the store when no message is
  waiting or before a request is answered, so a burst of keystrokes is one `Project::update`,
  and every request sees every edit before it.
- **Only what changed.** Each update's dirty set (after D8's summary cutoff) names the files
  whose diagnostics may have changed; each is converted and compared with what was last
  published, and only differences are sent. A body edit republishes at most the edited file;
  an export kind change reaches exactly the importers whose answers change.
- **Resolution.** `solid_resolve::NodeResolver`: relative imports against the store's files
  (the overlay included) then the disk, `tsconfig.json`/`jsconfig.json` `paths`, `package.json`
  `exports`/`imports` (default conditions `solid`, `browser`, `import`, `module`, `default`),
  workspace packages linked into `node_modules` mapped from their `dist/` to their sources.
- **Lazy load.** On `didOpen` the document goes into the store, then, level by level, what its
  imports resolve to and the store does not hold (`ModuleGraph::unloaded`, through
  `solid_resolve::Packages`): a workspace file is read from disk as a project file (one
  `update_many` per level), a `node_modules` package's module (or a file outside the workspace
  folders) is summarized without checks, following its re-exports; until its import closure is
  loaded: its first diagnostics include the cross-module rules across workspace files, and its
  packages are read in the flush right after (a second publication if they change anything).
  The background load's batches go through the same step, and packages nothing imports any
  more are dropped after an edit that removed edges (never on a body edit). The background loader walks and reads
  the workspace as `solid-check` does (`.gitignore`, hidden files, `node_modules` skipped) but
  only starts once the open documents have their first diagnostics (or after 300 ms with
  nothing open), so it never competes with them for the cores; it hands texts over in batches
  of 256 (each loaded in parallel between two messages), skipping files the store already
  holds. `SOLID_LSP_NO_BACKGROUND_LOAD=1` turns it off (tests).
- **Watching.** The server registers `workspace/didChangeWatchedFiles` for
  `**/*.{js,jsx,ts,tsx,tsrx}`, `**/solid-check.json` and `**/{package,tsconfig*,jsconfig*}.json`:
  a change to a closed file rereads it, a deletion removes it (a deleted directory, every file
  under it), the config file reloads the checks, a `package.json`/`tsconfig`/`jsconfig` change
  re-resolves the imports that read it (created or deleted: every import).

## Measured

codeimage (`bba0b86`, the whole monorepo, 1,222 files), Apple silicon, release, machine shared
with other builds (load average 10–30), two runs (`tests/measure.rs`, its doc comment has the
command), opening `apps/codeimage/src/pages/UnifiedEditor/shell/sections.tsx` (41 imports):

| Measure | Result |
| --- | ---: |
| First diagnostics of the opened file, from spawning the server | 44–48 ms |
| … in the server, from `initialized` (621 files loaded: the import closure) | 35–36 ms |
| Background load done, from `initialized` (1,222 files, and the packages' modules) | 153 ms |
| Keystroke (body edit), until the next request is answered (flush included) | 0.34 ms median, p90 ≤ 0.40 |
| Keystroke, the flush in the server (update, cross-module recheck, publication) | 0.28–0.29 ms median |
| Keystroke adding or removing a diagnostic, until the publication arrives | 0.33–0.34 ms median |
| Body edit of `src/i18n/index.ts` (116 importers) | 0.12–0.13 ms median |
| Export added to it | 0.22–0.25 ms median |
| Memory (RSS) after the load / at the end | 76–84 MB |

With module resolution (`solid_resolve`), measured against the server before it on the same
machine and run: the opened file's import closure grew from 91 to 621 files (aliases and
workspace packages now resolve), hence the first diagnostics (13 ms in the server before); the
background load also reads the packages' modules (57 ms before); keystrokes are unchanged
(0.33–0.34 ms before); a hub edit is 0.02 ms slower because the dirty walk visits a larger,
complete graph (unchanged with `"resolve": false`); memory 27 MB before.

Before the loader waited for the open documents, it competed with them: 30 ms in the server to
the first diagnostics (16 ms with no background load at all).

## Tests

`tests/protocol.rs` drives the binary over stdio with a small client (`tests/support`):
diagnostics with rule ids, positions and related information; an edit republishing only the
files it affects (and nothing when no diagnostic moves); an export kind change reaching the
importer, a body edit of the dependency publishing nothing, the closed file following
watched-file events and deletion; a quick fix applied by the client clearing its diagnostic,
"fix all" of a rule and `source.fixAll.solid`; hovers (an effect and its reads, a folded
constant, an imported signal through a renaming re-export, a component through `export *`,
a component's `onClick` prop against a native element's handler); the open document's import
closure loaded without the background load; rules from `solid-check.json`, the settings and a
watched change of the file; workspace diagnostics; inlay hints; UTF-16 incremental edits; a
`.tsrx` compile error and hover; a monorepo whose open document imports a workspace package
(through its `node_modules` link, `exports` into an unbuilt `dist/`) and a published package:
the closure loaded without the background load, `solid/uncalled-signal` through both with the
declarations as related information, hovers through the renaming re-export and the package's
`export *`, and a watched `package.json` edit re-resolving the import. Unit tests: positions,
URIs, settings (`resolve` over the file), the syntax lookups. `tests/measure.rs` (ignored) prints the numbers above for any project.
