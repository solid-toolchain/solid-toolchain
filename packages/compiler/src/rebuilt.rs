//! The compiler behind the napi option and result types.

use crate::api::{self, CompileOptions, Generate, Renderer, SourceNames, Syntax, Wrapper};
use crate::options::{
    DirectiveImportOption, ServerFunctionMeta, TransformDirectivesOptions,
    TransformDirectivesResult, TransformLazyOptions, TransformOptions, TransformPassesOption,
    TransformRefreshOptions, TransformResult, TransformSourceNamesOptions,
};
use napi::{Either, Error, Result};

fn to_napi(output: solid_compile::Output) -> TransformResult {
    let (css, css_hash) = match output.css {
        Some(stylesheet) => (Some(stylesheet.css), stylesheet.hash),
        None => (None, None),
    };
    TransformResult {
        code: output.code,
        map: output.map,
        css,
        css_hash,
        diagnostics: None,
        error: None,
    }
}

/// `transform`'s outcome: the output with its diagnostics, or the compile error as data.
fn transform_outcome(
    source: &str,
    outcome: std::result::Result<solid_compile::Output, solid_compile::Diagnostic>,
) -> TransformResult {
    match outcome {
        Ok(output) => {
            let diagnostics = crate::diagnostics::to_json(source, &output.diagnostics);
            TransformResult {
                diagnostics,
                ..to_napi(output)
            }
        }
        Err(error) => TransformResult {
            code: String::new(),
            map: None,
            css: None,
            css_hash: None,
            diagnostics: crate::diagnostics::to_json(source, std::slice::from_ref(&error)),
            error: Some(error.message),
        },
    }
}

fn error(diagnostic: solid_compile::Diagnostic) -> Error {
    Error::from_reason(diagnostic.message)
}

pub fn transform_lazy(
    code: &str,
    options: Option<&TransformLazyOptions>,
) -> Result<TransformResult> {
    let options = solid_compile::LazyOptions {
        filename: options.and_then(|o| o.filename.as_deref()),
        source_map: options.and_then(|o| o.source_map).unwrap_or(false),
    };
    solid_compile::transform_lazy(code, &options)
        .map(to_napi)
        .map_err(error)
}

pub fn transform_refresh(
    code: &str,
    options: Option<&TransformRefreshOptions>,
) -> Result<TransformResult> {
    let bundler = bundler(options.and_then(|o| o.bundler.as_deref()))?;
    if options.and_then(|o| o.jsx) == Some(true) {
        return Err(Error::from_reason(
            "transformRefresh does not support `jsx: true` (JSX-granularity mode); pass `jsx: false` like vite-plugin-solid does",
        ));
    }
    let options = solid_compile::RefreshOptions {
        filename: options.and_then(|o| o.filename.as_deref()),
        bundler,
        fix_render: options.and_then(|o| o.fix_render).unwrap_or(true),
        granular: options.and_then(|o| o.granular).unwrap_or(true),
        import_source: options.and_then(|o| o.import_source.as_deref()),
        source_map: options.and_then(|o| o.source_map).unwrap_or(false),
    };
    solid_compile::transform_refresh(code, &options)
        .map(to_napi)
        .map_err(error)
}

fn bundler(bundler: Option<&str>) -> Result<solid_compile::Bundler> {
    match bundler {
        None | Some("standard") => Ok(solid_compile::Bundler::Standard),
        Some("vite") => Ok(solid_compile::Bundler::Vite),
        Some(other) => Err(Error::from_reason(format!(
            "transformRefresh `bundler` option must be \"vite\" or \"standard\", got {other:?}"
        ))),
    }
}

/// `transform`'s `passes`, with `transformRefresh`'s defaults.
fn passes<'o>(
    option: Option<&'o TransformPassesOption>,
    root: Option<&'o str>,
) -> Result<solid_compile::Passes<'o>> {
    let Some(option) = option else {
        return Ok(solid_compile::Passes::default());
    };
    let refresh = match &option.refresh {
        None => None,
        Some(refresh) => Some(solid_compile::RefreshPass {
            bundler: bundler(refresh.bundler.as_deref())?,
            fix_render: refresh.fix_render.unwrap_or(true),
            granular: refresh.granular.unwrap_or(true),
            import_source: refresh.import_source.as_deref(),
        }),
    };
    Ok(solid_compile::Passes {
        source_names: option
            .source_names
            .as_ref()
            .map(|names| solid_compile::SourceNamesPass {
                locations: names.locations.unwrap_or(true),
                root,
            }),
        lazy: option.lazy.unwrap_or(false),
        refresh,
    })
}

