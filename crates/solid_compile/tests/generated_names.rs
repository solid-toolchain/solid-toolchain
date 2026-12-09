//! #362: what the compiler generates must not change what user code means.
//!
//! - The refresh pass turns a component `function F` into `const F = $$component(…)`, so it
//!   drops `F`'s overload signatures: kept, each would declare `F` a second time in the
//!   TypeScript output (upstream 2.0.3 keeps them).
//! - A component's ref method (`ref(r$) {…}`) and a bound listener (`e => handler(data, e)`)
//!   read user code inside a function whose parameter the compiler names: the name is fresh
//!   when the module spells it, so it never shadows a user binding (upstream 2.0.3 always binds
//!   `r$` and `e`). A module that spells neither keeps Babel's names.

use solid_compile::{
    Bundler, DomOptions, DynamicOptions, Generate, RefreshOptions, RefreshPass, SsrOptions,
    TransformOptions, UniversalOptions,
};

fn dom(hydratable: bool) -> DomOptions<'static> {
    DomOptions {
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
    }
}

fn ssr(hydratable: bool) -> SsrOptions<'static> {
    SsrOptions {
        module_name: "@solidjs/web",
        hydratable,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev: false,
    }
}

fn universal() -> UniversalOptions<'static> {
    UniversalOptions {
        module_name: "r-custom",
        effect_wrapper: Some("effect"),
        memo_wrapper: Some("memo"),
        wrap_conditionals: true,
    }
}

const ELEMENTS: &[String] = &[];

/// Every JSX output mode: the DOM's, hydratable or not, SSR's, hydratable or not, universal
/// and dynamic.
fn modes() -> Vec<(&'static str, Generate<'static>)> {
    vec![
        ("dom", Generate::Dom(dom(false))),
        ("dom-hydratable", Generate::Dom(dom(true))),
        ("ssr", Generate::Ssr(ssr(false))),
        ("ssr-hydratable", Generate::Ssr(ssr(true))),
        ("universal", Generate::Universal(universal())),
        (
            "dynamic",
            Generate::Dynamic(DynamicOptions {
                dom: dom(false),
                module_name: "r-custom",
                elements: ELEMENTS,
            }),
        ),
    ]
}

fn compile(source: &str, generate: Generate<'_>, refresh: Option<Bundler>) -> String {
    let built_ins = solid_compile::default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        filename: Some("a.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
        generate,
        passes: solid_compile::Passes {
            refresh: refresh.map(|bundler| RefreshPass {
                bundler,
                fix_render: true,
                granular: true,
                import_source: None,
                root: None,
            }),
            ..Default::default()
        },
        server_directive: Some("use server"),
    };
    solid_compile::transform(source, &options)
        .unwrap_or_else(|error| panic!("{source}: {}", error.message))
        .code
}

/// The early errors of `code`, parsed as TypeScript with JSX (the refresh output keeps both).
fn early_errors(code: &str) -> Vec<String> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, code, oxc_span::SourceType::tsx()).parse();
    let mut errors: Vec<String> = parsed.diagnostics.iter().map(ToString::to_string).collect();
    let checked = oxc_semantic::SemanticBuilder::new()
        .with_check_syntax_error(true)
        .build(&parsed.program);
    errors.extend(checked.diagnostics.iter().map(ToString::to_string));
    errors
}

const OVERLOADED: &str = r#"import type { JSX } from "solid-js";
export function Overloaded(): JSX.Element;
export function Overloaded(a: number): JSX.Element;
export function Overloaded(a?: number) {
  return <div>{a}</div>;
}
function Local(): JSX.Element;
function Local(a?: string) {
  return <span>{a}</span>;
}
export function format(a: number): string;
export function format(a: string): string;
export function format(a: any) {
  return String(a);
}
export default function Main(): JSX.Element;
export default function Main(props?: { x: number }) {
  return <p><Local /><Overloaded a={props?.x} />{format(1)}</p>;
}
"#;

/// The check below sees a redeclaration: upstream 2.0.3's output shape fails it.
#[test]
fn a_kept_signature_beside_its_const_is_an_early_error() {
    let upstream = "export function F(): number;\nconst F = 1;\nexport { F };\n";
    assert!(!early_errors(upstream).is_empty());
}

#[test]
fn refresh_drops_the_overload_signatures_of_a_registered_component() {
    for bundler in [Bundler::Vite, Bundler::Standard] {
        let outputs = [
            (
                "transformRefresh".to_owned(),
                solid_compile::transform_refresh(
                    OVERLOADED,
                    &RefreshOptions {
                        filename: Some("a.tsx"),
                        root: None,
                        bundler,
                        fix_render: true,
                        granular: true,
                        import_source: None,
                        source_map: false,
                    },
                )
                .unwrap()
                .code,
            ),
            (
                "transform dom + refresh".to_owned(),
                compile(OVERLOADED, Generate::Dom(dom(false)), Some(bundler)),
            ),
            (
                "transform dom-hydratable + refresh".to_owned(),
                compile(OVERLOADED, Generate::Dom(dom(true)), Some(bundler)),
            ),
        ];
        for (what, code) in outputs {
            let at = format!("{bundler:?} {what}:\n{code}");
            assert!(
                early_errors(&code).is_empty(),
                "{at}\n{:?}",
                early_errors(&code)
            );
            for name in ["Overloaded", "Local", "Main"] {
                assert!(code.contains(&format!("const {name} = ")), "{at}");
                // The implementation is the only function left of that name.
                assert_eq!(
                    code.matches(&format!("function {name}(")).count(),
                    1,
                    "{at}"
                );
            }
            // A function that is no component keeps its signatures.
            assert_eq!(code.matches("export function format(").count(), 3, "{at}");
        }
    }
}

