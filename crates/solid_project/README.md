# solid_project

## Purpose

The project host (ARCHITECTURE.md D10): every file of a project with its import and re-export
specifiers, what each resolves to, the reverse graph, the edge diff of every edit, and the dirty
set of an edit (the file and its transitive importers) with a cutoff hook. `Project` is the
store over the graph: each file's text and module summary (D8, `solid_summary`), the
summary-hash cutoff on every edit, and the cross-module queries (`query`) that resolve
re-exports and `export *` through the graph. With `Checks` (`Project::with_checks`) it also
keeps each file's D4 `Analysis` and its diagnostics: the single-file rules (D6), keyed by the
file's text and the checks, and the cross-module rules (`rules`), recomputed from stored uses
for an edit's dirty set. Each file is parsed once per text for all of it (scan, summary,
analysis, rules). It is the long-lived project store the LSP, a project-wide `check`
(`solid-check`, `crates/solid_check_cli`, its first consumer) and the Vite dev server share.

## Layer

Project host: above the pipeline. It reads `solid_compile`'s public API only (the `Session`,
`analyze_in`, `run_checks`, the facts types and the D6 rule list) and `solid_summary`; the graph
itself reads specifiers with `solid_syntax` alone. The cross-module rules live here, not in
`solid_check`, because they read the summaries of other files through `query`. It sits below the
hosts that serve a project (an LSP, a `check` binary, the napi host for the Vite dev server).
No compiler crate depends on it. The store loads every file through `solid_frontend::load`
(ARCHITECTURE.md D11), so a `.tsrx` file (feature `tsrx`) is held, summarized and checked like
any source; a loader outside the store (a package's module, a CSS module) supplies specifiers
and a summary through `set_imports` / `Project::set_module`.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_frontend` (each file's load and the
  tool-side filters; its TSRX front end with feature `tsrx`, which also turns on
  `solid_compile/tsrx`), `solid_check` (Solid's primitives, for
  `no-accessor-as-prop`'s signals declared in the file), `solid_compile`, `solid_summary` (plus
  oxc_allocator, oxc_ast, oxc_ast_visit, oxc_semantic and oxc_syntax for the scopes' ids,
  oxc_span, rustc-hash, serde_json for `config`).
- **Used by:** `solid_resolve` (the resolver the hosts plug in), `solid_check_cli`
  (`solid-check`), `solid_lsp` (`solid-lsp`).

## Key types and entry points

- `ModuleGraph<R: Resolver>`: `update(path, source)` (add or edit, scanning with
  `solid_syntax`), `update_many` (a project load: every new file exists before any import
  resolves), `set_imports` (specifiers another frontend scanned), `remove`, `rename`,
  `resolve_all` (after a resolver configuration change), `set_resolver` (a new resolver, then
  `resolve_all`), `invalidate(paths)` (paths outside the project changed on disk: a
  `package.json`, a `tsconfig.json`; the resolver drops its caches and exactly the imports
  that asked about them resolve again); each returns a `Change` (`roots`, per-importer
  `EdgeDiff`s, the removed file). Queries: `file`, `path`, `files`, `imports` (each specifier
  with its `Target`), `unloaded` (the imports whose resolver named a file the project does not
  hold yet, with its path: what a host loads to complete the graph), `dependencies`,
  `importers`, `error`: `src/graph.rs`.
- `ModuleGraph::dirty(roots, cutoff)`, `Cutoff` (`summary_changed(file) -> bool`, called on
  every dirty file after the dirty files it imports), `NoCutoff`, `DirtySet` (`files`
  dependencies first, `cut`): `src/dirty.rs`. The walk is lazy: it visits the roots and the
  importers of files whose summary changed, nothing past a cut. It goes through the graph's
  `Order`: its import cycles, ranked dependencies first, kept across the edits that leave it
  valid and built again on the next walk after one that does not. `dirty_eager` is the
  walk it replaced, which visits every reachable importer. It is kept as the tests' reference
  and runs a load (many roots, no order built yet).
- `Resolver` (`resolve(importer, specifier, &Lookup) -> Resolution`; `invalidate(paths)`,
  called before the imports that asked about added, removed, renamed or invalidated paths
  resolve again, nothing by default; `prepare(requests)`, the (importer, specifier) pairs a
  batch load is about to resolve, for a resolver to work out in parallel, nothing by
  default; `js_programs(path)`, what the configs say of the programs that may check a JavaScript
  file (`JsPrograms`: `Checked`, `Unchecked`, `Imported` (the import graph can prove it
  checked, never unchecked), `Unknown`, the default), with `checking_programs()` and
  `program_root(path)` for the graph's half, `reads_config(path)` (a file the configs were
  read from, which a watching host passes to `invalidate`) and `refresh_programs()` (a live
  host's inputs outside what it observes, checked before each update); any `Fn(&str, &str, &Lookup) -> Resolution` is one), `is_javascript`,
  `Lookup::exists`, `Resolution` (`File`, `External`, `Unresolved`), `RelativeResolver`,
  `normalize_path`: `src/resolve.rs`. The hosts plug in `solid_resolve::NodeResolver`
  (`tsconfig` `paths`, `package.json` `exports`, workspace packages, `node_modules`).
- `scan_imports`, `scan_program` (on a tree the caller parsed), `ImportRecord`, `ImportKind`
  (`Import`, `ReExport`, `Dynamic`, `TypeOnly`), `same_edges`: `src/scan.rs`.
  `ModuleGraph::update_scanned` / `update_many_scanned` take a caller's scan.
- `Project<R>`: `update`, `update_many`, `set_module` (specifiers and a summary a loader
  outside the store computed; `set_modules` for a batch with one dirty walk, which `solid_resolve::Packages` uses
  for packages' modules), `remove`, `rename`,
  `resolve_all`, `set_resolver`, `invalidate`, each returning an `Update` (the graph's
  `Change` and the `DirtySet` after the summary cutoff); `graph`, `text`, `summary`,
  `summary_error`; the queries `resolve_export`, `resolve_import`, `exports`: `src/project.rs`.
  With checks: `Project::with_checks(resolver, Checks)`, `set_checks`, and per file
  `analysis` (an `Arc<Analysis>`, computed on its first request: the checks run the
  check-only `solid_compile::analyze_for_checks`, without plans or D4's tables),
  `local_diagnostics`, `cross_diagnostics`, `uses`, `diagnostics` (both, in source order),
  `generated_spans` and `is_generated_span` (a `.tsrx` file's origin, as spans: what a hover
  or a hint must not point at).
  `update_many` processes files on every core (`SOLID_PROJECT_THREADS` sets the count), each
  worker on an 8 MiB stack (`WORKER_STACK`: the main thread's); each file is processed on a
  stack sized for its length wherever it runs (`solid_kernel::stack`), so no nesting aborts the
  run (#54);
  `update_many_owned` takes the texts instead of copying them; `update_many_contents` takes
  `Contents` (`Text`, or `Unread(Digest)`: a file a host can tell is unchanged since it last
  read it, whose results come from the store by digest), with `set_reader` (a `Reader`, how
  the project reads such a file's text: on a store miss, on the first `text`/`analysis`
  request, checked against the digest) and `read_unread` (reads them before a host reports
  positions; a file changed on disk since is taken as an edit).
- `Checks` (built-ins, static marker, the D6 `RuleSetting`s, the `ProjectRuleSetting`s;
  `transform(path)` is the options a file is analyzed with) and the one-parse `process`:
  `src/store.rs`.
- `Observer` (`Project::observer(path)`, `Project::update_observed(observer, text)`): a
  file's record taken from a compile's own session instead of a load of the store's (the Vite
  dev server: `solid_compile::transform_observed` shows it the module as written, and the
  napi `DevProject` hands it to the store). What it records equals `process`; it records
  nothing (and `update_observed` loads the file) when the compile cannot give that: other
  built-ins or static marker than the checks', a universal renderer, single-file rules to run
  in the store (they would report into the compile's diagnostics), a summary analyzed under
  other options than the checks', or a tree the analysis would normalize first. `src/store.rs`.
- `rules`: `ProjectRule` (`NoAccessorAsProp`, `solid/no-accessor-as-prop`), `ProjectRuleSetting`,
  `ImportUse` (the file's side of a cross-module rule), `collect_uses` / `UseCandidates::resolve`
  (from the tree and its scopes; the import table, the server-only code under the analysis's
  directive and the file's own coverage are the lint rules' slots, `solid_check::Shared`, which
  the store reads through `Session::checked`: never derived again, #63),
  `UseCandidates::local_diagnostics` (what the rule decides from the file alone through the
  value origins, the same slots' `solid_semantic::origins`: a signal it declares,
  among the file's single-file diagnostics, and nothing asked about a binding known to be no
  accessor), `check_uses` (the resolution side, no syntax; an import the summary marks
  `plain` is no accessor, nothing asked), `settle_imported` (the D6 rules' cases whose
  questions name an import, `solid/reactivity`'s callees: an `accessor` question on a `plain`
  export answered no from the summaries; `solid/imports`' `missing-export` and
  `exported-by:<module>` answered from the resolver's runtime link fact
  (`Resolver::runtime_export`: `RuntimeExport`, unknown with a `RuntimeUnknown` reason), each
  (module, name) asked once per file, always decided, never from the graph's edges; the rest left
  to the type layer; recomputed with the cross-module rules when a dependency's summary changes), `TypeScope` (`solid_check::types`'s,
  re-exported: whether TypeScript checks the file: a TypeScript dialect, or JavaScript a checking program
  holds or under `// @ts-check`; not `// @ts-nocheck`; three-valued; the store hands each
  file's coverage, `Project::programs(path)`, to the single-file checks as
  `AnalysisOptions::host`)
  and `Typing` (what TypeScript checks of an attribute, from its name: the rule never
  duplicates TypeScript, D12): `src/rules.rs`.
