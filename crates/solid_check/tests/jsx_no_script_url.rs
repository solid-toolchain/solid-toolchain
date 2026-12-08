//! `solid/jsx-no-script-url`: a `javascript:` URL in a URL sink of a native element, decided
//! from facts: mode reachability (`CheckCx::reach`), the render facts' writers, fates and
//! namespaces, the printed text and the constants' result leaves and known starts
//! (`Values::prefix`), and TypeScript's verdict on the attribute (`Ask::Rejected`). The runtime
//! premises (what Solid 2.0.4 leaves in the DOM, the server's markup and a hydrating client) are
//! `solid_equiv/tests/jsx_no_script_url.rs`.

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;
use support::{BUILT_INS, dom_render, spans};

const RULE: &str = "solid/jsx-no-script-url";

/// Where the rule runs: the file's dialect, what the host knows of TypeScript's coverage and of
/// the output mode, and the type layer's answers (`None`: no layer).
#[derive(Clone)]
struct Setup {
    dialect: SourceType,
    programs: TypeScope,
    generate: Option<OutputMode>,
    accepted: Option<Answer>,
    /// Where TypeScript's one error starts (the first occurrence of this text), with a type
    /// layer: every question whose span holds it answers yes, every other no.
    error_at: Option<&'static str>,
    /// That error's code: a question for other codes (`Ask::Rejected`) answers no (`None`: any
    /// question).
    error_code: Option<u32>,
}

/// A `.jsx` file no TypeScript program checks, compiled for the DOM, no type layer.
const JSX: Setup = Setup {
    dialect: SourceType::jsx(),
    programs: TypeScope::Unchecked,
    generate: Some(OutputMode::Dom),
    accepted: None,
    error_at: None,
    error_code: None,
};

/// A `.tsx` file, compiled for the DOM, with no type layer.
const TSX: Setup = Setup {
    dialect: SourceType::tsx(),
    programs: TypeScope::Unknown,
    generate: Some(OutputMode::Dom),
    accepted: None,
    error_at: None,
    error_code: None,
};

/// A `.tsx` file, the type layer saying TypeScript accepts the attribute.
const TYPED: Setup = Setup {
    accepted: Some(Answer::Yes),
    ..TSX
};

fn run(setup: &Setup, source: &str) -> Vec<Diagnostic> {
    run_under(setup, None, source)
}

/// [`run`] under the host render configuration `render` (`None`: the setup's output mode).
fn run_under(setup: &Setup, render: Option<&RenderConfig>, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, setup.dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = match (render, setup.generate.clone()) {
        (Some(render), _) => render.clone(),
        (None, Some(mode)) => RenderConfig {
            generate: Known::Known(mode),
            ..dom_render()
        },
        (None, None) => RenderConfig::UNKNOWN,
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
    let check = solid_check::rule(RULE).expect("the rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
        &solid_check::Shared::default(),
    );
    let mut diagnostics = checked.diagnostics;
    for case in &checked.pending {
        let resolved = case.resolve(|question| {
            // TypeScript's codes over the whole attribute (`Ask::Rejected`); any code over a
            // forwarded site's whole element, or from a native attribute through the
            // declarations its value was read from (`Ask::Reported`, #244).
            let text = &source[question.span.start as usize..question.span.end as usize];
            if let Some(at) = setup.error_at {
                let at = source.find(at).expect("the error's place") as u32;
                let asked = match (&question.ask, setup.error_code) {
                    (Ask::Rejected(codes), Some(code)) => codes.contains(code),
                    _ => true,
                };
                return if asked && question.span.start <= at && at < question.span.end {
                    Answer::Yes
                } else {
                    Answer::No
                };
            }
            match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), [2322]);
                    match setup.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                // The gate form: does TypeScript report anything in the span (any code)? It
                // does where it rejects the attribute.
                Ask::Reported => match setup.accepted {
                    // A forwarded site's: asked over its whole element (its tag, attributes and
                    // children). A native sink's (#244): from its `href` through the `const`s
                    // read, never starting at an element.
                    _ if text.starts_with('<') && !text.ends_with('>') => {
                        panic!("asked over {text:?}")
                    }
                    _ if !text.starts_with('<') && !text.contains("href") => {
                        panic!("asked over {text:?}")
                    }
                    Some(Answer::Yes) => Answer::No,
                    Some(Answer::No) => Answer::Yes,
                    _ => Answer::Unknown,
                },
                other => panic!("asked {other:?}"),
            }
        });
        diagnostics.extend(resolved.iter().cloned());
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    diagnostics
}

