//! The napi exports, each on the compiler's pipeline (`rebuilt.rs`).

use napi::Result;
use napi_derive::napi;

use crate::options::{
    TransformDirectivesOptions, TransformDirectivesResult, TransformLazyOptions, TransformOptions,
    TransformRefreshOptions, TransformResult, TransformSourceNamesOptions,
};
use crate::rebuilt;

/// The `"use server"` directive pass — a second, independent transform over
/// the same parse infrastructure as the JSX pass. Applies to plain
/// `.js`/`.ts` modules as well as JSX/TSX.
#[napi]
pub fn transform_directives(
    code: String,
    options: Option<TransformDirectivesOptions>,
) -> Result<TransformDirectivesResult> {
    rebuilt::transform_directives(&code, options.as_ref())
}

/// The `lazy()` / `lazyModule()` module-URL pass — injects
/// `__SOLID_LAZY_MODULE__:` placeholder arguments into
/// `lazy(() => import("..."))` and `lazyModule(() => import("..."))` calls
/// for the bundler plugin to resolve. Ported from vite-plugin-solid's
/// `lazy-module-url` Babel plugin.
#[napi]
pub fn transform_lazy(
    code: String,
    options: Option<TransformLazyOptions>,
) -> Result<TransformResult> {
    rebuilt::transform_lazy(&code, options.as_ref())
}

/// The solid-refresh HMR pass — wraps components in `$$component(...)`
/// registrations targeting the frozen solid-refresh runtime ABI. Ported from
/// the `solid-refresh` Babel plugin (jsx: false mode).
#[napi]
pub fn transform_refresh(
    code: String,
    options: Option<TransformRefreshOptions>,
) -> Result<TransformResult> {
    rebuilt::transform_refresh(&code, options.as_ref())
}

/// The `sourceNames.primitives` pass — names `createSignal`/`createMemo`/
/// `createStore`/… calls after the identifier they are declared as
/// (`createSignal(0, { name: "count" })`), prefixed with the enclosing
/// non-component function (`createCounter.count`). Plain JavaScript, so it
/// applies to `.js`/`.ts` modules as well as JSX/TSX.
#[napi]
pub fn transform_source_names(
    code: String,
    options: Option<TransformSourceNamesOptions>,
) -> Result<TransformResult> {
    rebuilt::transform_source_names(&code, options.as_ref())
}

/// The JSX transform. With `passes`, they run before it on the same parse and print.
#[napi]
pub fn transform(code: String, options: Option<TransformOptions>) -> Result<TransformResult> {
    rebuilt::transform(&code, options)
}

/// The compiler's facts about a module (ARCHITECTURE.md D4): parse and analysis, no emit. The
/// options are `transform`'s (its `passes` ignored); with `refresh`, the refresh pass's
/// components too, with `component_shapes` the component-shaped functions. Returns JSON (`index.js` parses it into `types.d.ts`'s `Facts`, or throws
/// `{ error, diagnostics }`), offsets in UTF-16 code units: one string crosses the boundary.
#[napi]
pub fn analyze(
    code: String,
    options: Option<TransformOptions>,
    refresh: Option<bool>,
    component_shapes: Option<bool>,
) -> String {
    rebuilt::analyze(
        &code,
        options,
        refresh.unwrap_or(false),
        component_shapes.unwrap_or(false),
    )
}

/// Lints a module on the compiler's own analysis (ARCHITECTURE.md D6): `transform`'s options
/// (its `passes` and `checks` ignored) and `rules` (eslint-plugin-solid's configuration as JSON,
/// as `transform`'s `checks` takes it; `solid/v2-strict` when absent); parse and analysis, no
/// emit. Returns JSON (`index.js` returns its `diagnostics`, or throws `{ error, diagnostics }`),
/// offsets in UTF-16 code units.
#[napi]
pub fn check(
    code: String,
    options: Option<TransformOptions>,
    rules: Option<String>,
) -> Result<String> {
    rebuilt::check(&code, options, rules)
}

