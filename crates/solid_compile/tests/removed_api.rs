//! `solid/removed-api`'s JSX part against the compile it renames: the compile's own `check()`
//! (a check-only host, the compile's options as its render configuration) reports exactly
//! where the transform with the same options refuses a removed 1.x attribute form, in every
//! output mode, and a transform with the rule on reports its own `solid/removed-attribute`
//! error alone (one owner per problem). Each merge-gate shape of PR #32 is an input here.

use solid_compile::check::{CheckOptions, RuleSetting, check};
use solid_compile::{
    Diagnostic, DomOptions, DynamicOptions, Generate, Severity, SsrOptions, TransformOptions,
    UniversalOptions, transform, transform_with_checks,
};

const RULE: &str = "solid/removed-api";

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

const ELEMENTS: [&str; 2] = ["div", "main"];

fn generates(elements: &[String]) -> Vec<(&'static str, Generate<'_>)> {
    vec![
        ("dom", Generate::Dom(dom(false))),
        ("dom-hydratable", Generate::Dom(dom(true))),
        ("ssr", Generate::Ssr(ssr(false))),
        ("ssr-hydratable", Generate::Ssr(ssr(true))),
        (
            "universal",
            Generate::Universal(UniversalOptions {
                module_name: "./renderer.mjs",
                effect_wrapper: Some("effect"),
                memo_wrapper: Some("memo"),
                wrap_conditionals: true,
            }),
        ),
        (
            "dynamic",
            Generate::Dynamic(DynamicOptions {
                dom: dom(false),
                module_name: "./renderer.mjs",
                elements,
            }),
        ),
    ]
}

fn options<'o>(generate: Generate<'o>, built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.jsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: true,
        generate,
        passes: Default::default(),
    }
}

fn rules(severity: Severity) -> [RuleSetting; 1] {
    [RuleSetting::new(
        solid_compile::check::rule(RULE).expect("the rule"),
        severity,
    )]
}

fn reports(source: &str, transform: &TransformOptions<'_>) -> Vec<Diagnostic> {
    check(
        source,
        &CheckOptions::new(transform, &rules(Severity::Warning)),
    )
    .unwrap_or_else(|error| panic!("{}: {source}", error.message))
    .into_iter()
    .filter(|diagnostic| diagnostic.code == RULE)
    .collect()
}

