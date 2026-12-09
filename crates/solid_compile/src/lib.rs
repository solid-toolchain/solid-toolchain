//! The pipeline: parse once, compute the facts every pass needs on the untouched tree, run the
//! passes in order on that one tree, and print once.
//!
//! Each public function is one of the compiler's entry points, as a choice of passes.

mod cache;
pub mod check;
pub mod facts;
mod session;
pub mod verdicts;

pub use cache::{ANALYSIS_BYTES_PER_SOURCE_BYTE, AnalysisCache, AnalysisKey, CachedAnalysis};
pub use check::{
    CheckAnalysis, CheckOptions, RuleSetting, analyze_for_checks, analyze_for_checks_as_written,
    check,
};
pub use facts::{AnalyzeOptions, FACTS_API_VERSION, analyze, analyze_in, analyze_module};
use oxc_allocator::Allocator;
pub use session::{Identity, JsxAnalysis, Parts, PassesRun, Session};
pub use solid_emit_dom::{DomOptions, DynamicOptions, UniversalOptions};
pub use solid_emit_ssr::SsrOptions;
use solid_kernel::SourceType;
pub use solid_kernel::location;
pub use solid_kernel::{Diagnostic, Severity, compose_maps};
pub use solid_passes::Bundler;
pub use solid_passes::Generate;
use solid_passes::{Jsx, Lazy, Pass, PassCx, Refresh, RuntimeImport, ServerFns, SourceNames};
pub use solid_passes::{ServerFunction, ServerFunctions};
pub use solid_plan::Unsupported;
pub use solid_semantic::AnalysisOptions;
use solid_semantic::ServerOptions;
pub use solid_semantic::host;
/// What a project host reads of the whole program from its root (`host::Host::program`).
pub use solid_semantic::program;
pub use solid_syntax::Module;

pub struct Output {
    pub code: String,
    pub map: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
    /// What `transformDirectives` extracted; empty for the other entry points.
    pub server_functions: ServerFunctions,
    /// A TSRX module's scoped styles; `None` for every other input.
    pub css: Option<Stylesheet>,
    /// A check whose outcome rests on Solid's identity, where the host can still ask its
    /// resolver for it ([`host::Alias::OpaqueSolidAsk`], read as kept), reported something
    /// (`solid_check::identity_rules`): `diagnostics` hold only if the resolver keeps Solid's
    /// packages in place there, else the host checks again with the entry opaque. Those rules'
    /// errors do not fail the compile (no pass, stage or emit sees them); every other rule's do,
    /// as without the entry. A host that does not decide must not pass the entry.
    pub identity_read: bool,
}

/// The scoped CSS a TSRX module extracts from its `<style>` elements. A TSRX module without one
/// still has a stylesheet, with empty `css` and no `hash`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stylesheet {
    /// Every stylesheet of the module, joined.
    pub css: String,
    /// The scope classes, joined with spaces; `None` without a `<style>`.
    pub hash: Option<String>,
}

impl Output {
    /// The input, unparsed.
    fn source(source: &str) -> Self {
        Self {
            code: source.to_owned(),
            map: None,
            diagnostics: Vec::new(),
            server_functions: ServerFunctions::default(),
            css: None,
            identity_read: false,
        }
    }
}

/// What to return when no pass changed anything.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WhenUnchanged {
    /// The input, unprinted and without a map.
    ReturnSource,
}

struct Run<'p> {
    passes: &'p [&'p dyn Pass],
    analysis: AnalysisOptions<'p>,
    source_type: SourceType,
    source_map: bool,
    when_unchanged: WhenUnchanged,
}

fn run(source: &str, path: &str, run: Run<'_>) -> Result<Output, Diagnostic> {
    solid_kernel::stack::for_source(source, move || run_on_stack(source, path, run))
}

fn run_on_stack(source: &str, path: &str, run: Run<'_>) -> Result<Output, Diagnostic> {
    let allocator = Allocator::default();
    let mut session = Session::parse(&allocator, source, path, run.source_type, run.analysis)?;
    let passed = session.run_passes(run.passes)?;
    let Parts {
        mut module,
        diagnostics,
        ..
    } = session.into_parts();
    if !passed.changed && run.when_unchanged == WhenUnchanged::ReturnSource {
        return Ok(Output {
            code: source.to_owned(),
            map: None,
            diagnostics: diagnostics.into_vec(),
            server_functions: passed.server_functions,
            css: None,
            identity_read: false,
        });
    }
    let printed = solid_kernel::print(
        &allocator,
        &mut module.program,
        run.source_map.then_some(path),
    );
    Ok(Output {
        code: printed.code,
        map: printed.map,
        diagnostics: diagnostics.into_vec(),
        server_functions: passed.server_functions,
        css: None,
        identity_read: false,
    })
}

pub struct LazyOptions<'o> {
    /// Without a filename there is no module to resolve against, and the input is returned.
    pub filename: Option<&'o str>,
    pub source_map: bool,
}

/// The `lazy()` module-URL pass on its own (`transformLazy`).
pub fn transform_lazy(source: &str, options: &LazyOptions<'_>) -> Result<Output, Diagnostic> {
    let Some(filename) = options.filename else {
        return Ok(Output::source(source));
    };
    run(
        source,
        filename,
        Run {
            passes: &[&Lazy],
            analysis: AnalysisOptions::default(),
            source_type: solid_syntax::lenient_source_type(filename),
            source_map: options.source_map,
            when_unchanged: WhenUnchanged::ReturnSource,
        },
    )
}

