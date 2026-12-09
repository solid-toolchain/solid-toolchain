//! `solid/style-prop`: camelCase keys and style strings on native elements, decided from the
//! render facts' writers, the constants' keys and attribute values, the style sink's printed
//! declarations, the comments and TypeScript's answers. The runtime premises (what Solid 2.0.4
//! writes, in the DOM, SSR and hydration) are `solid_equiv/tests/style_prop.rs`; the fixes are
//! held to the runtime by the fix check (`solid_fuzz`).

mod support;

use oxc_allocator::Allocator;
use solid_check::StyleProp;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;
use support::{BUILT_INS, dom_render, spans};

const RULE: &str = "solid/style-prop";

/// Where the rule runs: the file's dialect, what the host knows of TypeScript's coverage and of
/// the output mode, and the type layer's answers to a `Rejected` question and to a fix's
/// `Verify` (`None`: no layer).
#[derive(Clone)]
struct Setup {
    dialect: SourceType,
    programs: TypeScope,
    generate: Option<OutputMode>,
    rejected: Option<Answer>,
    verify: Option<Answer>,
    /// The rule's instance: its options.
    rule: &'static StyleProp,
}

/// A `.jsx` file no TypeScript program checks, compiled for the DOM.
const JSX: Setup = Setup {
    dialect: SourceType::jsx(),
    programs: TypeScope::Unchecked,
    generate: Some(OutputMode::Dom),
    rejected: None,
    verify: None,
    rule: &StyleProp::DEFAULT,
};

/// A `.tsx` file, compiled for the DOM, with no type layer.
const TSX: Setup = Setup {
    dialect: SourceType::tsx(),
    programs: TypeScope::Unknown,
    generate: Some(OutputMode::Dom),
    rejected: None,
    verify: None,
    rule: &StyleProp::DEFAULT,
};