pub fn transform_source_names(
    code: &str,
    options: Option<&TransformSourceNamesOptions>,
) -> Result<TransformResult> {
    let options = solid_compile::SourceNamesOptions {
        filename: options.and_then(|o| o.filename.as_deref()),
        locations: options.and_then(|o| o.locations).unwrap_or(true),
        root: options.and_then(|o| o.root.as_deref()),
        source_map: options.and_then(|o| o.source_map).unwrap_or(false),
    };
    solid_compile::transform_source_names(code, &options)
        .map(to_napi)
        .map_err(error)
}

pub fn transform_directives(
    code: &str,
    options: Option<&TransformDirectivesOptions>,
) -> Result<TransformDirectivesResult> {
    let client = match options.and_then(|o| o.mode.as_deref()) {
        Some("server") => false,
        Some("client") => true,
        _ => {
            return Err(Error::from_reason(
                "transformDirectives requires a `mode` option of \"server\" or \"client\"",
            ));
        }
    };
    let dev = match options.and_then(|o| o.env.as_deref()) {
        None | Some("production") => false,
        Some("development") => true,
        _ => {
            return Err(Error::from_reason(
                "transformDirectives `env` option must be \"production\" or \"development\"",
            ));
        }
    };
    let options = solid_compile::DirectivesOptions {
        filename: options.and_then(|o| o.filename.as_deref()),
        root: options.and_then(|o| o.root.as_deref()),
        client,
        dev,
        directive: options.and_then(|o| o.directive.as_deref()),
        source_map: options.and_then(|o| o.source_map).unwrap_or(false),
        register: options.and_then(|o| o.register.as_ref()).map(import_option),
        create: options.and_then(|o| o.create.as_ref()).map(import_option),
    };
    let output = solid_compile::transform_directives(code, &options).map_err(error)?;
    // Warnings go to stderr.
    for diagnostic in &output.diagnostics {
        eprintln!("{}", diagnostic.message);
    }
    Ok(TransformDirectivesResult {
        code: output.code,
        map: output.map,
        valid: output.server_functions.valid,
        functions: output
            .server_functions
            .functions
            .into_iter()
            .map(|function| ServerFunctionMeta {
                id: function.id,
                name: function.name,
                exports: function.exports,
            })
            .collect(),
    })
}

fn import_option(option: &DirectiveImportOption) -> solid_compile::ImportOption<'_> {
    solid_compile::ImportOption {
        default: option.kind.as_deref() == Some("default"),
        name: option.name.as_deref(),
        source: &option.source,
    }
}

/// The JSX transform: the napi options decoded into the Rust API's [`CompileOptions`] (the
/// public defaults applied), and a `generate` mode it does not implement reported after the
/// module's parse error.
pub fn transform(code: &str, options: Option<TransformOptions>) -> Result<TransformResult> {
    transform_observed(code, options, None)
}

/// [`transform`] showing the module as written to `observer` (the dev server's project store).
pub fn transform_observed(
    code: &str,
    options: Option<TransformOptions>,
    observer: Option<&mut dyn solid_compile::AsWritten>,
) -> Result<TransformResult> {
    let mut options = options.unwrap_or_default();
    let syntax = syntax(options.syntax.as_deref());
    let generate = match options.generate.as_deref() {
        None | Some("dom") => Generate::Dom,
        Some("ssr") => Generate::Ssr,
        Some("universal") => Generate::Universal,
        Some("dynamic") => Generate::Dynamic,
        Some(_) => {
            let filename = options.filename.as_deref();
            return Ok(transform_outcome(
                code,
                solid_compile::transform_unknown_generate(
                    code,
                    filename,
                    api::is_tsrx(syntax, filename),
                    options.require_import_source.as_deref(),
                ),
            ));
        }
    };
    let checks = check_rules(options.checks.take())?;
    let passes_option = options.passes.take();
    let passes_root = options.root.clone();
    let passes = passes(passes_option.as_ref(), passes_root.as_deref())?;
    let mut options = compile_options(options, syntax, generate);
    options.checks = checks;
    Ok(transform_outcome(
        code,
        api::transform_observed(code, &options, passes, observer),
    ))
}