pub struct RefreshOptions<'o> {
    /// Names the module in `location` metadata (relative to `root`) and the source map; without
    /// one there are no locations.
    pub filename: Option<&'o str>,
    /// The directory `location` paths are relative to; the working directory when `None`, as in
    /// the Babel plugin.
    pub root: Option<&'o str>,
    pub bundler: Bundler,
    pub fix_render: bool,
    pub granular: bool,
    /// The runtime module, `solid-refresh` by default (`solid-js/refresh` ships the same ABI).
    pub import_source: Option<&'o str>,
    pub source_map: bool,
}

/// The refresh pass's settings, shared by `transformRefresh` and `transform`'s `passes`.
#[derive(Clone, Copy, Debug)]
pub struct RefreshPass<'o> {
    pub bundler: Bundler,
    pub fix_render: bool,
    pub granular: bool,
    /// The runtime module, `solid-refresh` by default (`solid-js/refresh` ships the same ABI).
    pub import_source: Option<&'o str>,
    /// The directory `location` paths are relative to; the working directory when `None`, as in
    /// the Babel plugin (#426: `transform` gives its `root`, so a given root is never ignored).
    pub root: Option<&'o str>,
}

impl RefreshPass<'_> {
    fn pass(&self, filename: Option<&str>) -> Refresh {
        Refresh {
            bundler: self.bundler,
            fix_render: self.fix_render,
            granular: self.granular,
            location_base: filename
                .map(|filename| solid_kernel::location::relative_path(self.root, filename)),
            import_source: self.import_source.unwrap_or("solid-refresh").to_owned(),
        }
    }
}

/// The solid-refresh HMR pass on its own (`transformRefresh`).
pub fn transform_refresh(source: &str, options: &RefreshOptions<'_>) -> Result<Output, Diagnostic> {
    let refresh = RefreshPass {
        bundler: options.bundler,
        fix_render: options.fix_render,
        granular: options.granular,
        import_source: options.import_source,
        root: options.root,
    }
    .pass(options.filename);
    let path = options.filename.unwrap_or("module.tsx");
    run(
        source,
        path,
        Run {
            passes: &[&refresh],
            analysis: AnalysisOptions {
                refresh: refresh.analysis(),
                ..AnalysisOptions::default()
            },
            source_type: solid_syntax::lenient_source_type(path),
            source_map: options.source_map,
            when_unchanged: WhenUnchanged::ReturnSource,
        },
    )
}

pub struct SourceNamesOptions<'o> {
    /// Decides the dialect and names the file in `loc` and in the map. Without one, no `loc`.
    pub filename: Option<&'o str>,
    /// Write each call's `loc` after its `name`.
    pub locations: bool,
    /// The directory `loc` paths are relative to; the working directory when `None`.
    pub root: Option<&'o str>,
    pub source_map: bool,
}

/// The reactive-primitive naming pass on its own (`transformSourceNames`).
pub fn transform_source_names(
    source: &str,
    options: &SourceNamesOptions<'_>,
) -> Result<Output, Diagnostic> {
    // Nothing can import a primitive: return the input without parsing it.
    if !solid_semantic::source_names::PRIMITIVE_SOURCES
        .iter()
        .any(|module| source.contains(module))
    {
        return Ok(Output::source(source));
    }
    let location_base = options
        .filename
        .filter(|_| options.locations)
        .map(|filename| solid_kernel::location::relative_path(options.root, filename));
    let path = options.filename.unwrap_or("input.tsx");
    run(
        source,
        path,
        Run {
            passes: &[&SourceNames {
                location_base: location_base.as_deref(),
            }],
            source_type: solid_syntax::lenient_source_type(path),
            source_map: options.source_map,
            when_unchanged: WhenUnchanged::ReturnSource,
            analysis: AnalysisOptions::default(),
        },
    )
}

/// The server-function runtime, unless an integration points the imports elsewhere.
const SERVER_RUNTIME: &str = "@solidjs/web/server-functions";

/// A runtime import override: `{ kind: "named" | "default", name, source }`.
pub struct ImportOption<'o> {
    pub default: bool,
    pub name: Option<&'o str>,
    pub source: &'o str,
}

pub struct DirectivesOptions<'o> {
    /// Required: function ids hash the file's path.
    pub filename: Option<&'o str>,
    /// Ids hash the path relative to it, so client and server builds of one checkout agree.
    pub root: Option<&'o str>,
    /// The client build replaces server functions with references; the server registers them.
    pub client: bool,
    /// Pass each function's name to the runtime, for devtools.
    pub dev: bool,
    /// `use server` by default.
    pub directive: Option<&'o str>,
    pub source_map: bool,
    /// `registerServerReference`, used on the server.
    pub register: Option<ImportOption<'o>>,
    /// `createServerReference`, used on both sides.
    pub create: Option<ImportOption<'o>>,
}

fn runtime_import<'o>(option: Option<&ImportOption<'o>>, name: &'o str) -> RuntimeImport<'o> {
    match option {
        Some(option) => RuntimeImport {
            default: option.default,
            name: option.name.unwrap_or(name),
            source: option.source,
        },
        None => RuntimeImport {
            default: false,
            name,
            source: SERVER_RUNTIME,
        },
    }
}