/// The source text of each report.
fn reported(setup: &Setup, source: &str) -> Vec<String> {
    let diagnostics = run(setup, source);
    for diagnostic in &diagnostics {
        assert!(diagnostic.suggestions.is_empty(), "a fix: {source}");
    }
    spans(source, &diagnostics)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// `source` reports exactly `expected` (source texts) under `setup`.
#[track_caller]
fn assert_reports(setup: &Setup, source: &str, expected: &[&str]) {
    assert_eq!(reported(setup, source), expected, "{source}");
}

/// Silent under every setup.
#[track_caller]
fn assert_silent(source: &str) {
    for setup in [&TSX, &TYPED] {
        assert_reports(setup, source, &[]);
    }
    if !source.contains("declare ") && !source.contains(": ") {
        assert_reports(&JSX, source, &[]);
    }
}

#[test]
fn literal_values() {
    for (source, span) in [
        (
            r#"export const A = () => <a href="javascript:void(0)">x</a>;"#,
            r#"href="javascript:void(0)""#,
        ),
        (
            r#"export const A = () => <a href="JaVaScRiPt:x">x</a>;"#,
            r#"href="JaVaScRiPt:x""#,
        ),
        (
            r#"export const A = () => <a href={" \u0001\t java\tscr\nipt:x"}>x</a>;"#,
            r#"href={" \u0001\t java\tscr\nipt:x"}"#,
        ),
        (
            r#"export const A = () => <a href="jav&#x09;ascript:x">x</a>;"#,
            r#"href="jav&#x09;ascript:x""#,
        ),
        (
            r#"export const A = () => <a href="&#106;avascript&#58;x">x</a>;"#,
            r#"href="&#106;avascript&#58;x""#,
        ),
        (
            r#"export const A = () => <a href={`javascript:x`}>x</a>;"#,
            "href={`javascript:x`}",
        ),
        (
            r#"export const A = () => <a prop:href={"\0javascript:x"}>x</a>;"#,
            r#"prop:href={"\0javascript:x"}"#,
        ),
    ] {
        for setup in [&TSX, &TYPED, &JSX] {
            assert_reports(setup, source, &[span]);
        }
    }
    // A JSX string holds no escapes; `&Tab;` and `&colon;` are not decoded; markup turns a NUL
    // into U+FFFD; near misses.
    for source in [
        r#"export const A = () => <a href=" java\tscript:x">x</a>;"#,
        r#"export const A = () => <a href="java&Tab;script:x">x</a>;"#,
        r#"export const A = () => <a href="javascript&colon;x">x</a>;"#,
        r#"export const A = () => <a href={"\0javascript:x"}>x</a>;"#,
        r#"export const A = () => <a href={`\0javascript:${1}`}>x</a>;"#,
        r#"export const A = () => <a href="javascriptx:x">x</a>;"#,
        r#"export const A = () => <a href={" javascript:x"}>x</a>;"#,
        r#"export const A = () => <a href="/javascript:x">x</a>;"#,
        r#"export const A = () => <a href={undefined}>x</a>;"#,
        r#"export const A = () => <a href>x</a>;"#,
    ] {
        assert_silent(source);
    }
}

#[test]
fn computed_values() {
    // In place (TypeScript types it `string`): reported with no type layer too.
    for (source, span) in [
        (
            r#"declare const code: string; export const A = () => <a href={`javascript:${code}`}>x</a>;"#,
            "href={`javascript:${code}`}",
        ),
        (
            r#"declare const code: string; export const A = () => <a href={"javascript:" + code}>x</a>;"#,
            r#"href={"javascript:" + code}"#,
        ),
        (
            r#"declare const c: boolean; export const A = () => <a href={c ? "javascript:a()" : "/"}>x</a>;"#,
            r#"href={c ? "javascript:a()" : "/"}"#,
        ),
        (
            r#"declare const p: { x: string }; export const A = () => <a href={`\0javascript:${p.x}`}>x</a>;"#,
            "href={`\\0javascript:${p.x}`}",
        ),
    ] {
        assert_reports(&TSX, source, &[span]);
        assert_reports(&TYPED, source, &[span]);
    }
    // Through a name or a type assertion: only where TypeScript is known to report nothing
    // from the attribute through the `const`s read (#244).
    for (source, span) in [
        (
            r#"declare const code: string; const U = `javascript:${code}`; export const A = () => <a href={U}>x</a>;"#,
            "href={U}",
        ),
        (
            r#"export const A = () => <a href={"javascript:x" as string}>x</a>;"#,
            r#"href={"javascript:x" as string}"#,
        ),
        (
            r#"const U = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
            "href={U}",
        ),
        // A result leaf that is one (`c` true).
        (
            r#"declare const c: boolean; export const A = () => <a href={c && "javascript:x"}>x</a>;"#,
            r#"href={c && "javascript:x"}"#,
        ),
    ] {
        assert_reports(&TSX, source, &[]);
        assert_reports(&TYPED, source, &[span]);
    }
    // A result leaf that may be one, through `||`, `??` (a known start is never falsy, never
    // nullish: the right operand never runs).
    for (source, span) in [
        (
            r#"declare const code: string; export const A = () => <a href={`javascript:${code}` || "/safe"}>x</a>;"#,
            r#"href={`javascript:${code}` || "/safe"}"#,
        ),
        (
            r#"declare const code: string; export const A = () => <a href={("javascript:" + code) ?? "/safe"}>x</a>;"#,
            r#"href={("javascript:" + code) ?? "/safe"}"#,
        ),
    ] {
        assert_reports(&TSX, source, &[]);
        assert_reports(&TYPED, source, &[span]);
        assert_reports(
            &JSX,
            &source.replace(
                "declare const code: string; ",
                "let code = \"x\"; code = \"y\"; ",
            ),
            &[span],
        );
    }
    // Never the result (#80, opus-pr19-r2 3): a string of known non-empty start is truthy, so
    // `&&` gives its right operand; a test of known start takes the consequent.
    for source in [
        r#"declare const code: string; export const A = () => <a href={`javascript:${code}` && "/safe"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={("javascript:" + code) && "/safe"}>x</a>;"#,
        r#"declare const code: string; const U = `javascript:${code}`; export const A = () => <a href={U && "/safe"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={`javascript:${code}` ? "/safe" : "javascript:x"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={"/" || `javascript:${code}`}>x</a>;"#,
    ] {
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
        assert_reports(
            &JSX,
            &source.replace(
                "declare const code: string; ",
                "let code = \"x\"; code = \"y\"; ",
            ),
            &[],
        );
    }
    // A `let` nothing writes: the compiler folds it into the template. Where TypeScript does
    // not check the file only (#244): a `let` is no declaration the value is written in.
    // So is a `const` read inside a template: only a name that is a whole result leaf is
    // followed.
    for (source, span) in [
        (
            r#"let s = "javascript:x"; export const A = () => <a href={s}>x</a>;"#,
            "href={s}",
        ),
        (
            r#"const S = "java"; export const A = () => <a href={`${S}script:x`}>x</a>;"#,
            "href={`${S}script:x`}",
        ),
    ] {
        assert_reports(&JSX, source, &[span]);
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
    }
    // Values the constants do not know, or whose known part decides nothing.
    for source in [
        r#"declare const code: string; export const A = () => <a href={code}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={code + "javascript:x"}>x</a>;"#,
        r#"declare const code: string; export const A = () => <a href={`java${code}script:x`}>x</a>;"#,
        r#"declare const f: () => string; export const A = () => <a href={f()}>x</a>;"#,
        r#"let s = "javascript:x"; s = "/"; export const A = () => <a href={s}>x</a>;"#,
    ] {
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
    }
}

/// #244: TypeScript may reject a value where it is declared, outside the element (TS2322 at
/// `const U: SafeUrl`, TS1360 at its `satisfies` type, TS2352 at an `as`): a report at the
/// attribute would repeat its error. Where TypeScript may check the file, a value read from a
/// local `const` is reported only where the type layer answers that nothing is reported from the
/// attribute through the declarator; a value read through any other declaration is not judged.
#[test]
fn typescript_at_the_declaration() {
    const SAFE: &str = "type SafeUrl = `https://${string}`; ";
    let erring = |at: &'static str| Setup {
        error_at: Some(at),
        error_code: None,
        ..TSX
    };
    let declared = [
        (r#"const U: SafeUrl = "javascript:x";"#, "U: SafeUrl"),
        (r#"const U = "javascript:x" satisfies SafeUrl;"#, "SafeUrl;"),
        (
            r#"const U = "javascript:x" as SafeUrl;"#,
            "\"javascript:x\" as",
        ),
        (r#"const U: SafeUrl = `javascript:${"x"}`;"#, "U: SafeUrl"),
    ];
    for (declaration, at) in declared {
        // Before the element and after it (a component runs once the module is loaded).
        for source in [
            format!("{SAFE}{declaration} export const A = () => <a href={{U}}>x</a>;"),
            format!("{SAFE}export const A = () => <a href={{U}}>x</a>; {declaration}"),
        ] {
            assert_reports(&erring(at), &source, &[]);
            // TypeScript's error elsewhere (before the declarator): reported.
            assert_reports(&erring("type SafeUrl"), &source, &["href={U}"]);
            // No type layer: nothing in a checked file.
            assert_reports(&TSX, &source, &[]);
            // Unchecked: as before.
            assert_reports(&TSX, &format!("// @ts-nocheck\n{source}"), &["href={U}"]);
        }
    }
    // In the element: a `satisfies` TypeScript rejects is TS1360, not TS2322.
    let source = format!(
        "{SAFE}export const A = () => <a href={{\"javascript:x\" satisfies SafeUrl}}>x</a>;"
    );
    assert_reports(&erring("SafeUrl}"), &source, &[]);
    assert_reports(
        &erring("type SafeUrl"),
        &source,
        &[r#"href={"javascript:x" satisfies SafeUrl}"#],
    );
    // Through a conditional, one branch read from the `const`.
    let source = format!(
        "{SAFE}declare const c: boolean; const U: SafeUrl = \"javascript:x\"; export const A = () => <a href={{c ? U : \"/\"}}>x</a>;"
    );
    assert_reports(&erring("U: SafeUrl"), &source, &[]);
    assert_reports(&erring("declare"), &source, &[r#"href={c ? U : "/"}"#]);
    // Accepted declarations: no annotation, `string`, a type that accepts the value.
    for source in [
        r#"const U = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
        r#"const U: string = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
        r#"const U: `javascript:${string}` = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
        r#"const U = "javascript:x" as const; export const A = () => <a href={U}>x</a>;"#,
        r#"export const U = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
        r#"export function A() { const U = "javascript:x"; return <a href={U}>x</a>; }"#,
    ] {
        assert_reports(&TYPED, source, &["href={U}"]);
        assert_reports(&TSX, source, &[]);
    }
    // An unrelated error between the declarator and the attribute hides the report (one span:
    // silence tier).
    assert_reports(
        &erring("n: number"),
        r#"const U = "javascript:x"; const n: number = 1; export const A = () => <a href={U}>x</a>;"#,
        &[],
    );
    // Declarations the rule does not follow where TypeScript may check the file: silent even
    // where the type layer reports nothing.
    for source in [
        r#"let U = "javascript:x"; export const A = () => <a href={U}>x</a>;"#,
        r#"const V = "javascript:x"; const U = V; export const A = () => <a href={U}>x</a>;"#,
        r#"const V = "java"; const U = V + "script:x"; export const A = () => <a href={U}>x</a>;"#,
        r#"const { U } = { U: "javascript:x" }; export const A = () => <a href={U}>x</a>;"#,
        r#"const [U] = ["javascript:x"]; export const A = () => <a href={U}>x</a>;"#,
        r#"enum E { U = "javascript:x" } export const A = () => <a href={E.U}>x</a>;"#,
        r#"namespace N { export const U = "javascript:x"; } export const A = () => <a href={N.U}>x</a>;"#,
        r#"namespace N { const U = "javascript:x"; export const A = () => <a href={U}>x</a>; }"#,
        r#"const o = { u: "javascript:x" } as const; export const A = () => <a href={o.u}>x</a>;"#,
        r#"declare const c: boolean; let V = "/"; export const A = () => <a href={c ? "javascript:x" : V}>x</a>;"#,
    ] {
        assert_reports(&TYPED, source, &[]);
    }
    // Where TypeScript does not check the file, a `const` read through another is folded as
    // before.
    assert_reports(
        &JSX,
        r#"const V = "javascript:x"; const U = V; export const A = () => <a href={U}>x</a>;"#,
        &["href={U}"],
    );
}

/// #244: a type written in a comment, or nested anywhere in the element's value. TypeScript's
/// error starts outside the declarator (a JSDoc `@satisfies` before the `const`, TS1360 at its
/// tag), or inside the attribute under a code the in-place gate does not ask about (TS1360 for
/// a `satisfies` in a template): a `const` with any comment before or inside its declaration is
/// not followed, and a value with a wrapper or a comment anywhere in the attribute takes the
/// gate form over it.
#[test]
fn typescript_in_a_comment_or_nested() {
    const SAFE: &str = "type SafeUrl = `https://${string}`; declare const c: boolean;";
    let ts1360 = |at: &'static str| Setup {
        error_at: Some(at),
        error_code: Some(1360),
        ..TSX
    };
    for (attribute, at) in [
        (
            r#"href={`${"javascript:x" satisfies SafeUrl}`}"#,
            "SafeUrl}`",
        ),
        (
            r#"href={"" + ("javascript:x" satisfies SafeUrl)}"#,
            "SafeUrl)",
        ),
        (
            r#"href={/** @satisfies {SafeUrl} */ ("javascript:x")}"#,
            "@satisfies",
        ),
        (
            r#"href={`${/** @satisfies {SafeUrl} */ ("javascript:x")}`}"#,
            "@satisfies",
        ),
        (
            r#"href={c ? `${"javascript:x" as SafeUrl}` : "/"}"#,
            "SafeUrl}`",
        ),
        (r#"href={/* the link */ "javascript:x"}"#, "the link"),
    ] {
        let source = format!("{SAFE}\nexport const A = () => <a {attribute}>x</a>;");
        assert_reports(&ts1360(at), &source, &[]);
        // TypeScript reports nothing in the attribute: the rule's.
        assert_reports(&ts1360("type SafeUrl"), &source, &[attribute]);
        // No type layer: nothing.
        assert_reports(&TSX, &source, &[]);
    }
    // Written in place with no wrapper or comment: TypeScript types it `string`, reported with
    // no type layer too.
    let attribute = r#"href={`${"javascript:"}x`}"#;
    let source = format!("{SAFE}\nexport const A = () => <a {attribute}>x</a>;");
    assert_reports(&TSX, &source, &[attribute]);
    // A comment before or inside the declaration: not followed, whatever the type layer says.
    for declaration in [
        "/** @satisfies {SafeUrl} */\nconst U = \"javascript:x\";",
        "/** @satisfies {SafeUrl} */\n\nexport const U = \"javascript:x\";",
        "export /** @satisfies {SafeUrl} */ const U = \"javascript:x\";",
        "// the link\nconst U = \"javascript:x\";",
        "// @ts-expect-error\nconst U = \"javascript:x\";",
        "const U = /** @type {SafeUrl} */ (\"javascript:x\");",
        "const U = \"javascript:x\" /* the link */;",
        "const A0 = 1, /** @type {SafeUrl} */ U = \"javascript:x\";",
    ] {
        let source = format!("{SAFE}\n{declaration}\nexport const A = () => <a href={{U}}>x</a>;");
        assert_reports(&ts1360("type SafeUrl"), &source, &[]);
        // Unchecked: folded as before.
        assert_reports(&TSX, &format!("// @ts-nocheck\n{source}"), &["href={U}"]);
    }
    // A comment after the statement, or before another: followed.
    for declaration in [
        "const U = \"javascript:x\"; // the link",
        "// the module\nconst w = 1;\nconst U = \"javascript:x\";",
    ] {
        let source = format!("{SAFE}\n{declaration}\nexport const A = () => <a href={{U}}>x</a>;");
        assert_reports(&ts1360("type SafeUrl"), &source, &["href={U}"]);
    }
}

#[test]
fn sinks_and_namespaces() {
    assert_reports(
        &TSX,
        r#"export const A = () => <form action="javascript:x"><button formaction="javascript:y">b</button><input formaction="javascript:z" /></form>;"#,
        &[
            r#"action="javascript:x""#,
            r#"formaction="javascript:y""#,
            r#"formaction="javascript:z""#,
        ],
    );
    assert_reports(
        &TSX,
        r#"export const A = () => <div><iframe src="javascript:x" /><object data="javascript:x" /><video poster="javascript:x" /><q cite="javascript:x" /><img longdesc="javascript:x" /></div>;"#,
        &[
            r#"src="javascript:x""#,
            r#"data="javascript:x""#,
            r#"poster="javascript:x""#,
            r#"cite="javascript:x""#,
            r#"longdesc="javascript:x""#,
        ],
    );
    assert_reports(
        &TSX,
        r#"export const A = () => <div><a prop:href="javascript:x" /><button prop:formAction="javascript:x" /></div>;"#,
        &[
            r#"prop:href="javascript:x""#,
            r#"prop:formAction="javascript:x""#,
        ],
    );
    // SVG: `href` on the elements Solid's types declare it on.
    assert_reports(
        &TSX,
        r#"export const A = () => <svg><a href="javascript:x" /><use href="javascript:x" /><image href="javascript:x" /></svg>;"#,
        &[
            r#"href="javascript:x""#,
            r#"href="javascript:x""#,
            r#"href="javascript:x""#,
        ],
    );
    for source in [
        // Not a URL there.
        r#"export const A = () => <a title="javascript:x">x</a>;"#,
        r#"export const A = () => <div href="javascript:x" />;"#,
        r#"export const A = () => <x-link href="javascript:x" />;"#,
        r#"export const A = () => <svg><iframe src="javascript:x" /></svg>;"#,
        r#"export const A = () => <div><use href="javascript:x" /></div>;"#,
        r#"export const A = () => <math><a href="javascript:x" /></math>;"#,
        r#"export const A = () => <svg><a prop:href="javascript:x" /></svg>;"#,
        // No element made.
        r#"export const A = () => <div><textarea><a href="javascript:x" /></textarea></div>;"#,
        r#"export const A = () => <div><form action="/"><div><form action="javascript:x" /></div></form></div>;"#,
    ] {
        assert_silent(source);
    }
}

#[test]
fn typescript_spellings_and_duplicates() {
    // TypeScript's own errors where it checks the file; the rule's where it does not, when the
    // spelling lands in the sink (an HTML element lowercases names).
    for (source, unchecked) in [
        (
            r#"export const A = () => <a HREF="javascript:x">x</a>;"#,
            Some(r#"HREF="javascript:x""#),
        ),
        (
            r#"export const A = () => <button formAction="javascript:x">x</button>;"#,
            Some(r#"formAction="javascript:x""#),
        ),
        (
            r#"export const A = () => <a href="/" href="javascript:x">x</a>;"#,
            Some(r#"href="javascript:x""#),
        ),
        // SVG's `xlink:href` is the XLink attribute itself (#80).
        (
            r#"export const A = () => <svg><use xlink:href="javascript:x" /></svg>;"#,
            Some(r#"xlink:href="javascript:x""#),
        ),
        (
            r#"export const A = () => <div><svg><a xlink:href="javascript:x" /></svg></div>;"#,
            Some(r#"xlink:href="javascript:x""#),
        ),
        // Beside `href`, which a browser follows first; on an HTML element, no URL.
        (
            r#"export const A = () => <div><svg><a href="/" xlink:href="javascript:x" /></svg></div>;"#,
            None,
        ),
        (
            r#"export const A = () => <div><a xlink:href="javascript:x">x</a></div>;"#,
            None,
        ),
        (
            r#"export const A = () => <svg><animate href="javascript:x" /></svg>;"#,
            Some(r#"href="javascript:x""#),
        ),
        (
            r#"export const A = () => <button prop:formaction="javascript:x">x</button>;"#,
            None,
        ),
    ] {
        for setup in [&TSX, &TYPED] {
            assert_reports(setup, source, &[]);
        }
        assert_reports(&JSX, source, unchecked.as_slice());
    }
    // `// @ts-nocheck` is a file TypeScript does not check.
    assert_reports(
        &TSX,
        "// @ts-nocheck\nexport const A = () => <a HREF=\"javascript:x\">x</a>;",
        &[r#"HREF="javascript:x""#],
    );
    // The type layer rejects the attribute: silent.
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    assert_reports(
        &rejected,
        r#"export const A = () => <a href="javascript:x">x</a>;"#,
        &[],
    );
}

#[test]
fn writers() {
    for source in [
        // Another writer of the sink, in either order, or a spread that may hold it.
        r#"export const A = () => <a href="javascript:x" prop:href="/">x</a>;"#,
        r#"export const A = () => <a prop:href="javascript:x" href="/">x</a>;"#,
        r#"export const A = () => <a href={(() => "/")()} prop:href="javascript:x">x</a>;"#,
        r#"declare const rest: object; export const A = () => <a href="javascript:x" {...rest}>x</a>;"#,
        r#"declare const rest: object; export const A = () => <a {...rest} href="javascript:x">x</a>;"#,
    ] {
        assert_silent(source);
    }
    // A mode that keeps it (#80): the server's markup omits `prop:` and keeps `href`, under a
    // root whose tag decides the markup's namespace; two names, no TS17001. Only where the
    // host says a server renders: the DOM sets the property before the link is inserted, so a
    // client-only project (or one whose server render is unknown) never holds the URL.
    let kept = r#"export const A = () => <div><a href="javascript:x" prop:href="/">x</a></div>;"#;
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    for setup in [&TSX, &TYPED, &JSX] {
        assert_eq!(
            spans(kept, &run_under(setup, Some(&server), kept)),
            [r#"href="javascript:x""#],
        );
        assert_reports(setup, kept, &[]);
    }
    let no_server = RenderConfig {
        server_render: Known::Known(false),
        ..dom_render()
    };
    assert_eq!(run_under(&TSX, Some(&no_server), kept).len(), 0);
    assert_eq!(run_under(&TSX, Some(&RenderConfig::UNKNOWN), kept).len(), 0);
    // The same name twice is TS17001, whichever mode keeps which.
    assert_reports(
        &TSX,
        r#"export const A = () => <div><a href="/" href="javascript:x">x</a></div>;"#,
        &[],
    );
    assert_reports(
        &JSX,
        r#"export const A = () => <div><a href="/" href="javascript:x">x</a></div>;"#,
        &[r#"href="javascript:x""#],
    );
    // A ref runs after the attributes are written.
    assert_reports(
        &TSX,
        r#"let seen: Element; export const A = () => <a ref={(el) => (seen = el)} href="javascript:x">x</a>;"#,
        &[r#"href="javascript:x""#],
    );
}

#[test]
fn builds() {
    // Neither build renders it (sol-pr19, rereview-opus N4, rereview-sol §7).
    for source in [
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer) return <div />; return isServer ? <a href="javascript:x" /> : <div />; }"#,
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer === true) return <div />; return isServer ? <a href="javascript:x" /> : <div />; }"#,
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer) { if (1 > 0) { return <div />; } } return isServer ? <a href="javascript:x" /> : <div />; }"#,
        r#"import { isServer } from "@solidjs/web";
export function V() { if (isServer) return <div />; else return <b />; return <a href="javascript:x" />; }"#,
        r#"export function V() { return <div />; return <a href="javascript:x" />; }"#,
    ] {
        assert_silent(source);
    }
    // One build renders it.
    let client = r#"import { isServer } from "@solidjs/web";
export const V = () => <div>{isServer ? <b /> : <a href="javascript:x" />}</div>;"#;
    assert_reports(&TSX, client, &[r#"href="javascript:x""#]);
    // Only the server renders it, in an element whose namespace the server's markup decides.
    let server = r#"import { isServer } from "@solidjs/web";
export const V = () => <div>{isServer ? <div><a href="javascript:x" /></div> : <b />}</div>;"#;
    assert_reports(&TSX, server, &[r#"href="javascript:x""#]);
    // ... unless the host says no server renders.
    let no_server = RenderConfig {
        server_render: Known::Known(false),
        ..dom_render()
    };
    assert_eq!(run_under(&TSX, Some(&no_server), server).len(), 0);
    assert_eq!(run_under(&TSX, Some(&no_server), client).len(), 1);
    // The server's markup of a root whose own tag does not decide its namespace: unknown.
    let root = r#"import { isServer } from "@solidjs/web";
export const V = () => <div>{isServer ? <a href="javascript:x" /> : <b />}</div>;"#;
    assert_reports(&TSX, root, &[]);
    // A condition the environment decides (not folded): undecided, so silent (#230; it was
    // reported as "may render", opus-pr19-r2 B2).
    assert_reports(
        &TSX,
        r#"export const V = () => <div>{import.meta.env.DEV ? <a href="javascript:x" /> : <b />}</div>;"#,
        &[],
    );
    // Host data read in the client (`location`, `document`), data in a module the
    // environment entangles (a `fetch` flowing into a value), runtime data: each may leave the
    // element out, so silent (#230; reported before as "may render").
    for source in [
        r#"export const V = () => <div>{location.pathname !== "/" ? <a href="javascript:x" /> : <b />}</div>;"#,
        r#"const load = () => fetch("/x");
export const V = (p: { ok: boolean }) => <div>{p.ok ? <a href="javascript:x" /> : <b />}</div>;"#,
        r#"declare const c: boolean; export const V = () => <div>{c ? <a href="javascript:x" /> : <b />}</div>;"#,
    ] {
        assert_reports(&TSX, source, &[]);
    }
    // A hydrating client adopts the server's markup.
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..dom_render()
    };
    assert_eq!(
        run_under(
            &TSX,
            Some(&hydrating),
            r#"export const A = () => <div><a href="javascript:x" /></div>;"#
        )
        .len(),
        1
    );
    // ... and renders fresh wherever it is not hydrating (a client navigation, a branch shown
    // after hydration): a root whose own tag does not decide the markup's namespace is the
    // DOM template's (opus-pr19-r2 B1).
    for source in [
        r#"export const Nav = () => <a href="javascript:void(0)">x</a>;"#,
        r#"export const C = (p: { ok: boolean }) => <div>{true ? <a href="javascript:void(0)">x</a> : null}</div>;"#,
    ] {
        assert_eq!(
            run_under(&TSX, Some(&hydrating), source).len(),
            1,
            "{source}"
        );
    }
}

#[test]
fn components_and_universal_elements_are_out() {
    for source in [
        r#"export function Link(props: { to: string }) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"export const A = () => <Foo href="javascript:x" />;"#,
    ] {
        assert_silent(source);
    }
    let universal = Setup {
        generate: Some(OutputMode::Universal),
        ..TSX
    };
    assert_reports(
        &universal,
        r#"export const A = () => <a href="javascript:x">x</a>;"#,
        &[],
    );
}

/// A prop a component of this module writes unchanged into a native URL sink (#80 item 1):
/// reported at the render site's attribute, where the value is judged and where TypeScript
/// judges it against the component's props.
#[test]
fn forwarded_by_a_component() {
    const LINK: &str = "function Link(props) { return <a href={props.to}>x</a>; }\n";
    // Reported, `.tsx` and `.jsx` alike (a `.jsx` with no import is a module: #220).
    for (site, span) in [
        (r#"<Link to="javascript:x" />"#, r#"to="javascript:x""#),
        (r#"<Link to={"javascript:x"} />"#, r#"to={"javascript:x"}"#),
        // Written in the element: parentheses, a template of literals.
        (
            r#"<Link to={("javascript:x")} />"#,
            r#"to={("javascript:x")}"#,
        ),
        (
            r#"<Link to={`${"javascript:"}x`} />"#,
            r#"to={`${"javascript:"}x`}"#,
        ),
        (
            r#"<Link to="&#106;avascript&#58;x" />"#,
            r#"to="&#106;avascript&#58;x""#,
        ),
        // Only the site whose value is proven: a safe and an unknown one elsewhere.
        (
            r#"<><Link to="/" /><Link to={unknown()} /><Link to="javascript:x" /></>"#,
            r#"to="javascript:x""#,
        ),
        // The site's last writer of the key.
        (
            r#"<Link to="/" to="javascript:x" />"#,
            r#"to="javascript:x""#,
        ),
    ] {
        let source = format!("{LINK}export const A = () => {site};");
        assert_reports(&JSX, &source, &[span]);
        // Where TypeScript may check, only where the type layer accepts the attribute, even a
        // value written in place: the component's props type judges it (TS2322), not `string`.
        assert_reports(&TSX, &source, &[]);
        let expected: &[&str] = if site.contains(r#"to="/" to="#) {
            &[]
        } else {
            &[span]
        };
        assert_reports(&TYPED, &source, expected);
    }
    for source in [
        // An arrow, a deeper element, parentheses.
        "const Link = (props) => <div><span><a href={(props.to)}>x</a></span></div>;\nexport const A = () => <Link to=\"javascript:x\" />;",
        // Read elsewhere too, each use a JSX expression container's whole value.
        "import { Show } from \"solid-js\";\nfunction Link(props) { return <div title={props.title}><Show when={props.on}>{props.to}</Show><a href={props.to}>x</a></div>; }\nexport const A = () => <Link to=\"javascript:x\" />;",
        // A key `Object.prototype` holds: the site's own property shadows it.
        "function Link(props) { return <a href={props.toString}>x</a>; }\nexport const A = () => <Link toString=\"javascript:x\" />;",
    ] {
        assert_eq!(reported(&JSX, source).len(), 1, "{source}");
    }
    // The message names the site and the sink; a form's other attributes are not read here.
    let diagnostics = run(
        &JSX,
        "function Go(props) { return <div><a href={props.to}>x</a><form action={props.to} /></div>; }\nexport const A = () => <Go to=\"javascript:x\" />;",
    );
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].message,
        "A `javascript:` URL in `<Go to>`, which writes it into `<a href>`: the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead."
    );
    let diagnostics = run(
        &JSX,
        "function Go(props) { return <div><form action={props.to} /></div>; }\nexport const A = () => <Go to=\"javascript:x\" />;",
    );
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.ends_with(
        "the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL."
    ));
    // TypeScript at the caller, for every value: reported only where it reports nothing starting
    // in the attribute, whatever the code (TS2322 against the component's props, TS2820 for a
    // near-miss literal union, TS1360 for a `satisfies`). With no type layer, silent: a props
    // type may reject even a string written in place (tsc 6.0.3: TS2322 at `to`).
    let typed = "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\n";
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    let source = format!("{typed}export const A = () => <Link to=\"javascript:x\" />;");
    assert_reports(&TYPED, &source, &[r#"to="javascript:x""#]);
    assert_reports(&TSX, &source, &[]);
    assert_reports(&rejected, &source, &[]);
    for narrow in [
        "function Link(props: { to: `https://${string}` }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;",
        // TS2820 at `to`.
        "function Link(props: { to: \"/safe\" | \"javascript:void(0);\" }) { return <a href={props.to} />; }\nexport const A = () => <Link to=\"javascript:void(0)\" />;",
        // TS1360 inside `to`, at the `satisfies` type.
        "function Link(props: { to: string }) { return <a href={props.to} />; }\nexport const A = () => <Link to={\"javascript:void(0)\" satisfies `https://${string}`} />;",
    ] {
        assert_reports(&TSX, narrow, &[]);
        assert_reports(&rejected, narrow, &[]);
    }
    // A props type TypeScript resolves per call (generic, overloaded) may reject the value at
    // the tag or at another attribute (a branded `Safe<T>`, TS2769 at `kind`): silent even where
    // the type layer answers that it reports nothing in the element.
    for per_call in [
        "type Safe<T extends string> = T extends `javascript:${string}` ? { error: \"no\" } : unknown;\nfunction Link<T extends string>(props: { to: T } & Safe<T>) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;",
        "const Link = <T extends string = string,>(props: { to: T }) => <a href={props.to}>x</a>;\nexport const A = () => <Link<\"javascript:x\"> to=\"javascript:x\" />;",
        "function Link(props: { to: `https://${string}`; kind?: \"a\" }): any;\nfunction Link(props: { to: string; kind: \"b\" }): any;\nfunction Link(props: any) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" kind=\"a\" />;",
    ] {
        assert_reports(&TYPED, per_call, &[]);
    }
    // `@ts-expect-error` above the attribute: TypeScript then reports nothing there, so the
    // gate's answer is the type layer's (accepted: reported, the URL still lands).
    let expected = "function Link(props: { to: number }) { return <a href={String(props.to)} />; }\nfunction Go(props: { to: string }) { return <a href={props.to} />; }\nexport const A = () => (\n  <Go\n    // @ts-expect-error a test\n    to=\"javascript:x\"\n  />\n);";
    assert_reports(&TYPED, expected, &[r#"to="javascript:x""#]);
    assert_reports(&rejected, expected, &[]);
    let source =
        format!("{typed}const U = \"javascript:x\";\nexport const A = () => <Link to={{U}} />;");
    // A `const`: not written in the element (its declaration may carry TypeScript's error).
    assert_reports(&TYPED, &source, &[]);
    assert_reports(&TSX, &source, &[]);
    assert_reports(&rejected, &source, &[]);
    // A sink spelling TypeScript rejects at the element is its own error where it checks.
    let source = "function Link(props) { return <a HREF={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;";
    assert_reports(&TSX, source, &[]);
    assert_reports(&JSX, source, &[r#"to="javascript:x""#]);
}

/// Where a forwarded prop is not proven to reach the sink unchanged, or the site's value is not
/// what the props object reads: silent.
#[test]
fn forwarded_but_unproven() {
    for source in [
        // The issue's reproducers: an alias, `arguments`, a method's `this`, comment-only
        // children.
        r#"function Link(props) { const p = props; p.to = "/"; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { arguments[0].to = "/"; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { const read = () => arguments[0]; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { props.init(); return <a href={props.to}>x</a>; }
export const A = () => <Link init={() => 1} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.children}>x</a>; }
export const A = () => <Link children="javascript:x">{/* c */}</Link>;"#,
        // Every other use of the parameter.
        r#"function Link(props) { props.to = "/"; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { delete props.to; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { props.tag`x`; return <a href={props.to}>x</a>; }
export const A = () => <Link tag={function () { this.to = "/"; }} to="javascript:x" />;"#,
        r#"function Link(props) { props.f.call(props); return <a href={props.to}>x</a>; }
export const A = () => <Link f={function () { this.to = "/"; }} to="javascript:x" />;"#,
        r#"function Link(props) { props.f?.(); return <a href={props.to}>x</a>; }
export const A = () => <Link f={function () { this.to = "/"; }} to="javascript:x" />;"#,
        r#"function Link(props) { (0, props.f)(); props["f"](); return <a href={props.to}>x</a>; }
export const A = () => <Link f={() => 1} to="javascript:x" />;"#,
        r#"function Link(props) { for (const k in props) {} return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { const f = () => props; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>{props}</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { Object.assign(props, { to: "/" }); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { const { to, ...rest } = props; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a {...props} href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { console.log(props); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { merge } from "solid-js";
function Link(props) { const p = merge({ to: "/" }, props); return <a href={p.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { omit } from "solid-js";
function Link(props) { const p = omit(props, "x"); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        // Sites not all seen: exported, `<Dynamic>`, passed on, stored, called.
        r#"export function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { Dynamic } from "@solidjs/web";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Dynamic component={Link} to="javascript:x" />;"#,
        r#"import { Dynamic } from "@solidjs/web";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <><Link to="javascript:x" /><Dynamic component={Link} /></>;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const L = [Link];
export const A = () => <Link to="javascript:x" />;"#,
        // A site whose keys are not all known: a spread, `__proto__`, a namespaced name; a later
        // writer of the key.
        r#"const rest = { title: "t" }; function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link {...rest} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = (p) => <Link to="javascript:x" {...p} />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link __proto__={{ title: "t" }} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link on:click={() => 1} to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" {...{ to: "/" }} />;"#,
        // The value changed on the way, or read elsewhere than a native URL sink.
        r#"function Link(props) { return <a href={props.to + ""}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={`${props.to}`}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const clean = (u) => u; function Link(props) { return <a href={clean(props.to)}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props?.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props["to"]}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a title={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <button onClick={() => { location.href = props.to; }}>x</button>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <Other href={props.to} />; }
function Other(props) { return <b />; }
export const A = () => <Link to="javascript:x" />;"#,
        // Two levels: the outer site passes a member read.
        r#"function Link(props) { return <a href={props.to}>x</a>; }
function Outer(props) { return <Link to={props.to} />; }
export const A = () => <Outer to="javascript:x" />;"#,
        // A value the constants do not prove.
        r#"function Link(props) { return <a href={props.to}>x</a>; }
let u = "javascript:x"; export const set = () => { u = "/"; };
export const A = () => <Link to={u} />;"#,
        // A value not written in the element (round 4): a `const`, a template of one, a
        // conditional the constants decide, a member; its declaration may carry TypeScript's
        // error (`const U: SafeUrl = "javascript:x"`, TS2322 at `U`).
        r#"const U = "javascript:x";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={U} />;"#,
        r#"const K = "x";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={`javascript:${K}`} />;"#,
        r#"const U = "javascript:x"; const T = 1;
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={T ? U : "/"} />;"#,
        r#"const C = { u: "javascript:x" };
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={C.u} />;"#,
        // A site that may never run (round 2): under a `<Show>`, a `<For>`, a wrapper that
        // drops its children, a data condition; a value the site may not pass: a validator's
        // conditional, a logical whose test is undecided, a known start only.
        r#"import { Show } from "solid-js";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Show when={false}><Link to="javascript:x" /></Show>;"#,
        r#"function Hide() { return <span />; }
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Hide><Link to="javascript:x" /></Hide>;"#,
        r#"import { For } from "solid-js";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <For each={[]}>{() => <Link to="javascript:x" />}</For>;"#,
        r#"const show = () => false;
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => (show() ? <Link to="javascript:x" /> : <span />);"#,
        r#"import { Loading } from "solid-js";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Loading><Link to="javascript:x" /></Loading>;"#,
        r#"const u = "javascript:x"; const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={ok(u) ? u : "/blocked"} />;"#,
        r#"const u = "javascript:x"; const ok = (u) => u !== "javascript:x";
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={ok(u) ? u : "/blocked"} />;"#,
        r#"const u = "javascript:x"; export let blocked = false;
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={(blocked && "/blocked") || u} />;"#,
        r#"let code = "x"; export const touch = () => { code = "y"; };
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to={`javascript:${code}`} />;"#,
        // The component decides whether the sink renders (review B2): a condition, a throw, a
        // component element or a loop between its body's start and the sink, on the prop or on
        // anything else; a use of the parameter other than a container's whole value.
        r#"function Link(props) { if (/^javascript:/i.test(props.to)) return <span />; return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { return ok(props.to) ? <a href={props.to}>x</a> : <span />; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.to !== "javascript:x"}><a href={props.to}>x</a></Show>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.show}><a href={props.to}>x</a></Show>; }
export const A = () => <><Link show to="/" /><Link show={false} to="javascript:x" /></>;"#,
        r#"import { Show } from "solid-js";
function Link(props) { return <Show when={props.show}>{() => <a href={props.to}>x</a>}</Show>; }
export const A = () => <Link show={false} to="javascript:x" />;"#,
        r#"import { Switch, Match } from "solid-js";
function Link(props) { return <Switch><Match when={props.show}><a href={props.to}>x</a></Match></Switch>; }
export const A = () => <Link show={false} to="javascript:x" />;"#,
        r#"function Link(props) { if (props.hide) return null; return <a href={props.to}>x</a>; }
export const A = () => <><Link to="/" /><Link hide to="javascript:x" /></>;"#,
        r#"function Link(props) { return props.ok ? <a href={props.to}>x</a> : <span />; }
export const A = () => <Link ok={false} to="javascript:x" />;"#,
        r#"const assertSafe = (u) => { if (/^javascript:/i.test(u)) throw new Error(u); };
function Link(props) { assertSafe(props.to); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const assertSafe = (u) => { if (/^javascript:/i.test(u)) throw new Error(u); };
function Link(props) { try { assertSafe(props.to); } catch { return null; } return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const check = (u) => { if (/^javascript:/i.test(u)) throw new Error(u); };
function Link(props) { const run = () => check(props.to); run(); return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { const el = <a href={props.to}>x</a>; return ok(props.to) ? el : null; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const ok = (u) => !/^javascript:/i.test(u);
function Link(props) { const make = () => <a href={props.to}>x</a>; return ok(props.to) ? make() : null; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { for (const u of [props.to].filter((u) => u.startsWith("/"))) return <a href={props.to}>x</a>; return null; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { For } from "solid-js";
function Link(props) { return <For each={props.items}>{() => <a href={props.to}>x</a>}</For>; }
export const A = () => <Link items={[]} to="javascript:x" />;"#,
        r#"function Hide(props) { return <span />; }
function Link(props) { return <Hide><a href={props.to}>x</a></Hide>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"const [open] = [() => false];
function Link(props) { return open() && <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <a href={props.to} onClick={() => props.to.length}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        // An element inside a closure, a callback or a timer of the component runs only if
        // that function is called: never judged, called or not.
        r#"function Link(props) { const f = () => <a href={props.to}>x</a>; return <span />; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { setTimeout(() => <a href={props.to}>x</a>, 0); return <span />; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"function Link(props) { return <button onClick={() => <a href={props.to}>x</a>}>b</button>; }
export const A = () => <Link to="javascript:x" />;"#,
        // Unreached: an element after a folded return, a site neither build takes.
        // Unreached: an element after a folded return, a site neither build takes.
        r#"function Link(props) { if (false) { return <a href={props.to}>x</a>; } return <b />; }
export const A = () => <Link to="javascript:x" />;"#,
        r#"import { isServer } from "@solidjs/web";
function Link(props) { return <div><a href={props.to}>x</a></div>; }
export const A = () => <div>{isServer && !isServer ? <Link to="javascript:x" /> : null}</div>;"#,
        // A site in a component nothing renders; a name declared twice (the later one runs).
        r#"function Link(props) { return <a href={props.to}>x</a>; }
function Dead() { return <Link to="javascript:x" />; }
export const A = () => <Link to="/" />;"#,
        r#"export function App() {
  function Link(props) { return <a href={props.to}>x</a>; }
  function Link(props) { return <b>{props.to}</b>; }
  return <Link to="javascript:x" />;
}"#,
        // Another JSX runtime.
        r#"/** @jsxImportSource react */
function Link(props) { return <a href={props.to}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
        // A writer the element keeps over it.
        r#"function Link(props) { return <a href={props.to} {...props.rest}>x</a>; }
export const A = () => <Link to="javascript:x" />;"#,
    ] {
        assert_silent(source);
    }
}

#[test]
fn messages() {
    let diagnostics = run(
        &TSX,
        r#"export const A = () => <div><a href="javascript:x" /><q cite="javascript:x" /><svg><use href="javascript:x" /></svg></div>;"#,
    );
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "A `javascript:` URL in `<a href>`: the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead.",
            "A `javascript:` URL in `<q cite>`: the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.",
            "A `javascript:` URL in `<use href>`: the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.",
        ]
    );
    assert!(diagnostics.iter().all(|d| d.severity == Severity::Error));
    // The element's own attributes may leave a URL that runs when followed inert (#80,
    // opus-pr19-r2 7): `srcdoc` wins over `src`, a sandbox without `allow-scripts` runs no
    // `javascript:` URL, and `formaction` runs only when the element submits a form (outside
    // one it never does), with a type that submits.
    const RUNS: &str = "the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead.";
    const SUBMITS: &str = "the browser runs it as script when this element submits a form to it. For security, don't use `javascript:` URLs: use an event handler instead.";
    const HELD: &str = "the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.";
    for (source, said) in [
        (r#"<iframe src="javascript:x" />"#, RUNS),
        (r#"<iframe src="javascript:x" srcdoc="<p>x</p>" />"#, HELD),
        (r#"<iframe srcdoc="" src="javascript:x" />"#, HELD),
        (
            r#"<iframe src="javascript:x" sandbox="allow-scripts" />"#,
            HELD,
        ),
        (r#"<form action="javascript:x" />"#, RUNS),
        (r#"<form method="POST" action="javascript:x" />"#, RUNS),
        (r#"<form method="dialog" action="javascript:x" />"#, HELD),
        (r#"<form method={"get"} action="javascript:x" />"#, RUNS),
        (
            r#"<button formmethod="dialog" formaction="javascript:x">b</button>"#,
            HELD,
        ),
        (
            r#"<button formmethod="get" formaction="javascript:x">b</button>"#,
            SUBMITS,
        ),
        (
            r#"<form><button formaction="javascript:x">b</button></form>"#,
            SUBMITS,
        ),
        (r#"<button formaction="javascript:x">b</button>"#, SUBMITS),
        (
            r#"<button type="submit" formaction="javascript:x">b</button>"#,
            SUBMITS,
        ),
        (
            r#"<button type="menu" formaction="javascript:x">b</button>"#,
            SUBMITS,
        ),
        (
            r#"<button type=" Button " formaction="javascript:x">b</button>"#,
            HELD,
        ),
        (
            r#"<button type="reset" formaction="javascript:x">b</button>"#,
            HELD,
        ),
        (
            r#"<input type="submit" formaction="javascript:x" />"#,
            SUBMITS,
        ),
        (
            r#"<input type="IMAGE" formaction="javascript:x" />"#,
            SUBMITS,
        ),
        (r#"<input formaction="javascript:x" />"#, HELD),
        (r#"<input type="text" formaction="javascript:x" />"#, HELD),
    ] {
        let source = format!("export const A = () => <div>{source}</div>;");
        let diagnostics = run(&TSX, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(
            diagnostics[0].message.ends_with(said),
            "{source}: {}",
            diagnostics[0].message
        );
    }
    // A `type` not written as a string: the conditional message.
    let source = r#"declare const t: "button" | "submit"; export const A = () => <div><button type={t} formaction="javascript:x">b</button></div>;"#;
    let diagnostics = run(&TSX, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.ends_with(SUBMITS));
}

/// Linear in the elements, the attributes, a concatenation's operands and the `const`s a value
/// reads (the scaling kit's counter).
#[test]
fn linear() {
    assert_linear(
        "jsx-no-script-url, many URL attributes",
        128,
        |n| {
            let mut source = String::from("export const A = () => <div>");
            for index in 0..n {
                source.push_str(&format!("<a href=\"javascript:{index}\" title=\"t\" />"));
            }
            source.push_str("</div>;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    // An opaque module: n exported components with literal URLs and nested functions, and n
    // inert `eval` strings: the evals walked and each string parsed once, the exports found
    // once, each element two binary searches.
    assert_linear(
        "jsx-no-script-url, literal URLs in an opaque module",
        128,
        |n| {
            (0..n)
                .map(|index| {
                    format!(
                        "eval(\"document.title = '{index}'\");\nexport const A{index} = () => {{ const f = () => 1; return <div><a href=\"javascript:{index}\" /><a href={{`javascript:${{\"{index}\"}}`}} /></div>; }};\n"
                    )
                })
                .collect::<String>()
        },
        |source| {
            let found = run(&TYPED, source).len();
            assert!(found > 0);
            found
        },
    );
    assert_linear(
        "jsx-no-script-url, many attributes on one element",
        128,
        |n| {
            let mut source = String::from("export const A = () => <a");
            for index in 0..n {
                source.push_str(&format!(" data-x{index}=\"x\""));
            }
            source.push_str(" href=\"javascript:x\" />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    // Left-nested: below the depth gate (`MAX_PLANNED_DEPTH`) at 4n.
    assert_linear(
        "jsx-no-script-url, a long concatenation",
        32,
        |n| {
            let mut source = String::from(
                "declare const c: string;\nexport const A = () => <a href={\"javascript:\"",
            );
            for _ in 0..n {
                source.push_str(" + c");
            }
            source.push_str("} />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, a template of many substitutions",
        128,
        |n| {
            let mut source = String::from(
                "declare const c: string;\nexport const A = () => <a href={`javascript:",
            );
            for _ in 0..n {
                source.push_str("${c}");
            }
            source.push_str("`} />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    // A prop forwarded by a component: n render sites of it, and one site passing n keys it
    // forwards (each site's writers listed once per component and key, the module walked once).
    assert_linear(
        "jsx-no-script-url, many sites of a forwarding component",
        128,
        |n| {
            let mut source = String::from(
                "function L(p) { return <a href={p.to} title={p.t} />; }\nexport const App = () => <div>",
            );
            for index in 0..n {
                source.push_str(&format!("<L to=\"javascript:{index}\" t=\"t\" />"));
            }
            source.push_str("</div>;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, many forwarded keys at one site",
        128,
        |n| {
            let mut source = String::from("function L(p) { return <div>");
            for index in 0..n {
                source.push_str(&format!("<a href={{p.u{index}}} />"));
            }
            source.push_str("</div>; }\nexport const App = () => <L");
            for index in 0..n {
                source.push_str(&format!(" u{index}=\"javascript:{index}\""));
            }
            source.push_str(" />;\n");
            source
        },
        |source| run(&TYPED, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, a chain of consts",
        128,
        |n| {
            let mut source =
                String::from("declare const c: string;\nconst s0 = `javascript:${c}`;\n");
            for index in 1..n {
                source.push_str(&format!("const s{index} = s{} + c;\n", index - 1));
            }
            source.push_str(&format!(
                "export const A = () => <a href={{s{}}} />;\n",
                n - 1
            ));
            source
        },
        |source| run(&TYPED, source).len(),
    );
}

/// eslint-plugin-solid 0.20.1's own suite for the rule (`d3e946c`, MIT): every valid case
/// silent; every invalid one reported, but the two whose attribute is a prop of a component
/// (`<Link to>`, `<Foo bar>`): nothing proves the value reaches a URL attribute (the plugin
/// reports any attribute of any element). With the type layer accepting the attribute (a
/// name's value is not one TypeScript types `string` by construction).
#[test]
fn eslint_plugin_suite() {
    const VALID: &[&str] = &[
        r#"let el = <a href="https://example.com" />"#,
        r#"let el = <Link to="https://example.com" />"#,
        r#"let el = <Foo bar="https://example.com" />"#,
        r#"const link = "https://example.com";
    let el = <a href={link} />"#,
    ];
    const INVALID: &[&str] = &[
        r#"let el = <a href="javascript:alert('hacked!')" />"#,
        r#"let el = <Link to="javascript:alert('hacked!')" />"#,
        r#"let el = <Foo bar="javascript:alert('hacked!')" />"#,
        r#"const link = "javascript:alert('hacked!')";
    let el = <a href={link} />"#,
        r#"const link = "\tj\na\tv\na\ts\nc\tr\ni\tpt:alert('hacked!')";
    let el = <a href={link} />"#,
        r#"const link = "javascrip" + "t:alert('hacked!')";
    let el = <a href={link} />"#,
    ];
    for source in VALID {
        assert_reports(&TYPED, source, &[]);
    }
    // #230: each is a possible classic script (no `import`, no `export`), whose call graph is
    // opaque, so nothing proves the element lands; and none inserts it anywhere. Silent. As a
    // module's exported component, the same URLs are reported.
    for source in INVALID {
        assert_eq!(reported(&TYPED, source).len(), 0, "{source}");
        let exported = source.replace("let el = ", "export const El = () => ");
        let expected = if exported.contains("<a ") { 1 } else { 0 };
        assert_eq!(reported(&TYPED, &exported).len(), expected, "{exported}");
    }
}

/// The implementer checklist's classes A (identity), C (builds, control flow, host options) and
/// E (TypeScript's coverage), each with probes; the runtime half of B and C is
/// `solid_equiv/tests/jsx_no_script_url.rs`.
#[test]
fn checklist_identity_builds_and_coverage() {
    const URL: &str = r#"href="javascript:x""#;
    // A1: a JSX pragma, or a redirected `@solidjs/web`: another transform may compile the JSX.
    assert_reports(
        &TSX,
        "/** @jsxImportSource preact */\nexport const A = () => <a href=\"javascript:x\">x</a>;",
        &[],
    );
    // C10a (#92): `@jsxImportSource @solidjs/web` names Solid's own runtime; another pragma
    // beside it still names another.
    assert_eq!(
        reported(
            &TSX,
            "/** @jsxImportSource @solidjs/web */\nexport const A = () => <a href=\"javascript:x\">x</a>;"
        )
        .len(),
        1
    );
    assert_reports(
        &TSX,
        "/** @jsxImportSource @solidjs/web */\n/** @jsx h */\nexport const A = () => <a href=\"javascript:x\">x</a>;",
        &[],
    );
    for alias in [
        solid_semantic::host::Alias::Text {
            find: "@solidjs/web".to_owned(),
            replacement: "./web-shim".to_owned(),
        },
        solid_semantic::host::Alias::Opaque,
    ] {
        let aliased = RenderConfig {
            aliases: Known::Known(vec![alias]),
            ..dom_render()
        };
        assert_eq!(
            run_under(
                &TSX,
                Some(&aliased),
                r#"export const A = () => <a href="javascript:x">x</a>;"#
            )
            .len(),
            0
        );
    }
    // An alias of another package changes nothing.
    let other = RenderConfig {
        aliases: Known::Known(vec![solid_semantic::host::Alias::Text {
            find: "~".to_owned(),
            replacement: "./src".to_owned(),
        }]),
        ..dom_render()
    };
    assert_eq!(
        run_under(
            &TSX,
            Some(&other),
            r#"export const A = () => <a href="javascript:x">x</a>;"#
        )
        .len(),
        1
    );
    // A2: `isServer` through a namespace (folded per build: the client renders it), a
    // shadowing parameter (data): undecided, so silent (#230); a `const` alias (folded).
    assert_reports(
        &TSX,
        r#"import * as W from "@solidjs/web";
export const V = () => <div>{W.isServer ? <b /> : <a href="javascript:x" />}</div>;"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"export const V = (isServer: boolean) => <div>{isServer ? <b /> : <a href="javascript:x" />}</div>;"#,
        &[],
    );
    assert_reports(
        &TSX,
        r#"import { isServer } from "@solidjs/web";
const server = isServer;
export function V() { if (server) return <b />; return server ? <a href="javascript:x" /> : <b />; }"#,
        &[],
    );
    // An `isServer` of another module: not Solid's, data, so undecided: silent (#230; here the
    // `<a>` is in fact never built, the guard returning first).
    assert_reports(
        &TSX,
        r#"import { isServer } from "./env";
export function V() { if (isServer) return <b />; return isServer ? <a href="javascript:x" /> : <b />; }"#,
        &[],
    );
    // C2: `import.meta.env` with no host attesting its values: the environment's, undecided,
    // so silent (#230; reported before as "may render").
    assert_reports(
        &TSX,
        r#"export const V = () => <div>{import.meta.env.SSR ? <div><a href="javascript:x" /></div> : <b />}</div>;"#,
        &[],
    );
    // C3: a `switch` case that returns, a labelled jump, a loop whose body returns, a hoisted
    // function declaration after a return (reached through its hoisting), a classic script.
    assert_reports(
        &TSX,
        r#"export function V() { switch (1) { case 1: return <b />; } return <a href="javascript:x" />; }"#,
        &[],
    );
    assert_reports(
        &TSX,
        r#"export function V() { out: { break out; } return <a href="javascript:x" />; }"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"declare const items: number[]; export function V() { for (const _ of items) { return <b />; } return <a href="javascript:x" />; }"#,
        // Built only when `items` is empty: undecided, silent (#230).
        &[],
    );
    assert_reports(
        &TSX,
        r#"export function V() { return <L />; function L() { return <a href="javascript:x" />; } }"#,
        &[URL],
    );
    assert_reports(
        &TSX,
        r#"const A = () => <a href="javascript:x">x</a>;"#,
        // A possible classic script: its call graph is opaque, so whether another script
        // renders `A` is undecided: silent (#230).
        &[],
    );
    // C4: `effectWrapper: false`, `hydratable: false`, a static marker.
    for render in [
        RenderConfig {
            effect_wrapper: Known::Known(false),
            ..dom_render()
        },
        RenderConfig {
            hydratable: Known::Known(false),
            ..dom_render()
        },
    ] {
        assert_eq!(
            run_under(
                &TYPED,
                Some(&render),
                "declare const code: string;\nexport const A = () => <a href={`javascript:${code}`}>x</a>;"
            )
            .len(),
            1
        );
    }
    // A comment in the attribute, a marker too, takes the gate form (#244): reported where the
    // type layer says TypeScript reports nothing there, nothing with no type layer.
    let marked = "declare const code: string;\nexport const A = () => <a href={/*@static*/ `javascript:${code}`}>x</a>;";
    assert_reports(&TYPED, marked, &["href={/*@static*/ `javascript:${code}`}"]);
    assert_reports(&TSX, marked, &[]);
    assert_reports(
        &JSX,
        marked
            .replace(": string", "")
            .replace("declare const code", "let code")
            .as_str(),
        &["href={/*@static*/ `javascript:${code}`}"],
    );
    // E: a JavaScript file under `// @ts-check`, or whose coverage the host does not know: a
    // spelling TypeScript may reject is left to it.
    assert_reports(
        &JSX,
        "// @ts-check\nexport const A = () => <a HREF=\"javascript:x\">x</a>;",
        &[],
    );
    let unknown_js = Setup {
        programs: TypeScope::Unknown,
        ..JSX
    };
    assert_reports(
        &unknown_js,
        r#"export const A = () => <a HREF="javascript:x">x</a>;"#,
        &[],
    );
    assert_reports(
        &unknown_js,
        r#"export const A = () => <a href="javascript:x">x</a>;"#,
        &[URL],
    );
    // A `.ts`-dialect file with `// @ts-nocheck`: unchecked.
    assert_reports(
        &TSX,
        "// @ts-nocheck\nexport const A = () => <a href=\"/\" href=\"javascript:x\">x</a>;",
        &[URL],
    );
}

/// #261, ruling M: reported unless the dead-code fact proves the element is never built in
/// every build that may render it (`CheckCx::dead`, per build). Each dead form has a twin a
/// token apart that runs, reported. `solid_equiv/tests/jsx_no_script_url.rs`
/// (`dead_forms_never_build_the_sink`) runs each.
#[test]
fn code_that_never_runs_is_not_reported() {
    const SINK: &str = r#"<div><a href="javascript:x">x</a></div>"#;
    const SPAN: &str = r#"href="javascript:x""#;
    let lets = |test: &str| {
        format!("export const App = () => {{ {test} return <main>SINK</main>; return <main />; }};")
    };
    let tries = |body: &str| {
        format!(
            "export const App = () => {{ try {{ {body} return <main>SINK</main>; }} catch {{}} return <main />; }};"
        )
    };
    // (the module, reported).
    let shapes: Vec<(String, bool)> = vec![
        // S1, a dead path.
        (lets("if (false)"), false),
        (lets("if (true)"), true),
        ("export const App = () => { while (false) return <main>SINK</main>; return <main />; };".into(), false),
        ("export const App = () => <main>{false && SINK}</main>;".into(), false),
        ("export const App = () => <main>{true && SINK}</main>;".into(), true),
        // #230 review: held by a `const` read in the result, or by a `let`'s one write run
        // whenever the body runs, before the read: reported; built and dropped, a `let`
        // written again, a write under an undecided condition or in another function: silent.
        ("export const App = () => { const v = SINK; return <main>{v}</main>; };".into(), true),
        ("export const App = () => { const v = SINK; return <main />; };".into(), false),
        ("export const App = () => { let v = \"none\"; if (true) v = SINK; return <main>{v}</main>; };".into(), true),
        ("export const App = (p) => { let v = \"none\"; if (p.x) v = SINK; return <main>{v}</main>; };".into(), false),
        ("export const App = () => { let v = SINK; v = \"none\"; return <main>{v}</main>; };".into(), false),
        ("export const App = () => { let v; v = SINK; v = \"none\"; return <main>{v}</main>; };".into(), false),
        ("export const App = () => { let v = \"none\"; const r = <main>{v}</main>; v = SINK; return r; };".into(), false),
        ("export const App = () => { let v = \"none\"; const w = () => { v = SINK; }; w(); return <main>{v}</main>; };".into(), false),
        ("export const App = () => { let v = \"none\"; v = SINK; return <main>{v}</main>; };".into(), true),
        // D1, Solid's control flow with a literal condition.
        ("export const App = () => <main><Show when={false}>{SINK}</Show></main>;".into(), false),
        // #230: a component's children run only as it reads them; `lands` decides no
        // component, Solid's own included (F1's K-Show needs F4, which a `javascript:` URL
        // never leaves intact): silent.
        ("export const App = () => <main><Show when={true}>{SINK}</Show></main>;".into(), false),
        ("export const App = () => <main><Show when={false}>{() => SINK}</Show></main>;".into(), false),
        ("export const App = () => <main><Show when={false} fallback={SINK}>x</Show></main>;".into(), false),
        ("export const App = () => <main><For each={[]}>{() => SINK}</For></main>;".into(), false),
        ("export const App = () => <main><For each={[1]}>{() => SINK}</For></main>;".into(), false),
        // S2 and D2, after an abrupt completion or a certain throw.
        ("export const App = () => { return <main />; return SINK; };".into(), false),
        (tries("throw 0;"), false),
        (tries("void 0;"), true),
        (tries("(() => { throw 0; })();"), false),
        (tries("(() => {})();"), true),
        (tries("null.x;"), false),
        (tries("void null;"), true),
        ("export const App = () => { const f = () => { null.x; return SINK; }; try { return <main>{f()}</main>; } catch {} return <main />; };".into(), false),
        ("export const App = () => { const f = () => { void null; return SINK; }; try { return <main>{f()}</main>; } catch {} return <main />; };".into(), true),
        // S3 and D0, a function never called.
        ("export const App = () => { const never = () => SINK; return <main />; };".into(), false),
        ("export const App = () => { const once = () => SINK; return <main>{once()}</main>; };".into(), true),
        ("function unused() { return SINK; }\nexport const App = () => <main />;".into(), false),
        ("export function used() { return SINK; }\nexport const App = () => <main />;".into(), true),
        // D3, a slot a local component never reads.
        ("const W = (p) => <p />;\nexport const App = () => <main><W>{SINK}</W></main>;".into(), false),
        ("const W = (p) => <p>{p.children}</p>;\nexport const App = () => <main><W>{SINK}</W></main>;".into(), false),
        // An array method's callback is undecided (#230): silent, an empty array's (D4 needs
        // `Array.prototype` intact, F4, which a `javascript:` URL never leaves) and a full
        // one's alike.
        ("export const App = () => { let v = \"none\"; [].forEach(() => { v = SINK; }); return <main>{v}</main>; };".into(), false),
        ("export const App = () => { let v = \"none\"; [1].forEach(() => { v = SINK; }); return <main>{v}</main>; };".into(), false),
        // #261 S9: an own `forEach` replacing the built-in (and the built-in's twin above).
        ("export const App = () => { let v = \"none\"; const xs = [0]; xs.forEach = () => {}; xs.forEach(() => { v = SINK; }); return <main>{v}</main>; };".into(), false),
        // An insert of the same template that certainly throws (`CheckCx::unmounted`): the
        // template is in no output, before or after the insert, at any depth of it; a
        // component child whose function never returns too.
        ("const boom = () => { throw 0; };\nexport const App = () => <main>SINK{boom()}</main>;".into(), false),
        ("const boom = () => { throw 0; };\nexport const App = () => <main>{boom()}SINK</main>;".into(), false),
        ("function boom(n) { throw n; }\nexport const App = () => <main><p>{(boom(1))}</p><section>SINK</section></main>;".into(), false),
        ("export const App = () => <main>SINK{(() => { throw 0; })()}</main>;".into(), false),
        ("export const App = () => <main>SINK{null.x}</main>;".into(), false),
        ("export const App = () => { const B = () => { throw 0; }; return <main>SINK<B /></main>; };".into(), false),
        // Twins: an insert that may return, not called, optional, a component's children, an
        // insert of another template, a top-level component solid-refresh may wrap.
        ("const fine = () => 0;\nexport const App = () => <main>SINK{fine()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = () => <main>SINK{boom}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = () => <main>SINK{boom?.()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = () => <main>SINK<Show when={false}>{boom()}</Show></main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = () => <main>SINK{<p>{boom()}</p>}</main>;".into(), true),
        ("const B = () => { throw 0; };\nexport const App = () => <main>SINK<B /></main>;".into(), true),
        ("let boom = () => { throw 0; };\nexport const reset = () => { boom = () => 0; };\nexport const App = () => <main>SINK{boom()}</main>;".into(), true),
        // An element that may hand the template's nodes to code, or run code while it is
        // detached: reported.
        ("const boom = () => { throw 0; };\nlet keep;\nexport const App = () => <main><p ref={(el) => (keep = el)} />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = (p) => <main><p {...p} />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = (p) => <main><img src=\"x\" onError={p.h} />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = (p) => <main><img src=\"x\" on:error={p.h} />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = () => <main><my-el />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = () => <main><p is=\"my-p\" />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = (p) => <main><p innerHTML={p.h} />SINK{boom()}</main>;".into(), true),
        ("const boom = () => { throw 0; };\nexport const App = (p) => <main><p use:x={p.h} />SINK{boom()}</main>;".into(), true),
    ];
    let mut failures = Vec::new();
    for (shape, live) in &shapes {
        let source = format!(
            "import {{ Show, For }} from \"solid-js\";\n{}\n",
            shape.replace("SINK", SINK)
        );
        let expected: &[&str] = if *live { &[SPAN] } else { &[] };
        for setup in [&JSX, &TSX] {
            if reported(setup, &source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
    }
    // A forwarded site (#80 item 1) the fact proves never runs: the site's own build.
    const LINK: &str = "function Link(props) { return <a href={props.to}>x</a>; }\n";
    const SITE: &str = r#"<Link to="javascript:x" />"#;
    for (shape, live) in [
        (
            "export const App = () => { const never = () => SITE; return <main />; };",
            false,
        ),
        (
            "export const App = () => { const once = () => SITE; return <main>{once()}</main>; };",
            true,
        ),
        (
            "export const App = () => { try { null.x; return <main>SITE</main>; } catch {} return <main />; };",
            false,
        ),
        (
            "export const App = () => { try { void null; return <main>SITE</main>; } catch {} return <main />; };",
            true,
        ),
    ] {
        let source = format!("{LINK}{}\n", shape.replace("SITE", SITE));
        let expected: &[&str] = if live { &[r#"to="javascript:x""#] } else { &[] };
        if reported(&JSX, &source) != expected {
            failures.push(format!("expected {expected:?}: {source}"));
        }
    }
    // Per build: a throw only the client takes leaves the server's markup reported, silent
    // where the host says no server renders; one only the server takes leaves the client's.
    let no_server = RenderConfig {
        server_render: Known::Known(false),
        ..dom_render()
    };
    for (shape, reported, without_server) in [
        (tries("if (!isServer) null.x;"), 1, 0),
        (tries("if (isServer) null.x;"), 1, 1),
        // An insert that throws in one build: the other's output holds the template.
        (
            "const boom = () => { if (!isServer) throw 0; };\nexport const App = () => <main>SINK{boom()}</main>;".into(),
            1,
            0,
        ),
        (
            "const boom = () => { if (isServer) throw 0; };\nexport const App = () => <main>SINK{boom()}</main>;".into(),
            1,
            1,
        ),
    ] {
        let source = format!(
            "import {{ isServer }} from \"@solidjs/web\";\n{}\n",
            shape.replace("SINK", SINK)
        );
        let found = (
            run(&JSX, &source).len(),
            run_under(&JSX, Some(&no_server), &source).len(),
        );
        if found != (reported, without_server) {
            failures.push(format!(
                "expected {:?}, found {found:?}: {source}",
                (reported, without_server)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A member read of a binding in its temporal dead zone throws in every build before the
/// element is built (`Modes::find_dead`, "Certain throws"); a `try` whose finalizer may end
/// other than normally overrides the `return` of its block or handler, so the element built
/// there is not the function's result (`Modes::finally_overrides`, `CheckCx::lands`). Each
/// silent shape has a reported twin. `solid_equiv/tests/jsx_no_script_url.rs`
/// (`a_dead_zone_or_an_overriding_finally_never_lands`) runs them.
#[test]
fn a_dead_zone_or_an_overriding_finally_is_not_reported() {
    const SINK: &str = r#"<a href="javascript:x">x</a>"#;
    const SPAN: &str = r#"href="javascript:x""#;
    // (the module, reported).
    let shapes: Vec<(&str, bool)> = vec![
        // The temporal dead zone: a member read of a `let`, `const` or class written before
        // it, in the same function, throws before the element is built.
        (
            "export const App = () => { u.x; let u = { x: 1 }; return <main>SINK</main>; };",
            false,
        ),
        (
            "export const App = () => { typeof u.x; const u = {}; return <main>SINK</main>; };",
            false,
        ),
        (
            "export const App = () => { u.f(); const u = { f() {} }; return <main>SINK</main>; };",
            false,
        ),
        (
            "export const App = () => { u[\"x\"]; const u = null; return <main>SINK</main>; };",
            false,
        ),
        (
            "export const App = () => { u.x; let u; return <main>SINK</main>; };",
            false,
        ),
        (
            "export const App = () => { switch (1) { case 1: u.x; case 2: let u = {}; } return <main>SINK</main>; };",
            false,
        ),
        (
            "export const App = () => { l: { u.x; let u = {}; } return <main>SINK</main>; };",
            false,
        ),
        // Twins: the read after the declaration; a bare read or `typeof` of the name (Vite's
        // default build deletes it, and the element is built); a primitive the build inlines;
        // a nested function, never called before the declaration; caught; optional; a `var`
        // or a function declaration (hoisted).
        (
            "export const App = () => { let u = { x: 1 }; u.x; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { u; let u = {}; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { typeof u; let u = {}; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { u.length; const u = \"abc\"; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { const g = () => u.x; let u = {}; g(); return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { try { u.x; let u = {}; } catch {} return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { u?.x; let u = {}; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { u.x; var u = {}; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { g.x; function g() {} return <main>SINK</main>; };",
            true,
        ),
        // Values a minifier folds into the read (SWC's: an array, a function; terser's: a
        // class declaration), a `delete` (SWC's).
        (
            "export const App = () => { K.name; class K {} return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { g.name; const g = () => 1; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { u.length; const u = []; return <main>SINK</main>; };",
            true,
        ),
        (
            "export const App = () => { delete u.x; const u = {}; return <main>SINK</main>; };",
            true,
        ),
        // A finalizer that returns, throws, jumps out, may return, or certainly throws:
        // the `return` of the block or the handler is overridden.
        (
            "export const App = () => { try { return <main>SINK</main>; } finally { return null; } };",
            false,
        ),
        (
            "export const App = () => { try { return <main>SINK</main>; } finally { throw 0; } };",
            false,
        ),
        (
            "export const App = (p) => { try { return <main>SINK</main>; } finally { if (p.x) return null; } };",
            false,
        ),
        (
            "export const App = () => { try { return <main>SINK</main>; } finally { null.x; } };",
            false,
        ),
        (
            "export const App = () => { try { return <main>SINK</main>; } finally { u.x; let u = {}; } };",
            false,
        ),
        (
            "export const App = () => { for (;;) { try { return <main>SINK</main>; } finally { break; } } return null; };",
            false,
        ),
        (
            "export const App = () => { l: try { return <main>SINK</main>; } finally { break l; } return null; };",
            false,
        ),
        (
            "export const App = () => { try { try { return <main>SINK</main>; } finally {} } finally { return null; } };",
            false,
        ),
        (
            "export const App = () => { try { throw 0; } catch { return <main>SINK</main>; } finally { return null; } };",
            false,
        ),
        (
            "export const App = () => { const v = <main>SINK</main>; try { return v; } finally { return null; } };",
            false,
        ),
        (
            "const Inner = () => <main>SINK</main>;\nexport const App = () => { try { return <Inner />; } finally { return null; } };",
            false,
        ),
        // Twins: a finalizer that ends normally (empty, a statement, a function it only
        // creates, a `return` in a function of its own), a `catch` that returns, the
        // finalizer's own `return`, a function of its own in the block.
        (
            "export const App = () => { try { return <main>SINK</main>; } finally {} };",
            true,
        ),
        (
            "export const App = () => { try { return <main>SINK</main>; } finally { void 0; } };",
            true,
        ),
        (
            "export const App = () => { try { return <main>SINK</main>; } finally { const g = () => { return null; }; } };",
            true,
        ),
        (
            "export const App = () => { try { return <main>SINK</main>; } catch { return null; } };",
            true,
        ),
        (
            "export const App = () => { try { void 0; } finally { return <main>SINK</main>; } };",
            true,
        ),
        (
            "export const App = () => { const v = <main>SINK</main>; try { return v; } finally {} };",
            true,
        ),
        (
            "const Inner = () => { try { return <main>SINK</main>; } finally {} };\nexport const App = () => <Inner />;",
            true,
        ),
        (
            "export const App = () => { try { return (() => <main>SINK</main>)(); } finally {} };",
            true,
        ),
    ];
    let mut failures = Vec::new();
    for (shape, live) in &shapes {
        let source = format!("{}\n", shape.replace("SINK", SINK));
        let expected: &[&str] = if *live { &[SPAN] } else { &[] };
        for setup in [&JSX, &TSX] {
            if reported(setup, &source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A certain throw where a class is defined (a static initializer, a static block, a field's
/// computed key: `Modes`, "Class definitions") ends the path as one written around it: the
/// element after it is never built. Twins: code of the class that runs later (an instance
/// field, a method), that a build may delete (a method's computed key, the heritage, a key
/// with no initializer), a dead-zone read (not read in a class), a throw caught.
#[test]
fn a_certain_throw_where_a_class_is_defined_is_not_reported() {
    const SINK: &str = r#"<a href="javascript:x">x</a>"#;
    const SPAN: &str = r#"href="javascript:x""#;
    // (the component's code before its `return`, reported).
    let shapes: &[(&str, bool)] = &[
        ("class A { static x = null.y; }", false),
        ("class A { static { null.y; } }", false),
        ("class A { [null.y] = 1; }", false),
        ("class A { static a = 1; static [null.y] = 2; }", false),
        ("const B = class { static x = null.y; };", false),
        (
            "const boom = () => { throw 0; }; class A { static x = boom(); }",
            false,
        ),
        (
            "const f = () => { class A { static x = null.y; } }; f();",
            false,
        ),
        // Twins.
        ("class A { x = null.y; }", true),
        ("class A { static m() { null.y; } }", true),
        ("class A { [null.y]() {} }", true),
        ("class A extends null.y {}", true),
        ("class A { [null.y]; }", true),
        ("class A { static x = u.y; } let u = {};", true),
        ("try { class A { static x = null.y; } } catch {}", true),
        ("const f = () => { class A { static x = null.y; } };", true),
        ("class A { static x = null?.y; }", true),
        // A call marked `/*#__PURE__*/`, or of a function marked `/*#__NO_SIDE_EFFECTS__*/`:
        // terser and Vite 8's default build (Rolldown) delete it when its value is unused,
        // class and all, and the code after it runs (review 2026-12-08).
        (
            "const boom = () => { throw 0; }; class A { static x = /*#__PURE__*/ boom(); }",
            true,
        ),
        (
            "const boom = () => { throw 0; }; class A { [/*@__PURE__*/ boom()] = 1; }",
            true,
        ),
        (
            "/*#__NO_SIDE_EFFECTS__*/ function boom() { throw 0; } class A { static x = boom(); }",
            true,
        ),
        (
            "const boom = /*#__NO_SIDE_EFFECTS__*/ () => { throw 0; }; const v = boom();",
            true,
        ),
        (
            "const boom = () => { throw 0; }; const v = /*#__PURE__*/ boom();",
            true,
        ),
        ("const v = /*#__PURE__*/ (() => { throw 0; })();", true),
    ];
    let mut failures = Vec::new();
    for (code, live) in shapes {
        let shape = format!("export const App = () => {{ {code} return <main>SINK</main>; }};");
        let source = format!("{}\n", shape.replace("SINK", SINK));
        let expected: &[&str] = if *live { &[SPAN] } else { &[] };
        for setup in [&JSX, &TSX] {
            if reported(setup, &source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A finalizer that always ends normally does not override the `return` of its block: a
/// `break` or `continue` of its own loop, label or `switch`, a `return` or `throw` that never
/// runs, a `throw` (or a certain throw) a `try` of its own catches (`Modes::finally_overrides`).
/// Each has a silent twin: the jump leaves the finalizer, the `return` may run, the `throw` is
/// not caught (in the `catch`, the `finally` of a `try` inside, or past a `catch` pattern that
/// throws again), a loop that may not end. `solid_equiv/tests/jsx_no_script_url.rs`
/// (`a_dead_zone_or_an_overriding_finally_never_lands`) runs some.
#[test]
fn a_finally_that_ends_normally_is_reported() {
    const SINK: &str = r#"<a href="javascript:x">x</a>"#;
    const SPAN: &str = r#"href="javascript:x""#;
    const TRY: &str = "try { return <main>SINK</main>; } finally";
    // (the finalizer's code, the code around the `try` (`T` for it), reported).
    let shapes: &[(&str, &str, bool)] = &[
        ("for (const i of [1]) { break; }", "T", true),
        ("for (const i of [1]) { continue; }", "T", true),
        ("l: { break l; }", "T", true),
        (
            "l: for (const i of [1]) { for (const j of [1]) { break l; } }",
            "T",
            true,
        ),
        ("switch (1) { case 1: break; }", "T", true),
        ("if (false) return null;", "T", true),
        ("if (false) throw 0;", "T", true),
        ("while (false) {}", "T", true),
        ("try { throw 0; } catch {}", "T", true),
        ("try { throw 0; } catch (e) { void e; }", "T", true),
        ("try { null.x; } catch {}", "T", true),
        ("try { (() => { throw 0; })(); } catch {}", "T", true),
        ("try { try { throw 0; } finally {} } catch {}", "T", true),
        ("const g = () => { throw 0; };", "T", true),
        ("globalThis.f?.();", "T", true),
        // A `throw` the finalizer's own `try` catches, from its `catch` or its `finally`, a
        // loop left by its own `break` (review probes, 2026-12-08).
        (
            "try { try { throw 0; } catch { throw 1; } } catch {}",
            "T",
            true,
        ),
        (
            "try { try { throw 0; } finally { throw 1; } } catch {}",
            "T",
            true,
        ),
        ("do { break; } while (true);", "T", true),
        ("if (0.1 + 0.2 === 0.3) return null;", "T", true),
        // A `while` or `for` loop whose body breaks among its own statements, with no
        // `continue` of its own: each pass leaves it.
        ("for (;;) { break; }", "T", true),
        ("for (;;) break;", "T", true),
        ("while (true) { void 0; break; }", "T", true),
        ("for (;;) { if (globalThis.x) void 0; break; }", "T", true),
        (
            "while (true) { for (const j of [1]) { continue; } break; }",
            "T",
            true,
        ),
        ("for (let i = 0; ; i++) { break; }", "T", true),
        // A class's code that does not run where it is defined, or that a build may delete
        // there: an instance field's initializer, a method's body, a field's key with no
        // initializer (Babel's TypeScript preset drops it), a method's computed key and the
        // heritage (Babel's and SWC's ES5 output put them in a `/*#__PURE__*/` IIFE).
        ("class A { x = null.y; }", "T", true),
        ("class A { static m() { null.y; } }", "T", true),
        ("class A { static x = () => null.y; }", "T", true),
        ("class A { [null.y]; }", "T", true),
        ("class A { [null.y]() {} }", "T", true),
        ("class A extends null.y {}", "T", true),
        ("class A { static x = globalThis.y; }", "T", true),
        // Twins.
        ("for (const i of [1]) { return null; }", "T", false),
        (
            "for (const i of [1]) { break l; }",
            "l: { T } return null;",
            false,
        ),
        (
            "for (const i of [1]) { continue m; }",
            "m: for (const k of [1]) { T } return null;",
            false,
        ),
        (
            "switch (1) { case 1: break l; }",
            "l: { T } return null;",
            false,
        ),
        ("if (globalThis.x) return null;", "T", false),
        ("if (globalThis.x) throw 0;", "T", false),
        ("while (globalThis.x) {}", "T", false),
        ("while (true) {}", "T", false),
        (
            "for (;;) { if (globalThis.x) continue; break; }",
            "T",
            false,
        ),
        (
            "while (true) { if (globalThis.x) { continue; } break; }",
            "T",
            false,
        ),
        (
            "m: while (true) { for (const j of [1]) { continue m; } break; }",
            "T",
            false,
        ),
        ("for (;;) { if (globalThis.x) break; }", "T", false),
        ("for (;;) { l: { break l; } }", "T", false),
        ("try { throw 0; } catch { throw 1; }", "T", false),
        ("try { throw null; } catch ({ a }) { void a; }", "T", false),
        ("try { void 0; } finally { throw 0; }", "T", false),
        ("try { void 0; } catch {} finally { throw 0; }", "T", false),
        ("try { return null; } catch {}", "T", false),
        ("null.x;", "T", false),
        ("(() => { throw 0; })();", "T", false),
        // A class static block runs where the class is defined; a `continue` in a `switch`
        // leaves it for the loop around; a return the server build may run; a loop left only
        // through a conditional `break`; a `catch` pattern's default (review probes, 2026-12-08).
        ("class A { static { throw 0; } }", "T", false),
        // A certain throw where a class is defined (follow-up 1, review 2026-12-08): a static
        // initializer, a static block, a field's computed key, after another static.
        ("class A { static x = null.y; }", "T", false),
        ("class A { static #x = null.y; }", "T", false),
        ("class A { static { null.y; } }", "T", false),
        ("class A { [null.y] = 1; }", "T", false),
        ("class A { static [null.y] = 1; }", "T", false),
        ("class A { static a = 1; static x = null.y; }", "T", false),
        ("const B = class { static x = null.y; };", "T", false),
        ("class A { static x = (() => { throw 0; })(); }", "T", false),
        (
            "switch (1) { case 1: continue; }",
            "for (const k of [1]) { T } return null;",
            false,
        ),
        (
            "if (typeof window === \"undefined\") return null;",
            "T",
            false,
        ),
        ("while (true) { if (globalThis.x) break; }", "T", false),
        (
            "do { if (globalThis.x) continue; break; } while (true);",
            "T",
            false,
        ),
        (
            "l: { try { break l; } finally { return null; } }",
            "T",
            false,
        ),
        (
            "try { throw {}; } catch ({ a = null.x }) { void a; }",
            "T",
            false,
        ),
    ];
    let mut failures = Vec::new();
    for (finalizer, around, live) in shapes {
        let statement = format!("{TRY} {{ {finalizer} }}");
        let body = around.replace('T', &statement);
        let shape = format!("export const App = () => {{ {body} }};");
        let source = format!("{}\n", shape.replace("SINK", SINK));
        let expected: &[&str] = if *live { &[SPAN] } else { &[] };
        for setup in [&JSX, &TSX] {
            if reported(setup, &source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #230: reported only where the element lands, with no condition the build leaves undecided
/// between it and an entry (the module body, an export): a component's props and children
/// (Solid's or a foreign wrapper's, which may drop them), a callback, a function passed or
/// stored, a data or environment condition, at any depth through the render sites of a local
/// component. Each silent shape has a reported twin. `solid_equiv/tests/jsx_no_script_url.rs`
/// (`unrendered_children_never_hold_the_url`) runs them.
#[test]
fn unrendered_children_are_not_reported() {
    const SPAN: &str = r#"href="javascript:x""#;
    const TO: &str = r#"to="javascript:x""#;
    let silent = [
        // A foreign wrapper's children, and a local component rendered only there.
        "import { W } from \"./w\";\nexport const App = () => <main><W><a href=\"javascript:x\">x</a></W></main>;",
        "import { W } from \"./w\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main><W><L /></W></main>;",
        // A local wrapper that ignores its children (no D3 read: a spread hides its reads).
        "const W = (p) => <p {...p} children={null} />;\nconst L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main><W><L /></W></main>;",
        // Solid's control flow, a condition never decided, and two levels of local components.
        "import { Show } from \"solid-js\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nconst M = () => <div><L /></div>;\nexport const App = () => <main><Show when={false}><M /></Show></main>;",
        "import { For } from \"solid-js\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main><For each={[]}>{() => <L />}</For></main>;",
        "import { ok } from \"./ok\";\nconst U = \"javascript:x\";\nexport const App = () => <main>{ok(U) ? <a href={U}>x</a> : null}</main>;",
        "import { ok } from \"./ok\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main>{ok() && <L />}</main>;",
        // A component handed away, called back, or stored: whether it runs is not this module's.
        "import { Dynamic } from \"@solidjs/web\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main><Dynamic component={L} /></main>;",
        "import { route } from \"./router\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nroute({ component: L });",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main>{[1].map(() => <L />)}</main>;",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main><button onClick={() => L()}>x</button></main>;",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport const Ls = [L];",
        // Its function never rendered at all.
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main />;",
        // #230 review: built and dropped (never in a function's result), stored, a component
        // rendered or a helper called for nothing.
        "export const App = () => { const x = <a href=\"javascript:x\">x</a>; return <main />; };",
        "export function App() { <a href=\"javascript:x\">x</a>; return <main />; }",
        "export const App = () => <main>{void <a href=\"javascript:x\">x</a>}</main>;",
        "export const App = () => <main>{(<a href=\"javascript:x\">x</a>, null)}</main>;",
        "export const App = () => <main>{[<a href=\"javascript:x\">x</a>].length}</main>;",
        "export const App = () => <main title={String(<a href=\"javascript:x\">x</a>)} />;",
        "const keep = [];\nexport const App = () => { keep.push(<a href=\"javascript:x\">x</a>); return <main />; };",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport function App() { const unused = <L />; return <main />; }",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport function App() { L(); return <main />; }",
        "const L = () => { const a = <a href=\"javascript:x\">x</a>; return <p />; };\nexport const App = () => <main><L /></main>;",
        "export const el = <a href=\"javascript:x\">x</a>;",
        "export const App = () => { let v = <a href=\"javascript:x\">x</a>; v = null; return <main>{v}</main>; };",
        "export const App = (p) => { const v = <a href=\"javascript:x\">x</a>; if (p.x) return null; return <main>{v}</main>; };",
        "export const App = () => { const v = <a href=\"javascript:x\">x</a>; return () => <main>{v}</main>; };",
        // Recursion no entry reaches.
        "import { ok } from \"./ok\";\nconst L = () => <div><a href=\"javascript:x\">x</a><L /></div>;\nexport const App = () => <main>{ok() && <L />}</main>;",
    ];
    let reported_ = [
        // The twins: the same element where it lands.
        "import { W } from \"./w\";\nexport const App = () => <main><a href=\"javascript:x\">x</a><W /></main>;",
        "import { W } from \"./w\";\nconst L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main><W /><L /></main>;",
        "const L = () => <a href=\"javascript:x\">x</a>;\nconst M = () => <div><L /></div>;\nexport const App = () => <main><M /></main>;",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport const App = () => <main>{L()}</main>;",
        "const L = () => <a href=\"javascript:x\">x</a>;\nexport default function App() { return <main><L /></main>; }",
        "const L = () => <div><a href=\"javascript:x\">x</a><L /></div>;\nexport const App = () => <main><L /></main>;",
        "export const L = () => <a href=\"javascript:x\">x</a>;",
        // #230 review's twins: in the result through a `const`, `?:`, `||`, an array, a
        // sequence's last, a fragment.
        "export const App = () => { const v = <a href=\"javascript:x\">x</a>; return <main>{v}</main>; };",
        "export const App = () => <main>{true ? <a href=\"javascript:x\">x</a> : null}</main>;",
        "export const App = () => <main>{null || <a href=\"javascript:x\">x</a>}</main>;",
        "export const App = () => <main>{[<a href=\"javascript:x\">x</a>]}</main>;",
        "export const App = () => <main>{(0, <a href=\"javascript:x\">x</a>)}</main>;",
        "export const App = () => <><a href=\"javascript:x\">x</a></>;",
        "const L = () => { const a = <a href=\"javascript:x\">x</a>; return <p>{a}</p>; };\nexport const App = () => <main><L /></main>;",
    ];
    let mut failures = Vec::new();
    for (sources, expected) in [(&silent[..], &[][..]), (&reported_[..], &[SPAN][..])] {
        for source in sources {
            for setup in [&JSX, &TSX] {
                if reported(setup, source) != expected {
                    failures.push(format!("expected {expected:?}: {source}"));
                }
            }
        }
    }
    // A forwarded site (#80 item 1) lands as a native element does.
    const LINK: &str = "function Link(props) { return <a href={props.to}>x</a>; }\n";
    for (site, expected) in [
        (
            "import { W } from \"./w\";\nexport const App = () => <W><Link to=\"javascript:x\" /></W>;",
            &[][..],
        ),
        (
            "const S = () => <Link to=\"javascript:x\" />;\nexport const App = () => <main>{[1].map(() => <S />)}</main>;",
            &[][..],
        ),
        (
            "const S = () => <Link to=\"javascript:x\" />;\nexport const App = () => <main><S /></main>;",
            &[TO][..],
        ),
        (
            "export const App = () => <main><Link to=\"javascript:x\" /></main>;",
            &[TO][..],
        ),
    ] {
        let source = format!("{LINK}{site}\n");
        if reported(&JSX, &source) != expected {
            failures.push(format!("expected {expected:?}: {source}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #355: a native element renders the last valued `children` attribute as its child when it has
/// no JSX children, in every build: a URL there lands as a child's does. One it does not render
/// (beside JSX children, shadowed by a later one) is dropped unevaluated, as is a component only
/// it renders. Where the builds disagree, or a content property may replace or reset it, silent.
#[test]
fn a_children_attribute_lands_where_rendered() {
    const SPAN: &str = r#"href="javascript:x""#;
    const TO: &str = r#"to="javascript:x""#;
    const A: &str = r#"<a href="javascript:x">x</a>"#;
    const LINK: &str = "function Link(props) { return <a href={props.to}>x</a>; }\n";
    let cases: Vec<(String, &[&str])> = vec![
        // Rendered: the last valued one, on an element without JSX children.
        (
            format!("export const App = () => <main children={{{A}}} />;"),
            &[SPAN],
        ),
        (
            format!("export const App = () => <main children={{null}} children={{{A}}} />;"),
            &[SPAN],
        ),
        (
            format!("export const App = () => <main title=\"t\" children={{{A}}} />;"),
            &[SPAN],
        ),
        (
            format!("export const App = () => <main children={{<p children={{{A}}} />}} />;"),
            &[SPAN],
        ),
        (
            format!("export const App = () => <main children={{true ? {A} : null}} />;"),
            &[SPAN],
        ),
        (
            format!("const L = () => {A};\nexport const App = () => <main children={{<L />}} />;"),
            &[SPAN],
        ),
        (
            format!(
                "{LINK}export const App = () => <main children={{<Link to=\"javascript:x\" />}} />;"
            ),
            &[TO],
        ),
        (
            format!(
                "{LINK}export const App = () => <main>{{<Link to=\"javascript:x\" />}}</main>;"
            ),
            &[TO],
        ),
        // Dropped by every build.
        (
            format!("export const App = () => <main children={{{A}}}>real</main>;"),
            &[],
        ),
        (
            format!("export const App = () => <main children={{{A}}} children={{null}} />;"),
            &[],
        ),
        (
            format!("export const App = () => <main children={{(void 0, {A})}}>real</main>;"),
            &[],
        ),
        (
            format!(
                "const L = () => {A};\nexport const App = () => <main children={{<L />}}>real</main>;"
            ),
            &[],
        ),
        (
            format!(
                "{LINK}export const App = () => <main children={{<Link to=\"javascript:x\" />}}>real</main>;"
            ),
            &[],
        ),
        // Not proven: children that render nothing (official 2.0.3 drops the attribute), a
        // bare `children` after it (the builds disagree), a content property that
        // replaces or resets it, a void element's and a textarea's, a spread, a component's.
        (
            format!("export const App = () => <main children={{{A}}}>{{/* c */}}</main>;"),
            &[],
        ),
        (
            format!("export const App = () => <main children={{{A}}}>\n</main>;"),
            &[],
        ),
        (
            format!("export const App = () => <main children={{{A}}} children />;"),
            &[],
        ),
        (
            format!("export const App = () => <main children={{{A}}} textContent=\"t\" />;"),
            &[],
        ),
        (
            format!("export const App = () => <main innerHTML=\"t\" children={{{A}}} />;"),
            &[],
        ),
        (
            format!("export const App = () => <main children={{{A}}} prop:innerText=\"t\" />;"),
            &[],
        ),
        (
            format!("export const App = () => <br children={{{A}}} />;"),
            &[],
        ),
        (
            format!("export const App = () => <textarea children={{{A}}} />;"),
            &[],
        ),
        (
            format!("export const App = (p) => <main {{...p}} children={{{A}}} />;"),
            &[],
        ),
        (
            format!(
                "import {{ W }} from \"./w\";\nexport const App = () => <W children={{{A}}} />;"
            ),
            &[],
        ),
        (
            "export const App = () => <main children=\"s\" />;".to_owned(),
            &[],
        ),
    ];
    let mut failures = Vec::new();
    for (source, expected) in &cases {
        // A forwarded site is judged against the component's props type: TypeScript's (#80).
        let setups: &[&Setup] = if source.starts_with(LINK) {
            &[&JSX]
        } else {
            &[&JSX, &TSX]
        };
        for setup in setups {
            let found = reported(setup, source);
            if found != *expected {
                failures.push(format!("expected {expected:?}, found {found:?}: {source}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #282: a void element's children are dropped unevaluated in the DOM and SSR builds: a sink
/// in them builds nothing there (its `children` attribute alike).
#[test]
fn a_void_elements_children_build_nothing() {
    for setup in [
        &JSX,
        &TSX,
        &Setup {
            generate: Some(OutputMode::Ssr),
            ..JSX
        },
        &Setup {
            generate: None,
            ..JSX
        },
    ] {
        for source in [
            r#"export const A = () => <div><br><a href="javascript:x">x</a></br></div>;"#,
            r#"export const A = () => <input><form action="javascript:x" /></input>;"#,
            r#"export const A = () => <div><img>{<a href="javascript:x">x</a>}</img></div>;"#,
        ] {
            assert_reports(setup, source, &[]);
        }
    }
}

/// #254: a guard over a constant string the element never renders under. The guard is a
/// condition `lands` leaves undecided (#230): silent in every setup, with a type layer too; the
/// element outside any guard is reported. `solid_equiv/tests/jsx_no_script_url.rs` runs both.
#[test]
fn a_constant_guard_is_not_reported() {
    const GUARDED: &str = "const U = \"javascript:x\";\nexport const v = () => U.startsWith(\"javascript:\") ? null : <a href={U}>x</a>;\n";
    const PLAIN: &str = "const U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n";
    for setup in [&JSX, &TSX, &TYPED] {
        assert_reports(setup, GUARDED, &[]);
    }
    assert_reports(&JSX, PLAIN, &["href={U}"]);
}

/// #361: `@solidjs/babel-plugin`'s DOM output (what `@solidjs/vite-plugin` compiles with) assigns
/// a quoted `prop:` value's source text as its JavaScript string: `_el$.href =
/// "javascript&#58;x"` is a relative URL, `"java\x73cript:x"` a script. With no compile by this
/// compiler attesting the reading, a quoted `prop:` text holding a reference or a backslash is
/// not judged; a plain one, and the same text as an attribute (a template's, which the HTML
/// parser decodes alike), still are.
#[test]
fn a_quoted_prop_text_the_compilers_read_apart_is_not_judged() {
    for source in [
        r#"export const A = () => <a prop:href="javascript&#58;x" />;"#,
        r#"export const A = () => <a prop:href="&#106;avascript:x" />;"#,
        r#"export const A = () => <button prop:formAction="javascript&#58;x" />;"#,
    ] {
        assert_eq!(reported(&TSX, source), [] as [&str; 0], "{source}");
    }
    assert_reports(
        &TSX,
        r#"export const A = () => <div><a prop:href="javascript:x" /><a href="javascript&#58;x" /></div>;"#,
        &[r#"prop:href="javascript:x""#, r#"href="javascript&#58;x""#],
    );
}

/// The opus-355 review's claim, measured (`solid_equiv/tests/jsx_no_script_url.rs`,
/// `RAW_TEXT`): a template inserted below an element that a raw text element's content turns
/// into text (`<title><b>{<a …/>}</b></title>`) is never placed by the client (the insert's
/// parent is a text node or `null`: `insert` throws) and is text in the server's markup
/// (`CheckCx::inserted_into_text`). Inserted into the raw text element itself, the client's
/// `insert` appends a real element: reported. A static child is no element in any build
/// (already silent).
#[test]
fn a_template_inserted_into_raw_text_is_not_reported() {
    const SPAN: &str = r#"href="javascript:x""#;
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..dom_render()
    };
    let mut failures = Vec::new();
    let mut expect = |source: &str, expected: &[&str]| {
        for setup in [&JSX, &TSX] {
            if reported(setup, source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
        if run_under(&JSX, Some(&hydrating), source).len() != expected.len() {
            failures.push(format!("hydrating, expected {expected:?}: {source}"));
        }
    };
    for tag in [
        "script",
        "style",
        "xmp",
        "iframe",
        "noembed",
        "noframes",
        "plaintext",
        "title",
        "textarea",
    ] {
        for shape in [
            // The insert's parent is in the raw text element's content.
            "<P><b>{<a href=\"javascript:x\" />}</b></P>",
            "<P><b><i>{<a href=\"javascript:x\">x</a>}</i></b></P>",
            "<P>x<b>{(<a href=\"javascript:x\" />)}</b></P>",
            // A root the server's markup decides (a breakout tag), sealed in the text.
            "<P><i>{<b><a href=\"javascript:x\" /></b>}</i></P>",
            "<P><i title=\"t\" hidden>{<p>t<a href=\"javascript:x\" /></p>}</i></P>",
            // Static children: no element in any build.
            "<P><a href=\"javascript:x\" /></P>",
            "<P><b><a href=\"javascript:x\" /></b></P>",
            // #367: wrapped where the value reaches only the insert (an array, a logical, a
            // conditional, through parentheses and TypeScript's wrappers).
            "<P><b>{[<a href=\"javascript:x\" />]}</b></P>",
            "<P><b>{true && <a href=\"javascript:x\" />}</b></P>",
            "<P><b>{true ? <a href=\"javascript:x\" /> : null}</b></P>",
            "<P><b>{[<i>t</i>, false || (<a href=\"javascript:x\" />)]}</b></P>",
            "<P><i>{[`</P>`, true ? \"</P>\" : \"\", <b><a href=\"javascript:x\" /></b>]}</i></P>",
            // #367: in `P` itself, after two elements and before one: the walk to the
            // insert's marker throws before its value is built (a `ref` never runs).
            "<P><b /><i />{<a href=\"javascript:x\" />}<u /></P>",
            "<P><b /><i />t{<a ref={(el) => document.body.append(el)} href=\"javascript:x\" />}<u /></P>",
            // #367: literals a server writes escaped before the template.
            "<P><i title={\"</P>\"} lang={`</P>`} dir={(\"</P>\")} data-n={1}>{\"</P>\"}{`</P>`}{(\"</P>\")}{1}{<b><a href=\"javascript:x\" /></b>}</i></P>",
        ] {
            let source = format!(
                "export const A = () => <div>{}</div>;",
                shape
                    .replace("<P>", &format!("<{tag}>"))
                    .replace("</P>", &format!("</{tag}>"))
            );
            expect(&source, &[]);
        }
        for shape in [
            // Inserted into the raw text element itself: the client appends an element.
            "<P>{<a href=\"javascript:x\" />}</P>",
            "<P>x{<b><a href=\"javascript:x\" /></b>}</P>",
            "<P>{[<a href=\"javascript:x\" />]}</P>",
            // A wrapped template that hands out its element.
            "<P><b>{[<a ref={(el) => document.body.append(el)} href=\"javascript:x\" />]}</b></P>",
            "<P><b>{true && <a ref={(el) => document.body.append(el)} href=\"javascript:x\" />}</b></P>",
            // In `P` itself: one element before (the marker is `null`, the insert appends),
            // none after (no marker), or a component before (its position is the compiler's).
            "<P><b />{<a href=\"javascript:x\" />}<u /></P>",
            "<P><b /><i />{<a href=\"javascript:x\" />}</P>",
            "<P><b /><i />{<a href=\"javascript:x\" />}text</P>",
            "<P><b />{null}{<a href=\"javascript:x\" />}<u /></P>",
            // A template that hands its nodes to code (a `ref`, a handler, a spread) or holds
            // more than native elements and text.
            "<P><b>{<a ref={(el) => document.body.append(el)} href=\"javascript:x\" />}</b></P>",
            "<P><b>{<i><img onLoad={(e) => document.body.append(e.currentTarget.parentNode)} /><a href=\"javascript:x\" /></i>}</b></P>",
            "<P><b>{<i {...{}}><a href=\"javascript:x\" /></i>}</b></P>",
            "<P><b>{<i>{null}<a href=\"javascript:x\" /></i>}</b></P>",
            // Content written by a `children` attribute: its nodes may hand the template out
            // (a `ref` whose element's parent is the template's).
            "<P><b>{<a href=\"javascript:x\" children={<i ref={(el) => queueMicrotask(() => document.body.append(el.parentNode))} />} />}</b></P>",
            "<P><b>{<i children={<b ref={(el) => queueMicrotask(() => document.body.append(el.parentNode))} />}><a href=\"javascript:x\" /></i>}</b></P>",
        ] {
            let source = format!(
                "export const A = () => <div>{}</div>;",
                shape
                    .replace("<P>", &format!("<{tag}>"))
                    .replace("</P>", &format!("</{tag}>"))
            );
            expect(&source, &[SPAN]);
        }
    }
    // The server's markup: something before the template may end the text (an element of the
    // raw text element's tag, a component's or an insert's markup, an attribute or text that
    // may hold `</`): a breakout root's element is reported there. A root the markup does not
    // decide (`<a>` itself) is not. (A module with a `<script>` or a `<style>` leaves the
    // server's markup unknown already: the render facts' raw server HTML.)
    for source in [
        "const C = () => <title />;\nexport const A = () => <div><title><i><C />{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title><i><title />{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title><i title=\"&lt;\">{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title>&lt;<i>{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        // #367: what a server writes as it is: an attribute's concatenation (only its
        // run-time operands are escaped), a template's text in content, a value it does not
        // know, a content attribute, an event handler's name, a `textarea`'s value.
        "export const A = () => <div><title><i title={\"</title>\" + String()}>{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title><i>{`</title>${String()}`}{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title><i title={x}>{<b><a href=\"javascript:x\" /></b>}</i></title></div>;\nconst x = \"t\";",
        "export const A = () => <div><title><i>{[String(), <b><a href=\"javascript:x\" /></b>]}</i></title></div>;",
        "export const A = () => <div><title><i>{true ? null : \"\"}{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title><i innerHTML={\"</title>\"} />{<b><a href=\"javascript:x\" /></b>}</title></div>;",
        "export const A = () => <div><title><i onClick={\"t\"} />{<b><a href=\"javascript:x\" /></b>}</title></div>;",
        "export const A = () => <div><title><textarea value={\"</title>\"} /><i>{<b><a href=\"javascript:x\" /></b>}</i></title></div>;",
        "export const A = () => <div><title><i prop:title={\"t\"} />{<b><a href=\"javascript:x\" /></b>}</title></div>;",
    ] {
        expect(source, &[SPAN]);
    }
    for source in [
        // A miss (the runtime twin's): the component's `</title>` ends the text, and the server's
        // markup then holds an HTML `<a>`, but a root it does not decide is not judged there.
        "const C = () => <title />;\nexport const A = () => <div><title><i><C />{<a href=\"javascript:x\" />}</i></title></div>;",
        // The template's element after the attribute: its own start tag is text already.
        "export const A = () => <div><title><i>{<b><a title={\"t\"} href=\"javascript:x\" /></b>}</i></title></div>;",
    ] {
        expect(source, &[]);
    }
    // Where the facts give the raw text element no HTML namespace (foreign content, a
    // `select`), or a parse that depends on scripting (`noscript`), nothing is claimed: a
    // browser whose `select` parser keeps `<b>` (customizable select) places the element.
    expect(
        "export const A = () => <div><select><b>{<a href=\"javascript:x\" />}</b></select></div>;",
        &[SPAN],
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #367 (`solid_equiv/tests/jsx_no_script_url.rs`, `RAW_TEXT_SERVER`): nothing ends
/// `<plaintext>`'s text, so an element written after its start tag in its own template is text
/// in every build (the client parses the template so, and its walk there reads `null`), and so
/// is a template inserted below one; inserted into an element before it (an ancestor), the
/// client appends a real element. A component's markup before a template in `<plaintext>`
/// ends nothing either.
#[test]
fn an_element_after_plaintext_is_not_reported() {
    const SPAN: &str = r#"href="javascript:x""#;
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..dom_render()
    };
    let mut failures = Vec::new();
    let mut expect = |source: &str, expected: &[&str]| {
        for setup in [&JSX, &TSX] {
            if reported(setup, source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
        if run_under(&JSX, Some(&hydrating), source).len() != expected.len() {
            failures.push(format!("hydrating, expected {expected:?}: {source}"));
        }
    };
    for source in [
        "export const A = () => <div><plaintext /><a href=\"javascript:x\" /></div>;",
        "export const A = () => <div><p><plaintext /></p><b><a href=\"javascript:x\" /></b></div>;",
        "export const A = () => <div><plaintext /><b>{<a href=\"javascript:x\" />}</b></div>;",
        "export const A = () => <div><plaintext /><b>{[<i />, <a href=\"javascript:x\" />]}</b></div>;",
        "export const A = () => <div><plaintext /><a ref={(el) => document.body.append(el)} href=\"javascript:x\" /></div>;",
        "export const A = () => <div><plaintext>t</plaintext><title /><a href=\"javascript:x\" /></div>;",
        "const C = () => <plaintext />;\nexport const A = () => <div><plaintext><i><C />{<b><a href=\"javascript:x\" /></b>}</i></plaintext></div>;",
        "export const A = () => <div><plaintext><i title={\"</plaintext>\" + String()}>{`</plaintext>${String()}`}{<b><a href=\"javascript:x\" /></b>}</i></plaintext></div>;",
    ] {
        expect(source, &[]);
    }
    for source in [
        // Inserted into an element before it: the client appends a real element.
        "export const A = () => <div><plaintext />{<a href=\"javascript:x\" />}</div>;",
        // Another template: a fragment's, a container's.
        "export const A = () => <><plaintext /><a href=\"javascript:x\" /></>;",
        "export const A = () => <div><plaintext />{<b><a href=\"javascript:x\" /></b>}</div>;",
        // A template that hands out its element, inserted below one.
        "export const A = () => <div><plaintext /><b>{<a ref={(el) => document.body.append(el)} href=\"javascript:x\" />}</b></div>;",
        // Before it, or a `plaintext` with a spread (its parse is the same, but held to the
        // raw text element's rule).
        "export const A = () => <div><a href=\"javascript:x\" /><plaintext /></div>;",
        "export const A = () => <div><plaintext {...{}} /><a href=\"javascript:x\" /></div>;",
    ] {
        expect(source, &[SPAN]);
    }
    // SVG's `plaintext` is SVG's own element (#374): the tokenizer reads no plain text after
    // it, and the `<a>` after it is SVG's, whose `href` the client's template holds.
    for source in [
        "export const A = () => <div><svg><plaintext /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <svg><plaintext /><a href=\"javascript:x\" /></svg>;",
        "export const A = () => <div><svg><plaintext>t</plaintext><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><g><plaintext /></g><a href=\"javascript:x\" /></svg></div>;",
    ] {
        expect(source, &[SPAN]);
    }
    // Still silent here (no server render attested): a void tag the compilers write with no
    // end tag stays open in foreign content (the `<a>` becomes its child), a breakout tag
    // leaves it (the `<a>` is HTML's): the parser does not build the client's family as
    // written (`MARKUP_FOREIGN`). The server's markup holds the URL, reported where the host
    // says a server renders (`solid_equiv`'s `SELECT_FAMILY_AND_FOREIGN`).
    for source in [
        "export const A = () => <div><svg><input /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><b /><a href=\"javascript:x\" /></svg></div>;",
        // A `font` with `color` breaks out in any case (the tokenizer lowers `fONT`, the
        // compilers' attribute-free validation keeps it): the `textarea` after it is HTML's,
        // whose `<a>` is text.
        "export const A = () => <div><svg><font color=\"red\" /><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
        "export const A = () => <div><svg><fONT color=\"red\" /><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
    ] {
        expect(source, &[]);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #374 (`solid_equiv/tests/jsx_no_script_url.rs`, `SELECT_FAMILY`): where no `select` may be
/// open around it, an `option` (and an `optgroup`) is an ordinary element to the HTML parser,
/// which keeps its children: the client's template holds the `<a>`. Where one may be (an
/// ancestor in the template; on the server, a caller's around the root), the parsers disagree
/// (the customizable select's keeps it, the older "in select" mode drops it): not judged.
#[test]
fn an_option_outside_a_select_keeps_its_elements() {
    const SPAN: &str = r#"href="javascript:x""#;
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..dom_render()
    };
    let mut failures = Vec::new();
    let mut expect = |source: &str, expected: &[&str]| {
        for setup in [&JSX, &TSX] {
            if reported(setup, source) != expected {
                failures.push(format!("expected {expected:?}: {source}"));
            }
        }
        if run_under(&JSX, Some(&hydrating), source).len() != expected.len() {
            failures.push(format!("hydrating, expected {expected:?}: {source}"));
        }
    };
    for source in [
        "export const A = () => <div><option><a href=\"javascript:x\" /></option></div>;",
        "export const A = () => <option><a href=\"javascript:x\" /></option>;",
        "export const A = () => <option><b><a href=\"javascript:x\" /></b></option>;",
        "export const A = () => <datalist><option><a href=\"javascript:x\" /></option></datalist>;",
        "export const A = () => <div><optgroup><option><a href=\"javascript:x\" /></option></optgroup></div>;",
        "export const A = () => <optgroup><a href=\"javascript:x\" /></optgroup>;",
        "export const A = () => <div><option><svg><a href=\"javascript:x\" /></svg></option></div>;",
        "export const A = () => <svg><foreignObject><option><a href=\"javascript:x\" /></option></foreignObject></svg>;",
        // The same on the client alone: its template is parsed in a `<template>`.
        "import { isServer } from \"@solidjs/web\";\nexport const A = () => (isServer ? null : <option><i><a href=\"javascript:x\" /></i></option>);",
        // Its template is parsed alone, then inserted into the `select`.
        "const O = () => <option><a href=\"javascript:x\" /></option>;\nexport const A = () => <select><O /></select>;",
        "export const A = () => <select>{<option><a href=\"javascript:x\" /></option>}</select>;",
    ] {
        expect(source, &[SPAN]);
    }
    for source in [
        // A `select` open around it in the template.
        "export const A = () => <select><option><a href=\"javascript:x\" /></option></select>;",
        "export const A = () => <select><optgroup><option><a href=\"javascript:x\" /></option></optgroup></select>;",
        "export const A = () => <select><div><option><a href=\"javascript:x\" /></option></div></select>;",
        "export const A = () => <select><optgroup><a href=\"javascript:x\" /></optgroup></select>;",
        "export const A = () => <div><select><b /></select><select><option><i><a href=\"javascript:x\" /></i></option></select></div>;",
        // The server's markup alone (`isServer`): a caller may write the root in a `select`,
        // even below a breakout tag in the option.
        "import { isServer } from \"@solidjs/web\";\nexport const A = () => (isServer ? <option><i><a href=\"javascript:x\" /></i></option> : null);",
        "import { isServer } from \"@solidjs/web\";\nexport const A = () => (isServer ? <div><option><i><a href=\"javascript:x\" /></i></option></div> : null);",
        // An `option` or `optgroup` start tag closes the `option` it is written in.
        "export const A = () => <option><option><a href=\"javascript:x\" /></option></option>;",
        "export const A = () => <option><optgroup><a href=\"javascript:x\" /></optgroup></option>;",
        // A ruby part pops the option under a `ruby` (the `rt` is the option's sibling).
        "export const A = () => <ruby><option><rt><a href=\"javascript:x\" /></rt></option></ruby>;",
        "export const A = () => <ruby><optgroup><rp><a href=\"javascript:x\" /></rp></optgroup></ruby>;",
        // Raw text, an inert template's content.
        "export const A = () => <title><option><a href=\"javascript:x\" /></option></title>;",
    ] {
        expect(source, &[]);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #367 (`solid_equiv/tests/jsx_no_script_url.rs`, `RAW_TEXT`): a local component whose whole
/// body returns the template that writes the prop (static: nothing of it hands out its nodes),
/// rendered where a template's insert never places it (below a raw text element's descendant,
/// or in it after two elements and before one), forwards the URL into text.
#[test]
fn a_component_rendered_into_raw_text_is_not_reported() {
    const SPAN: &str = r#"to="javascript:x""#;
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..dom_render()
    };
    let mut failures = Vec::new();
    let mut expect = |source: &str, expected: &[&str]| {
        // `.jsx`: TypeScript judges a site's value against the component's props elsewhere.
        if reported(&JSX, source) != expected {
            failures.push(format!("expected {expected:?}: {source}"));
        }
        if run_under(&JSX, Some(&hydrating), source).len() != expected.len() {
            failures.push(format!("hydrating, expected {expected:?}: {source}"));
        }
    };
    for tag in ["script", "style", "title", "textarea", "xmp", "plaintext"] {
        let wrap = |shape: &str| {
            shape
                .replace("<P>", &format!("<{tag}>"))
                .replace("</P>", &format!("</{tag}>"))
        };
        for shape in [
            "const Link = (props) => <a href={props.to}>x</a>;\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            "function Link(props) { return (<a href={props.to} />); }\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            "const Link = (props) => { return <a href={props.to}><i>x</i></a>; };\nexport const A = () => <div><P><b /><i /><Link to=\"javascript:x\" /><u /></P></div>;",
        ] {
            expect(&wrap(shape), &[]);
        }
        for shape in [
            // Inserted into `P` itself: the client appends the element.
            "const Link = (props) => <a href={props.to}>x</a>;\nexport const A = () => <div><P><Link to=\"javascript:x\" /></P></div>;",
            // A template that hands out its element, a body that does more than return it, a
            // root that is not the element writing the prop, an `async` component.
            "const Link = (props) => <a ref={(el) => document.body.append(el)} href={props.to}>x</a>;\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            "function Link(props) { const a = <a href={props.to} />; document.body.append(a); return a; }\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            "const Link = (props) => <i><a href={props.to} /></i>;\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            "const Link = (props) => <a href={props.to}>{null}</a>;\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            "const Link = (props) => <a href={props.to}><i><b ref={(el) => document.body.append(el.parentNode.parentNode)} /></i></a>;\nexport const A = () => <div><P><b><Link to=\"javascript:x\" /></b></P></div>;",
            // Rendered outside raw text as well: that site is reported.
            "const Link = (props) => <a href={props.to}>x</a>;\nexport const A = () => <div><P><b><Link to=\"/\" /></b></P><Link to=\"javascript:x\" /></div>;",
        ] {
            expect(&wrap(shape), &[SPAN]);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// [`CheckCx::inserted_into_text`]'s walk is linear: many templates inserted into one raw text
/// element's content (each sealed, each scanned once), and one template nested deep there.
#[test]
fn a_template_inserted_into_raw_text_is_linear() {
    assert_linear(
        "jsx-no-script-url, many templates in a title",
        64,
        |n| {
            let mut source = String::from("export const A = () => <div><title>");
            for index in 0..n {
                source.push_str(&format!(
                    "<i title=\"t\">{{<b><a href=\"javascript:{index}\" /></b>}}</i>"
                ));
            }
            source.push_str("</title></div>;\n");
            source
        },
        |source| run(&TSX, source).len(),
    );
    // #367: many inserts in a title itself, each after two elements and before one (the walk
    // to its marker throws), wrapping templates in arrays and logicals; many elements and
    // inserts after a `<plaintext>`; many sites of a component in a title.
    assert_linear(
        "jsx-no-script-url, many wrapped inserts in a title",
        64,
        |n| {
            let mut source = String::from("export const A = () => <div><title><b /><i />");
            for index in 0..n {
                source.push_str(&format!(
                    "{{[<i />, \"t\", true && <b><a href=\"javascript:{index}\" /></b>]}}<u />"
                ));
            }
            source.push_str("</title></div>;\n");
            source
        },
        |source| run(&TSX, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, many elements after a plaintext",
        64,
        |n| {
            let mut source = String::from("export const A = () => <div><plaintext />");
            for index in 0..n {
                source.push_str(&format!(
                    "<b title=\"t\"><a href=\"javascript:{index}\" />{{<a href=\"javascript:{index}\" />}}</b>"
                ));
            }
            source.push_str("</div>;\n");
            source
        },
        |source| run(&TSX, source).len(),
    );
    assert_linear(
        "jsx-no-script-url, many component sites in a title",
        64,
        |n| {
            let mut source = String::from(
                "const Link = (props) => <a href={props.to}>x</a>;\nexport const A = () => <div><title><b>",
            );
            for index in 0..n {
                source.push_str(&format!("<Link to=\"javascript:{index}\" />"));
            }
            source.push_str("</b></title></div>;\n");
            source
        },
        |source| run(&JSX, source).len(),
    );
    // At 4n, below the depth a debug build's test thread overflows at (as outside a title).
    assert_linear(
        "jsx-no-script-url, a deep template in a title",
        16,
        |n| {
            let mut source = String::from("export const A = () => <div><title><i>{<b>");
            for _ in 0..n {
                source.push_str("<u>");
            }
            source.push_str("<a href=\"javascript:x\" />");
            for _ in 0..n {
                source.push_str("</u>");
            }
            source.push_str("</b>}</i></title></div>;\n");
            source
        },
        |source| run(&TSX, source).len(),
    );
}

/// #316's idea, here (an opaque module): `eval` makes the module opaque, which withdraws the
/// claims a string may break (a binding never written, a function never called, a `const`'s
/// value, the call graph that proves an element lands) and with them every report. A literal
/// written in place is not one of them: no string changes its text. Where every `eval` is given
/// an inert string (written in place; its code declares nothing, writes no name, runs no
/// `eval`: it touches no binding of the module, strict or wrapped as sloppy code), the URL is
/// reported where the element lands on claims no such string breaks
/// (`CheckCx::lands_in_export`): in the result of a function the module exports itself and no
/// code rebinds, reached from its start through no condition the facts leave undecided, in a
/// module whose body completes. The runtime half is `solid_equiv/tests/jsx_no_script_url.rs`'s
/// `an_opaque_module_still_holds_its_own_literal_url`.
#[test]
fn an_opaque_module_keeps_its_own_literal_url() {
    for (source, span) in [
        // The issue's survey: a quoted attribute, `eval` before or after.
        (
            "eval(\"\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
            "href=\"javascript:x\"",
        ),
        (
            "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"\");\n",
            "href=\"javascript:x\"",
        ),
        // A string or a template of literals in braces; an entity decoded as the transform
        // decodes it.
        (
            "eval(\"1\");\nexport const A = () => <a href={\"javascript:x\"}>x</a>;\n",
            "href={\"javascript:x\"}",
        ),
        (
            "eval(\"1\");\nexport const A = () => <a href={`javascript:x`}>x</a>;\n",
            "href={`javascript:x`}",
        ),
        (
            "eval(\"1\");\nexport const A = () => <a href={`java${\"script\"}:${`x`}`}>x</a>;\n",
            "href={`java${\"script\"}:${`x`}`}",
        ),
        (
            "eval(\"1\");\nexport const A = () => <a href=\"jav&#x09;ascript:x\">x</a>;\n",
            "href=\"jav&#x09;ascript:x\"",
        ),
        // Each export no code can rebind: a `const`, inline or by name, an anonymous default.
        (
            "eval(\"1\");\nexport default () => <div><a href=\"javascript:x\">x</a></div>;\n",
            "href=\"javascript:x\"",
        ),
        (
            "eval(\"1\");\nexport default function () { return <a href=\"javascript:x\">x</a>; }\n",
            "href=\"javascript:x\"",
        ),
        (
            "eval(\"1\");\nconst A = () => <a href=\"javascript:x\">x</a>;\nexport { A };\n",
            "href=\"javascript:x\"",
        ),
        (
            "eval(\"1\");\nconst A = function () { return <a href=\"javascript:x\">x</a>; };\nexport default A;\n",
            "href=\"javascript:x\"",
        ),
        // Strings that try to interfere while touching no binding: empty the body, write the
        // global object, in the module or in the component; a template written in place.
        (
            "export const A = () => { eval(\"document.body.textContent = ''\"); return <a href=\"javascript:x\">x</a>; };\n",
            "href=\"javascript:x\"",
        ),
        (
            "eval(\"globalThis.A = null; Object.defineProperty(globalThis, 'href', { value: '/' })\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
            "href=\"javascript:x\"",
        ),
        (
            "eval(`void 0`);\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
            "href=\"javascript:x\"",
        ),
        // What an inert string may still run: calls of a global's methods, arrows over their own
        // parameters, plain writes of a global's property, the operators that never throw.
        (
            "eval(\"document.querySelectorAll('a').forEach((a) => a.remove())\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
            "href=\"javascript:x\"",
        ),
        (
            "eval(\"'use strict'; window.x === 1 ? !document.title : typeof y, 1n, [``, { k: null }]\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
            "href=\"javascript:x\"",
        ),
        // A literal condition still folds; a local function that returns runs on the way.
        (
            "eval(\"1\");\nexport const A = () => <div>{true && <a href=\"javascript:x\">x</a>}</div>;\n",
            "href=\"javascript:x\"",
        ),
        (
            "const f = () => 1;\neval(\"1\");\nexport const A = () => { f(); return <a href=\"javascript:x\">x</a>; };\n",
            "href=\"javascript:x\"",
        ),
        // Other sinks; inserted into a raw text element itself, the client appends an element
        // (as in a module with no `eval`).
        (
            "eval(\"1\");\nexport const A = () => <form action=\"javascript:x\" />;\n",
            "action=\"javascript:x\"",
        ),
        (
            "eval(\"1\");\nexport const A = () => <div><title>{<a href=\"javascript:x\" />}</title></div>;\n",
            "href=\"javascript:x\"",
        ),
    ] {
        for setup in [&JSX, &TSX, &TYPED] {
            assert_reports(setup, source, &[span]);
        }
    }
}

/// #316's idea, here: what stays silent in an opaque module. A value that is no literal written
/// in place (a `let`, a `const`, a global, a concatenation), and an element whose landing
/// rests on a claim `eval` may break or the facts leave undecided.
#[test]
fn an_opaque_module_withdraws_what_eval_may_break() {
    for source in [
        // A function the module does not export: nothing proves it is called.
        "eval(\"1\");\nconst A = () => <a href=\"javascript:x\">x</a>;\n",
        // An `eval` given anything but an inert string written in place: a string that
        // declares (a sloppy bundle, `iife`, `cjs` or `umd`, lands its `var` in the module's
        // scope), one that writes a name (a bundler may lower the `const` to `var`), one that
        // runs `eval`, a value from elsewhere, a string that does not parse.
        "eval(\"var A = () => null\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "export const A = () => { eval(\"var href = '/'\"); return <a href=\"javascript:x\">x</a>; };\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\ntry { eval(\"A = () => null\"); } catch {}\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"eval('A = null')\");\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(location.hash);\n",
        "const code = \"\";\nexport const A = () => <a href=\"javascript:x\">x</a>;\neval(code);\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(`${\"\"}`);\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"<<\");\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval();\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"1\");\nFunction(\"A = null\")();\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"({ A } = {})\");\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"for (A in {}) ;\");\n",
        "export const A = () => <a href=\"javascript:x\">x</a>;\neval(\"(() => { A++; })()\");\n",
        // A string that certainly throws where the module runs it (review of #316's idea):
        // its code, written in place, would be proven to (a `throw`, `null`'s property, a local
        // function that always throws, a read in a binding's dead zone), or it is an early
        // error in strict code (`010`, `"\\08"`, `yield`, `delete u`, `break`, a duplicate
        // `let`, a label twice) or for any code; `undefined`'s property, `this`'s, `arguments`.
        "export const A = () => { eval(\"throw 1\"); return <a href=\"javascript:x\">x</a>; };\n",
        "eval(\"throw 1\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"null.x\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"undefined.x\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"(void 0).x\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"this.x\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"arguments\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "function f() { throw 1; }\nexport const A = () => { eval(\"f()\"); return <a href=\"javascript:x\">x</a>; };\n",
        "const f = () => { throw 1; };\neval(\"f()\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"u\");\nlet u = 1;\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"({ get a() { throw 1; } }).a\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"[1].map(() => { throw 1; })\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"document.x((a = null.x) => a)\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"new Error()\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"'a' in 1\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"1n + 1\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"010\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "export const A = () => { eval(\"010\"); return <a href=\"javascript:x\">x</a>; };\n",
        "eval(\"'\\\\08'\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"yield\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"delete u\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"break\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"let a; let a;\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"x: x: 1\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"/(/\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"super.x\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        // A `let`-held URL (a string may write it); a `const` (not followed here); a global.
        "let u = \"javascript:x\";\neval(\"u = '/'\");\nexport const A = () => <a href={u}>x</a>;\n",
        "let u = \"javascript:x\";\neval(\"1\");\nexport const A = () => <a href={u}>x</a>;\n",
        "const U = \"javascript:x\";\neval(\"1\");\nexport const A = () => <a href={U}>x</a>;\n",
        "eval(\"1\");\nexport const A = () => <a href={location.hash}>x</a>;\n",
        "eval(\"1\");\nexport const A = () => <a href={\"javascript:\" + location.hash}>x</a>;\n",
        // A component a string may rebind: a function declaration's binding is mutable, and
        // the importers read it (or its value when `export default A;` runs).
        "eval(\"A = () => null\");\nexport function A() { return <a href=\"javascript:x\">x</a>; }\n",
        "eval(\"1\");\nexport function A() { return <a href=\"javascript:x\">x</a>; }\n",
        "eval(\"1\");\nfunction A() { return <a href=\"javascript:x\">x</a>; }\nexport { A };\n",
        "eval(\"1\");\nfunction A() { return <a href=\"javascript:x\">x</a>; }\nexport default A;\n",
        "eval(\"1\");\nexport default function A() { return <a href=\"javascript:x\">x</a>; }\n",
        "eval(\"1\");\nexport let A = () => <a href=\"javascript:x\">x</a>;\n",
        // A raw text parent: the template inserted below an element whose content is text.
        "eval(\"1\");\nexport const A = () => <div><title><b>{<a href=\"javascript:x\" />}</b></title></div>;\n",
        // A component forwarding the URL: its render site and the component's sink rest on the
        // call graph, which an opaque module withdraws.
        "eval(\"1\");\nconst Link = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" />;\n",
        // A local function that always throws, on the way or in an insert of the template:
        // certain had `eval` left its binding as written, undecided otherwise.
        "const boom = () => { throw new Error(); };\neval(\"1\");\nexport const A = () => { boom(); return <a href=\"javascript:x\">x</a>; };\n",
        "function boom() { throw new Error(); }\neval(\"1\");\nexport const A = () => { boom(); return <a href=\"javascript:x\">x</a>; };\n",
        "const boom = () => { throw new Error(); };\neval(\"1\");\nexport const A = () => <main><a href=\"javascript:x\">x</a>{boom()}</main>;\n",
        "const boom = () => { throw new Error(); };\neval(\"1\");\nboom();\nexport const A = () => <a href=\"javascript:x\">x</a>;\n",
        // A module whose body never completes.
        "eval(\"1\");\nexport const A = () => <a href=\"javascript:x\">x</a>;\nthrow new Error();\n",
        // Conditions the facts leave undecided; a literal one that rules it out.
        "eval(\"1\");\nexport const A = () => <div>{location.hash ? <a href=\"javascript:x\">x</a> : null}</div>;\n",
        "eval(\"1\");\nexport const A = () => { if (location.hash) return null; return <a href=\"javascript:x\">x</a>; };\n",
        "const ON = true;\neval(\"1\");\nexport const A = () => <div>{ON && <a href=\"javascript:x\">x</a>}</div>;\n",
        "eval(\"1\");\nexport const A = () => <div>{false && <a href=\"javascript:x\">x</a>}</div>;\n",
        "import { Show } from \"solid-js\";\neval(\"1\");\nexport const A = () => <Show when={true}><a href=\"javascript:x\">x</a></Show>;\n",
        // Not in the function's result: built and dropped, held by a binding, in a callback,
        // in a nested function, a default.
        "eval(\"1\");\nexport const A = () => { const el = <a href=\"javascript:x\">x</a>; return null; };\n",
        "eval(\"1\");\nexport const A = () => { const el = <a href=\"javascript:x\">x</a>; return <p>{el}</p>; };\n",
        "eval(\"1\");\nexport const A = () => { let el = <a href=\"javascript:x\">x</a>; return <p>{el}</p>; };\n",
        "eval(\"1\");\nexport const A = () => <ul>{[1].map(() => <a href=\"javascript:x\">x</a>)}</ul>;\n",
        "eval(\"1\");\nexport const A = () => { const f = () => <a href=\"javascript:x\">x</a>; return f(); };\n",
        "eval(\"1\");\nexport const A = (el = <a href=\"javascript:x\">x</a>) => null;\n",
        // An `async` component's result is a promise; a generator's body runs as it is driven.
        "eval(\"1\");\nexport const A = async () => <a href=\"javascript:x\">x</a>;\n",
        "eval(\"1\");\nexport const A = function* () { return <a href=\"javascript:x\">x</a>; };\n",
        // At the module's top level.
        "eval(\"1\");\nexport const el = <a href=\"javascript:x\">x</a>;\n",
        // A possible classic script (no `import`, no `export`): sloppy code.
        "eval(\"1\");\nconst A = () => <a href=\"javascript:x\">x</a>;\nA();\n",
    ] {
        assert_silent(source);
    }
}

/// #374 follow-up (`solid_equiv/tests/jsx_no_script_url.rs`, `SELECT_FAMILY_AND_FOREIGN`): a
/// breakout tag in foreign content (any case; a `font` with `color` too) pops SVG or MathML in
/// the server's markup as in the client's template, so what follows is parsed as HTML (an HTML
/// `textarea` or `title`, whose `<a>` is text): the server's family is not built as written
/// either, and is not judged where the host says a server renders. A void tag only reparents
/// what follows, in the same namespace: still reported there.
#[test]
fn server_markup_after_a_breakout_is_not_reported() {
    const SPAN: &str = r#"href="javascript:x""#;
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..server.clone()
    };
    let mut failures = Vec::new();
    let mut expect = |source: &str, expected: &[&str]| {
        for render in [&server, &hydrating] {
            for setup in [&JSX, &TSX] {
                let found = run_under(setup, Some(render), source);
                if spans(source, &found) != expected {
                    failures.push(format!("expected {expected:?}: {source}"));
                }
            }
        }
    };
    for source in [
        "export const A = () => <div><svg><fONT color=\"red\" /><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
        "export const A = () => <div><svg><font color=\"red\" /><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
        "export const A = () => <div><svg><b /><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
        "export const A = () => <div><svg><bR /><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
        "export const A = () => <div><svg><dIV /><title><a href=\"javascript:x\" /></title></svg></div>;",
        "export const A = () => <div><svg><g><b /></g><textarea><a href=\"javascript:x\" /></textarea></svg></div>;",
        // Misses: the `<a>` after the breakout is HTML's, which holds the URL (an `mtext`
        // after it is an HTML element too); one before it is built as written, but the flag is
        // the family's (as on the client).
        "export const A = () => <div><math><b /><mtext><a href=\"javascript:x\" /></mtext></math></div>;",
        "export const A = () => <div><svg><b /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><a href=\"javascript:x\" /></svg><svg><b /></svg></div>;",
    ] {
        expect(source, &[]);
    }
    let void = "export const A = () => <div><svg><input /><a href=\"javascript:x\" /></svg></div>;";
    if spans(void, &run_under(&JSX, Some(&server), void)) != [SPAN] {
        failures.push(format!("expected the server's report: {void}"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #374 follow-up 1 (`solid_equiv/tests/jsx_no_script_url.rs`, `SELECT_FAMILY_AND_FOREIGN`):
/// the tree builder breaks out of foreign content at a `font` only with a `color`, `face` or
/// `size` attribute (any case). Any other `font` is SVG's or MathML's own element, and what
/// follows it is built as written: the `<a>` after it is an SVG link, a sink, on a fresh client,
/// in the server's markup and on a hydrating client. A `font` whose such attribute the client's
/// template and the server's markup may not agree on (a runtime write, a spread) is a breakout
/// in either: silent.
#[test]
fn a_font_breaks_out_only_by_its_attributes() {
    const SPAN: &str = r#"href="javascript:x""#;
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..server.clone()
    };
    let mut failures = Vec::new();
    let mut expect = |source: &str, expected: &[&str]| {
        for render in [None, Some(&server), Some(&hydrating)] {
            for setup in [&JSX, &TSX] {
                let found = run_under(setup, render, source);
                if spans(source, &found) != expected {
                    let setup = if std::ptr::eq(setup, &JSX) {
                        "jsx"
                    } else {
                        "tsx"
                    };
                    let render = render.map_or("client", |render| {
                        if std::ptr::eq(render, &hydrating) {
                            "hydrating"
                        } else {
                            "server"
                        }
                    });
                    failures.push(format!(
                        "expected {expected:?} ({setup}, {render}): {source}"
                    ));
                }
            }
        }
    };
    for source in [
        "export const A = () => <div><svg><font /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><fONT /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font id=\"f\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font>t</font><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><g><font /></g><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><math><font /><mi><a href=\"javascript:x\" /></mi></math></div>;",
    ] {
        expect(source, &[SPAN]);
    }
    for source in [
        "export const A = () => <div><svg><font color=\"red\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font COLOR=\"red\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><fONT fAcE=\"x\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font size=\"1\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font size /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font size={1} /><a href=\"javascript:x\" /></svg></div>;",
        // Written at runtime: absent from the client's template, in the server's markup.
        "export const A = (p) => <div><svg><font color={p.c} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font color={undefined} /><a href=\"javascript:x\" /></svg></div>;",
        // A spread's keys are not known; a namespaced form.
        "export const A = (p) => <div><svg><font {...p} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font prop:color={p.c} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><math><font face=\"x\" /><mi><a href=\"javascript:x\" /></mi></math></div>;",
    ] {
        expect(source, &[]);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #374 follow-up 3: both compilers write a literal raw only directly in a `script` or `style`
/// spelled in lower case; in `sCRIPT` or `sTYLE` they escape it, as in any other element (ours
/// and the official 2.0.3, SSR and hydratable SSR: `<sCRIPT>&lt;/title></sCRIPT>`). So
/// `inserted_into_text`'s `escaped` matches the tag case-sensitively: a literal `</title>` in
/// a `sCRIPT` inside a `title` does not end the title's text. (The case cannot change a report
/// today: a `script` in any case, or a `style` with content, already leaves the server's markup
/// unknown, the render facts' raw server HTML. This pins it if that ever narrows.)
#[test]
fn a_literal_in_a_script_in_another_case_is_escaped() {
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..server.clone()
    };
    let mut failures = Vec::new();
    for tag in ["script", "sCRIPT", "style", "sTYLE"] {
        let source = format!(
            "export const A = () => <div><title><b><{tag}>{{\"</title>\"}}</{tag}>{{<i><a href=\"javascript:x\" /></i>}}</b></title></div>;"
        );
        for render in [None, Some(&server), Some(&hydrating)] {
            for setup in [&JSX, &TSX] {
                if !run_under(setup, render, &source).is_empty() {
                    failures.push(format!("expected silent ({render:?}): {source}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #374 follow-up: the HTML parser lowercases tag names (an element's tag starts lowercase in
/// JSX, and the compilers write it as written): `sVG` opens SVG (an SVG `iframe` has no URL
/// sink), `pLAINTEXT`, `tEXTAREA` and `tITLE` read their content as text, a `fORM` in a form (or
/// a `form` in a `fORM`) makes no element (`solid_equiv`'s `SELECT_FAMILY_AND_FOREIGN`, the
/// Chromium and parse5 probes).
#[test]
fn a_tag_name_in_any_case_is_the_parser_s() {
    const SPAN: &str = r#"href="javascript:x""#;
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..server.clone()
    };
    let mut failures = Vec::new();
    for source in [
        "export const A = () => <sVG><iframe src=\"javascript:x\" /></sVG>;",
        "export const A = () => <div><sVG><b /><textarea><a href=\"javascript:x\" /></textarea></sVG></div>;",
        "export const A = () => <div><pLAINTEXT /><a href=\"javascript:x\" /></div>;",
        "export const A = () => <div><tEXTAREA><a href=\"javascript:x\" /></tEXTAREA></div>;",
        "export const A = () => <div><tITLE><b>{<a href=\"javascript:x\" />}</b></tITLE></div>;",
        "export const A = () => <div><form><fORM action=\"javascript:x\" /></form></div>;",
        "export const A = () => <div><fORM><form action=\"javascript:x\" /></fORM></div>;",
        "export const A = () => <div><select><oPTION><a href=\"javascript:x\" /></oPTION></select></div>;",
        "export const A = () => <div><sELECT><b><a href=\"javascript:x\" /></b></sELECT></div>;",
    ] {
        for render in [None, Some(&server), Some(&hydrating)] {
            for setup in [&JSX, &TSX] {
                if !run_under(setup, render, source).is_empty() {
                    failures.push(format!("expected silent: {source}"));
                }
            }
        }
    }
    // Still reported: an `oPTION` outside a select keeps its elements; `mATH`'s `mi` is a
    // text integration point, whose `<a>` is HTML's.
    for source in [
        "export const A = () => <div><oPTION><a href=\"javascript:x\" /></oPTION></div>;",
        "export const A = () => <div><mATH><mi><a href=\"javascript:x\" /></mi></mATH></div>;",
    ] {
        if reported(&JSX, source) != [SPAN] {
            failures.push(format!("expected reported: {source}"));
        }
    }
    // A template rooted at `sVG` is SVG (`root_namespace`), as one rooted at `svg`: its `<a>`'s
    // `href`, and its XLink `xlink:href` in a file TypeScript does not check (the review's
    // probe: newly reported with the root's namespace, `SELECT_FAMILY_AND_FOREIGN`).
    for (source, span) in [
        (
            "export const A = () => <sVG><a href=\"javascript:x\" /></sVG>;",
            SPAN,
        ),
        (
            "export const A = () => <sVG><a xlink:href=\"javascript:x\" /></sVG>;",
            r#"xlink:href="javascript:x""#,
        ),
    ] {
        for render in [None, Some(&server), Some(&hydrating)] {
            if spans(source, &run_under(&JSX, render, source)) != [span] {
                failures.push(format!("expected reported: {source}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Review of #374 follow-up 1: the tree builder compares a `font`'s attribute names after the
/// tokenizer lowers ASCII only (Chromium and parse5 agree): `ſize`, `fontSize` and `color:x` are
/// not `size`/`color`, so the `font` stays foreign and the `<a>` after it is a sink. A name that
/// may be written as `color` some other way (any `prefix:color`, a removed form, a spread, even
/// of a known object) stays a breakout: silent. The compilers add no attribute of these names
/// (`$ServerOnly`, `class`/`style`, `ref`, an event, `textContent`, `children`: probed against
/// the official 2.0.3 plugin, DOM, SSR, hydratable).
#[test]
fn a_font_attribute_name_breaks_out_only_as_written() {
    let server = RenderConfig {
        server_render: Known::Known(true),
        ..dom_render()
    };
    let hydrating = RenderConfig {
        hydratable: Known::Known(true),
        ..server.clone()
    };
    let mut failures = Vec::new();
    let reported = [
        "export const A = () => <div><svg><font ſize=\"1\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font fontSize=\"1\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font color:x=\"1\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font $ServerOnly /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font class={p.c} style={p.s} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font onColor={p.f} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font oncolor=\"x\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font textContent={p.t} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font children=\"x\" /><a href=\"javascript:x\" /></svg></div>;",
    ];
    let silent = [
        "export const A = () => <div><svg><font x:color=\"1\" /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font {...{}} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font {...{ color: \"r\" }} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font bool:color={p.b} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font attr:face={p.b} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = (p) => <div><svg><font use:size={p.b} /><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font><font color=\"r\" /></font><a href=\"javascript:x\" /></svg></div>;",
        "export const A = () => <div><svg><font><b /></font><a href=\"javascript:x\" /></svg></div>;",
    ];
    for (sources, expected) in [(&reported[..], 1), (&silent[..], 0)] {
        for source in sources {
            for render in [None, Some(&server), Some(&hydrating)] {
                for setup in [&JSX, &TSX] {
                    let found = run_under(setup, render, source).len();
                    if found != expected {
                        failures.push(format!(
                            "expected {expected}, found {found} ({render:?}): {source}"
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
