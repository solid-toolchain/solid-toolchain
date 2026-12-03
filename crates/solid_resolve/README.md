# solid_resolve

## Purpose

Real module resolution for the project host (ARCHITECTURE.md D10): `NodeResolver`, behind
`solid_project`'s `Resolver` trait, and `Packages`, which loads what it resolves to into a
`Project` lazily. With it, cross-module facts (D8 summaries, `solid/no-accessor-as-prop`, hover
through re-exports) work across `tsconfig` path aliases, workspace packages in monorepos and
published packages in `node_modules`.

## Layer

Project host, beside `solid_project` (it implements its trait and drives its `Project`). It does
I/O (it reads `package.json`, `tsconfig.json`, packages' files); `solid_project` stays
I/O-free. Used by the hosts: `solid-check` (`crates/solid_check_cli`) and `solid-lsp`
(`crates/solid_lsp`).

## Depends on / Used by

- **Depends on:** `solid_project` (the `Resolver` trait, `Lookup`, `Project`, `scan_imports`),
  `solid_summary` (packages' summaries), `oxc_resolver` 11 (no default features),
  `json-strip-comments`, `fast-glob` (the `include` globs `oxc_resolver` matches with), `serde_json`, `rustc-hash`, `oxc_allocator`.
- **Used by:** `solid_check_cli`, `solid_lsp`.

## Why `oxc_resolver`

`oxc_resolver` is the oxc project's Rust port of webpack's `enhanced-resolve`, used by Rolldown
(so by Vite 8) and oxlint. It implements what writing our own would have to get right: the
`exports`/`imports` algorithm (subpath patterns, condition objects in key order, arrays, `null`
targets), `tsconfig` discovery (the nearest config that includes the file, `extends` chains
through packages and arrays, `references`, `${configDir}`), `paths` and `baseUrl`,
`extensionAlias`, the `browser` field, builtins and symlinks. Resolving the way the project's
bundler does is the point, so it was used rather than rewritten. The same config lookup answers
`Resolver::js_programs` (the coverage fact, with every JSON file of the workspace's repository:
`src/programs.rs`, `NodeResolver::set_workspace`; JavaScript is known unchecked only when none
sets `checkJs`, each was read with certainty, and the search was complete), which the rules read to leave to TypeScript what
it checks (D12). Four things it does not do,
handled around it:

- **`allowJs` defaulting to `checkJs`.** TypeScript reads `allowJs` as `allowJs ?? checkJs` on
  the options after `extends` merging (`jsconfig.json`: `allowJs ?? true`), so a config with
  `checkJs: true` and no `allowJs` includes and checks its JavaScript files. `oxc_resolver`'s
  discovery counts a `.js`/`.jsx`/`.mjs`/`.cjs` file only under an explicit `allowJs: true`, so
  it found no config for such a file, or an ancestor's. For JavaScript files `NodeResolver`
  walks the directories itself (`src/js_config.rs`): each `tsconfig.json` loaded by
  `oxc_resolver` (parse, `extends`, `references` as it does them), matched with its
  `files`/`include`/`exclude` rules under the effective `allowJs`, a matching reference
  answering first, a solution-style config owning nothing itself. Two more TypeScript rules
  apply there: an effective `allowJs: false` puts a JavaScript file in no program even when
  `files` names it (TS6504), and without an `exclude` the `outDir`/`declarationDir` are
  excluded. The `jsconfig.json` fallback must include the file too. A JavaScript file's
  imports resolve with that config, as TypeScript's do; TypeScript files keep
  `oxc_resolver`'s lookup. Rewriting configs as `WorkspaceFs` reads them, so that
  `oxc_resolver` sees the effective value, was rejected: the default is decided on the merged
  options, and no per-file rewrite keeps both a base's explicit `allowJs` under a child that
  sets only `checkJs`, and a child's `checkJs: false` under a base's `allowJs`.

- **Invalidation.** Its cache keeps every stat and parse until `clear_cache()` (no per-path
  eviction), and the dependencies its `ResolveContext` reports are incomplete on a cache hit (a
  `package.json` is reported only by the resolution that first read it; `tsconfig` files never
  are). So `NodeResolver` reports to the graph, per import, what it can name itself (the
  importer's config chain, the answer's `package.json`) beside what the context reports, and
  drops the whole cache when an invalidation can change an answer (below).
- **Workspace sources.** A workspace package's `exports` usually point at `dist/`, which does
  not exist before a build and holds compiled output after one. `NodeResolver` gives it a file
  system (`WorkspaceFs`) that reads a workspace package's `package.json` with its targets
  mapped to sources (`rewrite_manifest`, below), so the algorithm itself stays untouched.
- **Project files that are not on disk.** Relative imports in project files go through
  `RelativeResolver` against the project's files first (an editor's unsaved files included),
  and only a miss asks the disk.

## Key types and entry points

- `NodeResolver::new(ResolveOptions)`: `src/resolver.rs`. Answers:
  - relative and absolute specifiers of project files: `RelativeResolver` against the project's
    files, then `oxc_resolver` on disk for a file the host has not loaded (with resolution
    off, the same candidates on disk, so a language server still loads an open file's
    closure);
  - everything else (and every specifier in a package's file): `oxc_resolver` with the
    importer's `tsconfig.json` (`TsconfigDiscovery::Auto`; for a JavaScript importer, the one
    that includes it with TypeScript's `allowJs` default, above) or, when none includes the file,
    the nearest `jsconfig.json` (TypeScript's lookup: a `tsconfig.json` hides a `jsconfig.json`
    above it);
  - `Resolution::File(path)` for a project file, or for a JS/TS file the project does not hold
    (a package's file under `node_modules`, a workspace file outside the checked directory or
    not loaded yet; the graph lists those in `ModuleGraph::unloaded`);
  - `Resolution::External` for builtins (`fs`, `node:fs`), URLs, `\0`/`virtual:` ids, CSS, JSON
    and other assets, a package that is not installed or does not export the subpath, a
    `browser: false` file, and packages' files when `packages` is off;
  - `Resolution::Unresolved` for an `#import` or a `paths` alias whose file does not exist yet
    (watched: creating the file resolves it).
- `ResolveOptions` (`enabled`, `platform`, `conditions`, `packages`, `workspace_sources`;
  `from_config` reads `solid-check.json`'s `resolve` section, `solid_project::config::
  ResolveConfig`). `oxc_resolver` runs with: extensions `.tsx .tsrx .ts .jsx .js .mts .mjs .cts
  .cjs .d.ts` (`RelativeResolver` tries `.tsrx` after `.tsx` too: a `.tsrx` file is a project
  file, ARCHITECTURE.md D11); `extensionAlias` `.js` → `.ts .tsx .js`, `.jsx` → `.tsx .jsx`, `.mjs` → `.mts .mjs`,
  `.cjs` → `.cts .cjs`; main fields `module`, `main`; the `browser` field on the browser
  platform; symlinks followed (a workspace package linked into `node_modules` answers its real
  path); `NODE_PATH` ignored.
- **The condition set.** Default: `solid`, then the platform's (`browser`, or `node`), then
  `import`, `module`, `default`. `solid` first because Solid packages publish their JSX sources
  under it (what `vite-plugin-solid` resolves too), which summarize best; ESM only (`import`,
  never `require`); never `types` (a `.d.ts` tells a summary nothing); never
  `development`/`production` (two builds of the same code). `exports` entries are matched in
  the package's key order, as Node does. Configurable: `"resolve": { "platform": "node" }` or
  `"conditions": [...]` (replaces the set) in `solid-check.json`, `--platform`/`--conditions`
  for `solid-check`, `solid.resolve` in the language server's settings.
- `rewrite_manifest(path, bytes)`: `src/manifest.rs`. For a workspace package (its
  `package.json`'s real path is outside `node_modules`), each target of `exports` (every
  condition and subpath, patterns included), `imports`, `module` and `main` is mapped to the
  source file that exists: the `source` field for the main entry when present; otherwise a
  target under an output directory (the package's `tsconfig.json` `outDir`/`declarationDir`,
  then `dist`, `build`, `lib`, `out`), optionally past one format directory (`esm`, `cjs`,
  `types`, ...), looked up under `rootDir`, `src` or the package root with a source extension
  (a `.d.ts` target maps the same way; a pattern keeps `.js` for the extension alias). A target
  with no source counterpart is left as is. Off with `workspaceSources: false`.
- `Packages`: `src/packages.rs`. `load(project, from, classify)` follows, from the given
  files, each import whose answer the project does not hold: a file under `node_modules` is a
  *library*, read and summarized (`solid_summary::summarize`, D8; no analysis, no checks, no
  diagnostics) and added with `Project::set_module` with only the specifiers its summary
  forwards from, so its re-exports and stars resolve and nothing else is followed; a `.d.ts`
  is added without a summary (queries answer `Opaque`), and so is a module over
  `MAX_LIBRARY_BYTES` (1 MiB: bundled tools such as `typescript.js` hold no Solid facts and
  were most of a load's memory). Each level is read and summarized on every core and added
  in one `Project::set_modules` (one dirty walk). Any other file goes to the host's
  `classify` (`Source::Project(text)` to check it, `Source::Library`, `Source::Skip`). Type-only
  imports are not followed. Summaries are cached by (path, package version) in memory and,
  with `set_store` (a persistent `solid_cache::DiskCache`), across processes by (path,
  version, text). `prune(project)` drops the libraries no project file reaches any more,
  through other libraries' re-exports (hosts call it after an edit removed edges; a cycle of
  libraries forwarding from each other goes too); `is_library(path)` tells hosts which files
  not to check or report; `load_deferring` loads project files only and returns the files
  whose packages are still to read.
- **On demand** (what the hosts use): `load_lazy(project, from, classify)` loads what the
  files' imports name outside `node_modules` as `load` does, then `load_demanded(project,
  classify)`: only what a question stepped through and found unresolved
  (`Project::take_demand`, which first works out the deferred imports among them): a package
  module (or what a library re-exports) as a library, any other file through `classify`
  (with what its relative imports name); adding them dirties their importers, whose
  cross-module rules ask again and may need the next module of a chain, until nothing more
  is wanted. `resolve_import(project, importer, specifier, imported, classify)` does the same
  for one question (a hover). Diagnostics and answers are those of `load` with every import
  resolved (`tests/lazy.rs`).
- **Lazy resolution** (`ResolveOptions::lazy`, off by default, on in `solid-check` and
  `solid-lsp`): a project file's non-relative specifiers (packages, `paths` aliases,
  workspace packages, `#imports`) are answered `Resolution::Deferred` without touching the
  disk, and worked out (`Resolver::resolve_now`, `ModuleGraph::resolve_deferred`) only when
  a question steps through them. A file's own results never read another file and its
  cross-module results read only the imports its rules' resolutions step through, so nothing
  a host reports changes; the graph lacks the edges no question needed. Relative imports are
  answered as before (from the project's files, then the disk).

## Invalidation

Every path a resolution depended on is watched by the graph for that import
(`Lookup::exists`): the candidates `oxc_resolver` probed outside `node_modules`, the
`package.json` files it read, the importer's `tsconfig.json`/`jsconfig.json` and the configs it
`extends` by relative path, and the `package.json` of the package the answer lies in (its real
path). Then:

- **A project file added or removed** (`Project::update`/`remove`/`rename`): the graph calls
  `Resolver::invalidate` with the path before resolving the imports that asked about it again;
  `NodeResolver` drops its cache when that path's existence differs from what `oxc_resolver`
  last saw (so loading files that already exist on disk, as the language server's background
  load does, keeps the cache).
- **A `package.json`, `tsconfig*.json` or `jsconfig*.json` edited**: the host calls
  `Project::invalidate(&[path])`; the cache is dropped and exactly the imports that read the
  file resolve again (their importers are the update's roots; edge changes propagate through
  the summary cutoff as any edit does). `solid-check --watch` and `solid-lsp` do this on
  file-watch events.
- **A config created or deleted, or packages installed**: `Project::resolve_all()` (no import
  watched a config that did not exist yet, and `node_modules` is not watched), which drops
  `NodeResolver`'s caches first (`Resolver::invalidate_all`; before, `oxc_resolver`'s cached
  lookups hid a created config). The hosts do this for configs; after `pnpm install`,
  restart (or `resolve_all`).
- **Deferred and demanded imports**: a deferred import asks nothing, so nothing re-resolves
  it; once worked out it watches what its resolution probed like any import, and re-resolves
  through `resolve_now` from then on. A re-resolution that changes what an import answers
  (another file, unloaded path, external, deferred) makes its importer a root even when its
  edges stay the same, so its cross-module results are asked again.
- Not tracked: a new source file that changes a workspace manifest's mapping is seen once the
  manifest is read again (an invalidation of it, or any cache drop).

## Performance

Resolutions are memoized by (importer directory, config, specifier): the same answer and the
same probes for every file of a directory importing `solid-js`; each importer's config is
looked up once. A batch load (`update_many`, `set_modules`) first hands its (importer,
specifier) pairs to `Resolver::prepare`, which resolves the distinct ones (deferred ones
excepted) on every core into the memo, so the graph's sequential pass hits it.

Eagerly, on codeimage (1,222 files, 1,583 distinct resolutions), resolution added about 20 ms
to a cold `solid-check` and packages (1,187 modules, 15 MB) 56 ms. With the hosts' lazy
resolution and packages on demand, no package module is read there (no rule steps into one)
and a cold `solid-check` takes 40 ms and 30 MB against 127 ms and 93 MB (37 ms and 29 MB with
`--no-resolve`); numbers in ARCHITECTURE.md D10 (*Cold start*). Measured on the way: deferring
only package names after classifying each bare specifier still cost 25 ms of `tsconfig`
discovery, classification stats and alias resolutions, which did not get faster on more cores
(the file-system calls serialize in the kernel), for edges no question read; hence deferring
every non-relative import.

## Invariants

- A relative import in a project file resolves exactly as `RelativeResolver` does whenever a
  project file matches; the resolver only adds answers where it found none.
- An answer under `node_modules` is never a project file to check: `Packages` adds it as a
  library (summary only), and only what project files import (and libraries re-export) is
  added.
- Resolution never depends on the order files were added: answers are disk paths, and the
  graph resolves an import to a project file only when one is at the answered path.

## The runtime link fact

`Resolver::runtime_export(importer, specifier, name)` (`src/runtime.rs`): whether a named
import links when the module runs, for `solid/imports`. The graph's edges cannot answer it:
they are resolved for analysis (the `solid` condition first, `paths`, `.js` → `.ts`, workspace
packages as their sources), and Node, Vite and a server build each load a file by their own
rules. The fact reads the installed packages instead and answers only where every loader
agrees:

- the importer is JavaScript (`.js`, `.jsx`) that runs as written: no config of the workspace
  can make TypeScript hold and emit JavaScript (`Programs::may_emit_js`, read by name in the
  same search as `checkJs`, and only when that search was complete), and no `paths` pattern or
  `baseUrl` of a config above it (or one such a config references) may redirect the specifier;
- every copy of the package in an ancestor's `node_modules`, and every file an `exports` entry
  selects under some condition set (`types` and `require` aside), is read (`solid_summary`),
  and all must agree;
- a package outside `node_modules`, one without `exports`, a pattern, an array or a `null`
  target, a `browser` field object, `#imports`, a re-export that is not a file as written, a
  module that is not provably an ES module (`.mjs`, or `.js` under `"type": "module"`), two
  stars with the name and a cycle are `RuntimeExport::Unknown` with their `RuntimeUnknown`.

Each module is read once, each (module, specifier) resolved once and each (module, name)
answered once, on an explicit stack; the memo lives until the resolver's caches are dropped
(`invalidate` of a config, `invalidate_all`). `NodeResolver::runtime_work` counts the steps.
Not followed: `node --preserve-symlinks` (modules are their real paths), import maps, loader
hooks, aliases the host did not forward.

## Tests

`tests/runtime.rs`: the runtime link fact's answers under every condition and copy, the reason
of each unknown, invalidation, and exact linear step counts at n, 2n and 4n (chains, a wide
module, a ladder of shared stars, two builds, many names; a chain of 20,000).

`tests/resolve.rs` (on-disk fixtures in a temporary directory, `tests/support`): `paths` and
`baseUrl` (wildcard, exact, `index`, a missing alias unresolved, a missing package external),
`extends` and the nearest config per file, `jsconfig.json`, `exports` conditions (the default
set, a custom set, the node platform, subpaths, `module` over `main`, the importer's `imports`,
a subpath not exported, packages off, resolution off), `.js` → `.ts`/`.jsx` → `.tsx` through
aliases, workspace packages through `node_modules` links (a `source` field, a pattern, `main`/
`module` under a format directory, a built package still mapped to its sources; the literal
behavior without the mapping), invalidation on `tsconfig.json` and `package.json` edits (only
the importers that read them are roots), and a file created or removed for a waiting alias.
`tests/packages.rs`: a pnpm-installed Solid package summarized through its re-exports and stars
(signal and component kinds, only the imported modules loaded, the `.d.ts`-only package opaque,
no checks on libraries), packages off, pruning and the (path, version) cache, and the end-to-end
monorepo: `solid/no-accessor-as-prop` across a workspace package (checked alone with the package
as a library, and as one project).
`tests/lazy.rs`: a lazy resolver with packages on demand against every import resolved and
every package module loaded (`load`), over random packages (signals, values, re-exports and
stars inside and across packages), project files importing them, namespaces and project
barrels, and random edits and config changes (a `paths` alias onto a project file, `baseUrl`,
the project's own package name, a `browser` alias; written, edited and removed as the hosts
apply them): after each, every project file's diagnostics and every import's resolution (a
hover's, every name and the namespace) equal a project built eagerly from scratch; only the
modules a rule steps through are read; a rule turned off reads none, turned on reads them.