/// The `"use server"` pass on its own (`transformDirectives`): extraction, then, on the client,
/// removal of what only the extracted functions used.
pub fn transform_directives(
    source: &str,
    options: &DirectivesOptions<'_>,
) -> Result<Output, Diagnostic> {
    let Some(filename) = options.filename else {
        return Err(Diagnostic::error(
            "solid/configuration",
            solid_kernel::Span::default(),
            "transformDirectives requires a `filename` option (function IDs hash the file path)",
        ));
    };
    let directive = options.directive.unwrap_or(DEFAULT_SERVER_DIRECTIVE);
    let relative = solid_kernel::location::relative_path(options.root, filename);
    let pass = ServerFns {
        filename,
        directive,
        client: options.client,
        dev: options.dev,
        hash: format!("{:x}", solid_kernel::hash::xxhash32(relative.as_bytes(), 0)),
        register: runtime_import(options.register.as_ref(), "registerServerReference"),
        create: runtime_import(options.create.as_ref(), "createServerReference"),
    };
    // Only the runtime's own `broadcast` is checked: the default module, or the one an
    // integration points the imports at.
    let runtime_sources: Vec<&str> = std::iter::once(SERVER_RUNTIME)
        .chain(options.register.iter().map(|option| option.source))
        .chain(options.create.iter().map(|option| option.source))
        .collect();
    run(
        source,
        filename,
        Run {
            passes: &[&pass],
            analysis: AnalysisOptions {
                server: ServerOptions {
                    directive,
                    client: options.client,
                    runtime_sources: &runtime_sources,
                    extracted: true,
                },
                ..AnalysisOptions::default()
            },
            source_type: solid_syntax::lenient_source_type(filename),
            source_map: options.source_map,
            when_unchanged: WhenUnchanged::ReturnSource,
        },
    )
}

pub struct TransformOptions<'o> {
    pub filename: Option<&'o str>,
    /// Compile only modules whose comments declare `@jsxImportSource <source>`; others are
    /// returned as written.
    pub require_import_source: Option<&'o str>,
    /// Route the file through the TSRX frontend (the `syntax` option, or a `.tsrx` name).
    pub tsrx: bool,
    pub source_map: bool,
    /// The comment that marks an expression static (`@static`).
    pub static_marker: &'o str,
    /// The components imported from the runtime unless a binding shadows them (`builtIns`).
    pub built_ins: &'o [String],
    /// Rewrite `<Show>` before the transform (`lowerShow`; it takes effect with
    /// `wrapConditionals` and a memo wrapper).
    pub lower_show: bool,
    /// The output mode and its options.
    pub generate: Generate<'o>,
    /// The passes to run before the JSX pass, on the same tree (`passes`).
    pub passes: Passes<'o>,
    /// The directive the server-function pass extracts on this module (`serverDirective`,
    /// [`DEFAULT_SERVER_DIRECTIVE`] by default), `None` where no server-function pass runs on
    /// it (server functions off, or their filter leaves the module out). The JSX transform
    /// never runs that pass; its facts read the directive (server-only code, the capture
    /// check), and `solid/no-invalid-server-capture` reports nothing without a pass.
    pub server_directive: Option<&'o str>,
    /// What the host knows of the project (`solid_semantic::host`): whether TypeScript checks
    /// this file when it is JavaScript with no pragma, and the render configuration. Only the
    /// checks read it; unknown by default. A compile's host fills the render configuration's
    /// output mode with its own ([`TransformOptions::render_config`]).
    pub host: solid_semantic::host::Host<'o>,
}

/// The server-function directive when nothing configures another (`transformDirectives`'
/// `directive`, `serverDirective`).
pub const DEFAULT_SERVER_DIRECTIVE: &str = "use server";

/// What `transform` runs before the JSX pass: what `transformSourceNames`, `transformLazy` and
/// `transformRefresh` would have done to the module, in that order, on the tree the JSX pass then
/// lowers. One parse and one print.
#[derive(Clone, Copy, Debug, Default)]
pub struct Passes<'o> {
    /// The reactive-primitive naming pass (`transformSourceNames`), first.
    pub source_names: Option<SourceNamesPass<'o>>,
    /// The `lazy()` module-URL pass (nothing without a `filename`, as `transformLazy`).
    pub lazy: bool,
    pub refresh: Option<RefreshPass<'o>>,
}

impl Passes<'_> {
    fn any(&self) -> bool {
        self.source_names.is_some() || self.lazy || self.refresh.is_some()
    }
}

/// The naming pass's settings in `passes`: `transformSourceNames`'s options less `filename` and
/// `sourceMap`, which `transform` gives.
#[derive(Clone, Copy, Debug, Default)]
pub struct SourceNamesPass<'o> {
    /// Write each call's `loc` after its `name` (needs a `filename`).
    pub locations: bool,
    /// The directory `loc` paths are relative to; the working directory when `None`.
    pub root: Option<&'o str>,
}

/// The compiler's static marker by default (`staticMarker`).
pub const DEFAULT_STATIC_MARKER: &str = "@static";

/// The control-flow components imported from the runtime by default (`builtIns`).
pub const DEFAULT_BUILT_INS: [&str; 10] = [
    "For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored",
];

pub fn default_built_ins() -> Vec<String> {
    DEFAULT_BUILT_INS
        .iter()
        .map(|name| (*name).to_owned())
        .collect()
}

