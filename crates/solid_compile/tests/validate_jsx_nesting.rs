//! `solid/validate-jsx-nesting`: the compile's template validation under the rule's id. In a
//! check-only host (`check`) it reports each template the mode's `validate` refuses, with the
//! validator's markup and what the parser makes of it; a transform with the rule on reports its
//! own `solid/invalid-markup` alone (one owner per problem). What an attribute may keep, what no
//! build renders, inserted elements and universal output are silent.

use solid_compile::check::{CheckOptions, RuleSetting, check};
use solid_compile::{
    Diagnostic, DomOptions, Generate, Severity, SsrOptions, TransformOptions, UniversalOptions,
    transform_with_checks,
};

const RULE: &str = "solid/validate-jsx-nesting";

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

/// A web output mode, by name.
type Web = (&'static str, fn() -> Generate<'static>);

const WEB: [Web; 4] = [
    ("dom", || Generate::Dom(dom(false))),
    ("dom-hydratable", || Generate::Dom(dom(true))),
    ("ssr", || Generate::Ssr(ssr(false))),
    ("ssr-hydratable", || Generate::Ssr(ssr(true))),
];

fn options<'o>(generate: Generate<'o>, built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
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

/// The source each report covers, in `mode`.
fn reported(source: &str, mode: Generate<'_>) -> Vec<String> {
    let built_ins = solid_compile::default_built_ins();
    reports(source, &options(mode, &built_ins))
        .iter()
        .map(|diagnostic| {
            source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

#[test]
fn reports_what_every_web_mode_refuses() {
    let cases = [
        (
            "export const A = () => <p><div>x</div></p>;",
            "<p><div>x</div></p>",
            "it reads `<p><div>#text</div></p>` as `<p></p><div>#text</div><p></p>`",
        ),
        (
            "export const A = () => <a href=\"/\"><span><a href=\"/b\">y</a></span></a>;",
            "<a href=\"/\"><span><a href=\"/b\">y</a></span></a>",
            "it reads `<a><span><a>#text</a></span></a>` as `<a><span></span></a><a>#text</a>`",
        ),
        (
            "export const A = () => <table><tr><td>1</td></tr></table>;",
            "<table><tr><td>1</td></tr></table>",
            "it reads `<table><tr><td>#text</td></tr></table>` as `<table><tbody><tr><td>#text</td></tr></tbody></table>`",
        ),
        (
            "export const A = () => <ul><li><p><ul><li><p><div /></p></li></ul></p></li></ul>;",
            "<ul><li><p><ul><li><p><div /></p></li></ul></p></li></ul>",
            "",
        ),
    ];
    let built_ins = solid_compile::default_built_ins();
    for (name, generate) in WEB {
        for (source, at, message) in cases {
            let found = reports(source, &options(generate(), &built_ins));
            assert_eq!(found.len(), 1, "{name}: {source}: {found:?}");
            let span = found[0].span;
            assert_eq!(
                &source[span.start as usize..span.end as usize],
                at,
                "{name}"
            );
            assert!(
                found[0]
                    .message
                    .starts_with("The HTML parser does not keep this template as written: "),
                "{}",
                found[0].message
            );
            if name == "dom" && !message.is_empty() {
                assert!(found[0].message.ends_with(message), "{}", found[0].message);
            }
        }
    }
}

/// Each template is reported where the compile reports it: every refused template of a module,
/// each at its root, components and fragments between them.
#[test]
fn every_refused_template_at_its_root() {
    let source = "import { Show } from 'solid-js';\nexport const A = () => <main><p><div /></p><Show when={x}><table><tr /></table></Show><ul><li /></ul></main>;\nexport const B = () => <><p><p /></p><i /></>;\n";
    for (name, generate) in WEB {
        assert_eq!(
            reported(source, generate()),
            [
                "<main><p><div /></p><Show when={x}><table><tr /></table></Show><ul><li /></ul></main>",
                "<table><tr /></table>",
                "<p><p /></p>"
            ],
            "{name}"
        );
    }
}

/// One owner: a transform with the rule on, at any level, reports the compile's own
/// `solid/invalid-markup` and never the rule.
#[test]
fn a_transform_reports_the_compile_error_alone() {
    let built_ins = solid_compile::default_built_ins();
    let source = "export const A = () => <p><div /></p>;\n";
    for (name, generate) in WEB {
        for severity in [Severity::Warning, Severity::Error] {
            let Err(error) = transform_with_checks(
                source,
                &options(generate(), &built_ins),
                None,
                &rules(severity),
            ) else {
                panic!("{name}: compiled");
            };
            assert_eq!(error.code, "solid/invalid-markup", "{name}");
        }
    }
    // A module the server accepts and the DOM refuses (sol-pr26 P1 3: one Vite server's SSR
    // environment): the server's transform reports nothing, whatever a DOM compile would.
    let textarea =
        "export const A = (p: { a: string; b: string }) => <textarea>{p.a}{p.b}</textarea>;\n";
    {
        let Ok(output) = transform_with_checks(
            textarea,
            &options(Generate::Ssr(ssr(false)), &built_ins),
            None,
            &rules(Severity::Error),
        ) else {
            panic!("the server refuses it");
        };
        assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    }
}

/// What the rule leaves out (opus/sol-pr26's findings among them).
#[test]
fn silent_where_the_parser_may_keep_it_or_nothing_renders_it() {
    let silent = [
        // Valid nesting.
        "export const A = () => <ul><li><p><b>x</b></p></li></ul>;",
        "export const A = () => <table><tbody><tr><td /></tr></tbody></table>;",
        // Inserted elements: each template is valid (sol-pr26 P1 2's shapes).
        "export const A = () => <p>{false && <div>Dead</div>}</p>;",
        "export const A = () => <p>{true ? \"Live\" : <div>Dead</div>}</p>;",
        "const props: { children?: string } = { children: \"Live\" };\nexport const A = () => <p children={<div>Ignored</div>} {...props} />;",
        "import { isServer } from '@solidjs/web';\nexport const A = () => <p>{!isServer && <div>Client</div>}</p>;",
        "export const A = (c: boolean) => <p>{c && <div />}</p>;",
        // An attribute decides the parse, which the compile's validator strips (sol-pr26 P1 4):
        // read here, and the parser keeps these.
        "export const A = () => <math><annotation-xml encoding=\"text/html\"><div>Live</div></annotation-xml></math>;",
        "export const A = () => <math><annotation-xml encoding=\"text/html\">{true && <div>Live</div>}</annotation-xml></math>;",
        "export const A = () => <math><annotation-xml Encoding=\"TEXT/HTML\"><div>Live</div></annotation-xml></math>;",
        "export const A = () => <table><input type=\"hidden\" /></table>;",
        "export const A = () => <table><input type=\"HIDDEN\" /></table>;",
        // Through a component.
        "const C = (p: any) => p.children;\nexport const A = () => <p><C><div /></C></p>;",
        // No build renders it: a function nothing calls, a branch the client never takes.
        "export {};\nfunction Unused() { return <p><div /></p>; }",
        "import { isServer } from '@solidjs/web';\nexport const A = () => (isServer ? <p><div /></p> : <i />);",
    ];
    for source in silent {
        for (name, generate) in WEB {
            let built_ins = solid_compile::default_built_ins();
            // The client never takes a server branch; the server always does.
            if source.contains("isServer ?") && name.starts_with("ssr") {
                assert_eq!(reported(source, generate()).len(), 1, "{name}: {source}");
                continue;
            }
            assert!(
                reports(source, &options(generate(), &built_ins)).is_empty(),
                "{name}: {source}"
            );
        }
    }
}

/// The attributes that decide a parse, which the compile's validator drops as the official
/// compiler does (lane A, eslint-plugin-solid's invalid #15, #18, #19, #23; each proven by a
/// twin on the official compiler, ours and Babel's: the browser builds another tree, and #18's
/// module throws as it walks it). The layout the rule reads keeps them: `annotation-xml`'s
/// `encoding` (an HTML integration point, its value ASCII case-insensitive), a `font`'s
/// `color`/`face`/`size` (out of SVG content), an `input`'s `type="hidden"` (kept in a table).
#[test]
fn the_attributes_that_decide_a_parse() {
    let reported_everywhere = [
        // #15: the tokenizer lower-cases the name: an integration point, the `<a>` in an `<a>`
        // is split.
        "export const A = () => <math><annotation-xml Encoding=\"text/html\"><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        // #19.
        "export const A = () => <math><annotation-xml encoding=\"text/html\"><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        "export const A = () => <math><annotation-xml encoding=\"application/xhtml+xml\"><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        // #18: `<font color>` leaves SVG content.
        "export const A = () => <svg><font color=\"red\"><a href=\"/one\"><a href=\"/two\" /></a></font></svg>;",
        "export const A = () => <svg><font size=\"2\" /></svg>;",
        "export const A = () => <svg><g><font face=\"serif\" /></g></svg>;",
        // #23: SVG's `title` in a non-integration `annotation-xml` is an HTML integration point.
        "export const A = () => <math><annotation-xml><svg><title><a href=\"/one\"><a href=\"/two\" /></a></title></svg></annotation-xml></math>;",
        // No `encoding`, or another one: not an integration point, a `<div>` leaves MathML.
        "export const A = () => <math><annotation-xml><div>Out</div></annotation-xml></math>;",
        "export const A = () => <math><annotation-xml encoding=\"text/plain\"><div>Out</div></annotation-xml></math>;",
        // An `input` of another type is foster-parented.
        "export const A = () => <table><input type=\"text\" /></table>;",
        "export const A = () => <table><input /></table>;",
        // Review-a: a value written at runtime that no parse depends on (the server renders
        // `title` into the tag, the client sets it after the clone): foster-parented whatever
        // its value.
        "export const A = (p: { title: string }) => <table><input type=\"text\" title={p.title} /></table>;",
        "export const A = (p: { v: string }) => <table><input value={p.v} /></table>;",
    ];
    for source in reported_everywhere {
        for (name, generate) in WEB {
            assert_eq!(reported(source, generate()).len(), 1, "{name}: {source}");
        }
    }
    let silent = [
        // Kept as written.
        "export const A = () => <math><annotation-xml><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;",
        "export const A = () => <svg><font><a href=\"/one\"><a href=\"/two\" /></a></font></svg>;",
        "export const A = () => <svg><font data-color=\"red\" /></svg>;",
        "export const A = () => <div><font color=\"red\"><b>x</b></font></div>;",
        "export const A = () => <math><annotation-xml encoding=\"text/html\"><a href=\"/one\" /><a href=\"/two\" /></annotation-xml></math>;",
    ];
    for source in silent {
        for (name, generate) in WEB {
            assert!(reported(source, generate()).is_empty(), "{name}: {source}");
        }
    }
    // A value written at runtime: the DOM's template is parsed without it (it is set after the
    // clone: no integration point, no breakout, the `<a>` stays in the `<a>`), the server
    // renders it into the markup (not known there): the root is reported in no mode. (A
    // spread element's children are a template of their own on the server, which the
    // server's compile refuses as it does today.)
    let dynamic = "export const A = (p: { e: string }) => <math><annotation-xml encoding={p.e}><a href=\"/one\"><a href=\"/two\" /></a></annotation-xml></math>;";
    let spread = "export const A = (p: any) => <svg><font {...p}><a href=\"/one\"><a href=\"/two\" /></a></font></svg>;";
    // A `type` written at runtime may be `hidden`, which keeps the `input` in the table on the
    // server (the DOM's template, parsed without it, fosters it: refused there).
    let kind = "export const A = (p: { t: string }) => <table><input type={p.t} /></table>;";
    for (name, generate) in &WEB[2..] {
        assert!(reported(kind, generate()).is_empty(), "{name}: {kind}");
    }
    for source in [dynamic, spread] {
        for (name, generate) in WEB {
            let found = reported(source, generate());
            assert!(
                found.iter().all(|at| !at.starts_with("<math")
                    && !at.starts_with("<svg")
                    && !at.starts_with("<table")),
                "{name}: {source}: {found:?}"
            );
        }
    }
}

/// C3 (a): a component the module renders only on the server is never rendered by the client
/// build, so the client's modes are silent on its template; one whose sites are not all seen
/// (exported) may be rendered by the client, and is reported there.
#[test]
fn a_component_rendered_only_on_the_server_is_not_the_client_s() {
    let server_only = "import { isServer } from '@solidjs/web';\nfunction Server() { return <p><div /></p>; }\nexport const A = () => (isServer ? <Server /> : <i />);";
    let exported = "import { isServer } from '@solidjs/web';\nexport function Server() { return <p><div /></p>; }\nexport const A = () => (isServer ? <Server /> : <i />);";
    for (name, generate) in WEB {
        let server = name.starts_with("ssr");
        assert_eq!(
            reported(server_only, generate()).len(),
            usize::from(server),
            "{name}: {server_only}"
        );
        assert_eq!(
            reported(exported, generate()).len(),
            1,
            "{name}: {exported}"
        );
    }
}

/// Universal output lays out no HTML template: silent, as its compile is.
#[test]
fn silent_for_universal_output() {
    let universal = Generate::Universal(UniversalOptions {
        module_name: "./renderer.mjs",
        effect_wrapper: Some("effect"),
        memo_wrapper: Some("memo"),
        wrap_conditionals: true,
    });
    assert!(reported("export const A = () => <p><div /></p>;", universal).is_empty());
}

/// The modes differ, and the rule follows the host's: a `<textarea>`'s two holes are DOM
/// markers the parser makes text of (the DOM refuses it), while the plain server writes them as
/// escaped text (it accepts it; the hydratable server marks them too); only a hydratable client keeps a document shell the plain DOM
/// refuses for its implied `<head>`.
#[test]
fn follows_the_mode() {
    let textarea =
        "export const A = (p: { a: string; b: string }) => <textarea>{p.a}{p.b}</textarea>;";
    let shell = "export const A = () => <html><body><div /></body></html>;";
    let expect = [
        ("dom", 1, 1),
        ("dom-hydratable", 1, 0),
        ("ssr", 0, 1),
        ("ssr-hydratable", 1, 1),
    ];
    for ((name, generate), (expected, textareas, shells)) in WEB.into_iter().zip(expect) {
        assert_eq!(name, expected);
        assert_eq!(
            reported(textarea, generate()).len(),
            textareas,
            "{name} textarea"
        );
        assert_eq!(reported(shell, generate()).len(), shells, "{name} shell");
    }
}

/// A server function that writes (a local of its own, or module state) leaves the mode facts
/// outside its body as they are: a template under a condition on runtime data is still reported
/// in every web mode (review of fact C's `CheckCx::reach`: the module's entanglement is the mode
/// facts' own).
#[test]
fn a_server_function_that_writes_changes_nothing_outside_its_body() {
    for after in [
        "",
        "export async function save() { \"use server\"; let n = 0; n++; return n; }\n",
        "let saved = 0;\nexport async function save() { \"use server\"; saved++; return saved; }\n",
    ] {
        let source =
            format!("export const A = (c: boolean) => (c ? <p><div /></p> : null);\n{after}");
        for (name, generate) in WEB {
            assert_eq!(
                reported(&source, generate()),
                ["<p><div /></p>"],
                "{name}: {source}"
            );
        }
    }
}

/// Review lane-a F4: a childless element whose spreads are closed (each key and value known,
/// no user code run) is read as its tag in the server's markup, so an `input` of another type
/// in a `table` is foster-parented there as in the DOM's template: reported in every mode. A
/// spread that may write `type` (open, or naming it, or a value that runs code) stays silent.
#[test]
fn a_closed_spread_on_an_input_in_a_table() {
    let reported_everywhere = [
        "export const A = () => <table><input type=\"text\" {...{ title: \"x\" }} /></table>;",
        "export const A = () => <table><input {...{ title: \"x\", name: \"n\" }} /></table>;",
    ];
    for source in reported_everywhere {
        for (name, generate) in WEB {
            assert_eq!(reported(source, generate()).len(), 1, "{name}: {source}");
        }
    }
    let silent_on_the_server = [
        "export const A = (p: any) => <table><input {...p} /></table>;",
        "export const A = () => <table><input {...{ type: \"hidden\" }} /></table>;",
        "export const A = (p: { t: string }) => <table><input {...{ type: p.t }} /></table>;",
        "export const A = (p: { t: () => string }) => <table><input {...{ title: p.t() }} /></table>;",
        "export const A = (p: { t: string }) => <table><input type={p.t} {...{ title: \"x\" }} /></table>;",
    ];
    for source in silent_on_the_server {
        for (name, generate) in &WEB[2..] {
            assert!(reported(source, generate()).is_empty(), "{name}: {source}");
        }
    }
}

/// Review 3 F1: with `requireImportSource` unset, Solid's compile builds the template whatever
/// `@jsx…` pragma the module holds (`@solidjs/compiler` 2.0.3 and the Babel plugin 2.0.3 print
/// `<p><div>` for both rows), so the parse that breaks it is reported in every web mode; with
/// `requireImportSource` set, a module naming another source is not compiled, nor checked.
#[test]
fn a_foreign_pragma_under_solid_s_compile() {
    for source in [
        "/** @jsxImportSource preact */\nexport const A = () => <p><div /></p>;",
        "/** @jsx h */\nimport { h } from 'preact';\nexport const A = () => <p><div /></p>;",
    ] {
        for (name, generate) in WEB {
            assert_eq!(
                reported(source, generate()),
                ["<p><div /></p>"],
                "{name}: {source}"
            );
            let built_ins = solid_compile::default_built_ins();
            let mut options = options(generate(), &built_ins);
            options.require_import_source = Some("@solidjs/web");
            assert!(reports(source, &options).is_empty(), "{name}: {source}");
        }
    }
}
