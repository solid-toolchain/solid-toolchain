//! The check-only analysis (`analyze_for_checks`, ARCHITECTURE.md D10): the rules read the same
//! facts as on the full analysis, the summary's part equals the projection of D4's `analyze`, the
//! render plans are built only when a rule declares them, and a module the transform refuses is
//! the same compile error.

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx};
use solid_compile::check::{CheckOptions, recommended};
use solid_compile::{
    AnalyzeOptions, Bundler, CheckAnalysis, DomOptions, Generate, Passes, RefreshPass, RuleSetting,
    Session, Severity, TransformOptions, analyze, analyze_for_checks,
};
use solid_semantic::Needs;

fn options<'o>(built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: false,
        generate: Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable: false,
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
        }),
        passes: Passes {
            refresh: Some(RefreshPass {
                bundler: Bundler::Vite,
                fix_render: false,
                granular: false,
                import_source: None,
                root: None,
            }),
            ..Passes::default()
        },
    }
}

/// The check-only analysis of `source` with `rules`, then the rules: its result, the rules'
/// diagnostics, and whether the plans were built.
fn light(
    source: &str,
    transform: &TransformOptions<'_>,
    rules: &[RuleSetting],
) -> (
    Result<CheckAnalysis, solid_compile::Diagnostic>,
    Vec<solid_compile::Diagnostic>,
    bool,
) {
    let allocator = Allocator::default();
    let mut session = Session::parse(
        &allocator,
        source,
        "input.tsx",
        solid_kernel::SourceType::tsx(),
        transform.analysis(),
    )
    .expect("parses");
    let analysis = analyze_for_checks(
        &mut session,
        &AnalyzeOptions::new(transform).with_refresh(true),
        rules,
    );
    if analysis.is_ok() {
        session.run_checks(rules);
    }
    let plans = session.computed_plans().is_some();
    (
        analysis,
        session.diagnostics().iter().cloned().collect(),
        plans,
    )
}

const CASES: [&str; 6] = [
    // Registrations, tags, a member tag, `this`, a built-in and a shadowed one.
    "import { For } from 'solid-js';\n\
     export const App = (props) => { const { a } = props; return <div>\
     <Panel /><ui.Button /><For each={[]}>{() => <Item />}</For></div>; };\n\
     export function Other() { const Show = (p) => p.children; return <Show><this /></Show>; }\n",
    // The attribute-value normalization: refresh reads the module as written.
    "export const A = () => <Box label=<Label text=\"x\" /> />;\n",
    // A `@refresh component` call and a context.
    "import { createContext } from 'solid-js';\nexport const Ctx = createContext();\n\
     // @refresh component\nexport const B = make(() => <i />);\n",
    // No JSX at all.
    "export const x = 1;\n",
    // Rules with fixes.
    "export const L = (props) => <ul>{props.items.map(item => <li>{item}</li>)}</ul>;\n\
     export const R = (props) => { if (props.a) return <a />; return props.b ? <b /> : <i />; };\n",
    // `_` and `$` initials are components.
    "export const D = () => <><_Inner /><$Outer /></>;\n",
];

#[test]
fn equals_the_full_analysis() {
    let built_ins = solid_compile::default_built_ins();
    let transform = options(&built_ins);
    let rules = recommended();
    for source in CASES {
        let full =
            analyze(source, &AnalyzeOptions::new(&transform).with_refresh(true)).expect("analyzes");
        let (analysis, diagnostics, plans) = light(source, &transform, &rules);
        assert_eq!(
            analysis.expect("analyzes"),
            CheckAnalysis::of(&full),
            "{source}"
        );
        let expected =
            solid_compile::check(source, &CheckOptions::new(&transform, &rules)).expect("checks");
        assert_eq!(diagnostics, expected, "{source}");
        assert!(!plans, "no rule reads the plans");
    }
    // The tags as the plan sees them: `For` names its import there (the plan calls the binding)
    // and `Show` a local, `this` and member tags are not identifiers; an unbound built-in is the
    // compiler's own import, not a component tag.
    let (analysis, _, _) = light(CASES[0], &transform, &rules);
    assert_eq!(
        analysis.unwrap().component_tags,
        ["For", "Item", "Panel", "Show"]
    );
    let (analysis, _, _) = light(
        "export const A = () => <For each={[]}>{() => <i />}</For>;\n",
        &transform,
        &rules,
    );
    assert!(analysis.unwrap().component_tags.is_empty());
}