/// The JSX transform (`transform` with `generate: "dom"`, `"ssr"`, `"universal"` or
/// `"dynamic"`). A parse error is the compile error the parser reports, and an unknown extension
/// is a configuration error (`solid/configuration`).
pub fn transform(source: &str, options: &TransformOptions<'_>) -> Result<Output, Diagnostic> {
    transform_with(source, options, None)
}

/// [`transform`] with a host's analysis cache (ARCHITECTURE.md D3): the module's facts and
/// plans are taken from `cache` when it holds them for the same key, and stored in it when it
/// does not. The output is the same either way.
pub fn transform_with(
    source: &str,
    options: &TransformOptions<'_>,
    cache: Option<&dyn AnalysisCache>,
) -> Result<Output, Diagnostic> {
    transform_with_checks(source, options, cache, &[])
}

/// [`transform_with`] that also runs `checks` (ARCHITECTURE.md D6) on the same session: on the
/// JSX transform's own analysis of the module as written, so they cost no parse and no
/// analysis (with passes before the transform, which change the tree, they run on the first
/// analysis those passes read). Their diagnostics join the output's; the output is the same
/// with or without them. TSRX modules, and modules `requireImportSource` skips, are not checked.
pub fn transform_with_checks(
    source: &str,
    options: &TransformOptions<'_>,
    cache: Option<&dyn AnalysisCache>,
    checks: &[RuleSetting],
) -> Result<Output, Diagnostic> {
    transform_observed(source, options, cache, checks, None)
}

/// A reader of the module as written on a compile's own session: the Vite dev server's project
/// store (ARCHITECTURE.md D10) takes a module's import scan, summary and cross-module uses from
/// the parse and the analysis its compile makes anyway, instead of a load of its own.
pub trait AsWritten {
    /// Called once per compile, on the module as written, before any pass or normalization
    /// changes the tree (never for TSRX, whose tree is generated). `next` is what the transform
    /// reads next on this tree (empty when it reads nothing before it normalizes): requesting it
    /// with one's own facts computes them once for both. The observer must leave the tree and
    /// the session's diagnostics as they are ([`check::analyze_for_checks_as_written`] does),
    /// so the output is the same with or without it.
    fn as_written(&mut self, session: &mut Session<'_, '_>, next: solid_semantic::Needs);
}

/// [`transform_with_checks`] that shows the module as written to `observer` ([`AsWritten`]).
/// The output is the same with or without it.
pub fn transform_observed(
    source: &str,
    options: &TransformOptions<'_>,
    cache: Option<&dyn AnalysisCache>,
    checks: &[RuleSetting],
    observer: Option<&mut dyn AsWritten>,
) -> Result<Output, Diagnostic> {
    solid_kernel::stack::for_source(source, move || {
        transform_observed_on_stack(source, options, cache, checks, observer)
    })
}

fn transform_observed_on_stack(
    source: &str,
    options: &TransformOptions<'_>,
    cache: Option<&dyn AnalysisCache>,
    checks: &[RuleSetting],
    observer: Option<&mut dyn AsWritten>,
) -> Result<Output, Diagnostic> {
    let configuration = |message: &str| {
        Err(Diagnostic::error(
            "solid/configuration",
            solid_kernel::Span::default(),
            message,
        ))
    };
    if options.tsrx {
        // `transformLazy` and `transformRefresh` do not read TSRX.
        if options.passes.any() {
            return configuration("`passes` do not apply to TSRX sources");
        }
        #[cfg(feature = "tsrx")]
        return transform_tsrx(source, options);
        #[cfg(not(feature = "tsrx"))]
        return configuration(
            "TSRX sources require a @solidjs/compiler build with the `tsrx` feature",
        );
    }
    let path = options.filename.unwrap_or("");
    let source_type = solid_syntax::source_type(path)?;
    let allocator = Allocator::default();
    // The checks read the compile's render configuration (its own output mode over the
    // host's); only they read it, so it is built only for a compile that runs them.
    let render = (!checks.is_empty()).then(|| options.render_config());
    let mut analysis = options.analysis_with(render.as_ref());
    // This compile emits after its checks: its backend reports its own refusals.
    analysis.host.compiles = true;
    let session = Session::parse(&allocator, source, path, source_type, analysis)?;
    transform_session(session, options, cache, checks, observer)
}

/// The message of the error for a `generate` mode `transform` does not implement.
pub const UNKNOWN_GENERATE: &str =
    "The @solidjs/compiler backend implements DOM, SSR, universal, and dynamic modes only";

/// `transform` with a `generate` mode it does not implement: the module's extension or parse
/// error first, then the module as written when `require_import_source` skips it, then
/// [`UNKNOWN_GENERATE`] (`solid/configuration`). A TSRX module (`tsrx`) is not parsed: the error
/// is the mode's.
pub fn transform_unknown_generate(
    source: &str,
    filename: Option<&str>,
    tsrx: bool,
    require_import_source: Option<&str>,
) -> Result<Output, Diagnostic> {
    solid_kernel::stack::for_source(source, move || {
        transform_unknown_generate_on_stack(source, filename, tsrx, require_import_source)
    })
}

