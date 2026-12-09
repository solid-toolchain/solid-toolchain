//! The DOM output the render facts read for `innerHTML` over static JSX children
//! (`solid_plan::effective`, `over_static_children`; `solid/no-innerhtml`'s "Children
//! overwritten"): on a fresh client the template holds the children, cloned first, and the
//! element's code then writes the property, which replaces them. Pinned here so a change to
//! the emitter that moves the write, or the children out of the template, fails beside the fact.

use solid_compile::{DomOptions, Generate, TransformOptions, default_built_ins, transform};

fn dom(source: &str) -> String {
    let built_ins = default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("a.jsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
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
    };
    transform(source, &options).unwrap().code
}

/// The output's lines after the import lines.
fn body(code: &str) -> Vec<&str> {
    code.lines()
        .filter(|line| !line.starts_with("import ") && !line.trim().is_empty())
        .collect()
}

#[test]
fn the_template_holds_static_children_and_the_property_is_written_after_the_clone() {
    for (source, template, write) in [
        (
            r#"let el = <div prop1 prop2={2} innerHTML="<p>Hello</p><p>world!</p>"><p>Child element content</p></div>;"#,
            "`<div prop1 prop2=2><p>Child element content`",
            r#"_el$.innerHTML = "<p>Hello</p><p>world!</p>";"#,
        ),
        (
            r#"let el = <div innerHTML="<b>x</b>">{"kid"} b <span>c<br /></span></div>;"#,
            "`<div>kid b <span>c<br>`",
            r#"_el$.innerHTML = "<b>x</b>";"#,
        ),
    ] {
        let code = dom(source);
        let lines = body(&code);
        assert_eq!(
            lines,
            [
                &*format!("var _tmpl$ = /* @__PURE__ */ _$template({template});"),
                "var _el$ = _tmpl$();",
                write,
                "let el = _el$;",
            ],
            "{code}"
        );
    }
    // Nested: the element is reached from the clone, then written.
    let code =
        dom(r#"let el = <section><div innerHTML="<b>x</b>"><p>a</p></div><span /></section>;"#);
    let lines = body(&code);
    let clone = lines
        .iter()
        .position(|line| *line == "var _el$ = _tmpl$();");
    let write = lines
        .iter()
        .position(|line| *line == r#"_el$2.innerHTML = "<b>x</b>";"#);
    assert!(
        matches!((clone, write), (Some(c), Some(w)) if c < w),
        "{code}"
    );
    assert!(
        code.contains("<section><div><p>a</p></div><span>"),
        "{code}"
    );
    assert!(!code.contains("insert"), "{code}");
}

#[test]
fn what_the_fact_leaves_unknown() {
    // An expression that renders nothing is still inserted, after the property write.
    let code = dom(r#"let el = <div innerHTML="<b>x</b>">kid{null}</div>;"#);
    let lines = body(&code);
    let write = lines
        .iter()
        .position(|line| *line == r#"_el$.innerHTML = "<b>x</b>";"#);
    let insert = lines
        .iter()
        .position(|line| line.starts_with("_$insert(_el$"));
    assert!(
        matches!((write, insert), (Some(w), Some(i)) if w < i),
        "{code}"
    );
    // `textContent` beside JSX children is not written at all.
    let code = dom(r#"let el = <div textContent={"a"}>{"kid"}</div>;"#);
    assert!(!code.contains("textContent"), "{code}");
}

/// A `<textarea>`: the template holds its static text (RCDATA to the template's parser, which
/// drops one leading newline after the start tag), the property is written after the clone
/// (second re-review of B, twin `jsx-leading-newlines`).
#[test]
fn a_textarea_holds_its_text_and_the_property_is_written_after_the_clone() {
    for (source, template, write) in [
        (
            r#"let el = <textarea innerHTML={"\nx"}>{"\nx"}</textarea>;"#,
            "`<textarea>\nx`",
            r#"_el$.innerHTML = "\nx";"#,
        ),
        (
            r#"let el = <textarea innerHTML="x">y</textarea>;"#,
            "`<textarea>y`",
            r#"_el$.innerHTML = "x";"#,
        ),
    ] {
        let code = dom(source);
        let lines = body(&code).join("\n");
        assert_eq!(
            lines,
            format!(
                "var _tmpl$ = /* @__PURE__ */ _$template({template});\nvar _el$ = _tmpl$();\n{write}\nlet el = _el$;"
            ),
            "{code}"
        );
    }
}

/// Review 3 of lane B, F1: a `<textarea>`'s text as each compiler writes it, which the render
/// facts (`solid_plan::effective::print::textarea_text`) model: the DOM template keeps JSX text
/// as written and escapes a folded insert or a default value (`&`, `<`); the server keeps JSX
/// text and a folded insert raw (refusing one whose markup would change) and escapes a default.
#[test]
fn textarea_template_and_server_text_review3_f1() {
    use solid_compile::SsrOptions;
    let built_ins = default_built_ins();
    let ssr = |source: &str| {
        let options = TransformOptions {
            host: Default::default(),
            server_directive: Some("use server"),
            filename: Some("a.jsx"),
            require_import_source: None,
            tsrx: false,
            source_map: false,
            static_marker: "@static",
            built_ins: &built_ins,
            lower_show: true,
            generate: solid_compile::Generate::Ssr(SsrOptions {
                module_name: "@solidjs/web",
                hydratable: false,
                validate: true,
                wrap_conditionals: true,
                memo_wrapper: Some("memo"),
                component_names: false,
                location_base: None,
                hoist_props: true,
                dev: false,
            }),
            passes: Default::default(),
        };
        transform(source, &options).map(|out| out.code.to_string())
    };
    // (source, the DOM template's text, the server's text or `None` where it refuses).
    let rows: [(&str, &str, Option<&str>); 5] = [
        (
            r#"let el = <textarea innerHTML="x">&amp;</textarea>;"#,
            "`<textarea>&amp;`",
            Some(r#""<textarea>&amp;</textarea>""#),
        ),
        (
            r#"let el = <textarea innerHTML="x">{"a&<b"}</textarea>;"#,
            "`<textarea>a&amp;&lt;b`",
            None,
        ),
        (
            r#"let el = <textarea innerHTML="x" defaultValue="y&<z" />;"#,
            "`<textarea>y&amp;&lt;z`",
            Some(r#""<textarea>y&amp;&lt;z</textarea>""#),
        ),
        (
            r#"let el = <textarea innerHTML="x">y</textarea>;"#,
            "`<textarea>y`",
            Some(r#""<textarea>y</textarea>""#),
        ),
        (
            r#"let el = <textarea innerHTML="x">{"\ny"}</textarea>;"#,
            "`<textarea>\ny`",
            Some(r#""<textarea>\ny</textarea>""#),
        ),
    ];
    for (source, template, server) in rows {
        let code = dom(source);
        assert!(code.contains(template), "{source}: {code}");
        match (ssr(source), server) {
            (Ok(code), Some(server)) => assert!(code.contains(server), "{source}: {code}"),
            (Err(_), None) => {}
            (out, _) => panic!("{source}: {:?}", out.map_err(|error| error.message)),
        }
    }
}
