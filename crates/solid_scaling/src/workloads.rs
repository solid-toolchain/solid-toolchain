//! What the gate measures on each shape: the compiler in every output mode, and the checker with
//! every rule on (the project store's path, the CLI's: the check-only analysis, the rules, the
//! module summary and the cross-module rules).

use solid_compile::{
    DomOptions, Generate, Passes, RefreshPass, SsrOptions, TransformOptions, UniversalOptions,
};
use solid_project::{Checks, Project, RelativeResolver};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

/// One measured operation on a module's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workload {
    /// `transform` to the DOM, client-only.
    Dom,
    /// `transform` to the DOM, hydratable.
    DomHydratable,
    /// `transform` to the DOM with `lowerShow` (`Show` lowered to conditionals).
    DomLowerShow,
    /// `transform` to SSR.
    Ssr,
    /// `transform` to SSR, hydratable.
    SsrHydratable,
    /// `transform` with a universal renderer.
    Universal,
    /// `solid-check`'s work on one file: every rule on, check-only analysis, module summary,
    /// cross-module rules (`solid_project::Project`), with `solid-check.json`'s `render`
    /// section saying the project compiles for the DOM (`generate: "dom"`) and has no server
    /// render (`serverRender: false`), resolved for the browser, so the rules whose premise is
    /// the output mode (`no-react-specific-props`, `style-prop`) or the build that runs the
    /// module (`no-single-arg-create-effect`) run past it.
    Check,
}

impl Workload {
    pub const ALL: [Workload; 7] = [
        Workload::Dom,
        Workload::DomHydratable,
        Workload::DomLowerShow,
        Workload::Ssr,
        Workload::SsrHydratable,
        Workload::Universal,
        Workload::Check,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Workload::Dom => "dom",
            Workload::DomHydratable => "dom-hydratable",
            Workload::DomLowerShow => "dom-lower-show",
            Workload::Ssr => "ssr",
            Workload::SsrHydratable => "ssr-hydratable",
            Workload::Universal => "universal",
            Workload::Check => "check",
        }
    }

    pub fn named(name: &str) -> Option<Workload> {
        Workload::ALL
            .into_iter()
            .find(|workload| workload.name() == name)
    }

    /// Runs the workload on `source` (a compile error is a result like any other: the work to
    /// reach it is what counts). Returns what it produced, so nothing is optimized away: the
    /// length of a compile's code (or of its error's message), the number of the check's
    /// diagnostics. The output meter's count ([`crate::Meter::Output`]).
    pub fn run(self, source: &str) -> usize {
        match self {
            Workload::Check => {
                let checks = Checks {
                    render: RenderConfig {
                        generate: Known::Known(OutputMode::Dom),
                        server_render: Known::Known(false),
                        // The server-function rules' premises, attested: the pass runs with
                        // the default directive, and nothing installs a DOM on the server.
                        server_directive: Known::Known(Some("use server".to_owned())),
                        server_installs_dom: Known::Known(false),
                        // The compiler's defaults, attested as a project's configuration
                        // would (no default stands in for them: W4), so every rule runs on
                        // every shape, a comment in its JSX or an unbound tag or not.
                        effect_wrapper: Known::Known(true),
                        static_marker: Known::Known(
                            solid_compile::DEFAULT_STATIC_MARKER.to_owned(),
                        ),
                        built_ins: Known::Known(solid_compile::default_built_ins()),
                        ..Checks::default_render()
                    },
                    ..Checks::default()
                }
                .resolved_with::<&str>(solid_semantic::host::Platform::Browser, None);
                let mut project = Project::with_checks(RelativeResolver::default(), checks);
                // A module graph (`shapes::FILE`): the modules after the first are the files
                // its imports lead through, so the cross-module rules' queries walk them. Loaded
                // one at a time (a batch runs on a thread pool, whose counts differ from run to
                // run), the last first, so each file's imports resolve as it is added, and the
                // checked module last: its one check sees the whole graph.
                let mut files = source.split(crate::shapes::FILE);
                let input = files.next().unwrap_or(source);
                let others: Vec<(&str, &str)> =
                    files.filter_map(|file| file.split_once('\n')).collect();
                for (path, text) in others.iter().rev() {
                    project.update(path, text);
                }
                project.update("/src/input.tsx", input);
                let file = project.graph().file("/src/input.tsx").expect("updated");
                project.diagnostics(file).len()
            }
            compile => match compile.compile(source) {
                Ok(code) => code.len(),
                Err(message) => message.len(),
            },
        }
    }

    /// A compile workload's output on `source`, or its error's message.
    pub fn compile(self, source: &str) -> Result<String, String> {
        let built_ins = solid_compile::default_built_ins();
        let options = transform_options(self, &built_ins);
        solid_compile::transform(source, &options)
            .map(|output| output.code)
            .map_err(|error| error.message)
    }
}

impl Workload {
    /// A compile workload's transform options (the refresh pass on, as a dev server compiles).
    pub fn transform_options(self, built_ins: &[String]) -> TransformOptions<'_> {
        transform_options(self, built_ins)
    }
}

fn transform_options(workload: Workload, built_ins: &[String]) -> TransformOptions<'_> {
    let dom = |hydratable| {
        Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable,
            context_to_custom_elements: true,
            omit_quotes: true,
            omit_attribute_spacing: true,
            inline_styles: true,
            omit_nested_closing_tags: false,
            omit_last_closing_tag: true,
            validate: true,
            wrap_conditionals: true,
            effect_wrapper: Some("effect"),
            dev: false,
            delegate_events: true,
            delegated_events: &[],
            memo_wrapper: Some("memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        })
    };
    let ssr = |hydratable| {
        Generate::Ssr(SsrOptions {
            module_name: "@solidjs/web",
            hydratable,
            validate: true,
            wrap_conditionals: true,
            memo_wrapper: Some("memo"),
            component_names: false,
            location_base: None,
            hoist_props: false,
            dev: false,
        })
    };
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: workload == Workload::DomLowerShow,
        generate: match workload {
            Workload::Dom | Workload::DomLowerShow => dom(false),
            Workload::DomHydratable => dom(true),
            Workload::Ssr => ssr(false),
            Workload::SsrHydratable => ssr(true),
            Workload::Universal => Generate::Universal(UniversalOptions {
                module_name: "solid-universal",
                effect_wrapper: Some("effect"),
                memo_wrapper: Some("memo"),
                wrap_conditionals: true,
            }),
            Workload::Check => unreachable!("not a compile"),
        },
        passes: Passes {
            refresh: Some(RefreshPass {
                bundler: solid_compile::Bundler::Vite,
                fix_render: false,
                granular: false,
                import_source: None,
                root: None,
            }),
            ..Passes::default()
        },
    }
}