- `query::{resolve_export, resolve_import, exports, target}` over a graph and any
  `Summaries` store, and `Resolved` (`Export { file, name, kind }`, `Namespace`, `External`,
  `Unresolved`, `Opaque`, `Missing`, `Ambiguous`, `Cycle`): `src/query.rs`. This is the API
  cross-module checks read ("is this import a component", "is this a server function").
- Questions on demand: `Summaries::unresolved` (told of every unresolved step a query takes;
  nothing by default), `query::Demand` (records them), `Project::demand_import` (a resolution
  that records them), `Project::take_demand` (`Demanded`: the deferred imports the cross-module
  rules' resolutions and `demand_import` stepped through, worked out with their updates, and
  the unloaded modules they name), `Resolution::Deferred` with `Resolver::resolve_now`,
  `ModuleGraph::deferred`/`resolve_deferred`, `Project::resolve_deferred`,
  `Resolver::invalidate_all` (called by `resolve_all`). This is what lets a host resolve and
  load only what a question needs (`solid_resolve::Packages::load_lazy`).
- `cache`: the persistent store of each file's results (`Store`, `MemoryStore`,
  `Project::set_store`; the key, by the text's `Digest` (length and xxh3-128), `BUILD_ID` from
  `build.rs`, the encoding;
  `module_key`/`encode_module`/`decode_module` for packages' summaries). Batch loads
  (`update_many`, `set_checks`) take an unchanged file's import records, summary, single-file
  diagnostics and uses from it; `update` (a keystroke) never touches it. The bytes live where
  the host puts them (`solid_cache::DiskCache`): `src/cache.rs`.
