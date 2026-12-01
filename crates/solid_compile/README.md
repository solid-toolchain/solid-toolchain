# solid_compile

## Purpose

The pipeline: parse once (or lower TSRX), compute the facts every pass needs on the untouched
tree, plan, run the passes in order on that one tree, and print once with one source map. Each
public function is one of the compiler's entry points, as a choice of passes, and each runs on
one `Session`: the per-file analysis that owns the parse and every slot derived from it.

## Layer

Pipeline: above every compiler crate, below the host.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_semantic`, `solid_plan`,
  `solid_check`, `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`; `solid_tsrx` behind the
  `tsrx` feature.
- **Used by:** the host `packages/compiler`, `solid_summary` (the public facts API only),
  `solid_diff`, `solid_fuzz`.

## Key types and entry points

- `Session` (`src/session.rs`, ARCHITECTURE.md D1): one file, one `AnalysisOptions`, typed
  slots filled once per generation of the tree: `document`, `module` (the parse), `lines`
  (`LineIndex`), `scoping`, `facts(needs)` (grown on the same scoping), `analyze_jsx(needs)`
  (precheck, facts, plans: `JsxAnalysis`), `diagnostics`. `run_passes` (a pass stage),
  `edit` (an edit that reports whether it changed the tree) and `module_mut` end a generation
  and empty the analysis slots; after a stage or edit that changed nothing, the next
  generation starts with the scoping already built (`scoping_builds` counts the builds).
  `into_parts` (`Parts`) consumes the session for the emit. The arena is the caller's
  (`&'a Allocator`).

- The analysis cache's side (`src/cache.rs`, ARCHITECTURE.md D3): `transform_with(source,
  options, Option<&dyn AnalysisCache>)` takes the JSX transform's facts and plans from a host's
  `AnalysisCache` on a hit and stores them on a miss; `AnalysisKey` (source, file name,
  `requireImportSource`, `passes`, `AnalysisOptions`, `Needs`: everything the analyzed tree and
  its analysis depend on, no printing option) and `CachedAnalysis` (facts, plans, and the ids
  analysis wrote into the tree, `solid_semantic::Stamps`, written into the fresh parse of a
  hit). The cache itself is the host's.

- The facts API (`src/facts.rs`, ARCHITECTURE.md D4): `analyze(source, &AnalyzeOptions) ->
  Analysis`, the transform's analysis with no pass and no emit, as owned tables keyed by byte
  range (`ExpressionFact`, `ElementFact`, `IdentifierFact`, `ComponentFact`, and with
  `AnalyzeOptions::component_shapes` the `ComponentShape`s: the lint rules' component-shaped
  functions, `solid_semantic::components`, found on the table walk) with queries by position; `FACTS_API_VERSION` (`major.minor`, additive within a major, every type
  `#[non_exhaustive]`). No internal type crosses it. `analyze_in(&mut Session, ..)` runs it on a
  session the caller made (the project host parses each file once for its scan, summary,
  analysis and checks), leaving the analyzed tree for `Session::run_checks`;
  `analyze_module(allocator, module, path, ..)` on a module a front end built
  (`solid_frontend::load`: the project host's `Project::analysis`, a `.tsrx` file's hover).

- Checks (`src/check.rs`, ARCHITECTURE.md D6): `check(source, &CheckOptions { transform,
  rules })`, the transform's analysis then the selected `solid_check` rules, no pass and no
  emit; `transform_with_checks(source, options, cache, rules)`, the same rules inside a compile
  on its own analysis (before the passes, when there are any, on the analysis they read); and
  `Session::run_checks(rules)`, which reads the session's slots and adds the diagnostics.
  `analyze_for_checks_as_written(session, options, rules, with)` is `analyze_for_checks` on a
  session a compile goes on to change: the same answer, the tree, its generation and its
  diagnostics left as they were, the facts requested with `with` (what the compile reads
  next) so they are computed once; `None` when the answer needs another tree (a bare JSX
  attribute value the analysis normalizes first, or a rule that reads the plans).
