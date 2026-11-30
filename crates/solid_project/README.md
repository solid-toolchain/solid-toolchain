# solid_project

## Purpose

The project host's module graph (ARCHITECTURE.md D10): every file of a project with its import
and re-export specifiers, what each resolves to, the reverse graph, the edge diff of every
edit, and the dirty set of an edit (the file and its transitive importers) with the hook where
D8's summary-hash cutoff plugs in. It is the first piece of the long-lived project store the
LSP, a project-wide `check` and the Vite dev server will share; the per-file facts (D4's
`solid_compile::analyze`, landed) join it next, and the summaries (D8) when they land.

## Layer

Project host: above syntax, beside the compiler rather than inside it. It reads specifiers
with `solid_syntax` and nothing from analysis, emit or the pipeline yet; once it keeps facts
(D4) and summaries (D8) it sits above `solid_compile`, and below the hosts that
serve a project (an LSP, a `check` binary, the napi host for the Vite dev server). No compiler
crate depends on it, and it never depends on a frontend: a `.tsrx` file's specifiers come from
its frontend through `set_imports`.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax` (plus oxc_allocator, oxc_ast, oxc_ast_visit,
  rustc-hash).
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

`cargo run --release -p solid_project --example graph_bench [modules]` times a synthetic
project (default 5,000 modules, four project imports each); numbers in ARCHITECTURE.md D10.