- `types` (ARCHITECTURE.md D12): the type layer's side of the store. Each file keeps, with its
  single-file results, the D6 rules' cases left to the type layer (`solid_check::types::
  Pending`) and `no-accessor-as-prop`'s (a local binding or an import the summaries cannot decide,
  asked whether it is one of Solid's accessors; a `signal` import's `count()` fix), and its
  answers; `local_diagnostics`/`cross_diagnostics` are the cases resolved with the answers
  (all unknown, the fast-facts results, until the host answered). `TypeOracle` (the host's:
  `solid_types::TsrsOracle`), `Project::wants_types`, `type_plan` (one `TypeBatch`: each
  file's questions, the files whose declaration signature decides the stale requests, the
  changed paths; answers the disk cache holds are applied here), `apply_types` (a
  `TypeReply`, or an error: every question unknown), `set_type_env` (the host's environment
  hash). Invalidation: an edit drops the file's answers (carrying those of the untouched
  code, provisionally) and marks stale the answer sets whose recorded closure holds it; a
  stale request is skipped when the oracle finds the edited file's declarations unchanged.
  A script's edit stales every answer, as do the edit that makes it a module and its removal
  (what the file was decides with what it is); its first load does not (the oracle read it
  already).
  Whether a file may be a script is `solid_semantic::script::is_script`, the one definition,
  computed when its text is processed (`Parsed::script`, cached with it).
  The disk cache keeps answers under (environment, path, text) with the closure's path hashes
  and digest, verified on lookup without resolving anything: `src/types.rs`.
  `resolve_type_closures` (the closures' deferred imports worked out, as a plan does) and
  `closure_unloaded` (the closure files that import a file the store does not hold) let a host
  load some files' closures whole ahead of the rest (`solid-lsp`'s open documents during its
  background load).
- `config::{Config, Level, ResolveConfig, rule_ids}`: `solid-check.json` (`rules`,
  `builtIns`, `staticMarker`, `resolve`) and per-rule overrides, turned into the project's
  `Checks` (and, by `solid_resolve`, the resolver's options); shared by
  `solid-check` and `solid-lsp` so both read a project's configuration the same way:
  `src/config.rs`.

## Invariants

- The graph after any sequence of edits equals the graph built from scratch from the same
  files (forward and reverse), whatever order they were added in.
- `importers(t)` is exactly the files whose `dependencies` contain `t`; both sorted.
- Exact invalidation: a resolver sees the project's files only through `Lookup::exists`, and
  every path it asked (plus the path it answered) is watched per import. Adding or removing a
  file, or `invalidate` of a path, re-resolves exactly the imports that asked about it, nothing
  else, after telling the resolver (`Resolver::invalidate`). With `RelativeResolver`,
  `External` specifiers ask nothing and are never re-resolved; a resolver that reads configs
  (`solid_resolve::NodeResolver`) reports them, so their imports follow config edits too.
- An import whose resolver answered a path the project does not hold is `Unresolved` and
  listed by `unloaded` until a file is added there (then it resolves like any waiting import).
- A body edit (same specifiers and kinds in the same order; spans may move) resolves nothing
  and changes no edge.
- A source that does not parse keeps the file's previous edges and records the error.
- File ids are never reused; a renamed file keeps its id.
- The dirty walk decides each file after every dirty file it imports; an import cycle is one
  unit (all members dirty together, by id; changed if any member's summary changed).
- `dirty` and `dirty_eager` make the same files dirty and cut and ask the cutoff about the same
  files; only the order of files that do not depend on each other may differ. The graph's
  order is valid after every edit: it ranks every file at or above the files it imports, and
  equal only inside one import cycle.
- `Project`'s cutoff: a dirty file is summarized again only when its text changed (or it was
  renamed); it counts as changed when its summary's hash (then value) changed, or when it
  forwards anything (a re-export or a star) and either its edges changed or a file it forwards
  from, directly or through other forwarding files, changed in this walk. So every file whose
  view of its dependencies (each import's target and that target's resolved exports) changed
  is dirty, and a body edit stops at the edited file (or its import cycle).
- A text that does not parse keeps the file's last summary (as the graph keeps its last
  edges) and records the error.
- Checks: a file's analysis, single-file diagnostics and uses depend on its text and the
  `Checks` only, and are computed when one of them changes, never for a dependency's edit (the
  same `Arc<Analysis>` is kept). Its cross-module diagnostics are recomputed from its uses for
  every file of an edit's dirty set, which (by the cutoff above) holds every file whose view of
  its dependencies changed. What the store keeps from its one load equals `analyze`, `check`
  and `summarize` run separately.
- A file of a front end that generates code (TSRX) keeps only what the tools report:
  `FrontEnd::admit` on its single-file diagnostics (none on generated code but compile errors,
  a repeated one once, fixes written in TSRX's spelling where the rules' TSX spelling has an
  exact one, then kept when they cover authored text and reload as TSRX) and no use whose span
  is generated. The reload (a lowering per fix) is done when the file is processed by default;
  with `Project::set_fix_checks_on_request(true)` (the language server; `solid-check` when it
  prints no fixes; the Vite dev server's store, `DevProject`) it is left for when a tool asks for the fixes: `Project::fixes(file,
  &Diagnostic)` and `fixes_of(file, &[&Diagnostic])` (several, a load per group of disjoint fixes)
  answer each from `solid_frontend::suggestions_load` on the file's text, keep the verdict for that text (by the
  fix's edits), and are how every tool reads the fixes it offers (a cross-module rule's fix on
  a `.tsrx` file is checked the same way). `Project::diagnostics` holds the fixes not checked
  yet; the diagnostics are the same either way. The disk cache records whether an entry's fixes
  were checked, so both kinds of store share entries. `fix_loads()` counts the fixes checked. Its type cases stay pending (the type layer asks them through the content
  mapper, D12) with each outcome filtered the same way, and a diagnostic its copies repeat is
  kept once when they are resolved. A script's results are not filtered, and its load costs
  what its parse did.
- A file's cross-module results depend only on the imports their resolutions step through;
  every such step that finds an import deferred or naming an unloaded module is recorded
  (`take_demand`), so a host that works them out and loads them gets the answers it would get
  with every import resolved and every module loaded. An import worked out stays worked out.
  A re-resolution that changes what an import answers makes its importer a root, edges
  changed or not.
- With a store, a batch load's results equal those of parsing: an entry is keyed by
  everything a parse's results depend on (path, text, checks, formats, the toolchain's build,
  the front ends it was built with: `solid_frontend::identity`, so a build without TSRX or on
  another engine revision never reads a `.tsrx` entry) and checks its path, text and checksum
  on read.
- A summary is stored per file and never depends on another file; re-exports are resolved at
  query time, and a re-export cycle resolves to `Resolved::Cycle` (a star leading back
  contributes nothing, as in the specification's `exportStarSet`). A query answers each
  (module, name) it reaches once (`query::Exports`: the strongly connected components of the
  re-exports, on an explicit stack), so it is linear in the modules and re-exports reached,
  however many paths of `export *` share a module and however deep the chain.

## Tests

`tests/graph.rs`: specifier scanning (every import/export/dynamic/type-only form), relative
resolution (extensions, `index`, `.js` → `.ts`, absolute, external, unresolved), edge diffs
on edit, parse errors keeping edges, new files resolving waiting importers (and taking over
by resolution order), deletion, rename (over another file too), cycles and self-imports, the
dirty set and its order, the cutoff hook (cut chains, cycles), a custom resolver with
frontend-supplied records, a resolver reading a config (`unloaded` answers, the resolver told
of added files, `invalidate` re-resolving only the imports that read the config), watch
release, path normalization, `update_many`, and a
randomized test: 3,000 random edits, removals and renames, after each of which the
incremental graph equals two built from scratch (one file at a time and `update_many`
importers first), the dirty set equals the brute-force reverse closure, and the lazy walk
equals the eager one (`tests/walks/mod.rs`: same files dirty, cut and asked, dependencies first,
cycles together by id) from random roots under a random cutoff, none and all. In-file tests:
`normalize_path`, Tarjan's order.

`tests/summaries.rs`: re-export chains (named, default, renamed, imported then exported,
namespaces, stars, externals, unresolved), ambiguous stars, re-export and star cycles,
frontend-supplied and summary-less modules, the cutoff (body edits stop at the file, export
changes stop at the importers, barrels and forwarding cycles propagate, removal, parse errors,
rename), and a randomized test: 2,000 random modules, body edits, removals and renames, after
each of which every stored summary equals a fresh `summarize`, every file's resolved exports
equal those of a project built from scratch, every file whose view of its dependencies changed
is dirty, a body edit's dirty set is all cut, and the eager walk given the store's answers
makes the same files dirty and cut while the store's order is dependencies first.

`tests/checks.rs`: `solid/no-accessor-as-prop` reported (named, default, aliased and namespace
imports, wrappers) and not reported (calls, handlers, refs, `prop:`, `attr:`/`bool:`/`use:`
(removed in Solid 2), `children`, components, custom elements, shadowing, server-only code,
type imports, externals, other kinds), through re-export chains, stars and namespaces; a signal the file declares itself
(its fix applied and checked again) and eslint-plugin-solid's `no-accessor-as-prop` suite (as
`.jsx`; silent and unasked as `.tsx`, TypeScript's errors); the TypeScript scope (typed
attributes skipped unasked, `data-*` reported for imported and local signals, `attr:`/`bool:` never,
other hyphenated names asking the gate, `.jsx` reporting everything, `// @ts-check` and
`// @ts-nocheck`) and the coverage from the resolver and the import graph (a configuration change, or an import
that moves a file into or out of a checking program, rechecks the JavaScript files, their
cache entries kept apart; unknown coverage silent); a dependency's edit keeping the
importer's analysis allocation; `set_checks`; the one parse equal to `analyze`, `check` and
`summarize` over every repository and corpus input; and 600 random edits after each of which
every file's diagnostics equal a project built from scratch.