- Observing a compile (ARCHITECTURE.md D10, the Vite dev server's project store):
  `transform_observed(source, options, cache, rules, observer)` is `transform_with_checks`
  showing the module as written to an `AsWritten` observer, once, before any pass or
  normalization changes the tree (never for TSRX), with the facts the compile reads next; the
  observer must leave the tree and the session's diagnostics alone, and the output is the same
  with or without it (`solid_project`'s `tests/observe.rs` holds it byte for byte over every
  repository and corpus input under four dev option sets).
  `check` and the transform with checks run no rule on a TSRX module (the napi and Vite
  outputs); the tools run them on its lowered tree through the store, which filters them
  (ARCHITECTURE.md D11).

The entry points, in `src/lib.rs`:

- `transform` (JSX transform; TSRX through `solid_tsrx::lower_module` when `options.tsrx`),
  `transform_module` (any frontend's `Module`), `transform_unknown_generate`.
- `transform_lazy`, `transform_refresh`, `transform_directives`, `transform_source_names`.
- The transform's phases: `TransformOptions::analysis` (the `AnalysisOptions` key, with the
  refresh options of a `passes.refresh`) and `TransformOptions::emit` (`EmitOptions`: the mode
  and its printing options, source map); `analyze_transform(&mut Session, ..)` (the passes
  before the transform, then `Session::analyze_jsx`, from the session's `AnalysisOptions`
  alone); `transform_module` emits from the session.
- Options and output: `TransformOptions`, `Passes`, `LazyOptions`, `RefreshOptions`,
  `DirectivesOptions`, `SourceNamesOptions`, `Output`, `Stylesheet`, `DEFAULT_BUILT_INS`,
  `UNKNOWN_GENERATE`; re-exports the emitters' option types, `Generate`, `Diagnostic`,
  `Module`.

## Invariants

- One parse, one print, one source map per call. Analysis runs before a group of passes, on
  the tree they receive; passes never analyze. Each analysis slot is computed at most once per
  generation of the tree, and every change of the tree goes through the session
  (`run_passes`, `edit`, `module_mut`, `into_parts`), so no fact or plan outlives the tree it
  describes. A scoping outlives its generation only into the next one of the same tree: a pass
  that changes the tree calls `PassCx::mark_changed`, an `edit` that changes it returns `true`,
  and debug builds check both (the tree against a copy taken before) and that the kept scoping
  is the one a rebuild gives (`solid_semantic::current::check`).
- Feature `tsrx` is optional: without it a TSRX source is a `solid/configuration` error.
- Facts and plans are derived from `AnalysisOptions` only (`TransformOptions::analysis`);
  the JSX pass and the print read `EmitOptions`. Printing options derive equal
  `AnalysisOptions`, and equal `AnalysisOptions` give equal facts and plans whatever the mode
  (`tests/analysis.rs`).
- Checks never change the output: `transform_with_checks` prints what `transform` prints, and
  only reads facts the transform computes anyway (`solid_check::NEEDS`, asserted). Neither
  does an observer (`transform_observed`): it reads the session before the passes and adds
  facts to the slot the passes read, never an edit or a diagnostic.
- A cached analysis is invisible: `transform_with` prints the same with or without a cache,
  hit or miss (`tests/cache.rs`, `solid-diff --repeat`). A hit still parses; the ids it writes
  into the parse are checked against the tree's shape, and a misfit is analyzed instead.
- Output is held byte for byte by `solid_diff` and the corpus ledger; an intended change is its
  own commit.

## Tests

`tests/analysis.rs` (facts and plans of every mode from one `AnalysisOptions` are equal),
`tests/cache.rs` (cached and uncached output equal, client then SSR and SSR then client, build
and dev passes; recorded ids line up with a fresh parse),
`tests/directives.rs`, `tests/refusals.rs`, (the facts API: `packages/compiler/tests/facts.rs`
and `crates/solid_diff/tests/facts_api.rs`, against the emitted code), `tests/session.rs` (slots computed once per
generation, grown facts, invalidation by passes and edits), `tests/spans.rs` (every mode, `hoistProps` and
coverage pragmas included, compiles the same with spans cleared, reversed or shuffled):
`cargo test -p solid_compile`
(and `--features tsrx`). The whole pipeline: `cargo run -p solid_diff --release` and the fuzz
gate.
