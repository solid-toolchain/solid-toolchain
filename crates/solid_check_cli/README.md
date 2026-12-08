# solid_check_cli

`solid-check`: checks a whole project with the compiler's rules (D6) and the cross-module rules,
over the project host (`solid_project`, ARCHITECTURE.md D10). The first consumer of the host:
it loads the project once, prints every file's diagnostics, and with `--watch` keeps the same
store fed by file-system events.

**Layer.** A binary above the project layer: it depends on `solid_project` (the store, the
graph, the cross-module rules), `solid_resolve` (module resolution and the packages' summaries),
`solid_compile` (the rule list), `solid_kernel` (diagnostics,
line/column rendering) and `solid_types` (the type layer's oracle, D12), plus `ignore` (the
walk), `notify` (watch) and `serde_json`. A library (`solid_check_cli::main`) and the binary
over it. Nothing in the main workspace depends on it.

**Two builds.** tsrs, which answers the type questions, lives in the types workspace
(`tools/types`, its own `Cargo.lock`, ARCHITECTURE.md D12) so its exact pins never resolve the
compiler's dependencies. The binary to use, with the type layer linked, is built there
(`solid_typed`'s `solid-check`: `solid_types_tsrs::link()`, then this crate's `main`); this
crate's own binary has no type layer (the rules decide from the facts, and a run that asks a
type question says so once).