`tests/tsrx.rs` (feature `tsrx`): a mixed project (a `.tsx` file reading a signal a `.tsrx`
module exports through a re-export, and the reverse with a namespace import; `./view` resolving
to `view.tsrx`; an export turning into a value rechecking the importer), a rule's fix on
`.tsrx` applied and checked again, a `@switch` discriminant reported once (twice by the raw
rule run) with its fix, a fix through a shorthand attribute and a dynamic tag spelled as TSRX,
an expression-position code block in JSX not reported (the compile re-runs it), a `.tsrx`
compile error; over every `.tsrx` input of the repository (100, 79 lower): the store equal to the separate entry points under the filters, no diagnostic on
generated code or repeated, and every offered fix compiling as TSRX and removing its
diagnostic; with the fixes checked on request, the same diagnostics and the same fixes offered
(`Project::fixes`) with nothing loaded again before one is asked for and a verdict kept per text,
and a fix that does not load as TSRX never offered (on load or on request, before and after an
edit). `tests/cache.rs`: a store checking fixes on load and one checking them on request read
each other's entries and offer the same fixes. `print_tsrx_diagnostics` (ignored) prints them for review.

`tests/observe.rs`: over every repository and corpus input (7,320 modules) under four option
sets a Vite dev server compiles with (the client with names, lazy and refresh before the JSX
transform; the server with names and lazy; the server with lazy beside the JSX pass; the
client with the compile's own `checks`), the compile with an `Observer` prints, maps and
reports byte for byte what it does without, and a store fed from the observers holds what the
store's own loads give (records and their targets, summaries and their errors, single-file and
cross-module diagnostics, uses). 28,576 of the 29,280 compiles record the file; 4 decline (a
bare JSX attribute value) and 700 never reach the observer (the input does not parse).