/// A rule that reads the plans and reports whether it got them.
struct ReadsPlans;

impl Check for ReadsPlans {
    fn rule(&self) -> &'static str {
        "test/reads-plans"
    }
    fn description(&self) -> &'static str {
        "reports the roots it was planned"
    }
    fn needs(&self) -> Needs {
        Needs::JSX | Needs::PLANS
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let roots = cx.plans.expect("declared").order.len();
        cx.report(
            solid_kernel::Span::new(0, 0),
            format!("{roots} roots"),
            Vec::new(),
        );
    }
}

static READS_PLANS: ReadsPlans = ReadsPlans;

#[test]
fn plans_are_built_only_for_a_rule_that_declares_them() {
    let built_ins = solid_compile::default_built_ins();
    let transform = options(&built_ins);
    let source = "export const A = () => <div>{<span />}</div>;\n";
    let (_, _, plans) = light(source, &transform, &recommended());
    assert!(!plans);
    let rules = [RuleSetting::new(&READS_PLANS, Severity::Warning)];
    let (analysis, diagnostics, plans) = light(source, &transform, &rules);
    assert!(plans);
    let full = analyze(source, &AnalyzeOptions::new(&transform).with_refresh(true)).unwrap();
    assert_eq!(analysis.unwrap(), CheckAnalysis::of(&full));
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].message, "2 roots");
}

#[test]
fn a_refused_module_is_the_same_compile_error() {
    let built_ins = solid_compile::default_built_ins();
    let transform = options(&built_ins);
    let source = "function f() { export const x = 1; }\nconst v = <div />;";
    let full = analyze(source, &AnalyzeOptions::new(&transform).with_refresh(true));
    let (analysis, diagnostics, _) = light(source, &transform, &recommended());
    assert_eq!(analysis.unwrap_err(), full.unwrap_err());
    assert!(diagnostics.is_empty());
}

/// `solid/no-invalid-server-capture` reads the directive the server-function pass runs with on
/// the module (`server_directive`): another directive's functions are its, and with none (no
/// pass on the module) a function stays in place and captures nothing.
#[test]
fn the_server_directive_is_the_host_s() {
    let built_ins = solid_compile::default_built_ins();
    let rules = [RuleSetting::new(
        solid_check::rule("solid/no-invalid-server-capture").unwrap(),
        Severity::Warning,
    )];
    let source = r#"export function make(a, b) {
  return [async () => { "use server"; return a; }, async () => { "use remote"; return b; }];
}"#;
    let reported = |server_directive| {
        let transform = TransformOptions {
            server_directive,
            ..options(&built_ins)
        };
        solid_compile::check(source, &CheckOptions::new(&transform, &rules))
            .unwrap()
            .iter()
            .map(|diagnostic| &source[diagnostic.span.start as usize..diagnostic.span.end as usize])
            .collect::<Vec<_>>()
    };
    assert_eq!(reported(Some("use server")), ["a"]);
    assert_eq!(reported(Some("use remote")), ["b"]);
    assert_eq!(reported(None), Vec::<&str>::new());
}