fn transform_unknown_generate_on_stack(
    source: &str,
    filename: Option<&str>,
    tsrx: bool,
    require_import_source: Option<&str>,
) -> Result<Output, Diagnostic> {
    let unknown = || {
        Diagnostic::error(
            "solid/configuration",
            solid_kernel::Span::default(),
            UNKNOWN_GENERATE,
        )
    };
    if tsrx {
        return Err(unknown());
    }
    let path = filename.unwrap_or("");
    let source_type = solid_syntax::source_type(path)?;
    let allocator = Allocator::default();
    let session = Session::parse(
        &allocator,
        source,
        path,
        source_type,
        AnalysisOptions::default(),
    )?;
    if let Some(required) = require_import_source
        && !session
            .module()
            .comment_table()
            .declares_jsx_import_source(required)
    {
        return Ok(Output::source(source));
    }
    Err(unknown())
}

/// A TSRX module, lowered by the TSRX frontend. The frontend's errors are legacy's. The tree
/// keeps its authored spans with or without a source map (only generated nodes' empty spans are
/// cleared), so comments, static markers, `loc` and error positions do not depend on
/// `sourceMap`.
#[cfg(feature = "tsrx")]
fn transform_tsrx(source: &str, options: &TransformOptions<'_>) -> Result<Output, Diagnostic> {
    let allocator = Allocator::default();
    let lowered = solid_tsrx::lower_module(
        &allocator,
        source,
        options.filename,
        options.built_in_module(),
    )?;
    let module = lowered.module;
    // TSRX reports its stylesheet, empty without a `<style>`, on every output (the
    // `requireImportSource` skip included).
    let mut output = transform_module(&allocator, module, options)?;
    output.css = Some(Stylesheet {
        css: lowered.css,
        hash: lowered.css_hash,
    });
    Ok(output)
}

impl<'o> TransformOptions<'o> {
    /// The module the output imports Solid's built-ins (`For`, `Show`, …) from: the mode's
    /// `moduleName` (dynamic mode's own, not its DOM half's).
    pub fn built_in_module(&self) -> &'o str {
        match &self.generate {
            Generate::Dom(dom) => dom.module_name,
            Generate::Ssr(ssr) => ssr.module_name,
            Generate::Universal(universal) => universal.module_name,
            Generate::Dynamic(dynamic) => dynamic.module_name,
        }
    }

    /// [`TransformOptions::analysis`] with `render` (when given) as the host's render
    /// configuration: what a session that runs checks is made with.
    pub fn analysis_with<'r>(
        &'r self,
        render: Option<&'r solid_semantic::host::RenderConfig>,
    ) -> AnalysisOptions<'r> {
        let analysis = self.analysis();
        match render {
            Some(render) => AnalysisOptions {
                host: solid_semantic::host::Host {
                    render,
                    ..analysis.host
                },
                ..analysis
            },
            None => analysis,
        }
    }

    /// The render configuration of this compile (`solid_semantic::host::RenderConfig`): its own
    /// output mode, the build it is for, hydration, `dev`, effect wrapper, static marker,
    /// built-ins and server-function directive, over what the host knows
    /// beyond it ([`TransformOptions::host`]: whether a server render exists, the server
    /// runtime, aliases). A host builds it before the options that borrow it.
    pub fn render_config(&self) -> solid_semantic::host::RenderConfig {
        use solid_semantic::host::{Build, Known, OutputMode, RenderConfig, Unbuilt};
        let (generate, hydratable, dev) = match &self.generate {
            Generate::Dom(dom) => (OutputMode::Dom, dom.hydratable, dom.dev),
            Generate::Ssr(ssr) => (OutputMode::Ssr, ssr.hydratable, ssr.dev),
            Generate::Universal(_) => (OutputMode::Universal, false, false),
            Generate::Dynamic(dynamic) => (
                OutputMode::Dynamic(dynamic.elements.to_vec()),
                dynamic.dom.hydratable,
                dynamic.dom.dev,
            ),
        };
        // The universal renderer has no hydration and no development build of its own.
        let universal = matches!(self.generate, Generate::Universal(_));
        // The server binds nothing in an effect, whatever the option.
        let effect_wrapper = match &self.generate {
            Generate::Dom(dom) => Known::Known(dom.effect_wrapper.is_some()),
            Generate::Dynamic(dynamic) => Known::Known(dynamic.dom.effect_wrapper.is_some()),
            Generate::Universal(universal) => Known::Known(universal.effect_wrapper.is_some()),
            Generate::Ssr(_) => Known::Unknown,
        };
        let mut render = RenderConfig {
            generate: Known::Known(generate),
            hydratable: if universal {
                Known::Unknown
            } else {
                Known::Known(hydratable)
            },
            dev: if universal {
                Known::Unknown
            } else {
                Known::Known(dev)
            },
            server_render: if matches!(self.generate, Generate::Ssr(_)) {
                Known::Known(true)
            } else {
                Known::Unknown
            },
            server_directive: Known::Known(self.server_directive.map(str::to_owned)),
            effect_wrapper,
            // The compile's own: what the analysis reads is what it compiles with.
            static_marker: Known::Known(self.static_marker.to_owned()),
            built_ins: Known::Known(self.built_ins.to_vec()),
            // This compile transforms the module whatever `@jsx…` pragma it holds (review 3
            // F1); with `requireImportSource` set, a module whose pragma names another source
            // is skipped and never checked, so a checked module's JSX is this compile's too
            // (review 4 B3).
            pragma_ignored: Known::Known(true),
            // The build this compile is for: a DOM compile is the client build's (the Vite
            // plugin compiles for the DOM only in its client environment, which resolves
            // Solid's browser entries), an SSR compile the server build's. A universal
            // renderer's is its own, and a dynamic compile's with it (its tags outside the DOM
            // list are that renderer's).
            build: match &self.generate {
                Generate::Dom(_) => Ok(Build::Client),
                Generate::Ssr(_) => Ok(Build::Server),
                Generate::Universal(_) | Generate::Dynamic(_) => Err(Unbuilt::Universal),
            },
            ..RenderConfig::UNKNOWN
        }
        .over(self.host.render.clone());
        // A test runner's module (by its path, as a project host decides it:
        // `solid_semantic::host::test_module`) is compiled for the runner's environment
        // (Vitest's `environment: "node"` compiles for the server), and the runner serves no
        // requests: whether a server render runs it is not known, whatever the host says.
        if solid_semantic::host::test_module(self.filename.unwrap_or("")) {
            render.server_render = Known::Unknown;
        }
        render
    }

    /// What the JSX transform's facts and plans depend on: the options that change what the
    /// module means, the output mode's few included (conditional memoization, universal and
    /// dynamic planning), and nothing it only prints with. Equal `AnalysisOptions` give equal facts and plans whatever the mode.
    pub fn analysis(&self) -> AnalysisOptions<'_> {
        let (wrap_conditionals, memo_wrapper, module_name) = match &self.generate {
            Generate::Dom(dom) => (dom.wrap_conditionals, dom.memo_wrapper, dom.module_name),
            Generate::Ssr(ssr) => (ssr.wrap_conditionals, ssr.memo_wrapper, ssr.module_name),
            Generate::Universal(universal) => (
                universal.wrap_conditionals,
                universal.memo_wrapper,
                universal.module_name,
            ),
            Generate::Dynamic(dynamic) => (
                dynamic.dom.wrap_conditionals,
                dynamic.dom.memo_wrapper,
                dynamic.module_name,
            ),
        };
        AnalysisOptions {
            static_marker: self.static_marker,
            built_ins: self.built_ins,
            lower_show: (self.lower_show && wrap_conditionals && memo_wrapper.is_some())
                .then_some(module_name),
            wrap_conditionals,
            memo_wrapper: memo_wrapper.is_some(),
            universal: matches!(self.generate, Generate::Universal(_) | Generate::Dynamic(_)),
            dom_elements: match &self.generate {
                Generate::Dynamic(dynamic) => Some(dynamic.elements),
                Generate::Dom(_) | Generate::Ssr(_) | Generate::Universal(_) => None,
            },
            host: self.host,
            // What the refresh pass before the transform finds (only refresh facts read it).
            // The analysis options do not read the location base: no filename, so no path to
            // resolve (a `getcwd`).
            refresh: self
                .passes
                .refresh
                .map(|refresh| refresh.pass(None).analysis())
                .unwrap_or_default(),
            server: ServerOptions {
                directive: self.server_directive.unwrap_or(DEFAULT_SERVER_DIRECTIVE),
                extracted: self.server_directive.is_some(),
                ..ServerOptions::default()
            },
        }
    }

    /// What only the JSX transform's output depends on: the mode and its printing options, and
    /// the source map.
    pub fn emit(&self) -> EmitOptions<'_> {
        EmitOptions {
            generate: &self.generate,
            source_map: self.source_map,
            filename: self.filename,
        }
    }
}

