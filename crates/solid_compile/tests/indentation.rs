//! The printer's indentation (`solid_kernel::MAX_INDENTED_DEPTH`, issue #143): a module nested
//! deeper than the bound prints without indentation, so its output stays linear in its depth;
//! below it, the output is indented as before; and only the printer's whitespace goes, never a
//! template's own.

use solid_compile::{DomOptions, Generate, TransformOptions, transform};

fn options(built_ins: &[String], source_map: bool) -> TransformOptions<'_> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map,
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
        passes: Default::default(),
    }
}

/// `n` classes nested in each other's method, around `middle`.
fn classes(n: usize, middle: &str) -> String {
    format!(
        "export function f() {{ {}{middle}{} }}",
        "class A { m() { ".repeat(n),
        " } }".repeat(n)
    )
}

fn compiled(source: &str) -> String {
    let built_ins = solid_compile::default_built_ins();
    // The compile recurses on the depth.
    let source = source.to_owned();
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            transform(&source, &options(&built_ins, false))
                .expect("compiles")
                .code
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn deep_nesting_prints_linear_output() {
    // Each class is four nodes deep at least: 100 of them are past the bound.
    let [a, b, c] = [100, 200, 400].map(|n| compiled(&classes(n, "return 1;")).len() as i64);
    // Quadratic before: 42,435 / 164,835 / 649,635 bytes.
    let curvature = c - 3 * b + 2 * a;
    assert!(
        curvature.abs() <= 3,
        "{a} / {b} / {c}: curvature {curvature}"
    );
    assert!(c < 10_000, "{c} bytes for 400 levels");
}

#[test]
fn deep_jsx_prints_linear_output() {
    // Nested `<Show>`s: every level an arrow and a call deeper (#142's 32k levels printed
    // 7.5 GB before).
    let shows = |n: usize| {
        format!(
            "import {{ Show }} from \"solid-js\";\nexport const App = (props) => {}<p>{{props.x}}</p>{};",
            "<Show when={props.a}>".repeat(n),
            "</Show>".repeat(n)
        )
    };
    let [a, b, c] = [1000, 2000, 4000].map(|n| compiled(&shows(n)).len() as i64);
    // Quadratic before: 7,097,732 / 28,194,732 / 112,388,732 bytes.
    let curvature = c - 3 * b + 2 * a;
    assert!(
        curvature.abs() <= 3,
        "{a} / {b} / {c}: curvature {curvature}"
    );
}

#[test]
fn shallow_code_is_indented_as_before() {
    assert_eq!(
        compiled(&classes(2, "return 1;")),
        "export function f() {\n\tclass A {\n\t\tm() {\n\t\t\tclass A {\n\t\t\t\tm() {\n\t\t\t\t\treturn 1;\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n"
    );
}

#[test]
fn only_the_printers_whitespace_goes() {
    let template = "`a\n\t\tb ${x}\n\t c`";
    let code = compiled(&classes(400, &format!("return {template};")));
    assert_eq!(
        code.matches(template).count(),
        1,
        "the template's own tabs: {code}"
    );
    let rest = code.replace(template, "");
    assert!(!rest.contains('\t'), "indented: {rest}");
    assert_eq!(rest.matches("class A").count(), 400);
}

#[test]
fn a_deep_module_still_maps() {
    let built_ins = solid_compile::default_built_ins();
    let source = classes(400, "return 1;");
    let output = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || transform(&source, &options(&built_ins, true)).expect("compiles"))
        .unwrap()
        .join()
        .unwrap();
    let map = output.map.expect("a map");
    assert!(map.contains("\"mappings\""), "{map}");
}