/// Every gate shape, unchecked by TypeScript (`// @ts-nocheck`).
const SHAPES: &[&str] = &[
    "export const a = <div classList={{ a: b }} on:click={f} attr:title={t} />;",
    "export const a = <div bool:hidden={h} />;",
    "export const a = <input use:activate />;",
    "export const a = <button oncapture:click={() => {}} />;",
    "export const a = <div on:unit-event={f} />;",
    "export const a = <main><p><b classList={{ x: 1 }} /></p></main>;",
    "export const a = <my-el use:tip />;",
    "export const a = <svg:rect classList={{ a: 1 }} />;",
    "export const a = <template><i on:click={f} /></template>;",
    "export const a = <Show when={x}><div classList={{ a: 1 }} /></Show>;",
    "export const a = <For each={xs}>{(x) => <li classList={{ a: x }} />}</For>;",
    "export const App = () => (\n  <view classList={{ active: true }}>\n    <circle classList={{ round: true }} />\n    <text on:click={() => \"click\"}>caption</text>\n  </view>\n);",
    "export const A = () => <circle classList={{ a: true }} />;",
    "export const A = () => <div><circle classList={{ a: true }} /></div>;",
    "export const A = () => <main><Comp><div classList={{ a: 1 }} /></Comp></main>;",
    "export const App = () => (\n  <div children={<span classList={{ active: true }} />}>ok</div>\n);",
    "export const App = () => <input children={<span classList={{a:true}} />} />;",
    "export const App = () => <div children={<span classList={{ a: 1 }} />} />;",
    "export const App = () => <div title={<b on:click={f} />} />;",
    "export const App = () => <div {...rest} classList={{ a: 1 }} />;",
    "export const a = <Button classList={{ a: b }} on:click={f} />;",
    "export const a = <ui.Button classList={{ a: b }} />;",
    r##"export const a = <svg><use xlink:href="#a" /></svg>;"##,
    "export const a = <div class={{ a: b }} onClick={f} prop:value={v} />;",
    "export const a = <><div classList={{ a: 1 }} /><p on:click={f} /></>;",
    "export const a = x ? <div classList={{ a: 1 }} /> : <p />;",
    "export const a = <div>{x && <span attr:id=\"y\" />}</div>;",
    "export const a = <table><tr><td classList={{ a: 1 }} /></tr></table>;",
    "export const a = <div title={<b classList={{ a: 1 }} />} title=\"x\" />;",
    "export const a = <div innerHTML=\"x\"><span classList={{ a: 1 }} /></div>;",
    "export const a = <div textContent=\"x\"><span classList={{ a: 1 }} /></div>;",
    "export const a = <div innerHTML={h}><span classList={{ a: 1 }} /></div>;",
    "export const a = <div children={<span classList={{ a: 1 }} />} children=\"x\" />;",
    "export const a = <div children={<span classList={{ a: 1 }} />}>{x}</div>;",
    "export const a = <img children={<span classList={{ a: 1 }} />} />;",
    "export const a = <input>{<span classList={{ a: 1 }} />}</input>;",
    "export const a = <div innerHTML=\"x\" children={<span classList={{ a: 1 }} />} />;",
    "export const a = <div {...p} children={<span classList={{ a: 1 }} />}>ok</div>;",
    "export const a = <Comp children={<span classList={{ a: 1 }} />}>ok</Comp>;",
    "export const a = <div ref={<span classList={{ a: 1 }} />} />;",
    "export const a = <div onClick={<span classList={{ a: 1 }} />} />;",
    "export const a = <div style={<span classList={{ a: 1 }} />} />;",
    "export const a = <div class={<span classList={{ a: 1 }} />} />;",
    "export const a = <script>{<span classList={{ a: 1 }} />}</script>;",
    "export const a = <textarea>{<span classList={{ a: 1 }} />}</textarea>;",
    // A `<noscript>`'s children: the DOM renders none and refuses their removed forms all the
    // same (opus-pr32-r2 1), through native elements alone.
    "export const a = <noscript><div classList={{ a: 1 }} /></noscript>;",
    "export const a = <noscript><p><b on:click={f} /><i attr:x=\"1\" /></p></noscript>;",
    "export const a = <div><noscript><img use:x /></noscript></div>;",
    "export const a = <noscript><Comp><div classList={{ a: 1 }} /></Comp></noscript>;",
    "export const a = <noscript>{<div classList={{ a: 1 }} />}</noscript>;",
    "export const a = <noscript><><div classList={{ a: 1 }} /></></noscript>;",
    "export const a = <noscript classList={{ a: 1 }}><div bool:x={y} /></noscript>;",
    "export const a = <noscript><noscript><div classList={{ a: 1 }} /></noscript></noscript>;",
    "export const a = <template><div classList={{ a: 1 }} /></template>;",
    "export const a = <noscript><main><div classList={{ a: 1 }} /></main></noscript>;",
    "export const a = <noscript><view><div classList={{ a: 1 }} /></view></noscript>;",
];

/// `source` with each removed form written as an attribute Solid 2 keeps (`classList` →
/// `class`, `on:x` → `data-on-x`, ...): whether the module compiles but for those forms.
fn without_removed_forms(source: &str) -> String {
    let mut out = source.replace("classList=", "class=");
    for prefix in ["oncapture:", "on:", "attr:", "bool:", "use:"] {
        out = out.replace(
            &format!(" {prefix}"),
            &format!(" data-{}-", &prefix[..prefix.len() - 1]),
        );
    }
    out
}