/// A lint rule configuration (`true`, or `transform`'s `checks` as JSON) resolved: the levels of
/// the rules it turns on, single-file and cross-module, and its warnings, as JSON
/// (`{ rules, warnings }`). Throws on an unknown preset, rule or level.
#[napi(js_name = "resolveChecks")]
pub fn resolve_checks(config: napi::Either<bool, String>) -> Result<String> {
    rebuilt::resolve_checks(config)
}

/// The lint rules `check` and `transform`'s `checks` know, as `[id, description]` pairs.
#[napi]
pub fn check_rules() -> Vec<Vec<String>> {
    crate::api::check_rules()
        .into_iter()
        .map(|rule| vec![rule.id.to_owned(), rule.description.to_owned()])
        .collect()
}

/// `transform` on the libuv thread pool: the compile runs off the JavaScript thread, so a
/// bundler's concurrent transform hooks compile in parallel.
#[napi(js_name = "transformAsync")]
pub fn transform_async(
    code: String,
    options: Option<TransformOptions>,
) -> napi::bindgen_prelude::AsyncTask<TransformTask> {
    napi::bindgen_prelude::AsyncTask::new(TransformTask { code, options })
}

pub struct TransformTask {
    code: String,
    options: Option<TransformOptions>,
}

/// Resolves to `[code, map, css, cssHash, diagnostics, error]`, which `index.js` shapes as
/// `transform`'s result (or throws, with `error`): a plain array converts the same under napi's
/// `noop` test build, where `#[napi(object)]` types have no JavaScript conversion.
impl napi::Task for TransformTask {
    type Output = TransformResult;
    type JsValue = Vec<Option<String>>;

    fn compute(&mut self) -> Result<TransformResult> {
        rebuilt::transform(&self.code, self.options.take())
    }

    fn resolve(&mut self, _env: napi::Env, output: TransformResult) -> Result<Self::JsValue> {
        Ok(vec![
            Some(output.code),
            output.map,
            output.css,
            output.css_hash,
            output.diagnostics,
            output.error,
            output.identity_read.map(|_| "read".to_owned()),
        ])
    }
}

/// The process's analysis cache (ARCHITECTURE.md D3): what it has done since the process started
/// or [`clear_analysis_cache`]; `null` when it is off (the default; `SOLID_COMPILER_CACHE=1` turns
/// it on).
#[napi(object)]
pub struct AnalysisCacheStats {
    pub hits: f64,
    pub misses: f64,
    pub evictions: f64,
    pub entries: u32,
    /// The estimated size of the analyses it holds.
    pub bytes: f64,
}

#[napi]
pub fn analysis_cache_stats() -> Option<AnalysisCacheStats> {
    crate::cache::stats().map(|stats| AnalysisCacheStats {
        hits: stats.hits as f64,
        misses: stats.misses as f64,
        evictions: stats.evictions as f64,
        entries: u32::try_from(stats.entries).unwrap_or(u32::MAX),
        bytes: stats.bytes as f64,
    })
}

/// Empties the process's analysis cache and zeroes its counters.
#[napi]
pub fn clear_analysis_cache() {
    crate::cache::clear();
}

/// The standalone passes' results (`code`, `map`) as `[code, map]`: a plain array, for napi's
/// `noop` test build (see [`TransformTask`]).
fn code_and_map(output: TransformResult) -> Vec<Option<String>> {
    vec![Some(output.code), output.map]
}

/// `transformLazy` on the libuv thread pool (as [`transform_async`]): resolves to
/// `[code, map]`, rejects with `transformLazy`'s error.
#[napi(js_name = "transformLazyAsync")]
pub fn transform_lazy_async(
    code: String,
    options: Option<TransformLazyOptions>,
) -> napi::bindgen_prelude::AsyncTask<TransformLazyTask> {
    napi::bindgen_prelude::AsyncTask::new(TransformLazyTask { code, options })
}

pub struct TransformLazyTask {
    code: String,
    options: Option<TransformLazyOptions>,
}

