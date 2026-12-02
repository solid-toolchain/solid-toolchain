//! Template registration: each distinct template is declared once, in first-seen order, and a
//! repeat reuses the first registration's name. The registrations are found through an index by
//! markup (gate 2 blocker 6: the linear scan of the registered templates made a module of many
//! distinct templates quadratic).

use solid_compile::{DomOptions, Generate, Passes, SsrOptions, TransformOptions};

fn options(generate: Generate<'_>) -> TransformOptions<'_> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &[],
        lower_show: false,
        generate,
        passes: Passes::default(),
    }
}

fn dom() -> Generate<'static> {
    Generate::Dom(DomOptions {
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
    })
}

fn ssr() -> Generate<'static> {
    Generate::Ssr(SsrOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: None,
        component_names: false,
        location_base: None,
        hoist_props: false,
        dev: false,
    })
}

fn compile(source: &str, generate: Generate<'_>) -> String {
    solid_compile::transform(source, &options(generate))
        .expect("compiles")
        .code
}

/// The name each template is written as: `_tmpl$` for the first, `_tmpl$<n>` after.
fn name(index: usize) -> String {
    if index == 0 {
        "_tmpl$".to_owned()
    } else {
        format!("_tmpl${}", index + 1)
    }
}

const INTERLEAVED: &str = "const C = () => <>\n<div data-name=\"0\" /><div data-name=\"1\" />\
    <div data-name=\"0\" /><b /><div data-name=\"1\" /><Comp /></>;\n";

#[test]
fn dom_repeats_reuse_the_first_registration_in_first_seen_order() {
    let code = compile(INTERLEAVED, dom());
    assert!(
        code.contains(
            "var _tmpl$ = /* @__PURE__ */ _$template(`<div data-name=0>`);\n\
             var _tmpl$2 = /* @__PURE__ */ _$template(`<div data-name=1>`);\n\
             var _tmpl$3 = /* @__PURE__ */ _$template(`<b>`);\n"
        ),
        "{code}"
    );
    assert!(
        code.contains("\t_tmpl$(),\n\t_tmpl$2(),\n\t_tmpl$(),\n\t_tmpl$3(),\n\t_tmpl$2(),\n"),
        "{code}"
    );
}

#[test]
fn ssr_repeats_reuse_the_first_registration_in_first_seen_order() {
    let code = compile(INTERLEAVED, ssr());
    assert!(
        code.contains(
            "var _tmpl$ = \"<div data-name=\\\"0\\\"></div>\";\n\
             var _tmpl$2 = \"<div data-name=\\\"1\\\"></div>\";\n\
             var _tmpl$3 = \"<b></b>\";\n"
        ),
        "{code}"
    );
    assert!(
        code.contains(
            "\t_$ssr(_tmpl$),\n\t_$ssr(_tmpl$2),\n\t_$ssr(_tmpl$),\n\t_$ssr(_tmpl$3),\n\t_$ssr(_tmpl$2),\n"
        ),
        "{code}"
    );
}

/// The blocker's input: many distinct sibling templates and a component last, each distinct
/// template declared once in order, then every one repeated in reverse, each reusing its name.
#[test]
fn many_distinct_templates_keep_their_order_and_reuse() {
    const N: usize = 4000;
    let mut source = String::from("const C = () => <>\n");
    for i in (0..N).chain((0..N).rev()) {
        source.push_str(&format!("<div data-name=\"{i}\" />\n"));
    }
    source.push_str("<Comp classList={{a:true}} />\n</>;\n");
    for (generate, call) in [(dom(), "{}()"), (ssr(), "_$ssr({})")] {
        let code = compile(&source, generate);
        let declared: Vec<&str> = code
            .lines()
            .filter_map(|line| line.strip_prefix("var ")?.split(" = ").next())
            .collect();
        let expected: Vec<String> = (0..N).map(name).collect();
        assert_eq!(declared, expected);
        let uses: Vec<&str> = code
            .lines()
            .filter_map(|line| line.trim().strip_suffix(','))
            .filter(|line| line.contains("_tmpl$"))
            .collect();
        let expected: Vec<String> = (0..N)
            .chain((0..N).rev())
            .map(|i| call.replace("{}", &name(i)))
            .collect();
        assert_eq!(uses, expected);
    }
}
