# solid_project

## Purpose

The project host (ARCHITECTURE.md D10): every file of a project with its import and re-export
specifiers, what each resolves to, the reverse graph, the edge diff of every edit, and the dirty
set of an edit (the file and its transitive importers) with a cutoff hook. `Project` is the
store over the graph: each file's text and module summary (D8, `solid_summary`), the
summary-hash cutoff on every edit, and the cross-module queries (`query`) that resolve
re-exports and `export *` through the graph. It is the long-lived project store the LSP, a
project-wide `check` and the Vite dev server will share; the per-file D4 facts join it next.

## Layer

Project host: above the pipeline, through `solid_summary` (which reads `solid_compile`'s public
facts API); the graph itself reads specifiers with `solid_syntax` alone. It sits below the
hosts that serve a project (an LSP, a `check` binary, the napi host for the Vite dev server).
No compiler crate depends on it, and it never depends on a frontend: a `.tsrx` file's
specifiers (and summary) come from its frontend through `set_imports` / `Project::set_module`.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_summary` (and through it
  `solid_compile`) (plus oxc_allocator, oxc_ast, oxc_ast_visit, rustc-hash).
- **Used by:** nothing yet.

## Key types and entry points

- `ModuleGraph<R: Resolver>`: `update(path, source)` (add or edit, scanning with
  `solid_syntax`), `update_many` (a project load: every new file exists before any import
  resolves), `set_imports` (specifiers another frontend scanned), `remove`, `rename`,
  `resolve_all` (after a resolver configuration change); each returns a `Change` (`roots`,
  per-importer `EdgeDiff`s, the removed file). Queries: `file`, `path`, `files`, `imports`
  (each specifier with its `Target`), `dependencies`, `importers`, `error`: `src/graph.rs`.
- `ModuleGraph::dirty(roots, cutoff)`, `Cutoff` (`summary_changed(file) -> bool`, called on
  every dirty file after the dirty files it imports), `NoCutoff`, `DirtySet` (`files`
  dependencies first, `cut`): `src/dirty.rs`.
- `Resolver` (`resolve(importer, specifier, &Lookup) -> Resolution`; any
  `Fn(&str, &str, &Lookup) -> Resolution` is one), `Lookup::exists`, `Resolution`
  (`File`, `External`, `Unresolved`), `RelativeResolver`, `normalize_path`: `src/resolve.rs`.
- `scan_imports`, `ImportRecord`, `ImportKind` (`Import`, `ReExport`, `Dynamic`, `TypeOnly`),
  `same_edges`: `src/scan.rs`.
- `Project<R>`: `update`, `update_many`, `set_module` (another frontend's specifiers and
  summary), `remove`, `rename`, `resolve_all`, each returning an `Update` (the graph's
  `Change` and the `DirtySet` after the summary cutoff); `graph`, `text`, `summary`,
  `summary_error`; the queries `resolve_export`, `resolve_import`, `exports`: `src/project.rs`.
- `query::{resolve_export, resolve_import, exports, target}` over a graph and any
  `Summaries` store, and `Resolved` (`Export { file, name, kind }`, `Namespace`, `External`,
  `Unresolved`, `Opaque`, `Missing`, `Ambiguous`, `Cycle`): `src/query.rs`. This is the API
  cross-module checks read ("is this import a component", "is this a server function").

## Invariants

- The graph after any sequence of edits equals the graph built from scratch from the same
  files (forward and reverse), whatever order they were added in.
- `importers(t)` is exactly the files whose `dependencies` contain `t`; both sorted.
- Exact invalidation: a resolver sees the project's files only through `Lookup::exists`, and
  every path it asked (plus the path it answered) is watched per import. Adding or removing a
  file re-resolves exactly the imports that asked about its path, nothing else. `External`
  specifiers ask nothing and are never re-resolved.
- A body edit (same specifiers and kinds in the same order; spans may move) resolves nothing
  and changes no edge.
- A source that does not parse keeps the file's previous edges and records the error.
- File ids are never reused; a renamed file keeps its id.
- The dirty walk decides each file after every dirty file it imports; an import cycle is one
  unit (all members dirty together; changed if any member's summary changed).
- `Project`'s cutoff: a dirty file is summarized again only when its text changed (or it was
  renamed); it counts as changed when its summary's hash (then value) changed, or when it
  forwards anything (a re-export or a star) and either its edges changed or a file it forwards
  from, directly or through other forwarding files, changed in this walk. So every file whose
  view of its dependencies (each import's target and that target's resolved exports) changed
  is dirty, and a body edit stops at the edited file (or its import cycle).
- A text that does not parse keeps the file's last summary (as the graph keeps its last
  edges) and records the error.
- A summary is stored per file and never depends on another file; re-exports are resolved at
  query time, and a re-export cycle resolves to `Resolved::Cycle` (a star leading back
  contributes nothing, as in the specification's `exportStarSet`).

## Tests

`tests/graph.rs`: specifier scanning (every import/export/dynamic/type-only form), relative
resolution (extensions, `index`, `.js` → `.ts`, absolute, external, unresolved), edge diffs
on edit, parse errors keeping edges, new files resolving waiting importers (and taking over
by resolution order), deletion, rename (over another file too), cycles and self-imports, the
dirty set and its order, the cutoff hook (cut chains, cycles), a custom resolver with
frontend-supplied records, watch release, path normalization, `update_many`, and a
randomized test: 3,000 random edits, removals and renames, after each of which the
incremental graph equals two built from scratch (one file at a time and `update_many`
importers first) and the dirty set equals the brute-force reverse closure. In-file tests:
`normalize_path`, Tarjan's order.

`tests/summaries.rs`: re-export chains (named, default, renamed, imported then exported,
namespaces, stars, externals, unresolved), ambiguous stars, re-export and star cycles,
frontend-supplied and summary-less modules, the cutoff (body edits stop at the file, export
changes stop at the importers, barrels and forwarding cycles propagate, removal, parse errors,
rename), and a randomized test: 2,000 random modules, body edits, removals and renames, after
each of which every stored summary equals a fresh `summarize`, every file's resolved exports
equal those of a project built from scratch, every file whose view of its dependencies changed
is dirty, and a body edit's dirty set is all cut.

`cargo run --release -p solid_project --example graph_bench [modules]` times a synthetic
project (default 5,000 modules, four project imports each); `--example summary_bench` times the
same project's load with summaries and its edits with the summary cutoff against the dirty set
without one. Numbers in ARCHITECTURE.md D10 and D8.