/// `checks` (or `check`'s `rules`) as the Rust API's rules: `true` every rule as a warning, an
/// object the rules it does not turn `"off"`. An unknown rule or level is an option error.
pub(crate) fn check_rules(
    option: Option<Either<bool, std::collections::HashMap<String, String>>>,
) -> Result<Vec<api::CheckRule>> {
    let map = match option {
        None | Some(Either::A(false)) => return Ok(Vec::new()),
        Some(Either::A(true)) => {
            return Ok(api::check_rules()
                .into_iter()
                .map(|rule| api::CheckRule::new(rule.id, api::Severity::Warning))
                .collect());
        }
        Some(Either::B(map)) => map,
    };
    let known = api::check_rules();
    let mut rules = Vec::with_capacity(map.len());
    for (rule, level) in map {
        if !known.iter().any(|known| known.id == rule) {
            return Err(Error::from_reason(format!(
                "@solidjs/compiler unknown lint rule `{rule}` (known: {})",
                known
                    .iter()
                    .map(|rule| rule.id)
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        let severity = match level.as_str() {
            "off" => continue,
            "warn" => api::Severity::Warning,
            "error" => api::Severity::Error,
            other => {
                return Err(Error::from_reason(format!(
                    "@solidjs/compiler lint rule `{rule}` level must be \"off\", \"warn\" or \"error\", got {other:?}"
                )));
            }
        };
        rules.push(api::CheckRule::new(rule, severity));
    }
    // A map has no order: run (and report) the rules in id order.
    rules.sort_by(|a, b| a.rule.cmp(&b.rule));
    Ok(rules)
}

/// The napi options as the Rust API's [`CompileOptions`], the public defaults applied.
fn compile_options(
    options: TransformOptions,
    syntax: Syntax,
    generate: Generate,
) -> CompileOptions {
    let dev = options.dev.unwrap_or(false);
    CompileOptions {
        filename: options.filename,
        root: options.root,
        syntax,
        module_name: options
            .module_name
            .unwrap_or_else(|| api::DEFAULT_MODULE_NAME.to_owned()),
        generate,
        hydratable: options.hydratable.unwrap_or(false),
        hoist_props: options.hoist_props.unwrap_or(true),
        dev,
        // `sourceNames` follows `dev`: unset, every kind is `dev`; in the object form each kind
        // left unspecified is `dev`. Production output is untouched unless asked for. Same
        // resolution as the Babel plugin's `sourceNames()`.
        source_names: match options.source_names {
            None => SourceNames::all(dev),
            Some(Either::A(enabled)) => SourceNames::all(enabled),
            Some(Either::B(picked)) => SourceNames {
                components: picked.components.unwrap_or(dev),
                bindings: picked.bindings.unwrap_or(dev),
                locations: picked.locations.unwrap_or(dev),
            },
        },
        source_map: options.source_map.unwrap_or(false),
        context_to_custom_elements: options.context_to_custom_elements.unwrap_or(true),
        delegate_events: options.delegate_events.unwrap_or(true),
        delegated_events: options.delegated_events.unwrap_or_default(),
        omit_quotes: options.omit_quotes.unwrap_or(true),
        omit_attribute_spacing: options.omit_attribute_spacing.unwrap_or(true),
        inline_styles: options.inline_styles.unwrap_or(true),
        effect_wrapper: wrapper(options.effect_wrapper),
        wrap_conditionals: options.wrap_conditionals.unwrap_or(true),
        lower_show: options.lower_show.unwrap_or(!dev),
        memo_wrapper: wrapper(options.memo_wrapper),
        static_marker: options.static_marker.unwrap_or_else(|| "@static".into()),
        require_import_source: options.require_import_source,
        validate: options.validate.unwrap_or(true),
        omit_nested_closing_tags: options.omit_nested_closing_tags.unwrap_or(false),
        omit_last_closing_tag: options.omit_last_closing_tag.unwrap_or(true),
        built_ins: options
            .built_ins
            .unwrap_or_else(solid_compile::default_built_ins),
        renderers: options
            .renderers
            .unwrap_or_default()
            .into_iter()
            .map(|renderer| Renderer {
                name: renderer.name,
                module_name: renderer.module_name,
                elements: renderer.elements,
            })
            .collect(),
        // `transform` decodes `checks` itself (an option error is thrown, not compiled).
        checks: Vec::new(),
    }
}

/// `analyze`: the napi options decoded as `transform` decodes them (its `passes` ignored), and
/// the facts as JSON (`crate::facts_json`), or the compile error as `{ error, diagnostics }`.
pub fn analyze(
    code: &str,
    options: Option<TransformOptions>,
    refresh: bool,
    component_shapes: bool,
) -> String {
    let mut options = options.unwrap_or_default();
    options.passes = None;
    options.checks = None;
    let syntax = syntax(options.syntax.as_deref());
    let generate = match options.generate.as_deref() {
        None | Some("dom") => Generate::Dom,
        Some("ssr") => Generate::Ssr,
        Some("universal") => Generate::Universal,
        Some("dynamic") => Generate::Dynamic,
        Some(_) => {
            let error = solid_compile::Diagnostic::error(
                "solid/configuration",
                Default::default(),
                solid_compile::UNKNOWN_GENERATE,
            );
            return crate::facts_json::error(code, &error);
        }
    };
    let compile = compile_options(options, syntax, generate);
    match api::analyze_internal(code, &compile, refresh, component_shapes) {
        Ok(analysis) => crate::facts_json::analysis(code, &analysis),
        Err(error) => crate::facts_json::error(code, &error),
    }
}

/// `check`: the napi options decoded as `transform` decodes them (its `passes` and `checks`
/// ignored), `rules` as `transform`'s `checks` (every rule as a warning when absent), and the
/// diagnostics as JSON (`{ diagnostics }`), or the compile error as `{ error, diagnostics }`.
pub fn check(
    code: &str,
    options: Option<TransformOptions>,
    rules: Option<std::collections::HashMap<String, String>>,
) -> Result<String> {
    let rules = check_rules(Some(rules.map_or(Either::A(true), Either::B)))?;
    let mut options = options.unwrap_or_default();
    options.passes = None;
    options.checks = None;
    let syntax = syntax(options.syntax.as_deref());
    let generate = match options.generate.as_deref() {
        None | Some("dom") => Generate::Dom,
        Some("ssr") => Generate::Ssr,
        Some("universal") => Generate::Universal,
        Some("dynamic") => Generate::Dynamic,
        Some(_) => {
            let error = solid_compile::Diagnostic::error(
                "solid/configuration",
                Default::default(),
                solid_compile::UNKNOWN_GENERATE,
            );
            return Ok(crate::facts_json::error(code, &error));
        }
    };
    let compile = compile_options(options, syntax, generate);
    Ok(match api::check_internal(code, &compile, Some(&rules)) {
        Ok(diagnostics) => format!(
            "{{\"diagnostics\":{}}}",
            crate::diagnostics::to_json(code, &diagnostics).unwrap_or_else(|| "[]".into())
        ),
        Err(error) => crate::facts_json::error(code, &error),
    })
}

/// Same fallthrough as the Babel plugin's `isTsrxSource`: any value other than "tsrx"/"jsx"
/// behaves as "auto".
fn syntax(option: Option<&str>) -> Syntax {
    match option {
        Some("tsrx") => Syntax::Tsrx,
        Some("jsx") => Syntax::Jsx,
        _ => Syntax::Auto,
    }
}

fn wrapper(option: Option<Either<bool, String>>) -> Wrapper {
    match option {
        None | Some(Either::A(true)) => Wrapper::Default,
        Some(Either::A(false)) => Wrapper::Disabled,
        Some(Either::B(name)) => Wrapper::Name(name),
    }
}