/// Where the compile refuses a removed form, `check()` reports it (with every other refusal of
/// the module); where it compiles, `check()` reports nothing. A module the backend refuses for
/// another reason once the forms are gone would be outside the verdicts' contract
/// (`solid_plan::effective`: the compile succeeds in that mode): the rule may stay silent
/// there, never report where the compile succeeds. None is left in the table.
#[test]
fn check_reports_where_the_compile_refuses() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    let mut refused = 0;
    let mut otherwise = 0;
    let mut failures = Vec::new();
    for shape in SHAPES {
        let source = format!("// @ts-nocheck\n{shape}");
        for (name, generate) in generates(&elements) {
            let options = options(generate, &built_ins);
            let found = reports(&source, &options);
            match transform(&source, &options) {
                Ok(_) => {
                    if !found.is_empty() {
                        failures.push(format!("{name}: compiles but reported\n{source}"));
                    }
                }
                Err(error) if error.code == "solid/removed-attribute" => {
                    refused += 1;
                    let reported = found.iter().any(|diagnostic| {
                        diagnostic.span == error.span
                            && error.message.starts_with(&diagnostic.message)
                    });
                    if reported {
                        continue;
                    }
                    if transform(&without_removed_forms(&source), &options).is_err() {
                        otherwise += 1;
                    } else {
                        failures.push(format!(
                            "{name}: refused at {:?} but not reported\n{source}",
                            error.span
                        ));
                    }
                }
                // Another refusal first: what it reports is not checked here.
                Err(_) => {}
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    assert!(refused >= 60, "{refused}");
    // A void element's JSX children compile since #282, and the JSX of a `children` attribute
    // the element does not render (a server spread's too) since #353: dropped, with the roots
    // in them, in DOM and SSR alike (as the official compiler drops them).
    assert_eq!(otherwise, 0, "{otherwise}");
}

/// A compile owns its refusal: with the rule on, at any level, the compile fails with its own
/// `solid/removed-attribute` error; universal output compiles with no report of the rule.
#[test]
fn a_compile_reports_its_own_error() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    let source = "// @ts-nocheck\nexport const a = <view classList={{ on: true }} />;\nexport const b = <div classList={{ on: true }} />;\n";
    for severity in [Severity::Warning, Severity::Error] {
        for (name, generate) in generates(&elements) {
            let options = options(generate, &built_ins);
            match transform_with_checks(source, &options, None, &rules(severity)) {
                Err(error) => assert_eq!(error.code, "solid/removed-attribute", "{name}"),
                Ok(output) => {
                    assert_eq!(name, "universal");
                    assert!(output.diagnostics.iter().all(|d| d.code != RULE));
                }
            }
        }
    }
}

/// `check()` has no project host: TypeScript may check JavaScript with no pragma, and checks a
/// TypeScript dialect (TS2322 on each form); only a file TypeScript does not check reports.
#[test]
fn check_leaves_checked_files_to_typescript() {
    let built_ins = solid_compile::default_built_ins();
    let source = "export const a = <div classList={{ a: true }} />;";
    for filename in ["input.jsx", "input.tsx"] {
        let options = TransformOptions {
            filename: Some(filename),
            ..options(Generate::Dom(dom(false)), &built_ins)
        };
        assert!(reports(source, &options).is_empty(), "{filename}");
        assert!(
            reports(&format!("// @ts-check\n{source}"), &options).is_empty(),
            "{filename}"
        );
        assert_eq!(
            reports(&format!("// @ts-nocheck\n{source}"), &options).len(),
            1,
            "{filename}"
        );
    }
}

/// #353: the JSX of a `children` attribute the element does not render (shadowed by a later
/// one, beside children that render, or on a void element in DOM and SSR) is dropped with the
/// roots in it, in every mode, as the official compiler drops it; a removed form there is never
/// refused. The DOM failed on it with `solid/internal` before.
#[test]
fn an_unrendered_children_attributes_jsx_is_dropped() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    // (source, whether the universal transform drops it too: it knows no void elements).
    let shapes = [
        ("<div children={<mark />}>ok</div>", true),
        ("<div children={<mark>{x()}</mark>}>{y()}</div>", true),
        ("<div children={<mark />} children={<i />} />", true),
        (
            "<div children={<mark classList={{ a: 1 }} />} children=\"s\" />",
            true,
        ),
        ("<main children={<mark on:click={f} />}>ok</main>", true),
        ("<section><p children={<mark />}>t</p></section>", true),
        ("<br children={<mark />} />", false),
        ("<img children={<mark>{x()}</mark>} />", false),
        ("<input children={<mark classList={{ a: 1 }} />} />", false),
    ];
    for (shape, universal_drops) in shapes {
        let source = format!("// @ts-nocheck\nexport const a = {shape};\n");
        for (name, generate) in generates(&elements) {
            let drops = universal_drops
                || matches!(name, "dom" | "dom-hydratable" | "ssr" | "ssr-hydratable");
            let output = transform(&source, &options(generate, &built_ins));
            if !drops {
                continue;
            }
            let output = output.unwrap_or_else(|error| panic!("{name}: {error:?}\n{shape}"));
            assert!(
                !output.code.contains("mark"),
                "{name}: {shape}\n{}",
                output.code
            );
        }
    }
}