fn run(setup: &Setup, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, setup.dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = match setup.generate.clone() {
        Some(mode) => RenderConfig {
            generate: Known::Known(mode),
            ..dom_render()
        },
        None => RenderConfig::UNKNOWN,
    };
    let options = AnalysisOptions {
        built_ins: &built_ins,
        universal: setup.generate == Some(OutputMode::Universal),
        host: Host {
            programs: setup.programs,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check: &'static dyn solid_check::Check = setup.rule;
    assert_eq!(check.rule(), RULE);
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    let mut diagnostics = checked.diagnostics;
    for case in &checked.pending {
        let resolved = case.resolve(|question| match question.ask {
            Ask::Rejected(codes) => {
                assert_eq!(codes.as_slice(), [2353, 2561]);
                setup.rejected.unwrap_or(Answer::Unknown)
            }
            Ask::Verify(_) => setup.verify.unwrap_or(Answer::Unknown),
            other => panic!("asked {other:?}"),
        });
        diagnostics.extend(resolved.iter().cloned());
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    diagnostics
}

/// `(span text, message, first fix applied or "")` per diagnostic.
fn reports(setup: &Setup, source: &str) -> Vec<(String, String, String)> {
    let diagnostics = run(setup, source);
    let texts = spans(source, &diagnostics);
    diagnostics
        .iter()
        .zip(texts)
        .map(|(diagnostic, text)| {
            let fixed = diagnostic
                .suggestions
                .first()
                .map(|suggestion| {
                    let fixed = suggestion.apply(source);
                    // A fix parses, and leaves one report fewer.
                    assert_eq!(run(setup, &fixed).len(), diagnostics.len() - 1, "{fixed}");
                    fixed
                })
                .unwrap_or_default();
            (text.to_owned(), diagnostic.message.clone(), fixed)
        })
        .collect()
}

/// The text the first fix of the only report writes in place of `old` in `source`.
fn fix_of(setup: &Setup, source: &str) -> Option<String> {
    let reports = reports(setup, source);
    assert_eq!(reports.len(), 1, "{source}: {reports:#?}");
    let fixed = &reports[0].2;
    (!fixed.is_empty()).then(|| fixed.clone())
}

fn silent(setup: &Setup, source: &str) {
    let diagnostics = run(setup, source);
    assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
}

const PRELUDE: &str = "import { createSignal } from \"solid-js\";\nconst [s] = createSignal(0);\n";

fn module(body: &str) -> String {
    format!("{PRELUDE}export const v = {body};\n")
}

#[test]
fn camel_case_keys() {
    let source = module(
        r#"<div style={{ fontSize: "10px", WebkitTransform: "none", unknownStyleProp: "1px", msTransform: "x", color: "red" }} />"#,
    );
    let found = reports(&JSX, &source);
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(text, message, _)| (text.as_str(), message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("fontSize", "Use font-size instead of fontSize."),
            (
                "WebkitTransform",
                "Use -webkit-transform instead of WebkitTransform."
            ),
            (
                "unknownStyleProp",
                "unknownStyleProp is not a valid CSS property."
            ),
            ("msTransform", "msTransform is not a valid CSS property."),
        ]
    );
    // Beside `color`, a key that writes a property, none is renamed (`renames_only_where_proven`).
    let fixed = reports(&JSX, &source);
    assert!(fixed.iter().all(|(.., fix)| fix.is_empty()), "{fixed:#?}");
    // Beside keys that write nothing, each is.
    let source = module(
        r#"<div style={{ fontSize: "10px", WebkitTransform: "none", unknownStyleProp: "1px", "--x": "a" }} />"#,
    );
    let fixed = reports(&JSX, &source);
    assert!(
        fixed[0]
            .2
            .contains(r#"{{ "font-size": "10px", WebkitTransform"#)
    );
    assert!(fixed[1].2.contains(r#""-webkit-transform": "none""#));
    assert_eq!(fixed[2].2, "");
    // SVG, a quoted key, a shorthand, a dynamic value.
    assert_eq!(
        fix_of(&JSX, &module(r#"<svg style={{ strokeWidth: 1 }} />"#)).unwrap(),
        module(r#"<svg style={{ "stroke-width": 1 }} />"#)
    );
    assert_eq!(
        fix_of(
            &JSX,
            &module(r#"<p style={{ "fontSize": s() ? "1px" : "2px" }} />"#)
        )
        .unwrap(),
        module(r#"<p style={{ "font-size": s() ? "1px" : "2px" }} />"#)
    );
    let source = format!(
        "{PRELUDE}const fontSize = \"1px\";\nexport const v = <p style={{{{ fontSize }}}} />;\n"
    );
    assert_eq!(
        fix_of(&JSX, &source).unwrap(),
        source.replace("{ fontSize }", "{ \"font-size\": fontSize }")
    );
    // sol-pr25 1: a key that is no plain identifier is read by the markup's CSS parser and by
    // `setProperty` apart (` coLor ` and `\63oLor` are `color` in the markup): nothing is said.
    for body in [
        r#"<p style={{ "fontSize ": 1 }} />"#,
        r#"<p style={{ " coLor ": "red" }} />"#,
        r#"<p style={{ "\\63oLor": "red" }} />"#,
        r#"<p style={{ "font/**/Size": "1px" }} />"#,
        "<p style={{ \"font\u{a0}Size\": \"1px\" }} />",
        r#"<p style={{ "fontSize:1px;color": "red" }} />"#,
    ] {
        silent(&JSX, &module(body));
    }
}

#[test]
fn computed_and_numeric_keys() {
    // A computed key the constants know is reported, never renamed.
    let source = format!(
        "{PRELUDE}const K = \"fontSize\";\nexport const v = <p style={{{{ [K]: \"1px\", [\"font\" + \"Weight\"]: 1 }}}} />;\n"
    );
    let found = reports(&JSX, &source);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().all(|(_, _, fix)| fix.is_empty()));
    assert_eq!(found[0].1, "Use font-size instead of fontSize.");
    // A key the constants do not know is not.
    silent(&JSX, &module(r#"<p style={{ [String(s())]: "1px" }} />"#));
    // Numbers name no camelCase.
    silent(&JSX, &module(r#"<p style={{ 1e3: "1px", 0: 1 }} />"#));
}

#[test]
fn renames_only_where_proven() {
    // Renamed: the key's only definition, beside keys that write nothing (custom properties,
    // camelCase keys that are no property) with plain literal values.
    for (body, fixes) in [
        (r#"<p style={{ fontSize: s() }} />"#, 1),
        (
            r#"<p style={{ fontSize: "1px", marginTop: 2, "--x": `a b` }} />"#,
            2,
        ),
        (
            r#"<p style={{ "--my-Var": "1px 2px", fontSize: "1px" }} />"#,
            1,
        ),
        // Only the key whose neighbours are all inert: `marginTop`'s neighbour is, `fontSize`'s
        // (a dynamic value: its text is the run's) is not.
        (r#"<p style={{ marginTop: s(), fontSize: "1px" }} />"#, 1),
    ] {
        let found = reports(&JSX, &module(body));
        let fixed = found.iter().filter(|(.., fix)| !fix.is_empty()).count();
        assert_eq!(fixed, fixes, "{body}: {found:#?}");
    }
    // Not renamed (one report each, no fix).
    for body in [
        // Another key of the new name, in any case.
        r#"<p style={{ fontSize: "1px", "font-size": "2px" }} />"#,
        r#"<p style={{ fontSize: "1px", "FONT-SIZE": "2px" }} />"#,
        // sol-pr25 1: the new name through CSS syntax (white space, an escape, a comment).
        r#"<p style={{ "font-size ": "2px", fontSize: "1px" }} />"#,
        r#"<p style={{ "font\\2d size": "2px", fontSize: "1px" }} />"#,
        r#"<p style={{ "font-/**/size": "2px", fontSize: "1px" }} />"#,
        // An alias, a vendor alias, a shorthand, a longhand, a logical twin: the engine's.
        r#"<p style={{ gap: "1px", gridGap: "2px" }} />"#,
        r#"<p style={{ "word-wrap": "break-word", overflowWrap: "normal" }} />"#,
        r#"<p style={{ transform: "none", WebkitTransform: "none" }} />"#,
        r#"<p style={{ font: "2px serif", lineHeight: "2" }} />"#,
        r#"<p style={{ "border-top-left-radius": "1px", borderRadius: "2px" }} />"#,
        r#"<p style={{ "margin-left": "1px", marginInlineStart: "2px" }} />"#,
        r#"<p style={{ all: "unset", fontSize: "1px" }} />"#,
        // Any key that writes a property, or may: nothing tells it from the cases above.
        r#"<p style={{ color: "red", fontSize: "1px" }} />"#,
        r#"<p style={{ colour: "red", fontSize: "1px" }} />"#,
        // A value's text that leaves its declaration, or is the run's.
        r#"<p style={{ "--x": "1;font-size:3px", fontSize: "1px" }} />"#,
        r#"<p style={{ "--x": "a(", fontSize: "1px" }} />"#,
        r#"<p style={{ "--x": "/*", fontSize: "1px" }} />"#,
        r#"<p style={{ "--x": "a\\3b b", fontSize: "1px" }} />"#,
        r#"<p style={{ "--x": s(), fontSize: "1px" }} />"#,
        r#"<p style={{ "--x": `${s()}`, fontSize: "1px" }} />"#,
        r#"<p style={{ get "--x"() { return "a"; }, fontSize: "1px" }} />"#,
        // sol-pr25 2: a second definition of the key, whatever its kind.
        r#"<p style={{ fontSize: "1px", get fontSize() { return undefined; } }} />"#,
        r#"<p style={{ fontSize: "1px", set fontSize(v) {} }} />"#,
        r#"<p style={{ fontSize: "1px", fontSize() {} }} />"#,
        // Keys the list does not hold or name.
        r#"<p style={{ fontSize: "1px", ...rest }} />"#,
        r#"<p style={{ fontSize: "1px", [String(s())]: "2px" }} />"#,
        r#"<p style={{ fontSize: "1px", __proto__: base }} />"#,
    ] {
        let found = reports(&JSX, &module(body));
        assert_eq!(found.len(), 1, "{body}: {found:#?}");
        assert_eq!(found[0].2, "", "{body}");
    }
    // Twice the same key: each is reported, none renamed (the object keeps the last one's
    // value, so renaming either changes which value is written).
    let found = reports(
        &JSX,
        &module(r#"<p style={{ fontSize: "1px", fontSize: "2px" }} />"#),
    );
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|(.., fix)| fix.is_empty()), "{found:#?}");
    let found = reports(
        &JSX,
        &module(r#"<p style={{ fontSize: "1px", ["font" + "Size"]: undefined }} />"#),
    );
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|(.., fix)| fix.is_empty()), "{found:#?}");
}

#[test]
fn not_reported() {
    for body in [
        // CSS ignores ASCII case.
        r#"<p style={{ COLOR: "red", Width: "1px", "font-Size": "1px" }} />"#,
        // Custom properties are anyone's.
        r#"<p style={{ "--myVar": "1px", "--x": "" }} />"#,
        // No camelCase hump: maybe a property the data does not know.
        r#"<p style={{ colour: "red", "-moz-new-thing": 1, "column-rule-inset": "4px", Anchor: 1 }} />"#,
        // Numbers on lengths (a quirks-mode document takes them).
        r#"<p style={{ width: 10, top: 5 }} />"#,
        // Getters, methods and setters.
        r#"<p style={{ get fontSize() { return "1px"; }, set marginTop(v) {}, paddingTop() {} }} />"#,
        // Components take whatever they declare.
        r#"<Box style={{ fontSize: "1px" }} />"#,
        r#"<ui.Box style="color: red" />"#,
        // A later spread may replace it.
        r#"<p style={{ fontSize: "1px" }} {...rest} />"#,
        r#"<p style="color: red" {...{}} />"#,
        // Not a style written as a string or an object literal.
        r#"<p style={S} />"#,
        r#"<p style={s() ? "color: red" : "color: blue"} />"#,
        // `prop:style` and another spelling the plan does not order.
        r#"<p prop:style={{ fontSize: "1px" }} />"#,
    ] {
        silent(&JSX, &module(body));
    }
    // Of two `style` attributes, only the one written.
    let found = reports(
        &JSX,
        &module(r#"<p style={{ fontSize: "1px" }} style={{ marginTop: "1px" }} />"#),
    );
    assert_eq!(spans_of(&found), ["marginTop"]);
    let found = reports(
        &JSX,
        &module(r#"<p style={{ marginTop: "1px" }} style="color: red" />"#),
    );
    assert_eq!(spans_of(&found), [r#"style="color: red""#]);
}

fn spans_of(found: &[(String, String, String)]) -> Vec<&str> {
    found.iter().map(|(text, ..)| text.as_str()).collect()
}

#[test]
fn output_modes() {
    let source = module(r#"<p style={{ fontSize: "1px" }} />"#);
    // A universal renderer's element, and an unknown output mode: silent.
    for generate in [Some(OutputMode::Universal), None] {
        silent(&Setup { generate, ..JSX }, &source);
    }
    // Dynamic mode: only the DOM's elements.
    let dynamic = Setup {
        generate: Some(OutputMode::Dynamic(vec!["p".to_owned()])),
        ..JSX
    };
    assert_eq!(run(&dynamic, &source).len(), 1);
    silent(&dynamic, &module(r#"<mesh style={{ fontSize: "1px" }} />"#));
    assert_eq!(
        run(
            &Setup {
                generate: Some(OutputMode::Ssr),
                ..JSX
            },
            &source
        )
        .len(),
        1
    );
    // JSX the server drops (in an event handler): the DOM's facts.
    let source = module(r#"<button onClick={() => mount(<p style={{ fontSize: "1px" }} />)} />"#);
    assert_eq!(run(&JSX, &source).len(), 1);
    // An earlier spread: the key still does nothing.
    assert_eq!(
        run(
            &JSX,
            &module(r#"<p {...rest} style={{ fontSize: "1px" }} />"#)
        )
        .len(),
        1
    );
}

#[test]
fn strings() {
    let cases: &[(&str, &str)] = &[
        (
            r#"<p style="color: red; width: 1px" />"#,
            r#"<p style={{"color":"red","width":"1px"}} />"#,
        ),
        (
            r#"<p style="color:Red;--My-X: a b" />"#,
            r#"<p style={{"color":"Red","--My-X":"a b"}} />"#,
        ),
        (
            r#"<p style="content: x &amp; y; margin: 1px&#10;  2px" />"#,
            r#"<p style={{"content":"x & y","margin":"1px 2px"}} />"#,
        ),
        (
            r#"<p style={"color: red"} />"#,
            r#"<p style={{"color":"red"}} />"#,
        ),
        (
            "<p style={`color: red;\n  width: 1px`} />",
            r#"<p style={{"color":"red","width":"1px"}} />"#,
        ),
        (
            r#"<svg style="stroke-width: 2; fill: red" />"#,
            r#"<svg style={{"stroke-width":"2","fill":"red"}} />"#,
        ),
        (
            r#"<p ref={el} style="color: red" />"#,
            r#"<p ref={el} style={{"color":"red"}} />"#,
        ),
    ];
    for (before, after) in cases {
        let source = module(before);
        let found = reports(&JSX, &source);
        assert_eq!(found.len(), 1, "{before}");
        assert_eq!(
            found[0].1,
            "Use an object for the style prop instead of a string."
        );
        assert_eq!(found[0].2, module(after), "{before}");
    }
    // Reported, no fix.
    for body in [
        // What no object writes, or what the markup's normalization reads apart.
        r#"<p style="--x:; color: red" />"#,
        r#"<p style="color: red !important" />"#,
        r#"<p style="font-family: 'A B'" />"#,
        r#"<p style="color: red; color: blue" />"#,
        r#"<p style="background: url(a;b)" />"#,
        "<p style=\"font-family: a\u{a0}b\" />",
        r#"<p style="--x: a  b" />"#,
        r#"<p style="colour: red" />"#,
        r#"<p style="" />"#,
        r#"<p style=";" />"#,
        // sol-pr25 3: the object would print another text than the string in the markup (a
        // selector on `style`, `getAttribute`, the hydrated DOM read the text).
        r#"<p style="color:red;" />"#,
        r#"<p style="color: red; width : 1px;" />"#,
        r#"<p style="color:red;;width:1px" />"#,
        r#"<p style=";color:red" />"#,
        r#"<p style="color:; width: 1px" />"#,
        r#"<p style=" color:red" />"#,
        r#"<p style="color:red " />"#,
        r#"<p style="color :red" />"#,
        r#"<p style="color:red ;width:1px" />"#,
        r#"<p style="COLOR:red" />"#,
        "<p style={`color: red;\n  width: 1px;`} />",
        // A substitution, a comment, a spread (each update writes a string as `cssText`).
        r#"<p style={`color: ${c}`} />"#,
        r#"<p style={/* keep */ "color: red"} />"#,
        r#"<p {...rest} style="color: red" />"#,
    ] {
        let found = reports(&JSX, &module(body));
        assert_eq!(found.len(), 1, "{body}: {found:#?}");
        assert_eq!(found[0].2, "", "{body}");
    }
    // C8, #69 item 4: raw server HTML elsewhere in the module (`MARKUP_RAW`: `<Dynamic>`, an
    // `innerHTML`, a `<script>`, a `<plaintext>`, before the element in its own root too) does
    // not refuse the fix: both forms print the same bytes, which parse alike wherever they
    // are. The fix check runs each (`solid_fuzz/fixes/style-prop-raw-markup-*.tsx`).
    let dynamic = "import { Dynamic } from \"@solidjs/web\";\n";
    for (body, fixed) in [
        (
            r#"<><p style="color: red" /><Dynamic component="b" /></>"#,
            r#"<><p style={{"color":"red"}} /><Dynamic component="b" /></>"#,
        ),
        (
            r#"<div><Dynamic component={s() ? "plaintext" : "b"} /><p style="color: red">x</p></div>"#,
            r#"<div><Dynamic component={s() ? "plaintext" : "b"} /><p style={{"color":"red"}}>x</p></div>"#,
        ),
        // A `<Dynamic>` that renders the same tag with a style of its own, a spread on an
        // ancestor (which may hold content or a `ref`, never this element's `style`).
        (
            r#"<div><Dynamic component="p" style="color: blue" /><p style="color: red" /></div>"#,
            r#"<div><Dynamic component="p" style="color: blue" /><p style={{"color":"red"}} /></div>"#,
        ),
        (
            r#"<div {...s()}><p style="color: red" /></div>"#,
            r#"<div {...s()}><p style={{"color":"red"}} /></div>"#,
        ),
    ] {
        let source = format!("{dynamic}{}", module(body));
        let found = reports(&JSX, &source);
        assert_eq!(found.len(), 1, "{body}: {found:#?}");
        assert_eq!(found[0].2, format!("{dynamic}{}", module(fixed)), "{body}");
    }
    // The raw markup family would not refuse these either, but the fix-offer gate (#232
    // part A) does: markup in `innerHTML` and a `<script>` may run code (F4).
    for body in [
        r#"<div><i innerHTML={"<textarea>"} /><p style="color: red" /></div>"#,
        r#"<div><script>{"x"}</script><p style="color: red" /><plaintext /></div>"#,
    ] {
        let found = reports(&JSX, &module(body));
        assert_eq!(found.len(), 1, "{body}: {found:#?}");
        assert_eq!(found[0].2, "", "{body}");
    }
    // Still no fix where the element's own family may not parse as written: JSX in an
    // attribute value of the family (`MARKUP_ATTRIBUTE`, the server writes it raw inside the
    // quotes while static), an HTML element in foreign content (`MARKUP_FOREIGN`).
    for body in [
        r#"<div title={<b />}><p style="color: red" /></div>"#,
        r#"<p style="color: red" title={<b />} />"#,
        r#"<svg><g><p style="color: red" /></g></svg>"#,
    ] {
        let found = reports(&JSX, &module(body));
        assert_eq!(found.len(), 1, "{body}: {found:#?}");
        assert_eq!(found[0].2, "", "{body}");
    }
    // No `import` or `export`: in a `.jsx` or `.tsx` file a native element makes the compiled
    // file a module (`solid_semantic::script::compiled_module`), so the constants know the
    // string: fixed. Not in a source with no path (`SourceType::jsx()`): Solid's plugin compiles
    // only those files by default. Opaque there: reported, no fix.
    let paths = ["probe.jsx", "probe.tsx"].map(|path| Setup {
        dialect: SourceType::from_path(path).unwrap(),
        ..JSX
    });
    for setup in &paths {
        let found = reports(setup, r#"const v = <p style="color: red" />;"#);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].2, r#"const v = <p style={{"color":"red"}} />;"#);
    }
    let found = reports(&JSX, r#"const v = <p style="color: red" />;"#);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].2, "");
    for setup in &paths {
        // Otherwise it may be a classic script, opaque: reported, no fix. A `@jsx` pragma
        // names another transform; a `with` or a function a sloppy block also binds in its
        // function (Annex B) is where the scopes, built for a script, are not the module's; an
        // HTML-like comment or a top-level `await` read as a name is where the grammar is not
        // the module's; a component's element or a fragment compiles to no import in some mode.
        for source in [
            "/** @jsx h */\nconst v = <p style=\"color: red\" />;",
            "/* @jsxImportSource solid-js */\nconst v = <p style=\"color: red\" />;",
            "with (o) {}\nconst v = <p style=\"color: red\" />;",
            "{ function f() {} }\nconst v = <p style=\"color: red\" />;",
            "function g() { if (x) { function f() {} } }\nconst v = <p style=\"color: red\" />;",
            "const v = <p style=\"color: red\" />; <!-- note",
            "const v = <p style=\"color: red\" />;\n--> note",
            "const t = await + \"\";\nconst v = <p style=\"color: red\" />;",
        ] {
            if source.starts_with("with") && setup.dialect.is_typescript() {
                continue;
            }
            let found = reports(setup, source);
            assert_eq!(found.len(), 1, "{source}");
            assert_eq!(found[0].2, "", "{source}");
        }
        // Strict code, an `async` function or a generator in a block: no Annex B binding.
        for source in [
            "\"use strict\";\n{ function f() {} }\nconst v = <p style=\"color: red\" />;",
            "{ async function f() {} function* g() {} }\nconst v = <p style=\"color: red\" />;",
            "function g() { \"use strict\"; { function f() {} } }\nconst v = <p style=\"color: red\" />;",
        ] {
            let found = reports(setup, source);
            assert_eq!(found.len(), 1, "{source}");
            assert_ne!(found[0].2, "", "{source}");
        }
    }
}

#[test]
fn typescript() {
    let source = module(
        r#"<div style={{ fontSize: "1px", "-webkitX": "1", "-webkitTransform": "none" }} style2="x" />"#,
    );
    // No type layer in a file TypeScript may check: no key report (it may reject them).
    silent(&TSX, &source);
    // The type layer says TypeScript rejects none of them there: reported. The renamed key
    // would leave the index signature for a declared type: no rename into a typed property.
    let accepted = Setup {
        rejected: Some(Answer::No),
        ..TSX
    };
    let found = reports(&accepted, &source);
    assert_eq!(
        spans_of(&found),
        ["fontSize", "\"-webkitX\"", "\"-webkitTransform\""]
    );
    assert_eq!(
        found[2].1,
        "Use -webkit-transform instead of -webkitTransform."
    );
    assert_eq!(found[2].2, "");
    // It rejects them: silent.
    silent(
        &Setup {
            rejected: Some(Answer::Yes),
            ..TSX
        },
        &source,
    );
    // A checked file's string fix writes only what csstype takes with any string.
    assert_eq!(
        fix_of(&TSX, &module(r#"<p style="color: red; --x: 1" />"#)).unwrap(),
        module(r#"<p style={{"color":"red","--x":"1"}} />"#)
    );
    for body in [
        r#"<p style="position: fixed" />"#,
        r#"<p style="colour: red" />"#,
    ] {
        assert_eq!(fix_of(&TSX, &module(body)), None, "{body}");
    }
    // A property whose type takes only keywords (#69 item 2): its object form is offered only
    // where the type layer finds the edited file type-checks (research 2.3, T1): clean,
    // offered; breaks or unknown (no layer, above), withheld. Not a name no table knows.
    let keyword = module(r#"<p style="position: fixed; color: red" />"#);
    let verified = |verify| Setup {
        verify: Some(verify),
        ..TSX
    };
    assert_eq!(
        fix_of(&verified(Answer::Yes), &keyword).unwrap(),
        module(r#"<p style={{"position":"fixed","color":"red"}} />"#)
    );
    for verify in [Answer::No, Answer::Unknown] {
        assert_eq!(fix_of(&verified(verify), &keyword), None);
    }
    assert_eq!(
        fix_of(
            &verified(Answer::Yes),
            &module(r#"<p style="colour: red" />"#)
        ),
        None
    );
    // A fix that needs no verdict asks none.
    let plain = run(&TSX, &module(r#"<p style="color: red" />"#));
    assert_eq!(plain[0].suggestions.len(), 1);
    // The same in a JavaScript file no program checks: fixed, unasked.
    assert!(fix_of(&JSX, &module(r#"<p style="position: fixed" />"#)).is_some());
}

/// The verified fix is asked as one `Ask::Verify` question, a fix gate of the report's own case
/// (research T4), whose span covers the edit; the report itself hangs on no question.
#[test]
fn verified_fix_question() {
    let source = module(r#"<p style="position: fixed" />"#);
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = dom_render();
    let options = AnalysisOptions {
        built_ins: &built_ins,
        host: Host {
            programs: TypeScope::Unknown,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    assert!(checked.diagnostics.is_empty());
    let [case] = &checked.pending[..] else {
        panic!("{:#?}", checked.pending);
    };
    assert!(case.own().is_empty());
    let [question] = &case.questions[..] else {
        panic!("{case:#?}");
    };
    assert!(matches!(question.ask, Ask::Verify(_)));
    let value = source.find("\"position").unwrap() as u32;
    assert_eq!(question.span, solid_kernel::Span::new(value, value + 17));
    let [gate] = &case.fixes[..] else {
        panic!("{case:#?}");
    };
    assert!(!gate.suggestion.verify, "the mark is cleared");
    // Reported whatever the answer; the fix only on yes.
    for answer in [Answer::Yes, Answer::No, Answer::Unknown] {
        let resolved = case.resolve(|_| answer);
        assert_eq!(resolved.len(), 1);
        assert_eq!(
            resolved[0].suggestions.len(),
            usize::from(answer == Answer::Yes)
        );
    }
    assert!(case.unknown()[0].suggestions.is_empty());
}

/// The rule's work grows linearly with keys, elements, string length and spreads.
#[test]
fn linear() {
    let check = |source: &String| run(&JSX, source).len();
    assert_linear(
        "style-prop: keys of one style object",
        2_000,
        |n| {
            let keys: String = (0..n)
                .map(|i| match i % 3 {
                    0 => "fontSize: \"1px\", ".to_owned(),
                    1 => format!("\"--v{i}\": {i}, "),
                    _ => format!("k{i}Px: 1, "),
                })
                .collect();
            module(&format!("<p style={{{{ {keys} }}}} />"))
        },
        check,
    );
    assert_linear(
        "style-prop: elements",
        1_000,
        |n| {
            let children: String = (0..n)
                .map(|i| format!("<p style={{{{ fontSize: \"{i}px\" }}}} /><i style=\"color: red; width: {i}px\" />"))
                .collect();
            module(&format!("<section>{children}</section>"))
        },
        check,
    );
    assert_linear(
        "style-prop: one long string",
        // Under the constants' 8 KiB bound at 4n: a longer string has no known text (no fix).
        120,
        |n| {
            let declarations: String = (0..n).map(|i| format!("--v{i}: {i}; ")).collect();
            module(&format!("<p style=\"{declarations}\" />"))
        },
        check,
    );
    assert_linear(
        "style-prop: spreads",
        1_000,
        |n| {
            let spreads: String = (0..n).map(|i| format!("{{...r{i}}} ")).collect();
            module(&format!(
                "<p {spreads}style={{{{ fontSize: \"1px\" }}}} style2=\"color: red\" />"
            ))
        },
        check,
    );
}

/// Whole modules the fix check (`solid_fuzz`, which runs every string literal of these tests)
/// renders under Solid 2.0.4 before and after each fix: the DOM (mount, an update, events),
/// SSR and hydration. Each holds fixes of both kinds, beside what may tell them apart: a `ref`
/// writing the style, a dynamic value, an earlier spread, SVG, a template, a custom property's
/// case, a value with runs of white space, entities; and beside each, what the rule reports
/// without a fix (a text the object would respell, a key beside one that writes a property).
const RENDERED: &[&str] = &[
    r#"import { createSignal } from "solid-js";
const [n, setN] = createSignal(1);
export const App = () => (
  <main>
    <p style="color: red; width: 1px" onClick={() => setN(n() + 1)}>a</p>
    <p ref={(el) => { el.style.top = "2px"; }} style="color:Red;--My-X: a b;margin: 1px&#10;  2px">b</p>
    <p style={{ fontSize: `${n()}px`, marginTop: "3px", "--c": "blue" }}>c</p>
    <p style="COLOR: red; width : 1px;">no fix: another text</p>
    <p style={{ fontSize: `${n()}px`, color: "blue" }}>no fix: beside a property</p>
    <p ref={(el) => el.style.setProperty("left", "4px")} style={{ WebkitTransform: "none", borderTopWidth: n() }}>d</p>
    <svg style="stroke-width: 2; fill: red"><circle style={{ strokeWidth: 1 }} /></svg>
    <p style={`content: x &amp; y;
      padding: 1px`}>e</p>
  </main>
);
"#,
    r#"import { createSignal } from "solid-js";
const [on, setOn] = createSignal(false);
const rest = { title: "t" };
export const App = () => {
  const fontSize = "9px";
  return (
    <section>
      <button onClick={() => setOn(!on())} style="cursor: pointer">toggle</button>
      <p {...rest} style={{ fontSize, "--lh": "2" }} title={on() ? "x" : "y"}>f</p>
      <p style={{ "fontSize": "1px", backgroundColor: on() ? "red" : undefined }}>g</p>
      <p style="background: url(x:y) no-repeat; grid-template-columns: [a] 1fr" />
      <p style={{ marginTop: "1px", paddingLeft: "2px" }}>h</p>
    </section>
  );
};
"#,
];

#[test]
fn rendered_inputs_hold_fixes() {
    for source in RENDERED {
        let found = reports(&JSX, source);
        let fixed = found.iter().filter(|(.., fix)| !fix.is_empty()).count();
        assert!(fixed >= 4, "{source}: {found:#?}");
    }
}

/// The plugin's `allowString` (eslint-plugin-solid 0.20.1, `style-prop` valid #10 and #11):
/// with `true`, a string written in place is not reported (Solid 2.0.4 applies it: `cssText`,
/// or the markup); the default reports it; a camelCase key is reported whatever the option
/// (it writes no declaration).
#[test]
fn allow_string_option() {
    let allowed = Setup {
        rule: StyleProp::with_options(Some(true)),
        ..JSX
    };
    let explicit_default = Setup {
        rule: StyleProp::with_options(Some(false)),
        ..JSX
    };
    // An absent option is the default, never `true`.
    assert!(std::ptr::eq(
        StyleProp::with_options(None),
        &StyleProp::DEFAULT
    ));
    assert!(!StyleProp::with_options(None).allow_string);
    let plugin_valid = [
        r#"let el = <div style="color: red;" />;"#,
        "let themeColor = \"red\";\nlet el = <div style={`color: ${themeColor};`} />;",
    ];
    let more = [
        r#"let el = <div style={"color: red"} />;"#,
        r#"let el = <div style={`color: red`} />;"#,
        r#"let el = <div style={("color: red")} />;"#,
        r#"let el = <div ref={r} style="color: red" />;"#,
    ];
    for source in plugin_valid.iter().chain(&more) {
        silent(&allowed, source);
        for setup in [&JSX, &explicit_default] {
            let found = reports(setup, source);
            assert_eq!(found.len(), 1, "{source}: {found:#?}");
            assert_eq!(
                found[0].1, "Use an object for the style prop instead of a string.",
                "{source}"
            );
        }
    }
    for source in [
        r#"let el = <div style={{ fontSize: "10px" }} />;"#,
        r#"let el = <div style={{ unknownStyleProp: "1px" }} />;"#,
    ] {
        assert_eq!(reports(&allowed, source), reports(&JSX, source), "{source}");
        assert_eq!(reports(&allowed, source).len(), 1, "{source}");
    }
    // A string and a camelCase key in one module: only the string's report goes.
    let source = r#"let a = <div style="color: red" />;
let b = <div style={{ fontSize: "10px" }} />;"#;
    let default = reports(&JSX, source);
    assert_eq!(default.len(), 2, "{default:#?}");
    assert_eq!(reports(&allowed, source), default[1..]);
}
