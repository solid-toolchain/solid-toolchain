# solid_lsp

`solid-lsp`: a Solid language server that runs **beside** the TypeScript server (tsgo, tsrs or
tsserver report the type errors; this server never does, though its rules ask tsrs's API, in
process, what the compiler's facts cannot decide: ARCHITECTURE.md D12). It reports what the Solid compiler knows: its
rules (D6) and the cross-module rules with their fixes (D5), compile errors and warnings, and
hovers saying what the compiler decided about a JSX expression or an imported binding (D4's
facts, D8's summaries). It is the second consumer of the project host (`solid_project`,
ARCHITECTURE.md D10), after `solid-check`. The VS Code extension is
[`packages/vscode-solid`](../../packages/vscode-solid/README.md).

**Layer.** A binary (and a library for its tests) above the project layer: `solid_project` (the
store, the graph, the queries, `config`), `solid_resolve` (module resolution, packages'
summaries), `solid_compile` (the facts API), `solid_frontend` (a file's load for the
per-request syntax questions, whatever its language),
`solid_kernel` (diagnostics), `solid_syntax` and oxc's AST and scopes (per-request syntax
questions). Protocol: `lsp-server` and `lsp-types`; `ignore` for the walk; `crossbeam-channel`.
Nothing in the main workspace depends on it. Feature `tsrx` (default, `solid_project/tsrx`):
`.tsrx` files in the store like any other. The type layer (`solid_types`' oracle, on a worker
thread, `types.rs`) answers through whatever the binary links: tsrs, in the types workspace
(`tools/types`, its own `Cargo.lock`, ARCHITECTURE.md D12), whose `solid_typed` builds the
`solid-lsp` to use (`solid_types_tsrs::link()`, then `solid_lsp::main`). This crate's own
binary links none (the facts alone), so tsrs's exact pins never resolve the compiler's
dependencies.

```text
client ── stdio ── lsp-server (reader/writer threads)
                        │
                main loop (server.rs): one thread owns
                  ├─ Project<NodeResolver> with Checks (solid_project, solid_resolve)
                  ├─ Packages: the packages' modules loaded for their summaries
                  ├─ open documents: the overlay over the disk state
                  └─ last published diagnostics per file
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
# tools/types/target/release/solid-lsp, with the type layer; speaks LSP over stdio
cargo build --release --manifest-path tools/types/Cargo.toml --bin solid-lsp
cargo build --release -p solid_lsp     # target/release/solid-lsp, without the type layer
```

Settings (`initializationOptions` and `workspace/didChangeConfiguration`, the `solid` section or
an object holding it):

```json
{
  "extends": "solid/v2",
  "rules": { "solid/prefer-for": "off", "solid/no-accessor-as-prop": "error" },
  "diagnostics": { "workspace": false, "tsrxCompileErrors": false },
  "inlayHints": { "reactivity": false },
  "resolve": { "conditions": ["solid", "browser", "import", "module", "default"] },
  "cache": true,
  "types": true,
  "typescript": { "inferredCheckJs": false }
}
```

`typescript.inferredCheckJs`: whether the editor's TypeScript checks a JavaScript file no
`tsconfig.json` or `jsconfig.json` holds (its inferred project's `checkJs`, VS Code's
`js/ts.implicitProjectConfig.checkJs`: an editor setting, in no file of the workspace). The
server also reads it from a `js/ts` or `javascript` section sent beside `solid`
(`implicitProjectConfig.checkJs`), which is how the VS Code extension sends it. It is part of
the coverage fact (`solid_project::InferredProject`): with it on, TypeScript reports in such a
file, so the rules that report only where TypeScript does not check are silent there; not
said, the coverage of such a file is unknown and they are silent too (never the same error
twice). A file a config holds is that config's project's whatever the editor infers.