/// #353 (review): the server's spread omits a `children` beside JSX children, a `prop:` and an
/// event handler; JSX in them is dropped with the roots in it, as the official
/// compiler drops it (`_$ssrElement("div", p, …)`). The server failed on it with
/// `solid/internal` before.
#[test]
fn a_server_spreads_omitted_props_jsx_is_dropped() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    let shapes = [
        "<div {...p} children={<mark />}>ok</div>",
        "<div children={<mark>{x()}</mark>} {...p}>{y()}</div>",
        "<div {...p} children={<mark />}>{a()}<b children={<mark />}>x</b></div>",
        "<div {...p} prop:x={<mark />} />",
        "<div {...p} onClick={<mark />} />",
        "<br {...p} prop:x={<mark classList={{ a: 1 }} />} />",
    ];
    for shape in shapes {
        let source = format!("// @ts-nocheck\nexport const a = {shape};\n");
        for (name, generate) in generates(&elements) {
            if !matches!(name, "ssr" | "ssr-hydratable") {
                continue;
            }
            let output = transform(&source, &options(generate, &built_ins))
                .unwrap_or_else(|error| panic!("{name}: {error:?}\n{shape}"));
            assert!(
                !output.code.contains("mark"),
                "{name}: {shape}\n{}",
                output.code
            );
        }
    }
}

/// #353 (review): beside a spread, the universal transform renders the last static `children`
/// attribute before it only when the element has no JSX children; any other static one before
/// the spread is dropped with the roots in it, as the official compiler drops it. A dynamic one,
/// or one after the spread, is a spread prop, written.
#[test]
fn a_universal_spreads_unrendered_children_jsx_is_dropped() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    // (shape, whether the output writes `mark`).
    let shapes = [
        ("<view children={<mark />} {...p}>ok</view>", false),
        (
            "<view children={<mark>{x()}</mark>} {...p}>{y()}</view>",
            true,
        ),
        (
            "<view children={<mark />} children={<i />} {...p} />",
            false,
        ),
        (
            "<view children={<mark classList={{ a: 1 }} />} children=\"s\" {...p} />",
            false,
        ),
        ("<view children={<i />} children={<mark />} {...p} />", true),
        ("<view {...p} children={<mark />}>ok</view>", true),
        ("<view children={<mark>{x()}</mark>} {...p} />", true),
    ];
    for (shape, written) in shapes {
        let source = format!("// @ts-nocheck\nexport const a = {shape};\n");
        for (name, generate) in generates(&elements) {
            if name != "universal" {
                continue;
            }
            let output = transform(&source, &options(generate, &built_ins))
                .unwrap_or_else(|error| panic!("{name}: {error:?}\n{shape}"));
            assert_eq!(
                output.code.contains("mark"),
                written,
                "{name}: {shape}\n{}",
                output.code
            );
        }
    }
}

/// #355: beside a spread, the server runs a `ref` only where evaluating it calls something (in
/// the markup thunk, after the spread). Any other is dropped with the roots in it, as the
/// official compiler 2.0.3 drops it: JSX there failed with "a root laid out and not in the
/// output". The client builds evaluate it in every case, as official does.
#[test]
fn a_server_spreads_ref_without_a_call_is_dropped() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    // (shape, whether the server's output writes `mark`).
    let shapes = [
        ("<div {...p} ref={<mark />} />", false),
        ("<div {...p} ref={<><mark /></>} />", false),
        ("<div {...p} ref={c ? <mark /> : r} />", false),
        ("<div {...p} ref={[<mark />]} />", false),
        ("<div {...p} ref={x.y[<mark />]} />", false),
        ("<div {...p} ref={() => <mark />} />", false),
        ("<div {...p} ref={<Mark />} />", false),
        ("<div ref={<mark />} {...p}>x</div>", false),
        // A call outside any function in it: run in the thunk.
        ("<div {...p} ref={(log(), <mark />)} />", true),
        ("<div {...p} ref={<mark>{f()}</mark>} />", true),
        // Without a spread the server evaluates it, as official does.
        ("<div ref={<mark />} />", true),
    ];
    for (shape, written) in shapes {
        let source = format!("// @ts-nocheck\nexport const a = {shape};\n");
        for (name, generate) in generates(&elements) {
            let output = transform(&source, &options(generate, &built_ins))
                .unwrap_or_else(|error| panic!("{name}: {error:?}\n{shape}"));
            let server = matches!(name, "ssr" | "ssr-hydratable");
            assert_eq!(
                output.code.to_lowercase().contains("mark"),
                written || !server,
                "{name}: {shape}\n{}",
                output.code
            );
        }
    }
}