const REF: &str = r#"declare const C: any;
const o: any = {};
export function A() {
  const r$ = "slot";
  return <C ref={o[r$]} />;
}
export function B() {
  return <><C ref={o[r$2]} /><C ref={(o.f as any)} /></>;
}
let r$2 = "other";
"#;

#[test]
fn a_ref_method_s_parameter_shadows_no_user_binding() {
    for (mode, generate) in modes() {
        let code = compile(REF, generate, None);
        let at = format!("{mode}:\n{code}");
        // `r$` and `r$2` are the module's: every ref method binds `r$3`.
        assert!(
            !code.contains("ref(r$)") && !code.contains("ref(r$2)"),
            "{at}"
        );
        assert_eq!(code.matches("ref(r$3) {").count(), 3, "{at}");
        assert!(code.contains("_$applyRef(_ref$, r$3)"), "{at}");
        assert!(code.contains("o[r$] = r$3"), "{at}");
        assert!(code.contains("o[r$2] = r$3"), "{at}");
    }
}

/// The helper's renamed local (#359) and the fresh ref parameter (#362) together: a module that
/// spells `_$applyRef`, `r$` and `e` gets `_$applyRef2(_ref$, r$2)`, each name its own.
#[test]
fn a_renamed_apply_ref_and_a_fresh_ref_parameter_stay_apart() {
    let source = "declare const C: any;\nconst _$applyRef = (a: any, b: any) => [a, b];\nconst e = 1;\nconst o: any = {};\nexport function A() {\n  const r$ = _$applyRef(o, e);\n  return <C ref={o[r$]} />;\n}\n";
    for (mode, generate) in modes() {
        let code = compile(source, generate, None);
        let at = format!("{mode}:\n{code}");
        assert!(code.contains("ref(r$2) {"), "{at}");
        assert!(code.contains("_$applyRef2(_ref$, r$2)"), "{at}");
        assert!(code.contains("o[r$] = r$2"), "{at}");
        assert!(code.contains("applyRef as _$applyRef2 }"), "{at}");
        assert!(
            !code.contains("ref(r$) {") && !code.contains("_$applyRef(_ref$"),
            "{at}"
        );
        assert!(early_errors(&code).is_empty(), "{at}");
    }
}

#[test]
fn unrelated_user_names_keep_the_default_listener_and_ref_parameters() {
    let source = r#"declare const C: any;
declare function handler(data: any, event: any): void;
const e2x = "the data";
const r$9a: any = {};
export const a = <><button onClick={[handler, e2x]} /><C ref={r$9a.current} /></>;
"#;
    for hydratable in [false, true] {
        // Use a direct listener so the compiler emits the event parameter for click.
        let generate = Generate::Dom(DomOptions {
            delegate_events: false,
            ..dom(hydratable)
        });
        let code = compile(source, generate, None);
        let at = format!("hydratable={hydratable}:\n{code}");
        assert!(code.contains("(e) => {"), "{at}");
        assert!(code.contains("return handler(e2x, e);"), "{at}");
        assert!(code.contains("ref(r$) {"), "{at}");
        assert!(code.contains("r$9a.current = r$;"), "{at}");
        let errors = early_errors(&code);
        assert!(errors.is_empty(), "{at}\n{errors:?}");
    }
}

#[test]
fn a_ref_method_keeps_babel_s_parameter_when_the_module_spells_none() {
    // A property or a type member named `r$` is no binding.
    let source = "declare const C: any;\nconst o: { r$: any } = { r$: 1 };\nexport const a = <C ref={o.r$} />;\n";
    for (mode, generate) in modes() {
        let code = compile(source, generate, None);
        assert!(code.contains("ref(r$) {"), "{mode}:\n{code}");
        assert!(code.contains("o.r$ = r$"), "{mode}:\n{code}");
    }
}

const LISTENER: &str = r#"declare function handler(data: any, event: any): void;
export function A() {
  const e = "the data";
  return <input onChange={[handler, e]} />;
}
export function B() {
  const e = { handler };
  return <input onMouseEnter={[e.handler, "fixed"]} />;
}
"#;

#[test]
fn a_bound_listener_s_parameter_shadows_no_user_binding() {
    for (mode, generate) in modes() {
        let code = compile(LISTENER, generate, None);
        let at = format!("{mode}:\n{code}");
        match mode {
            // The server attaches no listener; universal and dynamic set the handler as a prop.
            "ssr" | "ssr-hydratable" | "universal" | "dynamic" => {
                assert!(!code.contains("addEventListener"), "{at}");
            }
            _ => {
                assert!(
                    code.contains("(e2) => {\n\t\treturn handler(e, e2);"),
                    "{at}"
                );
                assert!(
                    code.contains("(e2) => {\n\t\treturn e.handler(\"fixed\", e2);"),
                    "{at}"
                );
                assert!(!code.contains("(e) =>"), "{at}");
            }
        }
    }
}

#[test]
fn a_bound_listener_keeps_babel_s_parameter_when_the_module_spells_none() {
    let source = "declare function handler(data: any, event: any): void;\nexport const a = <input onChange={[handler, \"d\"]} />;\n";
    for (mode, generate) in [
        ("dom", Generate::Dom(dom(false))),
        ("dom-hydratable", Generate::Dom(dom(true))),
    ] {
        let code = compile(source, generate, None);
        assert!(code.contains("(e) => {"), "{mode}:\n{code}");
        assert!(
            code.contains("return handler(\"d\", e);"),
            "{mode}:\n{code}"
        );
    }
}
