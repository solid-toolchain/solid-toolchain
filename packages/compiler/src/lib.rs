//! The compiler's host crate: the host-independent Rust API (`api.rs`, see the README) and the
//! napi binding. Each napi export (`exports.rs`) runs the compiler's pipeline (`rebuilt.rs`) on
//! the napi option and result types (`options.rs`); `typecheck.rs` is the TSRX typecheck
//! projection's export.

mod api;
pub mod cache;

// The host-independent Rust API (see the README).
#[cfg(all(feature = "tsrx", not(feature = "node")))]
pub use api::project_tsrx_for_typecheck;
pub use api::{
    AnalyzeOptions, CheckOptions, CheckRule, CompileError, CompileErrorKind, CompileOptions,
    CompileOutput, Diagnostic, Generate, Renderer, RuleInfo, Severity, SourceNames, Suggestion,
    Syntax, TextEdit, Wrapper, analyze, check, check_rules, compile, compile_program, facts,
    invalid_templates,
};
/// The scoped-CSS engine, which lives in its own crate.
pub use solid_style as style;
#[cfg(feature = "tsrx")]
pub use solid_tsrx_typecheck::{
    TsrxEmbeddedRegion, TsrxEmbeddedRegionKind, TsrxTypecheckMapping, TsrxTypecheckProjection,
    TsrxTypecheckProjectionOptions,
};

#[cfg(feature = "node")]
mod configs;
#[cfg(feature = "node")]
mod dev_project;
#[cfg(feature = "node")]
mod diagnostics;
#[cfg(feature = "node")]
mod exports;
#[cfg(feature = "node")]
mod facts_json;
#[cfg(feature = "node")]
mod options;
#[cfg(feature = "node")]
mod project_facts;
#[cfg(feature = "node")]
pub mod rebuilt;
#[cfg(all(feature = "node", feature = "tsrx"))]
mod typecheck;

#[cfg(feature = "node")]
pub use configs::{
    checks_js, invalidate_configs, prefetch_configs, set_config_roots, set_standalone_config_roots,
};
#[cfg(feature = "node")]
pub use dev_project::{DevProject, DevTransformTask, DevUpdateTask};
#[cfg(feature = "node")]
pub use exports::{
    TransformDirectivesTask, TransformLazyTask, TransformRefreshTask, TransformSourceNamesTask,
    TransformTask, analysis_cache_stats, analyze as analyze_json, check as check_json,
    check_rules as check_rules_json, clear_analysis_cache, resolve_checks, transform,
    transform_async, transform_directives, transform_directives_async, transform_lazy,
    transform_lazy_async, transform_refresh, transform_refresh_async, transform_source_names,
    transform_source_names_async,
};
#[cfg(feature = "node")]
pub use options::{
    DirectiveImportOption, RefreshPassOption, RenderOption, RendererOption, ServerFunctionMeta,
    SourceNamesOption, SourceNamesPassOption, TransformDirectivesOptions,
    TransformDirectivesResult, TransformLazyOptions, TransformOptions, TransformPassesOption,
    TransformRefreshOptions, TransformResult, TransformSourceNamesOptions,
};
#[cfg(feature = "node")]
pub use project_facts::{invalidate_project_facts, project_file_changed};
#[cfg(all(feature = "node", feature = "tsrx"))]
pub use typecheck::{
    ProjectTsrxForTypecheckOptions, TsrxTypecheckEmbeddedRegion, TsrxTypecheckProjectionResult,
    project_tsrx_for_typecheck,
};