/// What the JSX transform's output depends on beyond its analysis ([`TransformOptions::emit`]).
/// Facts and plans never see it: `solid_semantic` and `solid_plan` take [`AnalysisOptions`]
/// and cannot name the emitters' option types.
pub struct EmitOptions<'t> {
    /// The output mode and its options (hydratable, dev, wrappers, delegation, names, ...).
    pub generate: &'t Generate<'t>,
    pub source_map: bool,
    /// Names the source in the map.
    pub filename: Option<&'t str>,
}

/// What the JSX transform runs before its analysis.
enum Prepared {
    /// `requireImportSource` skips the module: the output as it is.
    Skipped(Output),
    /// Ready to analyze; `lazy` runs beside the JSX pass, on its analysis. `checked`: the
    /// checks ran before the passes, on the module as written.
    Ready { lazy: Option<Lazy>, checked: bool },
}

/// The passes before the JSX transform (each on its own analysis of the tree it receives), the
/// `requireImportSource` skip, and the attribute-value normalization the transform reads.
fn prepare(
    session: &mut Session<'_, '_>,
    options: &TransformOptions<'_>,
    checks: &[RuleSetting],
    observer: Option<&mut dyn AsWritten>,
) -> Result<Prepared, Diagnostic> {
    // As `transformSourceNames`: a module that names no primitive source has nothing to name.
    let names_base = options
        .passes
        .source_names
        .filter(|_| {
            solid_semantic::source_names::PRIMITIVE_SOURCES
                .iter()
                .any(|source| session.source().contains(source))
        })
        .map(|names| {
            options
                .filename
                .filter(|_| names.locations)
                .map(|filename| solid_kernel::location::relative_path(names.root, filename))
        });
    let source_names = names_base.as_ref().map(|base| SourceNames {
        location_base: base.as_deref(),
    });
    // As `transformLazy`: without a filename there is nothing to resolve against.
    let lazy = (options.passes.lazy && options.filename.is_some()).then_some(Lazy);
    let refresh = options
        .passes
        .refresh
        .map(|refresh| refresh.pass(options.filename));
    let skipped = options.require_import_source.is_some_and(|required| {
        !session
            .module()
            .comment_table()
            .declares_jsx_import_source(required)
    });
    // Refresh hoists and wraps component declarations, and the JSX facts are positional (what
    // legacy has learned when it reaches a root): the JSX pass analyzes the tree refresh left.
    // Lazy only appends arguments, which no JSX fact reads, so without refresh it shares the
    // JSX pass's analysis of the untouched tree. Naming adds call arguments the JSX facts were
    // not computed over, so it runs in the first stage, as in the chain, lazy after it.
    let mut before: Vec<&dyn Pass> = Vec::with_capacity(3);
    if refresh.is_some() || skipped || source_names.is_some() {
        before.extend(source_names.as_ref().map(|names| names as &dyn Pass));
        before.extend(lazy.as_ref().map(|lazy| lazy as &dyn Pass));
        before.extend(refresh.as_ref().map(|refresh| refresh as &dyn Pass));
    }
    let beside_jsx = before.is_empty();
    // The passes change the tree the JSX analysis then reads: check the module as written, on
    // the analysis the passes read (one scoping for both).
    let checked = !before.is_empty() && !skipped && !checks.is_empty();
    let passes_needs = before
        .iter()
        .fold(solid_semantic::Needs::default(), |needs, pass| {
            needs | pass.needs()
        });
    if let Some(observer) = observer {
        // What the next step reads on this tree: the checks and the passes, or nothing before
        // the normalization below ends the generation.
        let next = if checked {
            check::NEEDS | passes_needs
        } else {
            passes_needs
        };
        observer.as_written(session, next);
    }
    if checked {
        session.facts(check::NEEDS | passes_needs);
        session.run_checks(checks);
    }
    let passed = session.run_passes(&before)?.changed;
    if skipped {
        if !passed {
            return Ok(Prepared::Skipped(Output::source(session.source())));
        }
        // What the passes left, as their own export would print it.
        let allocator = session.allocator();
        let printed = solid_kernel::print(
            allocator,
            &mut session.module_mut().program,
            options
                .source_map
                .then_some(options.filename.unwrap_or("module.tsx")),
        );
        return Ok(Prepared::Skipped(Output {
            code: printed.code,
            map: printed.map,
            diagnostics: Vec::new(),
            server_functions: ServerFunctions::default(),
            css: None,
            identity_read: false,
        }));
    }
    // `a=<b />` means `a={<b />}`. When it rewrites nothing (and the passes changed nothing),
    // the JSX analysis reuses the scoping the passes read.
    session.edit(|allocator, module| {
        solid_syntax::normalize_jsx_attribute_values(allocator, &mut module.program)
    });
    Ok(Prepared::Ready {
        lazy: lazy.filter(|_| beside_jsx),
        checked,
    })
}