Rules: the first workspace folder's `solid-check.json` (read by `solid_project::config`, as
`solid-check` reads it; watched and reread on change), then the settings: `extends`
(eslint-plugin-solid's presets, a name or an array of them) replaces the file's presets, and
`rules` (`"off"`/`"warn"`/`"error"`, `0`/`1`/`2` or `[level, options]`) win per rule. With
neither file nor settings, `solid/v2-strict` (so `no-destructure`, `prefer-for`,
`no-react-specific-props` and `no-accessor-as-prop` are errors). A configuration problem, or an
option no rule reads, is shown as a warning and the defaults stand in. Resolution
(`solid_resolve`): the file's `resolve` section, then the settings' `resolve` fields over it
(`enabled`, `platform`, `conditions`, `packages`, `workspaceSources`; `"resolve": false` for
relative imports only); a change rebuilds the resolver and re-resolves every import. What the
project builds: the settings' `render` fields (`solid-check.json`'s `render` object) and
`serverDirective` over the file's, both over what the first folder's Vite config proves of
Solid's compiles, for that folder's modules only (another folder's keep the file, the settings
and the defaults; an unignored `dist/` or other bundle importing `vite` turns it off) (read as `solid-check` reads it: `solid_project::builds::compile`; reread when
a config of Vite or Vitest, a `package.json`, a workspace's marker, an ignore file or code
naming Vite in the folder changes, as a second app or a programmatic build withdraws it, and
checked again only when what it gives changed; not when a directory is moved in whole, a
directory above the folder changes, or the installed plugin does). `cache`
(default `true`): the persistent cache (`solid_cache`, the first workspace folder's pack under
`node_modules/.cache/solid-check` or the platform's cache directory, `SOLID_CHECK_CACHE_DIR`
over both), shared with `solid-check`; `false` neither reads nor writes it. `types` (default
`true`, or `{ "enabled": false }`): the type pass (below); `false` publishes the compiler's
facts alone.

## Features

- **Diagnostics** (`textDocument/publishDiagnostics`): every D6 rule, the cross-module rules
  (`solid/no-accessor-as-prop`), compile errors and analysis warnings, with the rule id as the
  `code`, `source: "solid"`, positions in UTF-16, and for a cross-module rule the declaration
  it read in the other module as `relatedInformation` (`count` in `export const [count,
  setCount] = createSignal(0)`: "`count` is declared here as a signal"). Open documents by
  default; `diagnostics.workspace` publishes every project file's. A `.tsrx` file's compile
  errors are not published by default: the `.tsrx` content mapper (`solid-tsrx-mapper`, through
  TypeScript) already reports exactly the compiler's error, so it would show twice;
  `diagnostics.tsrxCompileErrors` publishes them (for an editor without the mapper). Rule
  diagnostics are published either way.