/// A compile is for one build (`TransformOptions::render_config`: `dom` the client's, `ssr` the
/// server's, a universal renderer's unknown, and a dynamic compile's with it, whose other tags
/// are that renderer's: opus-pr23-r2 follow-up 2): `solid/no-single-arg-create-effect` reads
/// it (the Vite plugin compiles a module for the DOM only in its client environment).
#[test]
fn the_compile_s_build() {
    use solid_compile::check::check;
    use solid_compile::host::{Build, Host, TypeScope, Unbuilt};
    use solid_compile::{DynamicOptions, SsrOptions, UniversalOptions};
    let built_ins = solid_compile::default_built_ins();
    let source = "import { createEffect } from \"solid-js\";\ncreateEffect(() => 1);\n";
    let rules = [RuleSetting::new(
        solid_check::rule("solid/no-single-arg-create-effect").unwrap(),
        Severity::Warning,
    )];
    let ssr = Generate::Ssr(SsrOptions {
        module_name: "@solidjs/web",
        hydratable: true,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev: false,
    });
    let universal = Generate::Universal(UniversalOptions {
        module_name: "solid-universal",
        effect_wrapper: Some("effect"),
        memo_wrapper: Some("memo"),
        wrap_conditionals: true,
    });
    let elements = ["div".to_owned()];
    let Generate::Dom(dom) = options(&built_ins).generate else {
        panic!("a DOM compile by default");
    };
    let dynamic = Generate::Dynamic(DynamicOptions {
        dom,
        module_name: "solid-universal",
        elements: &elements,
    });
    let render = Default::default();
    for (generate, build, reported) in [
        (options(&built_ins).generate, Ok(Build::Client), 1),
        (ssr, Ok(Build::Server), 0),
        (universal, Err(Unbuilt::Universal), 0),
        (dynamic, Err(Unbuilt::Universal), 0),
    ] {
        let transform = TransformOptions {
            filename: Some("view.jsx"),
            // The compile's `checkJs: false`.
            host: Host {
                programs: TypeScope::Unchecked,
                render: &render,
                ..Host::default()
            },
            generate,
            ..options(&built_ins)
        };
        assert_eq!(transform.render_config().build, build);
        let found = check(source, &CheckOptions::new(&transform, &rules)).unwrap();
        assert_eq!(found.len(), reported, "{build:?}: {found:#?}");
    }
}

/// `solid/no-module-scope-reactive-primitive` reports in an SSR compile (the server build of a
/// server render, `TransformOptions::render_config`), and in no DOM compile nor test file.
#[test]
fn module_scope_state_in_the_ssr_compile() {
    use solid_compile::SsrOptions;
    use solid_compile::check::check;
    let built_ins = solid_compile::default_built_ins();
    let source = "import { createSignal } from \"solid-js\";\nconst [a, setA] = createSignal(0);\nfunction Child(props) { setA(props.v); return <p>{a()}</p>; }\nexport function App(props) { return <div><Child v={props.v} /></div>; }\n";
    let rules = [RuleSetting::new(
        solid_check::rule("solid/no-module-scope-reactive-primitive").unwrap(),
        Severity::Warning,
    )];
    let ssr = || {
        Generate::Ssr(SsrOptions {
            module_name: "@solidjs/web",
            hydratable: true,
            validate: true,
            wrap_conditionals: true,
            memo_wrapper: Some("memo"),
            component_names: false,
            location_base: None,
            hoist_props: true,
            dev: false,
        })
    };
    // A test runner's file (sol-pr11 5: Vitest's `environment: "node"` compiles it for the
    // server, and serves no requests): silent, by its path.
    for (generate, filename, reported) in [
        (ssr(), "view.jsx", vec!["createSignal(0)"]),
        (ssr(), "State.test.jsx", vec![]),
        (ssr(), "src/__tests__/view.jsx", vec![]),
        (options(&built_ins).generate, "view.jsx", vec![]),
    ] {
        let transform = TransformOptions {
            filename: Some(filename),
            generate,
            ..options(&built_ins)
        };
        let found = check(source, &CheckOptions::new(&transform, &rules)).unwrap();
        let found: Vec<&str> = found
            .iter()
            .map(|diagnostic| &source[diagnostic.span.start as usize..diagnostic.span.end as usize])
            .collect();
        assert_eq!(found, reported);
    }
}