`tests/cache.rs`: over every repository and corpus input, under three check settings and
none, a project loaded from a warm store (every file a hit) holds exactly what parsing gives
(records and their targets, summaries and errors, single-file and cross-module diagnostics
with their suggestions, uses, a `.tsrx` file's generated spans; the `.tsrx` inputs too with
feature `tsrx`); edits between runs miss exactly the edited files; other
checks share no entry; `set_checks` hits every file; another file's entry, another text and
every one-byte corruption of an entry are refused. Files loaded unread (by digest, through a
reader over an in-memory disk) hold what parsing gives, from a warm store without a read and
from a cold one by reading each; their texts read on request are the files'; a file changed on
disk after the load is not taken for its old text, and `read_unread`, `set_checks` on a cold
store and `rename` take it as an edit (each outcome equal to a project parsed from the final
texts); an editor's `update` with the same text is current; a miss without a reader is
skipped. A reload of an unchanged file keeps its parse error (it was cleared).

`cargo run --release -p solid_project --example graph_bench [modules]` times a synthetic
project (default 5,000 modules, four project imports each); `--example summary_bench` times the
same project's load with summaries and its edits with the summary cutoff against the dirty set
without one; `--example store_bench [dir]` loads the corpus (or a directory) with summaries
and with checks, one thread and every core, against the separate entry points. Numbers in
ARCHITECTURE.md D10 and D8. The graph over codeimage's imports (lazy resolution, a fresh
resolver per build) takes 4.7 ms against 6.5–7.0 before resolution stopped allocating a `String`
per candidate path (D10, *Warm runs without reading every file*).