- **Code actions** from D5 suggestions: each suggestion of a diagnostic under the cursor as a
  `quickfix` (the first preferred); "Fix all `<rule>` problems in this file" when a rule has
  two or more fixable diagnostics there; `source.fixAll.solid` (for `editor.codeActionsOnSave`)
  applying the first fix of every diagnostic. Fixes are merged without overlap (a suggestion
  that clashes with an earlier one is left for the next round) and sent against the document's
  version. A `.tsrx` fix is offered only once the edited file loads again as TSRX (D11), and
  that check (a lowering per fix) is made when an action shows the fix, not on an edit
  (`Project::set_fix_checks_on_request`; the verdicts kept for the document's version): listing
  the actions checks the fixes of the diagnostics in the range, and for a client that resolves
  an action's `edit` (`codeAction/resolve`, VS Code) a "fix all" action carries its document
  version and rule instead, its fixes checked when it is chosen (an action of an older version
  resolves to no edit). Without resolve support a "fix all" is checked when listed. On a 23 KB
  `.tsrx` file with 120 fixable `reactivity` warnings (release, medians): a keystroke 367 →
  3.6 ms, the first diagnostics on open about 400 → under 30 ms, the actions at a diagnostic after an edit
  3.1 ms (0.06 ms asked again), a "fix all" resolved 36 ms (120 reloads on every core);
  codeimage's `.tsx` unchanged (a keystroke 0.34 ms, code actions 0.05 ms).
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
- **Rename** (`textDocument/prepareRename`, `textDocument/rename`), for one case only: a `.tsrx`
  binding a shorthand attribute reads (*Rename*, below). Everywhere else the answer is `null`
  and TypeScript's rename stands; `textDocument/references` is not offered at all.
- **`.tsrx`** files (feature `tsrx`) are files of the store like any other (ARCHITECTURE.md
  D11): opened, walked in the background and loaded as imports; the D6 rules and the
  cross-module rules (with their related declaration), their fixes as code actions, hovers
  (facts from `Project::analysis`, an import's kind through the store), inlay hints. Nothing
  is reported, hovered or hinted on code the front end generated (`Project::is_generated_span`:
  a `@switch` case's `<Match>`), and its copies of an authored expression give one diagnostic
  and one hint.
- **Per-version syntax.** What a hover on a binding reads of a file's syntax (the binding under
  the cursor, the import it comes from, through the module's one import table,
  `solid_semantic::Imports`, in its view that keeps type-only imports, `Imports::declared`) and where a module declares each export (a cross-module
  diagnostic's related information) is one table per text (`syntax::Bindings`, one load: for a
  `.tsrx` file, one lowering), kept by an open document until its next change; asking again
  answers from it. A file not open builds it per request. `solid/status` counts the tables
  built (`bindingTables`).
- **Type-refined diagnostics** (D12, `types`): the facts' diagnostics are published first;
  then a type pass answers what the rules asked (a custom primitive's or a library's accessor
  set bare as an attribute, reported with its `name()` fix; a `.map` proven not an array's,
  dropped; a read made once of a proven accessor) and republishes only the files whose
  diagnostics the answers change. Open documents first: their questions are asked alone,
  during the background load once their import closures are loaded, the other files'
  afterwards and only with `diagnostics.workspace` (otherwise when opened). `.tsrx`
  documents too, in a project whose `tsconfig` maps `.tsrx` (`contentMappers`): the type layer
  serves the content mapper in process. If the type layer is missing or fails, one
  `window/showMessage` says so and the facts' diagnostics stand. One more says so, once per
  session, when what TypeScript checks cannot be known (no repository bounds the workspace's
  configs, a repository inside another one, or a folder opened through a symbolic link:
  `solid-check`'s "Degraded projects"), and one when a program reads a file the server does not
  hold, whose edits it never hears (#148).
- `solid/status` (a custom request): the store's size (`files`, and `packageModules` held for
  their summaries), the server's timings, and the type pass (`types`: enabled, started,
  passes, in flight, wanted, questions, from the cache, skipped by the declaration cutoff,
  `background` (files waiting behind the open documents), `backgroundBatches`, `firstBatch`
  (the paths the first batch asked), `firstRefinedMs`, `lastPassMs`, `lastReplyMs`,
  `closuresLoadedMs`: the main thread's time loading the open documents' closures ahead).

## Rename

The TypeScript server beside this one (tsgo or tsrs, with the `.tsrx` content mapper,
`packages/tsrx-mapper`) already renames and finds references across `.ts`, `.tsx` and `.tsrx`,
so this server offers neither where TypeScript is right, and VS Code takes one rename provider's
answer (the first that accepts `prepareRename`): two servers both accepting would make the
result depend on their order. Measured with tsgo 7.1.0-beta and tsrs 7.1.0-beta.tsrs6
(`packages/vscode-solid/test/rename-compare.mjs`, every identifier of a mixed project asked of
both servers):

| Case | TypeScript | Here |
| --- | --- | --- |
| A component renamed at its JSX tag, its closing tag, in `.tsx` and `.tsrx`, through `export *` | right (`Button as Btn` at a use site, every importer from the declaration) | nothing |
| A prop across component boundaries (`label` in `<Button label>`, the props type, `props.label`; `.tsx` ↔ `.tsrx`) | right | nothing |
| A signal through a renaming re-export (`export { count as total }`) | right (the alias kept) | nothing |
| `@for` item and `index`, `@catch` bindings, a `@switch` discriminant read once per case, `@if` tests | right (one edit per authored identifier) | nothing |
| References of all the above | right (the shorthand `{x}` once) | nothing |
| A dynamic tag's closing expression `</{props.as}>` | missed (the closing tag was generated): the rename broke the file | fixed in the mapper: the projection copies the closing expression (`__tsrx_closing={...}`), so TypeScript renames, finds and hovers it |
| A binding a shorthand attribute reads (`const title`; `<input {title} />`) | wrote `<input {label} />`: the attribute renamed too | **this server**: `<input title={label} />` |
| A prop passed as a shorthand (`<Button {label}>`, renamed from `Button`'s props) | wrote `{text}`: the value rebound | nothing written into the shorthand (its name is a navigation-only alias); the stale `label` stays a type error there |
| An exported binding a shorthand reads (`export const heading`; `<h1 {heading} />`) | writes `{renamed}` | left to TypeScript: renaming an export is cross-file, TypeScript's own (a known gap) |
| "Where is this signal read reactively" | n/a | not offered: hovers and inlay hints already show each expression's reads and evaluation (D4) |

*What is answered here.* `solid_frontend::rename::renamable` decides, on the lowered `.tsrx` tree
(scoping by `oxc_semantic`, the origin table, `solid_tsrx::spelling`): a binding a shorthand
attribute reads, declared in the file (an import included) and not exported by name, with one
declaration and every occurrence an authored identifier. Its rename is written in TSRX's
spelling: a shorthand attribute `title={label}`, a shorthand property or binding
`{ title: label }`, an import `title as label` (TypeScript's own convention at a use site), and
in a dynamic tag's closing expression too. The content mapper reads the same function (the
projection's verdict keeps the tree it lowers, `solid_tsrx::check_with_origin`) and strips the
rename feature from those occurrences (and the character on each side: tsrs maps a position to
every segment holding it, ends included), so TypeScript declines `prepareRename` exactly there;
`solid_tsrx_typecheck/tests/renames.rs` holds the two answers equal over every `.tsrx` input.
The answer is kept per document version like the hover table (`renameTables` in `solid/status`);
a `.ts`/`.tsx` file answers `null` without loading anything, and the VS Code client does not even
ask (`packages/vscode-solid`). A new name that is not an identifier, or is reserved, is an error.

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
  Lazy (`ResolveOptions::lazy`): a non-relative import is worked out only when a question
  steps through it, a cross-module rule's resolution or a hover.
- **Load on demand.** On `didOpen` the document goes into the store, then what its relative
  imports name and the store does not hold (`ModuleGraph::unloaded`), level by level, a
  workspace file read from disk as a project file (one `update_many` per level); then what the
  cross-module rules' resolutions step through (`solid_resolve::Packages::load_lazy`): their
  deferred imports worked out, a workspace file they reach loaded as a project file, a
  `node_modules` package's module (or a file outside the workspace folders) summarized without
  checks, following the re-exports the rule follows. All before the first publication, which
  is complete (no second one for packages). A hover on an imported binding works out and reads
  what its answer needs the same way (`Packages::resolve_import`). The background load's
  batches go through the same step, and packages no project file reaches any more are dropped
  after an edit that removed edges (never on a body edit).
- **Persistent cache.** Batch loads (an open document's closure, the background load, a
  configuration change) take an unchanged file's results from the pack read at start; the pack
  is written on a background thread when the background load ends, and at exit. Keystrokes
  never touch it. The background loader walks and reads
  the workspace as `solid-check` does (`.gitignore`, hidden files, `node_modules` skipped; a
  file whose metadata is unchanged since its text was last read is handed over by digest, not
  read: `solid_cache::DiskCache::contents`, and read later only if something needs its text,
  such as a diagnostic to publish; an open document's text is always the editor's) but
  only starts once the open documents have their first diagnostics (or after 300 ms with
  nothing open), so it never competes with them for the cores; it hands texts over in batches
  of 256 (each loaded in parallel between two messages), skipping files the store already
  holds. `SOLID_LSP_NO_BACKGROUND_LOAD=1` turns it off (tests).
- **Watching.** Where the first folder has a Vite config, the server also watches what the
  settings it may prove are read from (its repository, the directories above it, the installed
  plugin) itself, as `solid-check --watch` does: the client's watchers do not reach them.
  The server registers `workspace/didChangeWatchedFiles` for
  `**/*.{js,jsx,ts,tsx,tsrx}`, `**/solid-check.json`, `**/*.json`, the other files the
  coverage fact reads (`**/*.{jsonc,json5}`, `**/{tsconfig,jsconfig}*`) and its markers
  (`pnpm-workspace.yaml`, `lerna.json`, ignore files, `CACHEDIR.TAG`), and every creation and
  removal (`**/*`, for a directory moved in or out: one event, for the directory). The coverage
  is decided again on an event that can change it (`Resolver::reads_config`), not on a JSON
  write that says nothing (a build's output):
  a change to a closed file rereads it, a deletion removes it (a deleted directory, every file
  under it), the config file reloads the checks, a `package.json`/`tsconfig`/`jsconfig` change
  re-resolves the imports that read it (created or deleted: every import).

- **Type pass** (`types.rs`). After a flush, if a file's questions wait for answers, a pass is
  scheduled 60 ms after the edits pause (at once after a `didOpen`). The main thread plans it
  (`Project::types_wanted`, then `Project::type_plan_files`: answers the disk cache holds are
  applied at once; the rest is one batch with the open documents' texts as overlays) and
  hands it to the worker thread that owns the type layer (`solid_types::TsrsOracle`, its tsrs
  session created when first needed); one batch is in flight at a time.
- **Open documents first.** A pass asks the open documents' questions alone whenever one of
  them waits; the other files that wait are kept aside and asked 32 files a batch once none
  does, only with `diagnostics.workspace` (a closed file's answers are otherwise never shown;
  opening it asks). An answer records its file's import closure, which must be whole (the
  invalidation below relies on it), so during the background load a pass first loads the open
  documents' closures (`load_open_closures`: their deferred imports worked out, the workspace
  files their imports of every kind name loaded, type-only ones included, until nothing
  changes) and asks the open documents alone; the files the load brings later are none of
  the closures', so the answers stand. The other files wait for the load's end. As soon as an
  open document's facts ask something, the worker opens the session and a snapshot with the
  open documents (tsrs builds their programs, most of the first batch's time) and a thread
  hashes the environment (a parallel walk; the main thread never waits for it: a pass that
  finds it computing runs again 2 ms later). A script's first load does not stale every
  answer (only its edit does). A file's
  first load is not sent to tsrs as a change (it reads the same disk); a watched change is.
  A closed file whose answers an edit made stale, asked after the batch that carried the
  edit, asks again in full (nothing can compare the edited file's declarations any more). The reply is applied on the main thread
  (`Project::apply_types`, which drops answers to a text edited since) and the files whose
  diagnostics changed are published. An edit carries the answers of the code it did not touch
  (shifted with the text) until the file asks again, so typed diagnostics do not flicker; an
  edit of a dependency asks again only when its declaration emit changed. The environment
  (configurations, lockfile, `.d.ts` files, the set of source files: watched, lockfiles
  included) is hashed on the first pass and again after one of them changes.

## Measured

With the type layer (D12), codeimage, the same file opened, no cache, types on against
`"types": false`, interleaved, the range of the medians over 8 rounds (load average 7–24):

| Measure | Types on | Types off |
| --- | ---: | ---: |
| First diagnostics (the facts), from `initialized` | 15.0–16.4 ms | 14.7–15.6 ms |
| Type-refined diagnostics, from `initialized` | 409–431 ms (745 questions in 137 files; tsrs builds codeimage's program) | – |
| Keystroke (body edit), until the next request is answered | 0.35–0.38 ms | 0.35–0.39 ms |
| Keystroke, the flush in the server | 0.30–0.32 ms | 0.29–0.31 ms |
| Keystroke adding or removing a diagnostic, until published | 0.35–0.39 ms | 0.35–0.40 ms |
| Body edit of `src/i18n/index.ts`; export added to it | 0.13–0.17; 0.42–0.52 ms | 0.11–0.13; 0.38–0.43 ms |
| An edit's type pass on the worker | 24–25 ms | – |
| From an edit until its type pass is done (60 ms debounce included) | 85–86 ms | – |
| Memory (RSS) after the type pass | 245 MB | 39 MB |

Keystrokes wait for nothing of the type layer (a worker thread, after the debounce). The hub
edits' remainder is the graph the type pass completes (closures' deferred imports resolved:
an export change reaches 182 real importers instead of 126), as with `--eager-packages`
(ARCHITECTURE.md D12).

Before the type layer:

codeimage (`bba0b86`, the whole monorepo, 1,222 files), Apple silicon, release, 7 rounds
interleaved with the server before lazy resolution, medians, load average 4–15
(`tests/measure.rs`, its doc comment has the command), opening
`apps/codeimage/src/pages/UnifiedEditor/shell/sections.tsx` (41 imports), with an empty cache
directory (cold) and a warm one:

| Measure | Cold | Warm | Before |
| --- | ---: | ---: | ---: |
| First diagnostics of the opened file, from spawning the server | 7.3 ms | 6.2 ms | 33.3 ms |
| … in the server, from `initialized` | 5.3 ms | 4.2 ms | 31.3 ms |
| Files in the store then | 47 | 47 | 621 |
| Background load done, from `initialized` (1,222 files) | 64 ms | 56 ms | 164 ms |
| Keystroke (body edit), until the next request is answered (flush included) | 0.33 ms, p90 0.38 | 0.34 ms, p90 0.46 | 0.34 ms, p90 0.40 |
| Keystroke, the flush in the server (update, cross-module recheck, publication) | 0.28 ms | 0.28 ms | 0.29 ms |
| Keystroke adding or removing a diagnostic, until the publication arrives | 0.34 ms | 0.34 ms | 0.33 ms |
| Body edit of `src/i18n/index.ts` (116 importers) | 0.11 ms | 0.12 ms | 0.12 ms |
| Export added to it | 0.22 ms | 0.22 ms | 0.23 ms |
| Memory (RSS) after the load | 32 MB | 28 MB | 90 MB |

Since the background load hands unchanged files over by digest (ARCHITECTURE.md D10, *Warm
runs without reading every file*; 7 interleaved rounds, medians, load average 10–21): warm, the
background load is done 30.1 ms after `initialized` against 49.2 with the build before, with
20.8 MB resident against 26.8 (no text kept for the 1,029 files it adds, none read); first
diagnostics 4.0 against 4.3 ms; cold 52.5 against 58.8 ms; keystrokes and hub edits unchanged
(0.34–0.35 ms until answered, 0.29 ms flush, 0.11 and 0.22 ms).

Before module resolution the first diagnostics took 13 ms (91 files loaded) and 27 MB. The
first diagnostics are complete now (the package modules a rule needs are read before them; no
second publication), and keystrokes do not change: they never touch the cache.

With `.tsrx` files in the store (D11 part 2), against the build before, cold, 10 interleaved
rounds, medians (best): first diagnostics 4.75 ms from `initialized` (4.6) against 4.65 (4.5),
6.4 ms from spawn against 6.3; the background load 53.9 ms against 53.0; keystrokes and hub
edits unchanged (0.35 ms, 0.11 and 0.21–0.25 ms both). Resident memory varies with the threads'
arenas (27–31 MB either build; a one-thread `solid-check` of the same tree: 24.4–25.4 MB
both).

A hover on an import, 200 in a row on one version (release, three interleaved runs, load
average about 24, medians): in a 16.6 KB `.tsrx` file (40 components with `@switch`, `@for`,
`@if`), 10.0 ms each before the per-version table (one lowering each) against 0.04 ms after,
the first hover (which also builds the analysis) 20.7 ms both; in a 447-byte one, 0.12 ms
against 0.03; in the 15.9 KB `.tsx` equivalent, 0.14 ms against 0.05, the first 0.8 ms
both.

Open documents first (ARCHITECTURE.md D12), codeimage, `sections.tsx` opened, no cache, the
build before against this one, interleaved, 6 rounds: the range and the median of the rounds
(each keystroke row a round's median; load average 26–29, so the outliers are other
processes'):

| Measure | Before | Open documents first |
| --- | ---: | ---: |
| First diagnostics (the facts), from `initialized` | 4.6–7.4 ms (4.9) | 4.5–13.6 ms (4.8) |
| Type-refined diagnostics of the open document, from `initialized` | 244–274 ms (254) | 107–196 ms (117) |
| Questions asked, files (without `diagnostics.workspace`) | 24 in 21 | 1 in 1 |
| Background load done, from `initialized` | 51–58 ms (54) | 90–125 ms (95) |
| Keystroke (body edit), until the next request is answered | 0.33–0.66 ms (0.34) | 0.33–0.91 ms (0.34) |
| Keystroke, the flush in the server | 0.28–0.42 ms (0.29) | 0.28–0.78 ms (0.29) |
| From an edit until its type passes are done (60 ms debounce included) | 82–87 ms (84) | 64–80 ms (66) |
| An edit's type pass on the worker | 21.6–25.9 ms (22.7) | 3.4–17.8 ms (4.8) |
| Memory (RSS) after the first type pass | 217–219 MB | 178–180 MB |
| With `diagnostics.workspace`: type-refined diagnostics of the open document | 245–309 ms (249) | 106–129 ms (115) |
| … every file's questions answered (24 in 21 files), from `initialized` | 245–309 ms (249, one batch) | 143–171 ms (156) |

The worker's time for the first batch is the app's program (tsrs's), the same whatever is
asked; it now overlaps the background load. An edit's pass asks the edited document alone
(its two closed importers on codeimage are asked only with `diagnostics.workspace`, in a
background batch after it: 0.5–0.6 ms, against the 22 ms the declaration emits took); the hub
edits are unchanged (0.10–0.16 and 0.15–0.21 ms against 0.10–0.13 and 0.16–0.19). The final published diagnostics are identical
(with and without `diagnostics.workspace`, and the facts alone), and so is every one of the 24
answers. The background load ends later because tsrs builds the program on the same cores at
the same time.

Closures loaded ahead (ARCHITECTURE.md D12, *Closures loaded ahead*): on a workspace whose
background load takes longer than the open document's program, the corpus as one workspace
(5,392 files), the build before against this one, 6 interleaved rounds, best–median (load
average about 40):

| Measure | Before | Closures ahead |
| --- | ---: | ---: |
| Type-refined diagnostics, from `initialized`: ark-solid `date-picker/tests/basic.tsx` | 266–329 ms | 159–198 ms |
| … tanstack `examples/solid/kitchen-sink/src/main.tsx` | 245–254 ms | 138–145 ms |
| Background load done (ark; tanstack) | 263–325; 243–252 ms | 272–286; 252–257 ms |
| RSS after the load (ark; tanstack) | 142–144; 100–102 MB | 142–143; 99–102 MB |
| Keystroke until answered (ark; tanstack) | 0.08–0.15; 0.33–0.35 ms | 0.08–0.11; 0.33–0.36 ms |
| An edit's type pass on the worker (ark; tanstack) | 2.8–3.4; 1.2 ms | 2.7–3.1; 1.1–1.3 ms |

On codeimage (`sections.tsx`, its load ends before the program is built) nothing moves:
type-refined 76–79 against 79–82 ms, the load done 79–83 against 73–76, keystrokes 0.35 ms,
104 MB. Each open document is asked once, with the closure the whole store gives.

Rename (`tests/measure.rs`, `SOLID_LSP_BENCH_TSRX`), codeimage (`bba0b86`, `sections.tsx` opened)
with a generated 22 KB `.tsrx` file added (40 components, 120 shorthand attributes, `@if`,
`@for`, `@switch`), release, 4 rounds against origin/main's build interleaved, load average
15–18: `prepareRename` at each of the 2,709 identifiers of `sections.tsx` 0.03–0.04 ms median
(p90 0.04–0.06; `null` with no load); on the `.tsrx` file the first request 11.9–14.8 ms (one
lowering and the scoping: the version's table), then 0.04–0.05 ms median at each of its 2,685
identifiers (320 answered here), `rename` 0.05–0.07 ms, the first request after an edit
26.6–29.1 ms (the edit's flush, where the store lowers the file again, and the new table:
two lowerings of 22 KB). Keystrokes, hub edits, the first diagnostics and the background load are unchanged
against origin/main (medians 0.36–0.58 ms against 0.35–0.55, flush 0.31–0.63 against
0.30–0.47, hub 0.14–0.21 / 0.23–0.30 against 0.12–0.19 / 0.21–0.29 ms: the same ranges).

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
`.tsrx` rename (every occurrence of a shorthand-bound binding accepted, UTF-16 columns after
a non-ASCII character, an import, the edits written as TSRX, `null` for a prop, an `@for` item,
a member, a `.tsx` file, an invalid name refused, one table per version); a
`.tsrx` document checked like any file (an imported signal with its declaration, a `@switch`
discriminant's diagnostic once, its code action applied, hovers on an attribute and an import,
none on a generated `<Match>`, inlay hints without repeats, a compile error, repeated hovers on an import building no second
table); a `.tsrx` document's fixes checked only when a code action shows them (no reload on an
edit, one for the range's fix, the rest when a "fix all" is resolved, none twice for a version,
`source.fixAll.solid` the same edit, an action of an older version resolving to no edit); a monorepo whose open document imports a workspace package
(through its `node_modules` link, `exports` into an unbuilt `dist/`) and a published package:
the closure loaded without the background load, `solid/no-accessor-as-prop` through both with the
declarations as related information, hovers through the renaming re-export and the package's
`export *`, a hover reading a package module no rule needed, and a watched `package.json`
edit re-resolving the import; a warm cache (a session publishing what a cache-off session
publishes, every background-loaded file a hit and none read, an unsaved buffer over a file
the background load did not read, files changed on disk between sessions the misses, one of
them of the same size with its modification time put back, and workspace diagnostics over
unread files); the type pass (`cfg(feature = "types")`: compiled by the types workspace's `solid_typed`, which
runs `tests/protocol.rs` and `tests/measure.rs` against its binary; a scratch project with a minimal `solid-js` type
package): the facts' diagnostics first, then the type-refined one with its fix, an edit above
it carrying it without a publication that drops it, and the setting turned off returning to
the facts; `"types": false` from the start running no pass; open documents first (with
`diagnostics.workspace`, the first batch asking the open document alone and its refined
diagnostic published before the other file's, which a background batch asks; a dependency's
declaration change reaching both, the closed file asking again in full; without it, the
closed file never asked until opened, then asked and published); during a background load
held back (`SOLID_LSP_BACKGROUND_DELAY_MS`), an open document whose closure goes through a
deferred `paths` alias and a relative import below it typed before the load ends, asked once,
and published as a whole store publishes it; a `.tsrx` document in a project that maps
`.tsrx` typed through the content mapper served in process). Unit tests: positions,
URIs, settings (`resolve` over the file), the syntax lookups (the per-version table answering as
a load per request did, at every word boundary of the repository's `.tsrx` probes and
fixtures). `tests/measure.rs` (ignored) prints the numbers above for any project
(`SOLID_LSP_BENCH_BIN` measures another build with the same client,
`SOLID_LSP_BENCH_SETTINGS` passes settings: `{"types": false}` to compare).