**Next to `oxlint --type-aware`.** `solid-check` runs the Solid rules; for generic type-aware
TypeScript rules (typescript-eslint's `no-floating-promises` and the rest) run
`oxlint --type-aware`, whose backend is tsrs's `tsrs-lint` (tsrs ≥ 0.23), beside it. The type
layer here serves only the Solid rules and duplicates none of those.

## Usage

```sh
cargo run --release --manifest-path tools/types/Cargo.toml --bin solid-check -- [<dir>] [options]
# or: tools/types/target/release/solid-check [<dir>] [options]
# without the type layer: cargo run --release -p solid_check_cli -- [<dir>] [options]
```

- Walks `<dir>` (default `.`) for `.jsx`, `.tsx`, `.js`, `.ts` files (not `.d.ts`) and, with
  the `tsrx` feature (on by default), `.tsrx` files, loaded through their front end and checked
  like the others (ARCHITECTURE.md D11: no diagnostic on generated code, fixes that reload as
  TSRX), respecting
  `.gitignore`, `.ignore` and hidden files (`ignore`'s rules, also outside a git repository);
  `node_modules` is always skipped. Files are read on up to 4 threads: more contend in the
  kernel and only add system time.
- Loads every file into a `Project` with checks, in parallel (`SOLID_PROJECT_THREADS` sets the
  thread count), resolving imports with `solid_resolve::NodeResolver` (`tsconfig.json`/
  `jsconfig.json` `paths`, `package.json` `exports`/`imports`, workspace packages linked into
  `node_modules` mapped to their sources, `.js` → `.ts`), then loads what project files import
  and the walk did not read: the `node_modules` packages' modules (summarized, D8, never
  checked or printed) and workspace files outside `<dir>` or ignored (the same). Then prints
  each file's diagnostics, sorted by path:
  `path:line:column  severity  message  rule` (1-based line, 1-based UTF-16 column), then
  `N errors, M warnings in F of T files`.
- `--format json`: one JSON object, `{ files: [{ path, diagnostics: [{ rule, severity,
  message, line, column, endLine, endColumn, start, end, suggestions: [{ message, edits:
  [{ start, end, replacement }] }] }] }], errors, warnings, checked }` (`start`/`end`: byte
  offsets).
- Rules: eslint-plugin-solid's presets and levels. `solid-check.json` at the root (or
  `--config <file>`): `{ "extends": "solid/v2-strict", "rules": { "<id>": "off" | "warn" |
  "error" | 0 | 1 | 2 | [level, options] }, "builtIns": [...], "staticMarker": "...",
  "serverDirective": "use server" | false, "resolve": { "enabled", "platform", "conditions",
  "packages", "workspaceSources" }, "render": { "generate", "hydratable", "serverRender",
  "serverRuntime", "dev", "effectWrapper", "aliases" } }`. `serverDirective` is the directive the project's
  server-function pass extracts (`serverFunctions.directive`), or `false` when the project runs
  none (`solid/no-invalid-server-capture` then reports nothing: the functions stay where they
  are written). Left out, whether a pass runs is not known: the facts read `"use server"`, and
  the rules whose premise is that the pass runs (`solid/no-invalid-server-capture`,
  `solid/valid-use-server`, `solid/require-async-server-function`,
  `solid/no-browser-globals-in-server-function`) report nothing; set it where a pass runs. The
  CLI and the language server cannot see a bundler's filter: set `false`, or turn the rule off,
  where `"use server"` is not transformed. They read the root's manifests (`package.json`, and
  every one above it, `bunfig.toml`, `.npmrc`) for a DOM installer or a preload
  (`solid/no-browser-globals-in-server-function` needs none found, outside any workspace).
  `extends` is `solid/recommended`, `solid/typescript`, `solid/v2` or `solid/v2-strict`, or an
  array of them (a later one wins); without it, `solid/v2-strict`, also with no file at all:
  `no-destructure`, `prefer-for`, `no-react-specific-props` and `no-accessor-as-prop` are
  errors (exit 1), `reactivity` and `components-return-once` warnings. `rules` win over the
  presets. A plugin rule solid-check does not ship is accepted and ignored (`--list-rules`
  shows every plugin rule, its level per preset, and why one is not shipped); an option no
  rule reads is a warning on stderr (read today: `solid/self-closing-comp`'s `component` and
  `html`, an invalid value warned and the defaults used); an unknown preset, rule or level is a configuration
  error (exit 2). (`resolve` is `solid_resolve`'s options; `"resolve": false` resolves
  relative imports only.) `render` says what the project builds; a rule whose premise is a field
  left out is silent. Where `render` leaves a field out, the root's Vite config may say it
  (`solid_project::builds::compile`, read as written, never run): only when it is the one
  config that compiles the project's modules (the project in one repository: a `.git`
  directory at the root or above it, no `.git` file, none nested in another; no other config of
  Vite or Vitest in that repository or above the root, and no code file there naming Vite, as a
  programmatic build or a tool's config does; no workspace at the root or above it; no other
  config file of Vite's at the root, and no script running `vite` with `--config`, `--mode` or
  another root), the `@solidjs/vite-plugin` Node resolves is a 3.0.x release (no prerelease),
  and its default export is an object literal
  (or `defineConfig` of one, with no `mode` or `__proto__`) whose `plugins` are calls of known
  plugins (Solid's, `vite-tsconfig-paths`, Tailwind's), `@solidjs/vite-plugin`'s called with an
  object literal of static keys among `ssr`, `start`, `solid` (keys among `generate`,
  `hydratable`, `effectWrapper`, `staticMarker`, `builtIns`) and `serverFunctions` (`true`, `false`, or keys among
  `directive`). Any other key, a `__proto__` included, attests nothing. Then: `generate` is
  each build's own (the DOM's in the client build, the server's in the server build) unless
  `solid.generate` says otherwise;
  `hydratable` is `ssr` (a boolean literal, `false` when absent) unless `solid.hydratable`
  says otherwise; `serverRender` is `true` with `ssr: true` or `start`; `effectWrapper` is
  `solid.effectWrapper` (`true` when absent, the compiler's default; unknown for anything but
  a boolean literal, with no default under it); `staticMarker` and `builtIns` are
  `solid.staticMarker` (a non-empty string literal) and `solid.builtIns` (an array of string
  literals), the compiler's defaults when absent, unknown otherwise; the checks then read
  those (unless `solid-check.json` states its own). A root Vite config that names
  `propertyReadSideEffects` or `pure_getters` anywhere (the build may delete `null.x`) stops
  `null.x` counting as a certain throw; and with `serverFunctions` (no `filter`, the default directive) the
  modules under `src/` the pass's default filter holds are checked with `"use server"` as the
  directive. A test runner's file keeps only `solid.hydratable` (Vitest compiles
  `hydratable: false`), and nothing where Vitest may read another config (a `vitest.*` file at
  the root, a script running `vitest` with `--config`, `--root` or `--workspace`, `test`
  naming `projects` or `workspace`). A value not written as a literal leaves its field
  unknown. What it proves holds for the modules under the root only. A built bundle the walk
  reads also names Vite: an unignored `dist/` (the app's own `vite build` output not in
  `.gitignore`), or any committed bundle importing `vite`, turns these settings off. `--watch` rereads it when a config of Vite or Vitest, a `package.json`, a
  workspace's marker, an ignore file or code naming Vite in the project changes, or a
  directory is moved, and checks again only when what it gives changed; not when a directory
  above the root, or the installed plugin, changes.
  In a workspace (pnpm, yarn or npm `workspaces`, turbo, nx, lerna, rush), where no root config
  is read, an app package's own Vite config (one per package, by Vite's default names, read as
  above, the plugin 3.0.x where Node resolves it from that package: its `node_modules`, then
  each one above, through pnpm's links) says the same of that package's own modules, the
  nearest `package.json` above a module naming its package. Only where every config of Vite's
  in the repository is read so and agrees: a field two configs say otherwise is unknown
  everywhere (any config may compile any package's modules), and `null.x` stops being a certain
  throw everywhere when one config names an optimizer flag. A config whose one key is `test`,
  and Vitest's own files, compile no app; a test runner's file keeps nothing. Nothing is
  proven anywhere in the repository when a config is not read, two config files sit in one
  directory, a script of any package runs `vite` with `--config`, `--mode` or another root, a
  Babel configuration sits in it (or a manifest's `babel`), a link to a directory, a config or
  code sits in it, a workspace's root lies above it, or code names Vite, another Solid
  compiler (`unplugin-solid`, `babel-preset-solid`, SolidStart 1's Vinxi, Astro's
  `@astrojs/solid-js`, …) or a Babel runner (`babel-loader`, `@babel/core`, …). A library package (no
  config of its own) and the workspace's root package stay unknown. The plugin's version is
  read from what is installed, never from a lockfile.
  `--render '<json>'` (a `render` object) and `--server-directive <directive>|false` win over the
  file and the Vite config, field by field (`--render` is repeatable). With `"serverRender": false` the build every module runs in is the one the
  resolver's platform and listed conditions pick for `solid-js` (`--platform browser`: the
  client build; `node`: its server entry, with or without `--conditions`, as Node adds `node`
  to them; a browser platform with a runtime's condition: unknown), which
  `solid/no-single-arg-create-effect` needs. Without it, the project's module graph proves which
  builds load a module where it can (`solid_project::builds`: a Vite app's `index.html` module scripts (the client build) and the SSR entries its config names, `build.ssr` or `environments.ssr`, that render with `@solidjs/web` (the server build), over the imports every bundler keeps), and the
  rule reports where the client build is proven to load it; elsewhere a module may be one only
  a server render loads, and it reports nothing. `solid/no-module-scope-reactive-primitive`
  reports in a module such a rendering server build is proven to load. A test runner's file (`*.test.*`, `__tests__/`)
  is the runner's, never reported there. A Solid specifier the resolver sends elsewhere than
  the installed package (a `tsconfig.json` `paths` alias, a workspace package of that name)
  proves no Solid identity in the files it applies to. `--rule <id>=<level>` (repeatable) wins over the file. A compile
  error (a module that does not parse, or that the compiler refuses) is always an error.
- Exit code: 0 with no error (and, with `--deny-warnings`, no warning), 1 otherwise, 2 on a
  usage, configuration or I/O error.
- `--watch`: after the first report, waits for file-system events (a batch gathers them
  until 30 ms pass without one, 250 ms at most, so activity that never pauses cannot postpone
  it), applies them with `Project::update`/`remove`, and prints only the files whose results
  changed among the edit's dirty set (`path: no problems` when a file's last diagnostic went
  away; one JSON object per batch with `--format json`). New files are filtered by the root
  `.gitignore` only. The configuration file (`--config`, also outside `<dir>`, else
  `<dir>/solid-check.json`) is read again when it is edited, created or removed, with
  `--rule` and the resolution flags applied over it as at startup: new levels or presets
  recompute every file's results, and a changed `resolve` section re-resolves every import.
  A configuration that does not read (bad JSON, an unknown preset, rule or level, a removed
  `--config` file) is reported on stderr and the previous one stays. Once every watch is
  registered, after the first report, stderr says `solid-check: watching <dir>`: an edit
  made after that line is heard (the tests wait for it before their first edit).
- Resolution flags (over the config's `resolve`): `--no-resolve` (relative imports only, the
  behavior before `solid_resolve`), `--platform browser|node` (the default `exports`
  conditions: `solid`, the platform's, `import`, `module`, `default`), `--conditions a,b,c`
  (replaces them), `--no-packages` (packages stay external). Non-relative imports are resolved,
  and packages' modules read, only when a cross-module rule's resolution steps through them
  (`solid_resolve`'s lazy resolution and `Packages::load_lazy`); `--eager-packages` resolves
  every import and reads every package module project files import, as before (the same
  output, for comparison).
- The persistent cache (`solid_cache`): each file's results and the packages' summaries by
  content, in one pack per project root under `node_modules/.cache/solid-check` (the root's
  `node_modules`; else the platform's cache directory; `SOLID_CHECK_CACHE_DIR` over both;
  bounded by `SOLID_CHECK_CACHE_MB`, default 128). Read once at start, before the walk; a file
  whose metadata is unchanged since its text was last read is not read (`DiskCache::contents`:
  device, inode, size, modification and status-change times; files changed in the last 5 s
  are always read) and an unchanged file is not parsed again; the texts of the files with
  something to print are read to locate it (a file changed on disk since the walk is checked
  again first); written after the report, atomically, merged with what another process
  (`solid-lsp`) wrote meanwhile. The output is the same with or without it. `--no-cache`
  neither reads nor writes it.
- In `--watch`, a `package.json`/`tsconfig*.json`/`jsconfig*.json` edit re-resolves the imports
  that read it (`Project::invalidate`); one created or deleted re-resolves everything. Files
  outside `<dir>` (a workspace package's sources when checking one app) are not watched.
- **Types** (ARCHITECTURE.md D12): on by default. After the load, the questions the rules ask
  where the compiler's facts cannot decide (`solid/no-accessor-as-prop`: is this binding one of
  Solid's accessors; `solid/prefer-for`: is this `.map` an array's; `solid/reactivity`: is
  this callee an accessor) go to the type layer in one batch (tsrs's API in process, created
  on the first question: a project whose rules ask nothing, or whose answers all come from the
  cache, never creates it), and the results include the answers: a proven accessor reported
  with its `name()` fix, a `.map` proven not an array's dropped. Answers are kept in the
  persistent cache with the import closure they were answered in, and in `--watch` an edit asks
  again only for what its declarations (`.d.ts`) can change. `--no-types` gives the compiler's
  facts alone (what the rules reported without a type layer). If the type layer is missing (a
  build without it: this crate's own binary), fails, or does not answer within
  `SOLID_CHECK_TYPES_TIMEOUT_MS` (default 120000), the results are the facts' alone, with one
  notice on stderr; the exit code never depends on it.
- **Degraded projects** (#148): which files TypeScript checks, and which code it accepts, is
  known only from a search of the workspace's configs with a boundary: a repository's root
  (`.git`) with no repository or workspace above it, reached by its real path. Without one (no
  `.git`, as in an extracted archive, where any directory beside or above may hold a config
  that checks the files; a repository inside another one; a root reached through a symbolic
  link), the rules that rest on it (those declaring `Needs::COVERAGE`: they report only where
  TypeScript does not check the file, or accepts the code; `components-return-once` offers
  fewer `<Show>` fixes in JavaScript) report less, and one
  `solid-check: note:` on stderr says why, names those of them that are enabled, and says what
  lifts it (`git init` at the project's root; checking from the outer repository's root; the
  real path).
  In `--watch`, a TypeScript program that reads a file the walk does not hold (a gitignored
  module, a `.mjs` script its `include` takes) leaves its answers unproven, since its edits are
  never heard: one note says so (a run without `--watch` reads that file as it is). The cache
  keeps no answer read through such a program, and an answer it keeps is asked again when such
  a module appears or disappears, or a declaration file changes (#158); `--watch` keeps no
  answer of what TypeScript checks or accepts in it. What the programs read outside the
  project (under `node_modules`, the workspace root's included; a gitignored file) is recorded
  as it was, and a warm run takes no type answer once any of it changed: an edit, a package
  added, removed or relinked, a `package.json` edit, whatever the lockfile says (#164).
- `--timings` (stderr): the type pass (questions asked and in how many files, answers by
  outcome, from the cache, skipped by the declaration cutoff, whether the session started and
  its time), the walk, read, load and packages times, the cache's write, and how
  the project files' imports resolved (deferred imports worked out for the count, after the
  timings) (`imports: N to project files, M to package modules (K loaded), E
  external, U unresolved`); in watch mode, per batch, the time in
  the store (`update`: parse, analysis, rules, summary, cutoff, cross-module recheck), the
  dirty set's size and the total including printing.

## Attest your build

A rule reports only what it proves, and three of the compiler's options change what a module
means: `effectWrapper` (whether a value re-runs), `staticMarker` (the comment that writes a
value once) and `builtIns` (which unbound tags are Solid's `<Show>`, `<For>`, …). The compiler's
defaults are not taken for a build `solid-check` cannot read (#202). A Vite config at the root
that it reads whole (`@solidjs/vite-plugin` 3.0.x, every option a literal) attests what it
passes (its `solid` object's literals, else the defaults); otherwise say what your build passes in `solid-check.json`:

```json
{
  "render": { "effectWrapper": true },
  "staticMarker": "@static",
  "builtIns": ["For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored"]
}
```

(These are the compiler's defaults: write your own values if your build sets them.) Until
then, `solid/prefer-structured-class` stays silent, and a file with a comment where Solid reads a
static marker (`{/* note */ value}`, `class={/*@once*/ …}`) or an unbound component tag (TSRX's
`@if`, `@for` and `@switch` lower to unbound `<Show>`, `<For>`, `<Switch>`) is not checked by
the rules that read what those decide (`solid/self-closing-comp`, which reads syntax alone,
still runs where only the marker is unknown). The summary line counts those files
(`N files not checked: …`; `"unchecked"` in `--format json`), and the language server logs each
one.

For the marker, each such file also gets a line naming the comment that may be the marker (the
first one found where Solid reads a marker; a run's first comment, the one the compiler
compares), at its line and column, with its text on one line and cut at 60 characters:

```
src/graph.tsx:24:15  not checked  only the rules that read syntax alone ran: `// hovered node should take precedence over inspected node` sits where Solid reads a static marker, so the module means what the build's `staticMarker` says, which nothing attests (state it as "staticMarker" in solid-check.json, or let a Vite config solid-check reads whole pass it: see the README, "Attest your build")
```

`--format json` lists them as `"markerComments": [{ "path", "line", "column", "comment" }]`, and
the language server's log line names the same comment. The comment is usually an ordinary note
(`highlighted={ // … }`); it changes nothing unless your build's `staticMarker` is that exact
text, but solid-check cannot know that until the marker is attested: add `"staticMarker"` (your
build's value, `"@static"` if it sets none) to `solid-check.json` and the file is checked in
full.

## Measured

With the type layer (D12; load average 7–38, best and median of interleaved rounds): codeimage
cold 217–250 ms and 244 MB against 37–40 ms and 42 MB with `--no-types` (745 questions in 137
files; tsrs builds the project's programs), warm 22.7 ms against 18.3 ms (no file read; the session never
starts: the answers come from the cache, checked against their closures in 2 ms); smail cold
31 ms and 86 MB against 6 ms and 16 MB, warm 0.3 ms of type pass. Diagnostics unchanged on
both and on the corpus (`docs/real-apps/lint-comparison.md`, "The type layer").

Before the type layer:

codeimage (1,222 files), release, 7 interleaved rounds, medians of the process's wall time and
peak RSS: 40 ms and 30 MB cold (`--no-cache`), 36 ms and 25 MB with a warm cache, against 127
ms and 93 MB with every import resolved and every package module read (the binary before lazy
resolution; `--eager-packages` does the same work). Details in ARCHITECTURE.md D10
(*Cold start*). Since warm runs stat unchanged files instead of reading them (D10, *Warm runs
without reading every file*; 7 interleaved rounds on a loaded machine, medians, against the
binary before): warm, codeimage 85 → 71 ms wall, 127 → 87 ms CPU, 32 → 28 MB (`--timings`:
walk 14.5 → 7.8 ms, load 13.6 → 8.9 ms, no file read), the corpus (5,384 files) 245 → 182 ms,
462 → 278 ms CPU, 85 → 72 MB; cold within noise (82 against 96 ms on codeimage). Walking and loading `.tsrx` changed none of it (D11 part 2: the load on one core
59.1 ms against 58.9, the same output). The repository's 95 `.tsrx` inputs (30 KB): 7.8 ms on one
core with the rules off, 13.7 ms with them, of which about 6 ms checks the ~70 fixes by
loading each edited file again. Only the JSON prints fixes, so only it checks them (as each
file is processed, so the cache keeps the answer); the human format, `--watch` included,
leaves them unchecked (`Project::set_fix_checks_on_request`): cold, the repository's `.tsrx`
inputs on one core 25.6 → 19.2 ms, a 23 KB `.tsrx` file with 120 fixes 391 → 11 ms; the JSON
byte for byte the same and its times unchanged (codeimage, the corpus, the `.tsrx` inputs,
cold and warm). Either format reads the other's cache entries.

## Tests

`tests/cli.rs`: the walk (`.gitignore`, `node_modules`, `.d.ts`, other extensions), human and
JSON output, positions, the config file and flags, unknown rules and options, exit codes; a
pnpm-style monorepo (a workspace package through its `node_modules` link with an unbuilt
`dist/`, a `paths` alias, a published package): `solid/no-accessor-as-prop` through each, the
import counts, `--no-resolve`, `--no-packages`, checking one app with the package outside it,
and conditions from the config and from `--conditions`; `--eager-packages` printing what the
lazy load prints; a warm cache printing what `--no-cache` prints, after edits between runs
(one of the same size with its modification time put back, one a replacement by rename), with
other rules and over a corrupt pack, a warm run reading no unchanged file; files changed within
the racy margin read on every run (an edit of the same size at once never taken for the first
text); with the type layer, the type answers among the entries (a warm run never starts it);
the type layer (`cfg(feature = "types")`: compiled by the types workspace's `solid_typed`, which
runs this file against its binary): a custom primitive's accessor proven and reported,
`--no-types` giving the facts alone, a batch timing out falling back with one notice; without
it (this crate's binary), one notice and the facts' results; `.tsrx` files (feature `tsrx`): a rule on authored
TSRX, a `.tsx` file reading a signal a `.tsrx` module exports, a `.tsrx` compile error, and a
warm cache printing what a cold run prints.