impl napi::Task for TransformLazyTask {
    type Output = TransformResult;
    type JsValue = Vec<Option<String>>;

    fn compute(&mut self) -> Result<TransformResult> {
        rebuilt::transform_lazy(&self.code, self.options.as_ref())
    }

    fn resolve(&mut self, _env: napi::Env, output: TransformResult) -> Result<Self::JsValue> {
        Ok(code_and_map(output))
    }
}

/// `transformRefresh` on the libuv thread pool: resolves to `[code, map]`.
#[napi(js_name = "transformRefreshAsync")]
pub fn transform_refresh_async(
    code: String,
    options: Option<TransformRefreshOptions>,
) -> napi::bindgen_prelude::AsyncTask<TransformRefreshTask> {
    napi::bindgen_prelude::AsyncTask::new(TransformRefreshTask { code, options })
}

pub struct TransformRefreshTask {
    code: String,
    options: Option<TransformRefreshOptions>,
}

impl napi::Task for TransformRefreshTask {
    type Output = TransformResult;
    type JsValue = Vec<Option<String>>;

    fn compute(&mut self) -> Result<TransformResult> {
        rebuilt::transform_refresh(&self.code, self.options.as_ref())
    }

    fn resolve(&mut self, _env: napi::Env, output: TransformResult) -> Result<Self::JsValue> {
        Ok(code_and_map(output))
    }
}

/// `transformSourceNames` on the libuv thread pool: resolves to `[code, map]`.
#[napi(js_name = "transformSourceNamesAsync")]
pub fn transform_source_names_async(
    code: String,
    options: Option<TransformSourceNamesOptions>,
) -> napi::bindgen_prelude::AsyncTask<TransformSourceNamesTask> {
    napi::bindgen_prelude::AsyncTask::new(TransformSourceNamesTask { code, options })
}

pub struct TransformSourceNamesTask {
    code: String,
    options: Option<TransformSourceNamesOptions>,
}

impl napi::Task for TransformSourceNamesTask {
    type Output = TransformResult;
    type JsValue = Vec<Option<String>>;

    fn compute(&mut self) -> Result<TransformResult> {
        rebuilt::transform_source_names(&self.code, self.options.as_ref())
    }

    fn resolve(&mut self, _env: napi::Env, output: TransformResult) -> Result<Self::JsValue> {
        Ok(code_and_map(output))
    }
}

/// `transformDirectives` on the libuv thread pool. Resolves to rows of strings: first
/// `[code, map, valid]` (`valid` is `"valid"` or absent), then one `[id, name, ...exports]` per
/// extracted function, which `index.js` shapes as `transformDirectives`'s result.
#[napi(js_name = "transformDirectivesAsync")]
pub fn transform_directives_async(
    code: String,
    options: Option<TransformDirectivesOptions>,
) -> napi::bindgen_prelude::AsyncTask<TransformDirectivesTask> {
    napi::bindgen_prelude::AsyncTask::new(TransformDirectivesTask { code, options })
}

pub struct TransformDirectivesTask {
    code: String,
    options: Option<TransformDirectivesOptions>,
}

impl napi::Task for TransformDirectivesTask {
    type Output = TransformDirectivesResult;
    type JsValue = Vec<Vec<Option<String>>>;

    fn compute(&mut self) -> Result<TransformDirectivesResult> {
        rebuilt::transform_directives(&self.code, self.options.as_ref())
    }

    fn resolve(
        &mut self,
        _env: napi::Env,
        output: TransformDirectivesResult,
    ) -> Result<Self::JsValue> {
        let mut rows = Vec::with_capacity(output.functions.len() + 1);
        rows.push(vec![
            Some(output.code),
            output.map,
            output.valid.then(|| "valid".to_owned()),
        ]);
        rows.extend(output.functions.into_iter().map(|function| {
            [function.id, function.name]
                .into_iter()
                .chain(function.exports)
                .map(Some)
                .collect()
        }));
        Ok(rows)
    }
}
