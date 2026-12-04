# solid_summary

## Purpose

Per-module summaries with a hash (ARCHITECTURE.md D8): what another module can know about a
module without reading its body. Each export with its kind (component, context, signal,
signal function, store, store function, server function, function, value, type, unknown), the
re-exports and `export *` it forwards (recorded by specifier, resolved later through the
project graph), which declared exports are *plain* (their type is their declaration's own: a
function or class declaration, an enum, a `const` with no annotation holding a function,
class or literal written in place; never an alias such as Solid's `Accessor<T>`), its exported
constants (an exported top-level `const` folded to a bounded primitive, or a read of the
build's environment: `src/constants.rs`), the props each exported component inserts in place
(#118's rule over the module's own functions: `src/in_place.rs`, #134), and whether the module
is a `"use server"` module. Position-free, canonical,
versioned (`major.minor`, a newer major refused), serialized as a small line-oriented text, and
hashed (FNV-1a 64 of that text) for the project host's early cutoff.

## Layer

Project analysis: above the pipeline. It reads a module's syntax with `solid_syntax` and the
compiler's public facts (D4: `solid_compile::analyze` with the refresh registrations, and its
element table) and nothing internal. No compiler crate depends on it; `solid_project` stores a
summary per file and resolves the re-exports.

## Depends on / Used by

- **Depends on:** `solid_compile` (the public facts API only), `solid_semantic` (the constants'
  fold and the environment read, for the exported constants), `solid_syntax`, `solid_kernel`
  (plus oxc_allocator, oxc_ast, oxc_ast_visit, oxc_semantic, oxc_span, oxc_str, oxc_syntax,
  rustc-hash).
- **Used by:** `solid_project`.

## Key types and entry points

- `summarize(source, path) -> Result<Summary, Diagnostic>`: `src/classify.rs` (the rules, in
  the module documentation and on each `ExportKind` variant). `summarize_parsed(program,
  source, path, analysis, scoping)` is the same on a tree the caller parsed and its D4 analysis under
  `analysis_options(path, built_ins)` (read only when `wants_analysis(source, path)`, which
  reads a `.tsrx` file as JSX): the project host's one load per file, a lowered `.tsrx` module
  included.
- `Summary` (`server`, `exports`, `export(name)`, `stars`, `plain(name)`, `plain_exports`,
  `constant(name)`, `constants`, `in_place(name)`, `in_place_exports`, `fact(name)`,
  `forwarded_specifiers`, `hash`, `Summary::new`, `with_plain`, `with_constants` and
  `with_in_place` for a summary another frontend computes), `Fact` (what an importer asks of
  one export: a `Constant` or the props in place), `in_place` (`src/in_place.rs`: what an
  entry proves, its bounds), `Constant` and
  `constants::is_declaration_file` (`src/constants.rs`: what an entry proves, its bounds), `Export`, `Binding`
  (`Local(kind)`, `ReExport { specifier, imported }`), `Imported` (`Name`, `Namespace`),
  `ExportKind`, `FORMAT_VERSION`: `src/lib.rs`.
- `Summary::encode`/`Summary::decode`, `DecodeError` (`NewerMajor`, `OlderMajor`, ...), the
  grammar: `src/format.rs`.

## Invariants

- A summary depends on its module's text and path (the dialect) only, never on another module:
  an imported binding is a `ReExport` when exported and `Unknown` when only used.
- Position-free and canonical: no span; exports sorted by name, one per name; stars sorted
  without repeats. An edit that keeps every export and its kind (bodies, comments, statement
  order, imports not re-exported) keeps the summary, its encoding and its hash.
- `decode(encode(s)) == s`; equal summaries have equal encodings and hashes.
- Within a major the format only grows; readers skip unknown line tags and read unknown kinds
  as `unknown`. A changed classification rule bumps the minor (every stored hash is then stale).
- Every recursion over bindings and function bodies is bounded (`MAX_NESTING`).

## Tests

`tests/summary.rs`: a positive and a negative case per kind (components by shape, by D4's
refresh registration with tag evidence or the pragma, `lazy`, under `@refresh skip`; contexts;
signals through aliases and namespace imports; signal and store functions through local
bindings, arrays and objects; `"use server"` functions and modules; values, types and unknowns,
value/type merging and overloads), re-exports recorded by specifier, body edits keeping the
hash, export changes changing it, the encoding (escaping, a name spelled `*`), versioning
(newer minor read, an older minor's text read with nothing plain, newer and older major
refused), errors, bounded recursion, and plain exports (declarations, unannotated
initializers, `satisfies`; not an annotation, an assertion, a call's result, a `let`, a
re-export or a type; an annotation added changes the hash, a body edit does not).

`cargo run --release -p solid_summary --example summarize_corpus` times `summarize` over the
fetched corpus (numbers in ARCHITECTURE.md D8; `DUMP=<path part>` prints matching summaries).