/// What [`transform_module`] computes before it emits anything: the passes before the JSX
/// transform, then the facts and plans from the session's [`AnalysisOptions`] alone
/// (`transform_module` makes its session with [`TransformOptions::analysis`]); `None` when
/// `requireImportSource` skips the module. The output mode never reaches this far: given equal
/// `AnalysisOptions`, every mode gets equal facts and plans. The tree is left as the analysis
/// read it, and the analysis stays in the session's slots for the emit.
pub fn analyze_transform<'s>(
    session: &'s mut Session<'_, '_>,
    options: &TransformOptions<'_>,
) -> Result<Option<JsxAnalysis<'s>>, Diagnostic> {
    let lazy = match prepare(session, options, &[], None)? {
        Prepared::Skipped(_) => return Ok(None),
        Prepared::Ready { lazy, .. } => lazy,
    };
    session.analyze_jsx(jsx_needs(lazy.as_ref())).map(Some)
}

/// What the JSX pass reads, and `lazy` when it runs beside it.
fn jsx_needs(lazy: Option<&Lazy>) -> solid_semantic::Needs {
    lazy.map_or(Jsx::NEEDS, |lazy| Jsx::NEEDS | lazy.needs())
}

/// The JSX transform of a parsed module, whatever built its tree: nothing downstream reads a
/// span to find a node, so a generated node may carry an empty one.
pub fn transform_module<'a>(
    allocator: &'a Allocator,
    module: Module<'a>,
    options: &TransformOptions<'_>,
) -> Result<Output, Diagnostic> {
    solid_kernel::stack::for_source(module.source(), move || {
        transform_module_on_stack(allocator, module, options)
    })
}

fn transform_module_on_stack<'a>(
    allocator: &'a Allocator,
    module: Module<'a>,
    options: &TransformOptions<'_>,
) -> Result<Output, Diagnostic> {
    let session = Session::new(
        allocator,
        module,
        options.filename.unwrap_or(""),
        options.analysis(),
    );
    transform_session(session, options, None, &[], None)
}

