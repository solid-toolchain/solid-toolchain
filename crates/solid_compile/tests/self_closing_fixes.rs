//! `solid/self-closing-comp`'s fixes change nothing but the spelling: each fixed source parses
//! and compiles to the same code as the original in every mode (DOM, SSR, both hydratable,
//! universal, dynamic). The rule's own tests (`solid_check`) pin the fixed text. The fix check
//! (`solid_fuzz::fixes`, its gate `crates/solid_fuzz/tests/fixes.rs`) runs every rule's fixes
//! this way with the default options; this test keeps the `component`/`html` options the
//! binding's `check` cannot pass (`"none"`: the closing-tag fix).

use solid_check::SelfClosingComp;
use solid_compile::check::{CheckOptions, RuleSetting};
use solid_compile::{
    DomOptions, DynamicOptions, Generate, Severity, SsrOptions, TransformOptions, UniversalOptions,
    transform,
};

fn dom() -> DomOptions<'static> {
    DomOptions {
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
    }
}

fn ssr() -> SsrOptions<'static> {
    SsrOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev: false,
    }
}

fn modes(elements: &[String]) -> Vec<(&'static str, Generate<'_>)> {
    vec![
        ("dom", Generate::Dom(dom())),
        (
            "dom-hydratable",
            Generate::Dom(DomOptions {
                hydratable: true,
                ..dom()
            }),
        ),
        ("ssr", Generate::Ssr(ssr())),
        (
            "ssr-hydratable",
            Generate::Ssr(SsrOptions {
                hydratable: true,
                ..ssr()
            }),
        ),
        (
            "universal",
            Generate::Universal(UniversalOptions {
                module_name: "r-custom",
                effect_wrapper: Some("effect"),
                memo_wrapper: Some("memo"),
                wrap_conditionals: true,
            }),
        ),
        (
            "dynamic",
            Generate::Dynamic(DynamicOptions {
                dom: dom(),
                module_name: "r-custom",
                elements,
            }),
        ),
    ]
}

fn options<'o>(generate: Generate<'o>, built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: true,
        generate,
        passes: Default::default(),
        server_directive: Some("use server"),
    }
}

/// `code` without its comments and whitespace: what is left when the printer places a comment
/// differently.
fn without_comments(code: &str) -> String {
    let allocator = oxc_allocator::Allocator::default();
    let module = solid_syntax::parse_source(&allocator, code, solid_kernel::SourceType::mjs())
        .unwrap_or_else(|error| panic!("{}: {code}", error.message));
    let mut text = String::new();
    let mut at = 0;
    for comment in &module.program.comments {
        text.push_str(&code[at..comment.span.start as usize]);
        at = comment.span.end as usize;
    }
    text.push_str(&code[at..]);
    text.retain(|ch| !ch.is_whitespace());
    text
}

/// `source` with the rule's fixes applied (one report at least), then checked: it parses, the
/// rule reports nothing more, and every mode compiles it to the original's code (`exact`), or
/// to it but for where the printer puts a comment.
fn fixed_compiles_the_same(rule: &'static SelfClosingComp, source: &str, exact: bool) -> String {
    let built_ins = solid_compile::default_built_ins();
    let elements = vec!["view".to_owned()];
    let rules = [RuleSetting::new(rule, Severity::Warning)];
    let check = |source: &str| {
        let transform = options(Generate::Dom(dom()), &built_ins);
        solid_compile::check::check(source, &CheckOptions::new(&transform, &rules))
            .unwrap_or_else(|error| panic!("{}: {source:?}", error.message))
    };
    let diagnostics = check(source);
    assert!(!diagnostics.is_empty(), "{source:?}");
    let mut fixed = source.to_owned();
    for diagnostic in diagnostics.iter().rev() {
        fixed = diagnostic.suggestions[0].apply(&fixed);
    }
    assert!(check(&fixed).is_empty(), "{fixed:?}");
    for (mode, generate) in modes(&elements) {
        let compiled = options(generate, &built_ins);
        let compile = |source: &str| {
            transform(source, &compiled)
                .unwrap_or_else(|error| panic!("{mode}: {}: {source:?}", error.message))
                .code
        };
        let (fixed_code, code) = (compile(&fixed), compile(source));
        if exact {
            assert_eq!(fixed_code, code, "{mode}: {source:?} -> {fixed:?}");
        } else {
            assert_eq!(
                without_comments(&fixed_code),
                without_comments(&code),
                "{mode}: {source:?} -> {fixed:?}"
            );
        }
    }
    fixed
}

