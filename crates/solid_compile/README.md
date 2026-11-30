# solid_compile

## Purpose

The pipeline: parse once (or lower TSRX), compute the facts every pass needs on the untouched
tree, plan, run the passes in order on that one tree, and print once with one source map. Each
public function is one of the compiler's entry points, as a choice of passes.

## Layer

Pipeline: above every compiler crate, below the host.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_semantic`, `solid_plan`,
  `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`; `solid_tsrx` behind the `tsrx` feature.
- **Used by:** the host `packages/compiler`, `solid_diff`, `solid_fuzz`.

## Key types and entry points

All in `src/lib.rs`:

- `transform` (JSX transform; TSRX through `solid_tsrx::lower_module` when `options.tsrx`),
  `transform_module` (any frontend's `Module`), `transform_unknown_generate`.
- `transform_lazy`, `transform_refresh`, `transform_directives`, `transform_source_names`.
- The transform's phases: `TransformOptions::analysis` (the `AnalysisOptions` key) and
  `TransformOptions::emit` (`EmitOptions`: the mode and its printing options, source map);
  `analyze_transform` and `analyze_jsx` (facts and plans, `JsxAnalysis`, from
  `AnalysisOptions` alone); `transform_module` emits from them.
- Options and output: `TransformOptions`, `Passes`, `LazyOptions`, `RefreshOptions`,
  `DirectivesOptions`, `SourceNamesOptions`, `Output`, `Stylesheet`, `DEFAULT_BUILT_INS`,
  `UNKNOWN_GENERATE`; re-exports the emitters' option types, `Generate`, `Diagnostic`,
  `Module`.

## Invariants

- One parse, one print, one source map per call. Analysis runs before a group of passes, on
  the tree they receive; passes never analyze.
- Feature `tsrx` is optional: without it a TSRX source is a `solid/configuration` error.
- Facts and plans are derived from `AnalysisOptions` only (`TransformOptions::analysis`);
  the JSX pass and the print read `EmitOptions`. Printing options derive equal
  `AnalysisOptions`, and equal `AnalysisOptions` give equal facts and plans whatever the mode
  (`tests/analysis.rs`).
- Output is held byte for byte by `solid_diff` and the corpus ledger; an intended change is its
  own commit.

## Tests

`tests/analysis.rs` (facts and plans of every mode from one `AnalysisOptions` are equal),
`tests/directives.rs`, `tests/refusals.rs`, `tests/spans.rs` (every mode, `hoistProps` and
coverage pragmas included, compiles the same with spans cleared, reversed or shuffled):
`cargo test -p solid_compile`
(and `--features tsrx`). The whole pipeline: `cargo run -p solid_diff --release` and the fuzz
gate.