/// The JSX transform on a session made with [`TransformOptions::analysis`] over `source` as
/// written: prepare, analyze (or take the analysis from `cache`), emit.
fn transform_session(
    mut session: Session<'_, '_>,
    options: &TransformOptions<'_>,
    cache: Option<&dyn AnalysisCache>,
    checks: &[RuleSetting],
    observer: Option<&mut dyn AsWritten>,
) -> Result<Output, Diagnostic> {
    let source = session.source();
    let (lazy, checked) = match prepare(&mut session, options, checks, observer)? {
        Prepared::Skipped(output) => return Ok(output),
        Prepared::Ready { lazy, checked } => (lazy, checked),
    };
    let needs = jsx_needs(lazy.as_ref());
    debug_assert!(needs.contains(check::NEEDS));
    // Without passes before the transform, the checks read its analysis (or the cache's).
    let rules = if checked { &[] } else { checks };
    let analysis = (!rules.is_empty()).then(|| *session.options());
    let checks = Checks {
        rules,
        options: analysis.as_ref(),
    };
    let Some(cache) = cache else {
        session.analyze_jsx(needs)?;
        return emit_jsx(session.into_parts(), None, lazy, &options.emit(), &checks);
    };
    // The tree `prepare` left is a function of the key's inputs (see `cache`).
    let key = AnalysisKey::new(source, options, needs);
    if let Some(cached) = cache.get(&key) {
        if cached.stamps.apply(&session.module().program) {
            return emit_jsx(
                session.into_parts(),
                Some(&cached),
                lazy,
                &options.emit(),
                &checks,
            );
        }
        // Not the tree the entry was computed on (which the key rules out): analyzing it
        // writes every id again.
        debug_assert!(false, "a cached analysis that does not fit its key's tree");
    }
    session.analyze_jsx(needs)?;
    let mut parts = session.into_parts();
    let (Some(facts), Some(plans)) = (parts.facts.take(), parts.plans.take()) else {
        unreachable!("the session was analyzed");
    };
    let stamps = solid_semantic::Stamps::record(&parts.module.program, source.len() / 5);
    let cached = std::sync::Arc::new(CachedAnalysis::new(key, facts, plans, stamps));
    cache.insert(cached.clone());
    emit_jsx(parts, Some(&cached), lazy, &options.emit(), &checks)
}

/// The checks the emit runs on the analysis before the JSX pass changes the tree.
struct Checks<'c> {
    rules: &'c [RuleSetting],
    /// The session's options; `None` without rules.
    options: Option<&'c AnalysisOptions<'c>>,
}

/// The JSX pass (and `lazy` beside it) on the analyzed module, printed once: on the analysis
/// in `parts`, or on `cached` (a cache's, whose ids the tree carries).
fn emit_jsx(
    parts: Parts<'_>,
    cached: Option<&CachedAnalysis>,
    lazy: Option<Lazy>,
    options: &EmitOptions<'_>,
    checks: &Checks<'_>,
) -> Result<Output, Diagnostic> {
    let Parts {
        allocator,
        mut module,
        facts,
        plans,
        lines,
        mut diagnostics,
        mut identity,
    } = parts;
    let (facts, plans) = match (cached, &facts, &plans) {
        (Some(cached), _, _) => (&cached.facts, &cached.plans),
        (None, Some(facts), Some(plans)) => (facts, plans),
        (None, _, _) => unreachable!("the session was analyzed"),
    };
    if let Some(options) = checks.options {
        let slots = solid_check::Shared::default();
        let solid_check::Checked {
            diagnostics: mut found,
            pending,
            ..
        } = solid_check::run_typed(&module, facts, Some(plans), options, checks.rules, &slots);
        solid_check::types::resolve_unknown(&mut found, &pending);
        Identity::take(
            &mut identity,
            &solid_check::identity_rules(options, &slots),
            &mut found,
        );
        for diagnostic in found {
            diagnostics.push(diagnostic);
        }
    }
    let jsx = Jsx {
        generate: match options.generate {
            Generate::Dom(dom) => Generate::Dom(DomOptions { ..*dom }),
            Generate::Ssr(ssr) => Generate::Ssr(SsrOptions { ..*ssr }),
            Generate::Universal(universal) => Generate::Universal(*universal),
            Generate::Dynamic(dynamic) => Generate::Dynamic(DynamicOptions {
                dom: DomOptions { ..dynamic.dom },
                ..*dynamic
            }),
        },
    };
    let mut cx = PassCx::new(allocator, facts, &mut diagnostics, &lines).with_plans(plans);
    if let Some(lazy) = lazy {
        lazy.run(&mut module, &mut cx);
    }
    jsx.run(&mut module, &mut cx);
    if let Some(unsupported) = cx.unsupported.take() {
        return Err(unsupported.diagnostic());
    }
    // The checks whose outcome rests on Solid's identity where the host can still ask are not
    // among `diagnostics` (`Identity`): the host fails on their errors, or checks again.
    if let Some(error) = diagnostics
        .iter()
        .find(|d| d.severity == solid_kernel::Severity::Error)
    {
        return Err(error.clone());
    }
    let map_path = options.filename.unwrap_or(if module.is_tsrx() {
        "input.tsrx"
    } else {
        "input.jsx"
    });
    let printed = solid_kernel::print(
        allocator,
        &mut module.program,
        options.source_map.then_some(map_path),
    );
    let mut diagnostics = diagnostics.into_vec();
    let identity_read = identity.is_some();
    diagnostics.extend(
        identity
            .into_iter()
            .flat_map(|identity| identity.diagnostics),
    );
    Ok(Output {
        code: printed.code,
        map: printed.map,
        identity_read,
        diagnostics,
        server_functions: ServerFunctions::default(),
        css: None,
    })
}