/// The "should not be self-closing" fix with a comment after the `/`: the comment is kept
/// where it was, and the `/` it ends with (`*/`) is not taken for the element's. The printer
/// keeps a block comment there in the element's call (`_tmpl$(/* c */)`), and no comment of a
/// written closing tag lands there: those compile the same but for that comment.
#[test]
fn closing_tags_written_around_comments() {
    let none = SelfClosingComp::with_options(Some("none"), Some("none")).unwrap();
    for (source, output, exact) in [
        (
            "export const a = <div / /* c */ >;",
            "export const a = <div /* c */ ></div>;",
            false,
        ),
        (
            "export const a = <Comp a={1} / /**/>;",
            "export const a = <Comp a={1} /**/></Comp>;",
            false,
        ),
        (
            "export const a = <div / // c\n>;",
            "export const a = <div // c\n></div>;",
            true,
        ),
        (
            "export const a = <div /* c *//>;",
            "export const a = <div /* c */></div>;",
            true,
        ),
        (
            "export const a = <div />;",
            "export const a = <div></div>;",
            true,
        ),
    ] {
        assert_eq!(fixed_compiles_the_same(none, source, exact), output);
    }
}

/// Whitespace children are none beside a content property or a spread (main's 03ff0f06 and
/// 7bf48404): those elements are reported, and self-closed they compile the same.
#[test]
fn content_properties_and_spreads_self_close() {
    for source in [
        "export const a = (p: any) => <div children={p.x}>\n</div>;",
        "export const a = (p: any) => <div children={<b />}>\n</div>;",
        "export const a = (p: any) => <p innerHTML={p.x}>\n</p>;",
        "export const a = () => <p innerHTML=\"<b>x</b>\">\n</p>;",
        "export const a = (p: any) => <p textContent={p.x}>\n  </p>;",
        "export const a = () => <b innerText=\"t\">\n</b>;",
        "export const a = (p: any) => <div {...p}>\n</div>;",
        "export const a = (p: any) => <my-el a=\"1\" {...p}>\n</my-el>;",
        "export const a = (p: any) => <view children=\"x\" {...p}>\n</view>;",
    ] {
        fixed_compiles_the_same(&SelfClosingComp::DEFAULT, source, true);
    }
}

/// Comments in the removed closing tag move before ` />`; the code is the same.
#[test]
fn comments_in_the_closing_tag_compile_the_same() {
    for source in [
        "export const a = <div></div /* keep */>;",
        "export const a = <div></div // why\n>;",
        "export const a = <div></div // why\r\n>;",
    ] {
        fixed_compiles_the_same(&SelfClosingComp::DEFAULT, source, true);
    }
}

/// A line comment right before the `/` (`<Comp⏎ a={1} // why⏎/>`): the fix keeps its line
/// break, parses, and compiles the same.
#[test]
fn closing_tags_after_a_line_comment() {
    let none = SelfClosingComp::with_options(Some("none"), Some("none")).unwrap();
    for source in [
        "export const a = <div // c\n/>;",
        "export const a = <div /* c */ // d\n/>;",
        "export const a = <div // c\r\n/>;",
        "export const a = <div\n  // c\n  />;",
        "export const a = <Comp\n    a={1} // why\n  />;",
        // Round 4: the comment ends in whitespace.
        "export const a = <div // c   \n/>;",
        "export const a = <div // c\t\n/>;",
        "export const a = <div // c \r\n/>;",
        "export const a = <Comp\n  a={1} // why \n/>;",
        "export const a = <div // c\u{a0}\n/>;",
        "export const a = <div // c \n />;",
        "export const a = <div /* x */ // y  \n/>;",
        "export const a = <div // c\n  // d  \n/>;",
        "export const a = <div / // c  \n>;",
    ] {
        fixed_compiles_the_same(none, source, true);
    }
    // A block comment after the `/` stays there: the printer places it differently (see
    // `closing_tags_written_around_comments`), the code is the same.
    fixed_compiles_the_same(
        none,
        "export const a = <div\n  // c  \n  / /* d */ >;",
        false,
    );
}
