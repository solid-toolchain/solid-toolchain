//! `solid/no-boolean-enumerated-attribute`: a boolean on `draggable` where what Solid 2.0.4
//! prints leaves the element in the other state, decided from the constants, the render facts'
//! writers, the printed text (`effective::print`), the mode facts and TypeScript's verdict on
//! the attribute (`Ask::Rejected`). The runtime premises (Solid 2.0.4 in the DOM, SSR and
//! hydration, `el.draggable` read in jsdom) are `solid_equiv/tests/no_boolean_enumerated_attribute.rs`.

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;
use support::{BUILT_INS, dom_render, spans};

const RULE: &str = "solid/no-boolean-enumerated-attribute";

#[derive(Clone)]
struct Setup {
    dialect: SourceType,
    programs: TypeScope,
    generate: Option<OutputMode>,
    /// The type layer's answer to "does TypeScript accept the attribute" (`None`: no layer).
    accepted: Option<Answer>,
    /// The host's `hydratable`.
    hydratable: Known<bool>,
    /// The host attests one build, the client's (`serverRender: false`).
    one_build: bool,
    /// What the host read of the program (`Host::program`): `None`, no root; `Some("")`, a
    /// program with nothing but the module (the style picture known); `Some(css)`, one with
    /// that stylesheet.
    styles: Option<&'static str>,
}

const JSX: Setup = Setup {
    dialect: SourceType::jsx(),
    programs: TypeScope::Unchecked,
    generate: Some(OutputMode::Dom),
    accepted: None,
    hydratable: Known::Known(false),
    one_build: false,
    styles: Some(""),
};

const TSX: Setup = Setup {
    dialect: SourceType::tsx(),
    programs: TypeScope::Unknown,
    generate: Some(OutputMode::Dom),
    accepted: None,
    hydratable: Known::Known(false),
    one_build: false,
    styles: Some(""),
};

/// What the rule asks TypeScript about the attribute (sol-pr22-r2 B3).
const REJECTED: [u32; 8] = [2322, 2352, 2365, 2367, 2839, 2845, 2872, 2873];

fn run(setup: &Setup, source: &str) -> (Vec<Diagnostic>, usize) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, setup.dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = match setup.generate.clone() {
        Some(mode) if setup.one_build => RenderConfig {
            generate: Known::Known(mode),
            hydratable: setup.hydratable.clone(),
            server_render: Known::Known(false),
            build: Ok(Build::Client),
            ..dom_render()
        },
        Some(mode) => RenderConfig {
            generate: Known::Known(mode),
            hydratable: setup.hydratable.clone(),
            ..dom_render()
        },
        None => RenderConfig::UNKNOWN,
    };
    let program = setup.styles.map(|text| {
        let mut program = solid_semantic::program::ProgramScan::bare("/app");
        match solid_semantic::program::stylesheet_rules(text, &|_| false) {
            Ok(rules) => program.rules = rules,
            Err(why) => program.styles_unknown = Some(why),
        }
        program.images = vec!["/app/public/logo.png".into(), "/app/src/logo.png".into()];
        program
    });
    let options = AnalysisOptions {
        built_ins: &built_ins,
        universal: setup.generate == Some(OutputMode::Universal),
        host: Host {
            programs: setup.programs,
            render: &render,
            program: program.as_ref(),
            module_path: Some("/app/src/view.jsx"),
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
    let asked = checked.pending.len();
    for case in &checked.pending {
        let resolved = case.resolve(|question| {
            let text = &source[question.span.start as usize..question.span.end as usize];
            assert!(
                ["draggable", "aria-", "spellcheck"]
                    .iter()
                    .any(|name| text.starts_with(name)),
                "asked at {text:?}"
            );
            match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), REJECTED);
                    match setup.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                other => panic!("asked {other:?}"),
            }
        });
        diagnostics.extend(resolved.iter().cloned());
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    (diagnostics, asked)
}

const PRELUDE: &str = r#"import { createSignal } from "solid-js";
import { isServer } from "@solidjs/web";
const [c] = createSignal(false);
const YES = true;
const NO = false;
"#;

fn module(jsx: &str) -> String {
    format!("{PRELUDE}export const App = (props) => {jsx};\n")
}

fn reported_in(setup: &Setup, jsx: &str) -> Vec<String> {
    let source = module(jsx);
    let (diagnostics, _) = run(setup, &source);
    for diagnostic in &diagnostics {
        assert!(diagnostic.suggestions.is_empty(), "no fix: {jsx}");
    }
    spans(&source, &diagnostics)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn reported(jsx: &str, expected: &[&str]) {
    assert_eq!(reported_in(&JSX, jsx), expected, "{jsx}");
}

fn silent(jsx: &str) {
    reported(jsx, &[]);
}

#[test]
fn true_on_elements_not_draggable_by_default() {
    for (jsx, span) in [
        ("<div draggable>x</div>", "draggable"),
        ("<div draggable={true}>x</div>", "draggable={true}"),
        ("<li draggable={YES}>x</li>", "draggable={YES}"),
        ("<span draggable={!0}>x</span>", "draggable={!0}"),
        ("<p draggable={1 < 2}>x</p>", "draggable={1 < 2}"),
        ("<ul><li draggable>a</li></ul>", "draggable"),
        ("<div><div><b draggable>a</b></div></div>", "draggable"),
    ] {
        reported(jsx, &[span]);
    }
}

#[test]
fn false_on_img() {
    reported(
        "<img src=\"/logo.png\" draggable={false} />",
        &["draggable={false}"],
    );
    reported(
        "<img src=\"/logo.png\" draggable={NO} />",
        &["draggable={NO}"],
    );
}

#[test]
fn states_that_agree_are_silent() {
    for jsx in [
        // `auto` is not draggable: the same as `false`.
        "<div draggable={false}>x</div>",
        "<div draggable={NO}>x</div>",
        // `auto` on an `<img>` is draggable: the same as `true`.
        "<img src=\"/logo.png\" draggable />",
        "<img src=\"/logo.png\" draggable={true} />",
        "<embed draggable />",
        // Keywords.
        "<div draggable=\"true\">x</div>",
        "<img src=\"/logo.png\" draggable=\"false\" />",
        "<div draggable={\"true\"}>x</div>",
    ] {
        silent(jsx);
    }
}

#[test]
fn values_not_proven_silent() {
    for jsx in [
        "<div draggable={c()}>x</div>",
        "<div draggable={props.d}>x</div>",
        "<div draggable={c() ? true : \"true\"}>x</div>",
        "<div draggable={isServer && !isServer ? true : \"true\"}>x</div>",
        "<div draggable={isServer}>x</div>",
        "<img src=\"/logo.png\" draggable={c() && false} />",
        // A fold through a built-in a program may replace.
        "<div draggable={Boolean(1)}>x</div>",
        "<div draggable={String(true) === \"true\"}>x</div>",
    ] {
        silent(jsx);
    }
}

/// A `.jsx` file with no `import` or `export` is a module once Solid compiles it
/// (`solid_semantic::script::compiled_module`), but not where the script grammar the file was
/// parsed with reads it apart from the module grammar the compile reads (`read_apart`): there
/// the constants claim nothing.
#[test]
fn a_script_the_module_grammar_reads_apart_is_silent() {
    let setup = |path: &str| Setup {
        // A `.js` path parsed with JSX, as a tool may do it.
        dialect: SourceType::from_path(path).unwrap().with_jsx(true),
        // A `.tsx` file's report waits for TypeScript's answer: it accepts the attribute.
        accepted: Some(Answer::Yes),
        ..JSX
    };
    let count = |path: &str, source: &str| run(&setup(path), source).0.len();
    let plain = "let y = 1; const on = false;\nconst v = <img src=\"/logo.png\" draggable={on} />;";
    // The premise holds: reported.
    assert_eq!(count("drag.jsx", plain), 1);
    assert_eq!(count("drag.tsx", plain), 1);
    // Not a `.jsx`/`.tsx` file: Solid's plugin does not compile it by default.
    assert_eq!(count("drag.js", plain), 0);
    for source in [
        // Babel reads `false < !--y ? "true" : 0`, and renders `draggable="true"`.
        "let y = 1; const on = false\n<!--y ? \"true\" : 0; const v = <img src=\"/logo.png\" draggable={on} />;",
        // `-->` at the start of a line: a comment in a script, a syntax error in a module.
        "const on = false;\n--> y\nconst v = <img src=\"/logo.png\" draggable={on} />;",
        // `await` an identifier in a script, a top-level `await` in a module.
        "const on = false;\nconst t = await + \"\";\nconst v = <img src=\"/logo.png\" draggable={on} />;",
    ] {
        assert_eq!(count("drag2.jsx", source), 0, "{source}");
    }
}

#[test]
fn types_prove_nothing() {
    // A type proves nothing of the value, even where TypeScript accepts the attribute.
    let accepted = Setup {
        accepted: Some(Answer::Yes),
        ..TSX
    };
    for jsx in [
        "<div draggable={props.d as true}>x</div>",
        "<div draggable={(props.d as any) satisfies boolean}>x</div>",
        "<div draggable={props.d!}>x</div>",
    ] {
        assert!(reported_in(&accepted, jsx).is_empty(), "{jsx}");
    }
}

#[test]
fn elements_not_checked() {
    for jsx in [
        // Not breakout tags: their namespace or `auto` state depends on where they are.
        "<a href=\"/\" draggable>x</a>",
        "<a HREF=\"/\" draggable>x</a>",
        "<button draggable>x</button>",
        "<svg><g draggable>x</g></svg>",
        "<svg><path draggable>x</path></svg>",
        "<math><mi draggable>x</mi></math>",
        // An HTML element in foreign content: the parser may rebuild the family.
        "<svg><div draggable>x</div></svg>",
        // Custom elements and components.
        "<my-el draggable />",
        "<div is=\"my-el\" draggable>x</div>",
        "<Box draggable />",
        // Something else may write the attribute.
        "<div {...props} draggable>x</div>",
        "<div draggable {...props}>x</div>",
        "<div ref={props.r} draggable>x</div>",
        "<div draggable prop:draggable={true}>x</div>",
        "<div Draggable draggable>x</div>",
        // Not built as written: dropped in a `<textarea>` (which the compile refuses) or after
        // its `value`, in a `<select>`'s `<option>`, replaced by `innerHTML`, inert in a
        // `<template>`, text in a `<noscript>`.
        "<textarea><div draggable>x</div></textarea>",
        "<textarea value=\"ok\"><div draggable>x</div></textarea>",
        "<select><option><b draggable>x</b></option></select>",
        "<div innerHTML={props.h}><b draggable>x</b></div>",
        "<template><b draggable>x</b></template>",
        "<noscript><b draggable>x</b></noscript>",
        // An ancestor's spread may hold content that replaces it; a client property that may
        // replace children makes the family's tree unknown.
        "<div {...props}><b draggable>x</b></div>",
        "<div><select prop:length={0} /><b draggable>x</b></div>",
        // Another spelling.
        "<div Draggable />",
        "<div attr:draggable>x</div>",
    ] {
        silent(jsx);
    }
}

/// #85 item 4: a `ref`, a spread or a custom element elsewhere in the module runs code at
/// mount, which may change the tree afterwards as any later code may; the rule asks the tree as
/// the client builds it (`Render::built_as_written`), and the writers per cause in each mode
/// (C8: the raw server HTML a spread or a custom element makes is no reason). The element's
/// own `ref` or spread is a writer of the attribute, and an ancestor's `ref` or spread a writer
/// of its content: still silent.
#[test]
fn code_at_mount_elsewhere_is_not_asked() {
    for (jsx, span) in [
        (
            "<div><i ref={props.r} /><b draggable>x</b></div>",
            "draggable",
        ),
        ("<div><my-el /><b draggable>x</b></div>", "draggable"),
        ("<div><i {...props} /><b draggable>x</b></div>", "draggable"),
        // Raw server HTML elsewhere (`MARKUP_RAW`) may keep the element from being built, never
        // give it another value.
        // (A `spellcheck` there: a module writing HTML may write a stylesheet, and the
        // `draggable` report needs the style picture known.)
        (
            "<div><i innerHTML={props.h} /><input spellcheck={false} /></div>",
            "spellcheck={false}",
        ),
        (
            "<div><script>{\"x\"}</script><b draggable>x</b></div>",
            "draggable",
        ),
        (
            "<div><b is=\"my-b\" /><b draggable>x</b></div>",
            "draggable",
        ),
        (
            "<div><i ref={(el) => el.parentNode.querySelector(\"input\").setAttribute(\"spellcheck\", \"true\")} /><input spellcheck={false} /></div>",
            "spellcheck={false}",
        ),
        (
            "<><i ref={props.r} /><img src=\"/logo.png\" draggable={false} /></>",
            "draggable={false}",
        ),
    ] {
        reported(jsx, &[span]);
    }
    for jsx in [
        // An ancestor's own `ref` may write its content (`REF_MAY_WRITE`), which its JSX
        // children then are not.
        "<div ref={props.r}><b draggable>x</b></div>",
        "<div ref={props.r}><b draggable ref={props.s}>x</b></div>",
        "<div><i ref={props.r} /><b {...props} draggable>x</b></div>",
        "<div {...props}><i ref={props.r} /><b draggable>x</b></div>",
        "<div><i ref={props.r} /><select><option><b draggable>x</b></option></select></div>",
        "<div><i ref={props.r} /><template><b draggable>x</b></template></div>",
        "<div><i ref={props.r} /><div innerHTML={props.h}><b draggable>x</b></div></div>",
    ] {
        silent(jsx);
    }
}

#[test]
fn builds_that_never_render_it() {
    let source = format!(
        "{PRELUDE}export const App = () => {{ if (true) return null; return <div draggable>x</div>; }};\n"
    );
    assert!(run(&JSX, &source).0.is_empty());
    let source = format!(
        "{PRELUDE}function unused() {{ return <div draggable>x</div>; }}\nexport const App = () => null;\n"
    );
    assert!(run(&JSX, &source).0.is_empty());
}

#[test]
fn universal_renderers_silent() {
    let setup = Setup {
        generate: Some(OutputMode::Universal),
        ..JSX
    };
    assert!(reported_in(&setup, "<div draggable>x</div>").is_empty());
}

#[test]
fn typescript() {
    // `true` is TS2322 under Solid 2.0.4's types: never reported without the layer's answer.
    assert!(reported_in(&TSX, "<div draggable>x</div>").is_empty());
    let accepted = Setup {
        accepted: Some(Answer::Yes),
        ..TSX
    };
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    assert_eq!(
        reported_in(&accepted, "<div draggable>x</div>"),
        ["draggable"]
    );
    assert!(reported_in(&rejected, "<div draggable>x</div>").is_empty());
    // `false` written in place goes through the gate too: a project's JSX types may reject it
    // (sol-pr22-r2 B3, `draggable?: "true" | "false"`), and nothing is reported without the
    // layer's answer.
    assert!(reported_in(&TSX, "<img src=\"/logo.png\" draggable={false} />").is_empty());
    assert!(reported_in(&rejected, "<img src=\"/logo.png\" draggable={false} />").is_empty());
    assert_eq!(
        reported_in(&accepted, "<img src=\"/logo.png\" draggable={false} />"),
        ["draggable={false}"]
    );
    // sol-pr22-r2 B3: TS2367 (`1 === 2`) and TS2352 (`false as "false"`) in the attribute are
    // among the codes asked (`REJECTED`, asserted in `run`): a rejected answer is silent.
    for jsx in [
        "<img src=\"/logo.png\" draggable={1 === 2 ? \"true\" : false} />",
        "<img src=\"/logo.png\" draggable={(false as \"false\")} />",
    ] {
        assert!(reported_in(&TSX, jsx).is_empty(), "{jsx}");
        assert!(reported_in(&rejected, jsx).is_empty(), "{jsx}");
    }
    // A `false` through a binding goes through the gate.
    assert!(reported_in(&TSX, "<img src=\"/logo.png\" draggable={NO} />").is_empty());
    assert_eq!(
        reported_in(&accepted, "<img src=\"/logo.png\" draggable={NO} />"),
        ["draggable={NO}"]
    );
    // Pragmas: the last leading directive is TypeScript's (the coverage fact).
    let source = format!(
        "// @ts-nocheck\n// @ts-check\n{PRELUDE}export const App = () => <div draggable>x</div>;\n"
    );
    let js = Setup {
        programs: TypeScope::Unknown,
        ..JSX
    };
    assert!(run(&js, &source).0.is_empty());
    // sol-pr22 P1: TypeScript reads the last leading directive, its name in any case, and
    // only a `//` comment; a directive after a statement is none.
    for (pragmas, reported) in [
        ("// @ts-nocheck\n", 1),
        ("// @TS-NOCHECK\n", 1),
        ("// @ts-nocheck\n// @ts-check\n", 0),
        ("/* @ts-nocheck */\n", 0),
        ("// @ts-nocheck-typo\n", 0),
        ("\"use strict\";\n// @ts-nocheck\n", 0),
    ] {
        let source =
            format!("{pragmas}{PRELUDE}export const App = () => <div draggable>x</div>;\n");
        assert_eq!(run(&TSX, &source).0.len(), reported, "{pragmas}");
    }
}

#[test]
fn hydration() {
    // sol-pr22-r2 B1: a hydrating client adopts the server's element, which another branch may
    // have printed with the keyword: silent unless the host says nothing hydrates.
    let source = "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <div id=\"t\" draggable>Drag target</div>\n  : <div id=\"t\" draggable=\"true\">Drag target</div>;\n";
    let inverse = "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <img src=\"/logo.png\" draggable={false} />\n  : <img src=\"/logo.png\" draggable=\"false\" />;\n";
    // Review-a B1 (twin `hydration-check.mjs`): the server renders `Server`, the client
    // `Client` at the same place; the hydrated `<img>` keeps the server's `draggable="false"`.
    let split = "import { isServer } from \"@solidjs/web\";\nexport function Client() { return <img src=\"/logo.png\" id=\"split\" draggable={false} />; }\nexport function Server() { return <img src=\"/logo.png\" id=\"split\" draggable=\"false\" />; }\nexport const Split = isServer ? Server : Client;\n";
    let plain = |jsx: &str| {
        format!(
            "import {{ createSignal }} from \"solid-js\";\nconst [c] = createSignal(false);\nexport const App = (props) => {jsx};\n"
        )
    };
    for hydratable in [Known::Known(true), Known::Unknown] {
        let setup = Setup {
            dialect: SourceType::tsx(),
            hydratable: hydratable.clone(),
            ..JSX
        };
        assert!(run(&setup, source).0.is_empty());
        assert!(run(&setup, inverse).0.is_empty());
        let setup = Setup {
            hydratable: hydratable.clone(),
            ..JSX
        };
        assert!(run(&setup, split).0.is_empty(), "{hydratable:?}");
        // The element's JSX runs whenever its function does, on the server and the client,
        // and no module of the program branches on the build (`ProgramScan::builds_agree`):
        // the server prints this element, the client adopts it (lane A's TRUE rows in apps
        // that render on the server).
        for (jsx, span) in [
            ("<div draggable>x</div>", "draggable"),
            (
                "<section><label><input spellcheck={false} /></label></section>",
                "spellcheck={false}",
            ),
        ] {
            let source = plain(jsx);
            assert_eq!(
                spans(&source, &run(&setup, &source).0),
                [span],
                "{hydratable:?}"
            );
            // A module naming a build branch, this one or another (`isServer`,
            // `typeof window`, `import.meta.env.SSR`): the server may print another tree.
            for branch in [
                "import { isServer } from \"@solidjs/web\";\n",
                "const browser = typeof window !== \"undefined\";\n",
                "const ssr = import.meta.env.SSR;\n",
            ] {
                let source = format!("{branch}{}", plain(jsx));
                assert!(run(&setup, &source).0.is_empty(), "{branch}");
            }
            let mut elsewhere = Setup { ..setup.clone() };
            elsewhere.styles = None;
            assert!(
                run(&elsewhere, &source).0.is_empty(),
                "no root read: whether the builds agree is unknown"
            );
        }
        // A condition or a component between them: what the server printed there is not known.
        for jsx in [
            "<div>{c() && <div draggable>x</div>}</div>",
            "<div>{c() ? <img src=\"/logo.png\" draggable={false} /> : null}</div>",
            "<Card><div draggable>x</div></Card>",
        ] {
            assert!(
                run(&setup, &plain(jsx)).0.is_empty(),
                "{hydratable:?} {jsx}"
            );
        }
    }
    let off = Setup {
        dialect: SourceType::tsx(),
        ..JSX
    };
    assert_eq!(run(&off, source).0.len(), 1);
    assert_eq!(run(&off, inverse).0.len(), 1);
}

#[test]
fn messages_state_the_printed_value() {
    // sol-pr22-r2 B2: the report says only what Solid prints, and claims no drag of its own.
    for (jsx, keyword) in [
        ("<div draggable>x</div>", "\"true\""),
        ("<img src=\"/logo.png\" draggable={false} />", "\"false\""),
    ] {
        let source = module(jsx);
        let (diagnostics, _) = run(&JSX, &source);
        assert_eq!(diagnostics.len(), 1, "{jsx}");
        let message = &diagnostics[0].message;
        assert!(
            message.contains("not a `draggable` keyword")
                || message.contains("no `draggable` keyword"),
            "{message}"
        );
        assert!(
            message.contains(&format!("write `draggable={keyword}`")),
            "{message}"
        );
        assert!(
            !message.contains("drag ")
                && !message.contains("draggable.")
                && !message.contains("auto"),
            "{message}"
        );
    }
}

#[test]
fn eslint_plugin_cases() {
    // eslint-plugin-solid 0.20.1's cases for the rule: what it reports by name, and what the
    // state makes of it here.
    reported("<div draggable={true}>x</div>", &["draggable={true}"]);
    reported("<div draggable>x</div>", &["draggable"]);
    silent("<div draggable={false}>x</div>");
    // Not a text field: what an ancestor's `false` turns off is its descendants', which no
    // fact here follows.
    silent("<div spellcheck={false} />");
    // `""` is the true state's empty value default.
    silent("<div contenteditable={true} />");
    silent("<textarea spellcheck={true} />");
    // Lane A's proven cases (eslint-plugin-solid's invalid #1, #6 to #9; twins under the
    // evaluation's twins/C2/).
    reported("<textarea spellcheck={false} />", &["spellcheck={false}"]);
    reported("<input spellcheck={false} />", &["spellcheck={false}"]);
    reported(
        "<button aria-expanded={false} />",
        &["aria-expanded={false}"],
    );
    reported("<div aria-hidden={true} />", &["aria-hidden={true}"]);
    reported(
        "<button aria-pressed={c() > 0} />",
        &["aria-pressed={c() > 0}"],
    );
    reported("<div draggable={!c()}>x</div>", &["draggable={!c()}"]);
    // Its valid cases.
    for jsx in [
        "<div draggable=\"true\">x</div>",
        "<div draggable=\"false\">x</div>",
        "<span aria-expanded=\"false\" />",
        "<p translate=\"no\" />",
        "<div draggable={c()}>x</div>",
        "<button aria-pressed={c()} />",
        "<button aria-expanded={c() ? \"true\" : \"false\"} />",
        "<div contenteditable />",
        "<p translate />",
        "<input disabled={true} />",
        "<input readonly={false} />",
        "<button aria-disabled={false} />",
        "<div aria-busy={c()} />",
        "<Toggle draggable={false} aria-expanded={false} />",
    ] {
        silent(jsx);
    }
}

#[test]
fn linear() {
    assert_linear(
        "no-boolean-enumerated-attribute: draggable elements",
        1_000,
        |n| {
            let elements: String = (0..n)
                .map(|i| match i % 3 {
                    0 => "<li draggable>x</li>".to_owned(),
                    1 => "<img src=\"/logo.png\" draggable={false} />".to_owned(),
                    _ => format!("<li draggable={{props.d{i}}}>x</li>"),
                })
                .collect();
            module(&format!("<ul>{elements}</ul>"))
        },
        |source| run(&JSX, source).0.len(),
    );
}

/// A server function that writes (a local of its own, or module state) leaves the mode facts
/// outside its body as they are: a condition on runtime data there stays one (`CheckCx::reach`
/// reads the body apart, with the module's entanglement as the mode facts find it; review of
/// fact C's `CheckCx::reach`).
#[test]
fn a_server_function_that_writes_changes_nothing_outside_its_body() {
    let jsx = "(props.on ? <div draggable={true}>x</div> : null)";
    for after in [
        "",
        "export async function save() { \"use server\"; return 1; }\n",
        "export async function save() { \"use server\"; let n = 0; n++; return n; }\n",
        "let saved = 0;\nexport async function save() { \"use server\"; saved++; return saved; }\n",
        "export function make() { return async () => { \"use server\"; let n = 0; n += 1; return n; }; }\n",
    ] {
        let source = format!("{}{after}", module(jsx));
        let (diagnostics, _) = run(&JSX, &source);
        assert_eq!(
            spans(&source, &diagnostics),
            ["draggable={true}"],
            "{source}"
        );
    }
}

/// Recall round: an element written in this module inside a component's JSX children or props
/// (imported or not, the component unread) is reported: its attribute is the one written
/// wherever the component renders it (`Render::built_where_placed`: the template read from its
/// own root down, which the client clones as written and the component inserts through the
/// DOM). What the rule asks elsewhere still holds there: the parser's drops within that
/// template, the element's own writers, a value proven, a build that may render it, nothing
/// hydrating.
#[test]
fn inside_components_children_and_props() {
    let module = |jsx: &str| {
        format!(
            "{PRELUDE}import {{ Card }} from \"./card\";\nimport {{ Show }} from \"solid-js\";\nfunction Local(p) {{ return <b>{{p.children}}</b>; }}\nexport const App = (props) => {jsx};\n"
        )
    };
    for (jsx, span) in [
        ("<Card><div draggable>x</div></Card>", "draggable"),
        ("<Card header={<div draggable>x</div>} />", "draggable"),
        (
            "<Card><ul><li draggable={YES}>a</li></ul></Card>",
            "draggable={YES}",
        ),
        (
            "<Card><img src=\"/logo.png\" draggable={false} /></Card>",
            "draggable={false}",
        ),
        ("<Local><div draggable>x</div></Local>", "draggable"),
        (
            "<div><Card><span draggable>x</span></Card></div>",
            "draggable",
        ),
        ("<Card><Card><p draggable>x</p></Card></Card>", "draggable"),
        // Review: inserted where an element renders (the parser's rearranging aside: the
        // client inserts through the DOM, the server's foster parenting keeps the element).
        ("<p><Card><div draggable>x</div></Card></p>", "draggable"),
        (
            "<table><Card><div draggable>x</div></Card></table>",
            "draggable",
        ),
        (
            "<ul><For each={props.l}>{(i) => <li draggable>item {i}</li>}</For></ul>",
            "draggable",
        ),
        ("<Card>{c() && <b draggable>x</b>}</Card>", "draggable"),
        (
            "<Show when={c()}><div draggable>x</div></Show>",
            "draggable",
        ),
        ("<div>{c() && <b draggable>x</b>}</div>", "draggable"),
        (
            "<Card><div autocorrect={false} /></Card>",
            "autocorrect={false}",
        ),
    ] {
        let source = module(jsx);
        let (diagnostics, _) = run(&JSX, &source);
        assert_eq!(spans(&source, &diagnostics), [span], "{jsx}");
    }
    for jsx in [
        // Not built as written within the template.
        "<Card><select><option><b draggable>x</b></option></select></Card>",
        "<Card><template><b draggable>x</b></template></Card>",
        "<Card><noscript><b draggable>x</b></noscript></Card>",
        "<Card><div innerHTML={props.h}><b draggable>x</b></div></Card>",
        "<Card><div {...props}><b draggable>x</b></div></Card>",
        // Something else on the element may write it.
        "<Card><div {...props} draggable>x</div></Card>",
        "<Card><div ref={props.r} draggable>x</div></Card>",
        // A value not proven; the states agree.
        "<Card><div draggable={c()}>x</div></Card>",
        "<Card><div draggable={false}>x</div></Card>",
        "<Card><img src=\"/logo.png\" draggable /></Card>",
        // The component's own prop, not an element's attribute.
        "<Card draggable />",
        // Review: inserted where it may not render as built, as an element written there
        // would not be (an inert `<template>`, a `<noscript>`, a classic `<select>`, SVG
        // content, a custom element that may not slot it, an ancestor's spread, `ref` or
        // content writer), through a component, a conditional or a `<Show>`.
        "<template><Card><div draggable>x</div></Card></template>",
        "<template>{c() && <b draggable>x</b>}</template>",
        "<template><Show when={c()}><div draggable>x</div></Show></template>",
        "<noscript><Card><div draggable>x</div></Card></noscript>",
        "<select><Card><li draggable>x</li></Card></select>",
        "<select>{c() && <li draggable>x</li>}</select>",
        "<select><Show when={c()}><li draggable>x</li></Show></select>",
        "<select><option>{c() && <b draggable>x</b>}</option></select>",
        "<svg>{c() && <div draggable>x</div>}</svg>",
        "<svg><g>{c() && <div draggable>x</div>}</g></svg>",
        "<svg>{c() && <g>{c() && <div draggable>x</div>}</g>}</svg>",
        "<svg><Card><div draggable>x</div></Card></svg>",
        "<my-el><Card><div draggable>x</div></Card></my-el>",
        "<my-el>{c() && <b draggable>x</b>}</my-el>",
        "<div {...props}><Card><div draggable>x</div></Card></div>",
        "<div {...props}>{c() && <b draggable>x</b>}</div>",
        "<div ref={props.r}><Card><div draggable>x</div></Card></div>",
        "<div ref={props.r}>{c() && <b draggable>x</b>}</div>",
        "<div textContent={props.t}><Card><b draggable>x</b></Card></div>",
        "<div textContent={props.t}>{c() && <b draggable>x</b>}</div>",
        "<Card><template><Card><b draggable>x</b></Card></template></Card>",
    ] {
        let source = module(jsx);
        assert!(run(&JSX, &source).0.is_empty(), "{jsx}");
    }
    // Where the project may hydrate (a component between: what the server printed there is not
    // known), or no build renders it: silent.
    let source = module("<Card><div draggable>x</div></Card>");
    for hydratable in [Known::Known(true), Known::Unknown] {
        let setup = Setup { hydratable, ..JSX };
        assert!(run(&setup, &source).0.is_empty());
    }
    let source = format!(
        "{PRELUDE}import {{ Card }} from \"./card\";\nexport const App = () => {{ if (true) return null; return <Card><div draggable>x</div></Card>; }};\n"
    );
    assert!(run(&JSX, &source).0.is_empty());
}

/// #85 item 1, measured against HTML and Solid 2.0.4 (which prints `true` as `""` and removes
/// the attribute for `false`, `aria-*` included). `""` is the true state's empty value default
/// of `spellcheck`, `contenteditable`, `writingsuggestions` (True), `translate` (Yes) and
/// `autocorrect` (On): `true` is right there. A removed one is in its default or inherit
/// state, which an ancestor decides (any ancestor of a root is unknown) for all but
/// `autocorrect`: with no attribute, an element that does not inherit it from a form owner is
/// On, so `false` on it is reported. `spellcheck` on a text field and the `aria-*` states are
/// their own tests'.
#[test]
fn autocorrect_false_where_no_form_owner_decides() {
    for (jsx, span) in [
        ("<div autocorrect={false} />", "autocorrect={false}"),
        (
            "<p contenteditable autocorrect={NO}>x</p>",
            "autocorrect={NO}",
        ),
        ("<span autocorrect={1 > 2}>x</span>", "autocorrect={1 > 2}"),
        (
            "<form><div autocorrect={false} /></form>",
            "autocorrect={false}",
        ),
    ] {
        reported(jsx, &[span]);
    }
    for jsx in [
        // A form owner (an ancestor, or `form="id"` anywhere) may give it `off`; an `<input>`
        // of some types is Off whatever it says.
        "<input autocorrect={false} />",
        "<input type=\"password\" autocorrect={false} />",
        "<textarea autocorrect={false} />",
        "<button autocorrect={false} />",
        "<select autocorrect={false} />",
        "<fieldset autocorrect={false} />",
        "<output autocorrect={false} />",
        // `""` is On, as `true` means; keywords; another spelling; a value not proven.
        "<div autocorrect />",
        "<div autocorrect={true} />",
        "<div autocorrect=\"off\" />",
        "<div autoCorrect={false} />",
        "<div autocorrect={c()} />",
        // The other enumerated attributes.
        "<div spellcheck={false} />",
        "<div spellcheck={true} />",
        "<div contenteditable={false} />",
        "<div contenteditable={true} />",
        "<div translate={false} />",
        "<div writingsuggestions={false} />",
        "<div aria-busy={false} />",
    ] {
        silent(jsx);
    }
}

/// #374 follow-up: the HTML parser lowercases tag names, so an element written in a raw text
/// element, a `<template>`, a `<noscript>` or a `<select>` (or an `<option>` in one) of any case
/// is not built as written (`solid_equiv`'s probes, Chromium and parse5). A tag of its own in
/// another case (`dIV`, `iMG`) is not checked: the tag list is matched as written, and an
/// `iMG` would otherwise be judged as a tag not draggable by default.
#[test]
fn tag_names_in_any_case() {
    for jsx in [
        "<div><tEMPLATE><div draggable>x</div></tEMPLATE></div>",
        "<div><nOSCRIPT><div draggable>x</div></nOSCRIPT></div>",
        "<div><tEXTAREA><div draggable>x</div></tEXTAREA></div>",
        "<div><tITLE><div draggable>x</div></tITLE></div>",
        "<div><pLAINTEXT><div draggable>x</div></pLAINTEXT></div>",
        "<div><sELECT><div draggable>x</div></sELECT></div>",
        "<div><select><oPTION><div draggable>x</div></oPTION></select></div>",
        "<div><sELECT><oPTION><div draggable>x</div></oPTION></sELECT></div>",
        "<div><sVG><b /><div draggable>x</div></sVG></div>",
        "<div><dIV draggable /></div>",
        "<div><iMG draggable /></div>",
    ] {
        silent(jsx);
    }
}

/// An ARIA state where the element's role supports it: `true` prints `""` (no value: the
/// state's default), `false` removes it (`undefined`, for the states where that is not
/// `"false"`), and a boolean of unknown value is one of the two.
#[test]
fn aria_states_where_the_role_supports_them() {
    for (jsx, span) in [
        ("<button aria-expanded={false} />", "aria-expanded={false}"),
        ("<button aria-expanded />", "aria-expanded"),
        ("<button aria-pressed={NO} />", "aria-pressed={NO}"),
        ("<button aria-pressed={true} />", "aria-pressed={true}"),
        (
            "<div role=\"button\" aria-pressed={false} />",
            "aria-pressed={false}",
        ),
        (
            "<div role=\"BUTTON\" aria-pressed={false} />",
            "aria-pressed={false}",
        ),
        (
            "<li role=\"option\" aria-selected={c() === 1}>x</li>",
            "aria-selected={c() === 1}",
        ),
        (
            "<div role=\"checkbox\" aria-checked={true} />",
            "aria-checked={true}",
        ),
        (
            "<div role=\"switch\" aria-checked={!c()} />",
            "aria-checked={!c()}",
        ),
        ("<div aria-hidden={true} />", "aria-hidden={true}"),
        ("<div aria-hidden />", "aria-hidden"),
        (
            "<span aria-hidden={c() === 1 && c() !== 2} />",
            "aria-hidden={c() === 1 && c() !== 2}",
        ),
        ("<svg aria-hidden={true} />", "aria-hidden={true}"),
        (
            "<div role=\"combobox\" aria-expanded={\"a\" in props} />",
            "aria-expanded={\"a\" in props}",
        ),
    ] {
        reported(jsx, &[span]);
    }
}

#[test]
fn aria_states_that_change_nothing_or_are_not_known_silent() {
    for jsx in [
        // `false`: the state's default is the same (`aria-hidden`), or user agents read a
        // missing required state as they choose (`aria-checked`).
        "<div aria-hidden={false} />",
        "<div role=\"checkbox\" aria-checked={false} />",
        // States outside the list: their default is `"false"`.
        "<button aria-disabled={true} />",
        "<div aria-busy={!c()} />",
        // A role that does not support the state, or none: the state means nothing.
        "<span aria-expanded={false} />",
        "<div aria-pressed={true} />",
        "<div role=\"listbox\" aria-pressed={true} />",
        "<li aria-selected={false}>x</li>",
        // A role not known: dynamic, several tokens, several attributes, a spread.
        "<div role={props.r} aria-selected={false} />",
        "<div role=\"tab button\" aria-selected={false} />",
        "<div role=\"tab\" ROLE=\"none\" aria-selected={false} />",
        "<div ROLE=\"tab\" aria-selected={false} />",
        "<div role=\"tab\" {...props} aria-selected={false} />",
        "<button {...props} aria-expanded={false} />",
        // The implicit role of an element in foreign content is not a button's.
        "<svg><button aria-expanded={false} /></svg>",
        // Keywords, and values not known to be booleans.
        "<button aria-expanded=\"false\" />",
        "<button aria-expanded={c()} />",
        "<button aria-expanded={c() ?? false} />",
        "<button aria-expanded={c() || \"false\"} />",
        // Something else may write the attribute: a ref, another spelling.
        "<button ref={props.r} aria-expanded={false} />",
        // Custom elements and components.
        "<my-button aria-expanded={false} />",
        "<Button aria-expanded={false} />",
    ] {
        silent(jsx);
    }
}

/// A boolean of unknown value on `draggable`: either one leaves the element in its `auto`
/// state, so the value changes nothing.
#[test]
fn draggable_booleans_of_unknown_value() {
    for (jsx, span) in [
        ("<div draggable={!c()}>x</div>", "draggable={!c()}"),
        (
            "<img src=\"/logo.png\" draggable={c() > 1} />",
            "draggable={c() > 1}",
        ),
        (
            "<span draggable={c() === 1 || !c()}>x</span>",
            "draggable={c() === 1 || !c()}",
        ),
    ] {
        reported(jsx, &[span]);
    }
    for jsx in [
        "<div draggable={c() && true}>x</div>",
        "<div draggable={c() ? true : false}>x</div>",
        "<div draggable={c() ? \"true\" : \"false\"}>x</div>",
        "<button draggable={!c()}>x</button>",
    ] {
        silent(jsx);
    }
}

/// `spellcheck={false}` on a text field: removed, the browser's default (on) or an ancestor's
/// state decides. Silent where an ancestor in the JSX may write it.
#[test]
fn spellcheck_false_on_a_text_field() {
    for (jsx, span) in [
        ("<textarea spellcheck={false} />", "spellcheck={false}"),
        ("<input spellcheck={false} />", "spellcheck={false}"),
        ("<input type=\"text\" spellcheck={NO} />", "spellcheck={NO}"),
        (
            "<input type=\"SEARCH\" spellcheck={false} />",
            "spellcheck={false}",
        ),
        (
            "<div><label><input spellcheck={false} /></label></div>",
            "spellcheck={false}",
        ),
        // Disabled or read-only only in some states (en-passant's `GameImport.tsx:63`, lane A
        // TRUE): edited in the others.
        (
            "<textarea disabled={c()} spellcheck={false} />",
            "spellcheck={false}",
        ),
        (
            "<input disabled={busy() || !ready()} spellcheck={false} />",
            "spellcheck={false}",
        ),
        (
            "<input readOnly={c() ? true : false} spellcheck={false} />",
            "spellcheck={false}",
        ),
        (
            "<input disabled={false} spellcheck={false} />",
            "spellcheck={false}",
        ),
        // An editing host (solid-primitives' `selection.stories.tsx:158`, lane A TRUE).
        (
            "<div contentEditable spellcheck={false} />",
            "spellcheck={false}",
        ),
        (
            "<div contenteditable=\"true\" spellcheck={false} />",
            "spellcheck={false}",
        ),
        (
            "<p contentEditable=\"PLAINTEXT-ONLY\" spellcheck={false}>x</p>",
            "spellcheck={false}",
        ),
        (
            "<div contentEditable innerHTML=\"a <b>b</b>\" spellcheck={false} />",
            "spellcheck={false}",
        ),
    ] {
        reported(jsx, &[span]);
    }
    for jsx in [
        // The keywords, and `true` (`""` is the true state).
        "<input spellcheck=\"false\" />",
        "<textarea spellcheck={true} />",
        "<textarea spellcheck />",
        // An ancestor writes it (inherited), or may (a spread).
        "<div spellcheck=\"false\"><input spellcheck={false} /></div>",
        "<div spellCheck=\"false\"><p><input spellcheck={false} /></p></div>",
        "<div {...props}><input spellcheck={false} /></div>",
        "<div spellcheck=\"false\">{c() && <input spellcheck={false} />}</div>",
        // Not a field whose spelling is checked: another type, read-only, disabled.
        "<input type=\"checkbox\" spellcheck={false} />",
        "<input type=\"email\" spellcheck={false} />",
        "<input type={props.t} spellcheck={false} />",
        "<input readonly spellcheck={false} />",
        "<input readOnly={true} spellcheck={false} />",
        "<textarea disabled=\"\" spellcheck={false} />",
        "<textarea disabled={0} spellcheck={false} />",
        "<textarea disabled={c() ? \"a\" : 1} spellcheck={false} />",
        // Something else writes it.
        "<input {...props} spellcheck={false} />",
        "<input ref={props.r} spellcheck={false} />",
        // Not a text field nor an editing host, foreign content, a component.
        "<div spellcheck={false} />",
        "<div contentEditable=\"false\" spellcheck={false} />",
        "<div contentEditable={c()} spellcheck={false} />",
        "<div contentEditable={false} spellcheck={false} />",
        "<div contentEditable={true} spellcheck={false} />",
        "<div contentEditable=\"inherit\" spellcheck={false} />",
        "<div contentEditable contentEditable=\"false\" spellcheck={false} />",
        "<div contentEditable {...props} spellcheck={false} />",
        "<div contentEditable prop:contentEditable=\"false\" spellcheck={false} />",
        "<img contentEditable spellcheck={false} />",
        "<my-el contentEditable spellcheck={false} />",
        "<input contentEditable spellcheck={false} />",
        "<svg><div contentEditable spellcheck={false} /></svg>",
        "<svg><textarea spellcheck={false} /></svg>",
        "<TextArea spellcheck={false} />",
        // Values not known.
        "<input spellcheck={c()} />",
        "<input spellcheck={!c()} />",
    ] {
        silent(jsx);
    }
}

/// A host whose browser checks no spelling (a VS Code webview: `RenderConfig::spell_checker`
/// known `false`) shows nothing either way.
#[test]
fn spellcheck_where_the_browser_checks_no_spelling() {
    let source = module("<input spellcheck={false} />");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    // With no root read (`Host::program` none), whether the manifests make the host a VS Code
    // extension is unknown: silent unless the project says (`render.spellChecker`).
    let read = solid_semantic::program::ProgramScan::bare("/app");
    for (spell_checker, program, count) in [
        (Known::Unknown, Some(&read), 1),
        (Known::Unknown, None, 0),
        // Nor any report with no root read: whether another JSX runtime owns the module's
        // package is unknown (a host that compiles it with Solid's transform knows).
        (Known::Known(true), None, 0),
        (Known::Known(true), Some(&read), 1),
        (Known::Known(false), Some(&read), 0),
    ] {
        let render = RenderConfig {
            generate: Known::Known(OutputMode::Dom),
            hydratable: Known::Known(false),
            spell_checker,
            ..dom_render()
        };
        let options = AnalysisOptions {
            built_ins: &built_ins,
            host: Host {
                programs: TypeScope::Unchecked,
                render: &render,
                program,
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
        assert_eq!(
            checked.diagnostics.len(),
            count,
            "{:?} {}",
            render.spell_checker,
            program.is_some()
        );
    }
}

/// In a file TypeScript checks, the new attributes go through the same gate: reported only
/// where the type layer says TypeScript accepts the attribute (Solid 2.0.4's types accept
/// `false` on `aria-expanded` and `spellcheck`, and reject `true` and `boolean` on the ARIA
/// states: TS2322 reports those).
#[test]
fn typescript_gates_the_new_attributes() {
    let accepted = Setup {
        accepted: Some(Answer::Yes),
        ..TSX
    };
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    for (jsx, span) in [
        ("<button aria-expanded={false} />", "aria-expanded={false}"),
        ("<input spellcheck={false} />", "spellcheck={false}"),
        ("<div aria-hidden={true} />", "aria-hidden={true}"),
        (
            "<button aria-pressed={c() > 0} />",
            "aria-pressed={c() > 0}",
        ),
    ] {
        assert_eq!(reported_in(&accepted, jsx), [span], "{jsx}");
        assert!(reported_in(&rejected, jsx).is_empty(), "{jsx}");
        assert!(reported_in(&TSX, jsx).is_empty(), "{jsx}");
    }
}

/// Another JSX runtime compiles the module (`Calls::solid_jsx`): a `@jsx…` pragma naming it
/// (or, in a project, a package whose manifest names React's or Preact's runtime and none of
/// Solid's: `solid_check_cli`'s `the_manifests_say_whose_jsx_and_which_browser`), whose
/// transform prints a boolean as `"true"`/`"false"`: silent.
#[test]
fn another_jsx_runtime_is_silent() {
    let jsx = "<div draggable>x<span role=\"radio\" aria-checked={c() === 1} /></div>";
    assert_eq!(run(&JSX, &module(jsx)).0.len(), 2);
    for pragma in ["/** @jsxImportSource react */\n", "/** @jsx h */\n"] {
        let source = format!("{pragma}{}", module(jsx));
        assert!(run(&JSX, &source).0.is_empty(), "{pragma}");
    }
}

/// Recall round: a `ref` that only assigns the element (a `let` or `var` declared alone, never
/// written), hands it to a proven signal's setter, or is an arrow doing only that, runs no code
/// that writes the element (`CheckCx::ref_writes_nothing`): `REF_MAY_WRITE` is set aside. Any
/// other `ref` still keeps the element's attributes unknown.
#[test]
fn a_ref_that_only_keeps_the_element() {
    let answers = |body: &str| {
        let source = format!(
            "import {{ createSignal, createStore, Show }} from \"solid-js\";\n\
             const [c] = createSignal(false);\n\
             export function App(props) {{\n{body}\n}}\n"
        );
        let (diagnostics, _) = run(&JSX, &source);
        spans(&source, &diagnostics)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for body in [
        "let input;\nreturn <input ref={input} spellcheck={false} />;",
        "var input;\nreturn <input ref={input} spellcheck={false} />;",
        "let input;\nreturn <input ref={(el) => { input = el; }} spellcheck={false} />;",
        "let input;\nreturn <input ref={(el) => (input = el)} spellcheck={false} />;",
        "const [el, setEl] = createSignal();\nreturn <input ref={setEl} spellcheck={false} />;",
        "const [el, setEl] = createSignal();\nreturn <input ref={(e) => setEl(e)} spellcheck={false} />;",
        "let a, b;\nreturn <input ref={(el) => { a = el; b = el; }} spellcheck={false} />;",
        "let input;\nreturn <><i ref={input} /><img src=\"/logo.png\" ref={input} draggable={false} /></>;",
        // A key of a `const` object literal read only as `r.key`.
        "const r = { current: null };\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { current: null };\nreturn <img src=\"/logo.png\" ref={(el) => { r.current = el; }} draggable={false} />;",
        // Review lane-a B6: read only where no code runs with it.
        "let input;\nconst open = () => (input ? 1 : 2);\nreturn <input ref={input} spellcheck={false} />;",
        "let input;\nconst open = () => !input || typeof input === \"object\" || input === props.o;\nreturn <input ref={input} spellcheck={false} />;",
        "const [el, setEl] = createSignal();\nconst shown = () => (el() ? 1 : 0);\nreturn <input ref={setEl} spellcheck={false} />;",
        "const r = { current: null };\nconst ready = () => r.current !== null;\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        // Below an ancestor whose `ref` only keeps its element: in its children, in a nested
        // root inserted there.
        "let stage;\nreturn <div ref={stage}><img src=\"/logo.png\" draggable={false} /></div>;",
        // A literal kept in a `let`.
        "let named = false;\nreturn <input ref={(el) => { named = true; }} spellcheck={false} />;",
        "const r = { current: null };\nreturn <div ref={(el) => (r.current = el)}>{c() ? null : <div><img src=\"/logo.png\" draggable={false} /></div>}</div>;",
        "let a, b;\nreturn <div ref={a}><p ref={b}><Show when={c()}><img src=\"/logo.png\" draggable={false} /></Show></p></div>;",
    ] {
        assert_eq!(answers(body).len(), 1, "{body}");
    }
    for body in [
        // Code that may write the element, or a name that may hold a function.
        "return <input ref={(el) => el.setAttribute(\"spellcheck\", \"false\")} spellcheck={false} />;",
        "let input;\nreturn <input ref={(el) => { input = el; el.spellcheck = true; }} spellcheck={false} />;",
        "let f = (el) => {};\nreturn <input ref={f} spellcheck={false} />;",
        "const f = (el) => {};\nreturn <input ref={f} spellcheck={false} />;",
        "let input;\ninput = props.f;\nreturn <input ref={input} spellcheck={false} />;",
        "var input;\nvar input = props.f;\nreturn <input ref={input} spellcheck={false} />;",
        "const [s, setS] = createStore({});\nreturn <input ref={setS} spellcheck={false} />;",
        "const obj = {};\nreturn <input ref={(el) => (obj.x = el)} spellcheck={false} />;",
        "const x = 1;\nreturn <input ref={(el) => (x = el)} spellcheck={false} />;",
        "let a;\nreturn <input ref={[a, props.r]} spellcheck={false} />;",
        "return <input ref={props.r} spellcheck={false} />;",
        "const v = <input ref={input} spellcheck={false} />;\nlet input;\nreturn v;",
        "let input;\nreturn <input ref={async (el) => { input = el; }} spellcheck={false} />;",
        "let input;\nreturn <input ref={(el = props.f) => { input = el; }} spellcheck={false} />;",
        "let input;\nreturn <input ref={(el) => { input = el; }} ref={props.r} spellcheck={false} />;",
        // Review lane-a B6: the kept element read where code runs with it (handed to an
        // effect, a member read or called, returned, exported, compared loosely).
        "const [node, setNode] = createSignal();\ncreateEffect(node, (el) => { if (el) el[\"drag\" + \"gable\"] = false; });\nreturn <img src=\"/logo.png\" ref={setNode} draggable={false} />;",
        "const [node, setNode] = createSignal();\nconst f = () => node()?.focus;\nreturn <input ref={setNode} spellcheck={false} />;",
        "let r;\nonMount(() => r.setAttribute(\"spellcheck\", \"true\"));\nreturn <input ref={r} spellcheck={false} />;",
        "let r;\nconst f = () => r;\nreturn <input ref={r} spellcheck={false} />;",
        "let r;\nconst f = () => r || props.o;\nreturn <input ref={r} spellcheck={false} />;",
        "let r;\nconst f = () => r == props.o;\nreturn <input ref={r} spellcheck={false} />;",
        "let r;\nconst f = () => r.offsetWidth;\nreturn <input ref={r} spellcheck={false} />;",
        "let r;\nconst f = () => { r.scrollTop = 0; };\nreturn <input ref={r} spellcheck={false} />;",
        "let r;\nconst f = () => { r.current.x = 0; };\nreturn <input ref={(el) => (r = el)} spellcheck={false} />;",
        "const r = { current: null };\nconst f = () => r.current;\nreturn <img src=\"/logo.png\" ref={(el) => { r.current = el; }} draggable={false} />;",
        "const r = { current: null };\nconst f = () => { r.current.draggable = true; };\nreturn <img src=\"/logo.png\" ref={(el) => { r.current = el; }} draggable={false} />;",
        // An object that escapes, a key it does not hold, an accessor or a spread in it.
        "const r = { current: null };\nprops.take(r);\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { current: null };\nreturn <img src=\"/logo.png\" ref={(el) => (r.other = el)} draggable={false} />;",
        "const r = { set current(v) {} };\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { ...props.o, current: null };\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { __proto__: props.p, current: null };\nreturn <img src=\"/logo.png\" ref={(el) => (r.other = el)} draggable={false} />;",
        "let r = { current: null };\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { current: null };\nreturn <img src=\"/logo.png\" ref={(el) => (r[\"current\"] = el)} draggable={false} />;",
        "const r = { current: null };\nprops.o = { r };\nreturn <img src=\"/logo.png\" ref={(el) => (r.current = el)} draggable={false} />;",
        // The platform's focus, blur or select, now or from a timer (review-a B4): another
        // module or script may have replaced the method, and the focus events it fires run
        // the element's or an ancestor's listeners (or a delegated one), which may write it.
        "let named = false;\nreturn <input ref={(el) => { named = true; setTimeout(() => el.focus({ preventScroll: true }), 0); }} spellcheck={false} />;",
        "return <input ref={(el) => el.focus()} spellcheck={false} />;",
        "return <input ref={(el) => queueMicrotask(() => { el.select(); })} spellcheck={false} />;",
        "return <input ref={(el) => requestAnimationFrame(() => el.blur())} spellcheck={false} />;",
        "return <input onFocus={(e) => e.currentTarget.setAttribute(\"spellcheck\", \"false\")} ref={(el) => queueMicrotask(() => el.focus())} spellcheck={false} />;",
        // A focus the module may have replaced, a timer it shadows, another method or
        // argument, a literal kept in a `const` or a member.
        "HTMLElement.prototype.focus = props.f;\nreturn <input ref={(el) => el.focus()} spellcheck={false} />;",
        "Object.defineProperty(props.p, props.k, props.d);\nreturn <input ref={(el) => el.focus()} spellcheck={false} />;",
        "const setTimeout = props.t;\nreturn <input ref={(el) => setTimeout(() => el.focus(), 0)} spellcheck={false} />;",
        "return <input ref={(el) => setTimeout(() => el.focus(), props.ms)} spellcheck={false} />;",
        "return <input ref={(el) => el.focus(props.o)} spellcheck={false} />;",
        "return <input ref={(el) => el.click()} spellcheck={false} />;",
        "return <input ref={(el) => setTimeout(() => { el.focus(); props.f(); }, 0)} spellcheck={false} />;",
        "const r = { a: 1 };\nreturn <input ref={(el) => { r.a = 2; }} spellcheck={false} />;",
        // Below an ancestor whose `ref` may write it.
        "return <div ref={props.r}>{c() ? null : <img src=\"/logo.png\" draggable={false} />}</div>;",
        "let a;\nreturn <div ref={a}><p ref={props.r}>{c() && <img src=\"/logo.png\" draggable={false} />}</p></div>;",
    ] {
        assert_eq!(answers(body), Vec::<String>::new(), "{body}");
    }
}

/// Recall round: where the host attests one build, the client's (`serverRender: false`), a
/// condition that may depend on the build through state (`Why::Entangled`: the module's
/// environment reads reach a `let`) is runtime data of that build, as any data condition is.
/// Not with two builds or an unknown host, nor where the build folds the condition.
#[test]
fn one_client_build_reads_an_entangled_condition_as_data() {
    let source = |jsx: &str| {
        format!(
            "import {{ createSignal, Show }} from \"solid-js\";\n\
             import {{ isServer }} from \"@solidjs/web\";\n\
             const [c] = createSignal(false);\n\
             let width = window.innerWidth;\n\
             export const App = () => {jsx};\n"
        )
    };
    let one = Setup {
        one_build: true,
        ..JSX
    };
    let answers = |setup: &Setup, jsx: &str| {
        let source = source(jsx);
        let (diagnostics, _) = run(setup, &source);
        diagnostics.len()
    };
    for jsx in [
        "<div>{c() && <input spellcheck={false} />}</div>",
        "<Show when={c()}><input spellcheck={false} /></Show>",
        "<div>{!isServer && <input spellcheck={false} />}</div>",
    ] {
        assert_eq!(answers(&one, jsx), 1, "{jsx}");
    }
    for jsx in [
        "<div>{c() && <input spellcheck={false} />}</div>",
        "<Show when={c()}><input spellcheck={false} /></Show>",
    ] {
        assert_eq!(answers(&JSX, jsx), 0, "two builds: {jsx}");
        // The same without the environment read reaching a `let`: data in both builds.
        let plain = source(jsx).replace("let width = window.innerWidth;\n", "");
        assert_eq!(run(&JSX, &plain).0.len(), 1, "not entangled: {jsx}");
    }
    for jsx in [
        // The client build never runs it.
        "<div>{isServer && <input spellcheck={false} />}</div>",
        "<div>{typeof window === \"undefined\" && <input spellcheck={false} />}</div>",
    ] {
        assert_eq!(answers(&one, jsx), 0, "{jsx}");
    }
}

/// Recall round: an element's own `ref` and `innerHTML` (a `contentEditable` example) replace
/// only its children: the element itself, and what lies beside it, stay placed.
#[test]
fn a_ref_d_editing_host_with_its_own_markup() {
    for jsx in [
        "<section><div ref={(el) => (holder.el = el)} contentEditable innerHTML=\"a <b>b</b>\" spellcheck={false} /></section>",
        "<section><p ref={(el) => (holder.el = el)} innerHTML={props.h} /><input spellcheck={false} /></section>",
    ] {
        let source =
            format!("const holder = {{ el: null }};\nexport const App = (props) => {jsx};\n");
        assert_eq!(run(&JSX, &source).0.len(), 1, "{jsx}");
    }
    // An ancestor's `ref` that may write; another attribute that may change the tree.
    for jsx in [
        "<section ref={props.r}><p ref={(el) => (holder.el = el)} innerHTML={props.h} /><input spellcheck={false} /></section>",
        "<section><p ref={(el) => (holder.el = el)} innerHTML={props.h} prop:title={props.t} /><input spellcheck={false} /></section>",
    ] {
        let source =
            format!("const holder = {{ el: null }};\nexport const App = (props) => {jsx};\n");
        assert_eq!(run(&JSX, &source).0.len(), 0, "{jsx}");
    }
}

/// Recall round: a spread whose keys the module spells, each a plain attribute's that no check
/// reads (`CheckCx::spreads_closed`), on the field or on an ancestor.
#[test]
fn closed_spreads() {
    let answers = |body: &str| {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nexport function App(props) {{\n{body}\n}}\n"
        );
        run(&JSX, &source).0.len()
    };
    for body in [
        "const words = props.words;\nconst tool = () => words ? { toolparamdescription: \"on\" } : {};\nreturn <input type=\"search\" {...tool()} spellcheck={false} />;",
        "const [on] = createSignal(false);\nconst tool = () => { return on() && { \"data-tool\": `tool` }; };\nreturn <input {...tool()} spellcheck={false} />;",
        "const [on] = createSignal(false);\nreturn <input {...(!on() && typeof on === \"function\" ? { title: -1 } : { title: void 0 })} spellcheck={false} />;",
        "return <input type=\"search\" {...{ \"data-x\": \"1\" }} spellcheck={false} />;",
        "const LABEL = \"Name\";\nreturn <input spellcheck={false} {...{ \"aria-label\": LABEL }} />;",
        "const tool = props.tool;\nconst form = () => (tool ? { toolname: null } : {});\nreturn <form {...form()}><input spellcheck={false} /></form>;",
        "return <section {...{ \"data-a\": 1 }}><img src=\"/logo.png\" draggable={false} /></section>;",
    ] {
        assert_eq!(answers(body), 1, "{body}");
    }
    for body in [
        // A value that is not a known primitive (review-a B4): writing it coerces it to text,
        // which runs an object's `toString`, whose code may write the element (a queued
        // `setAttribute`); a getter runs at every read.
        "const tool = () => props.words ? { toolparamdescription: props.words } : {};\nreturn <input type=\"search\" {...tool()} spellcheck={false} />;",
        "return <input spellcheck={false} {...{ \"aria-label\": props.label }} />;",
        "return <input spellcheck={false} {...{ title: { toString() { return \"t\"; } } }} />;",
        "return <input spellcheck={false} {...{ get title() { return \"t\"; } }} />;",
        "return <input spellcheck={false} {...{ title: [\"a\"] }} />;",
        // A key that writes the sink in another spelling, any key, a `ref`, content, an
        // event handler, a key the checks read, a function the module may change.
        "const tool = () => ({ spellCheck: \"true\" });\nreturn <input {...tool()} spellcheck={false} />;",
        "return <input {...props} spellcheck={false} />;",
        "const tool = () => ({ ref: (el) => el.setAttribute(\"spellcheck\", \"true\") });\nreturn <input {...tool()} spellcheck={false} />;",
        "return <form {...{ children: props.c }}><input spellcheck={false} /></form>;",
        "return <form {...{ innerHTML: props.h }}><input spellcheck={false} /></form>;",
        "return <input {...{ onfocus: props.f }} spellcheck={false} />;",
        "return <input {...{ type: props.t }} spellcheck={false} />;",
        "return <form {...{ spellcheck: \"true\" }}><input spellcheck={false} /></form>;",
        "let tool = () => ({});\ntool = props.f;\nreturn <input {...tool()} spellcheck={false} />;",
        "const tool = (x) => x;\nreturn <input {...tool({})} spellcheck={false} />;",
        "return <input {...{ ...props.o }} spellcheck={false} />;",
        "return <input {...(props.s || {})} spellcheck={false} />;",
        "return <form {...props}><input spellcheck={false} /></form>;",
        // Evaluating the spread runs user code (review lane-a; runtime twins
        // `solid_equiv::no_boolean_enumerated_attribute::LATE_WRITERS`): a prop's getter, a
        // call, a member read, a setter, a global, a derived signal, a conversion; any of them
        // may queue a write of the attribute.
        "const tool = () => props.words ? { toolparamdescription: \"on\" } : {};\nreturn <input type=\"search\" {...tool()} spellcheck={false} />;",
        "const tool = () => { return props.on && { \"data-tool\": `tool` }; };\nreturn <input {...tool()} spellcheck={false} />;",
        "return <input {...(later() ? { title: \"s\" } : {})} spellcheck={false} />;",
        "return <input {...{ title: (later(), \"s\") }} spellcheck={false} />;",
        "return <input {...{ title: void later() }} spellcheck={false} />;",
        "return <input {...{ title: (sink.v = \"s\") }} spellcheck={false} />;",
        "return <input {...(globalFlag ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const on = () => later();\nreturn <input {...(on() ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const [on] = createSignal(() => later());\nreturn <input {...(on() ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const [on] = createSignal(false);\nreturn <input {...(on(1) ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const o = props.o;\nreturn <input {...(o == 1 ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const o = props.o;\nreturn <input {...(\"k\" in o ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const o = props.o;\nreturn <input {...(-o ? { title: \"s\" } : {})} spellcheck={false} />;",
        "const o = props.o;\nreturn <input {...{ title: `${o}` }} spellcheck={false} />;",
        "const form = () => (props.tool ? { toolname: null } : {});\nreturn <form {...form()}><input spellcheck={false} /></form>;",
    ] {
        assert_eq!(answers(body), 0, "{body}");
    }
}

/// HTML's checkable text fields: the Text, Search and URL states (not Email's).
#[test]
fn spellcheck_on_a_url_field() {
    reported(
        "<input type=\"url\" spellcheck={false} />",
        &["spellcheck={false}"],
    );
    silent("<input type=\"email\" spellcheck={false} />");
}

/// The 2026-12-09 verdicts count a `draggable` removal (or `""`) as a real bug only where a
/// drag actually starts, and CSS, the page's state or an overlay may keep it from starting
/// (review-a B2, twins `lint/behavior.jsx`, `chromium-branch.json`): the report needs the
/// style picture known (`ProgramScan::styles_known`, read from the project's root) and the
/// element a box a press reaches. Anything unknown is silent, never a default.
#[test]
fn the_style_picture_must_be_known() {
    let with = |css: Option<&'static str>, source: &str| {
        let setup = Setup { styles: css, ..JSX };
        run(&setup, source).0.len()
    };
    let app = |jsx: &str| {
        format!("import {{ Show }} from \"solid-js\";\nexport const App = (props) => {jsx};\n")
    };
    let img = "<img src=\"/logo.png\" draggable={false} />";
    // A program of paint-only stylesheets: known.
    for css in [
        "",
        ".a { color: red; background: url(x.png) } :root { --gap: 4px }",
        "@media (prefers-color-scheme: dark) { body { color: white } }",
    ] {
        assert_eq!(with(Some(css), &app(img)), 1, "{css}");
        assert_eq!(with(Some(css), &app("<li draggable>Item</li>")), 1, "{css}");
    }
    // No root read: unknown.
    assert_eq!(with(None, &app(img)), 0);
    // Any declaration that may decide a press, a box or an overlay, in a rule that may match
    // an element of the program, a style tool's at-rule, an import the scan does not read
    // (review-a: a winning `!important`, an inactive media or hover rule, an attribute
    // selector, an unloaded or imported stylesheet, a child's `pointer-events: auto` under a
    // `none` ancestor all need the cascade decided; none is decided here).
    let carried = "<div class=\"other box overlay a b hover-trigger\" id=\"media\"><img src=\"/logo.png\" id=\"override\" draggable={false} /></div>";
    for css in [
        ".other { pointer-events: none }",
        "#override { pointer-events: none !important } img { pointer-events: auto }",
        "@media (min-width: 1px) { #media { pointer-events: none } }",
        ".hover-trigger:hover + img { pointer-events: none }",
        "[data-drag=\"no\"] { -webkit-user-drag: none }",
        ".box { display: none }",
        ".overlay { position: fixed; inset: 0 }",
        ".a { margin-top: -10px }",
        ".a { margin: var(--gap) }",
        "body { line-height: 0.8 }",
        "body { font-size: 0 }",
        ".a { & .b { margin: -1px } }",
        "@tailwind utilities;",
        "@import \"https://cdn.example/x.css\";",
        "* { width: 10px }",
        // Review 3 B1 (Chrome, the 9-point drag runner): a line box taller than its font may
        // cover the next line's element, a vertical padding or border on an inline box covers
        // its neighbours, a font under 2px has no box to press.
        "body { font-size: 16px; line-height: 1.5 }",
        "h1 { border-bottom: 1px solid #ccc }",
        "span { padding: 4px 0 }",
        "body { font-size: 1px }",
        "body { font-size: 0.5em }",
    ] {
        assert_eq!(with(Some(css), &app(carried)), 0, "{css}");
    }
    // Review lane-a F3 (Chrome: printed 1 drag, keyword 0). A reset of box-preserving
    // declarations, and a rule whose selectors need a class or id no element carries.
    for css in [
        "* { box-sizing: border-box; margin: 0; padding: 0 } body { font-size: 16px; line-height: normal }",
        "ul { list-style: none; margin: 0 auto; padding-left: 1.5rem } h1 { font-size: 2em; text-align: center; border-left: 1px solid #ccc; border-bottom: 0; outline: none }",
        ".other { pointer-events: none }",
        "@media (min-width: 1px) { #media { pointer-events: none } }",
        ".hover-trigger:hover + img { pointer-events: none }",
        ".box, .overlay > img { display: none }",
        ".a .b:not(.c) { position: fixed }",
    ] {
        assert_eq!(with(Some(css), &app(img)), 1, "{css}");
    }
    // The program may carry the class: a value the scan cannot spell, a spread, a
    // `classList` write.
    for jsx in [
        "<div class={props.kind}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div class={`x-${props.kind}`}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div {...props}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div ref={(el) => el.classList.add(props.kind)}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div class={{ [props.kind]: true }}><img src=\"/logo.png\" draggable={false} /></div>",
    ] {
        assert_eq!(
            with(Some(".other { pointer-events: none }"), &app(jsx)),
            0,
            "{jsx}"
        );
    }
    // Spelled: strings, a conditional, a template's holes between spaces, an object's keys.
    for jsx in [
        "<div class={props.on ? \"a\" : \"b\"}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div class={`a ${props.on ? \"b\" : \"c\"}`}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div class={{ a: props.on, b: true }}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div {...{ class: \"a\" }}><img src=\"/logo.png\" draggable={false} /></div>",
    ] {
        assert_eq!(
            with(Some(".other { pointer-events: none }"), &app(jsx)),
            1,
            "{jsx}"
        );
        assert_eq!(
            with(Some(".b, .a { pointer-events: none }"), &app(jsx)),
            0,
            "{jsx}"
        );
    }
    // The module's own constructs (review-a's `behavior.jsx` rows): a `<style>` element, an
    // inline style (even a paint-only one: no cascade is decided), `inert`, `hidden`, a
    // utility class's stylesheet the scan never sees (its tool is unknown above), a listener
    // that may cancel the drag, an anchor or a button that drags or takes the press, HTML
    // written at run time, a package that may inject styles.
    for jsx in [
        "<section><style>{\"#no-drag { pointer-events: none }\"}</style><img src=\"/logo.png\" id=\"no-drag\" draggable={false} /></section>",
        "<div style=\"pointer-events: none\"><img src=\"/logo.png\" style=\"pointer-events: auto\" draggable={false} /></div>",
        "<img src=\"/logo.png\" style={{ opacity: 0.5 }} draggable={false} />",
        "<div inert><img src=\"/logo.png\" draggable={false} /></div>",
        "<div hidden><img src=\"/logo.png\" draggable={false} /></div>",
        "<div onDragStart={(e) => e.preventDefault()}><img src=\"/logo.png\" draggable={false} /></div>",
        "<div onMouseDown={(e) => e.preventDefault()}><img src=\"/logo.png\" draggable={false} /></div>",
        "<button><img src=\"/logo.png\" draggable={false} /></button>",
        "<div><i innerHTML={props.h} /><img src=\"/logo.png\" draggable={false} /></div>",
        "<dialog open><img src=\"/logo.png\" draggable={false} /></dialog>",
    ] {
        assert_eq!(with(Some(""), &app(jsx)), 0, "{jsx}");
    }
    for source in [
        format!("import \"@kobalte/core/styles.css\";\n{}", app(img)),
        format!(
            "import {{ styled }} from \"solid-styled-components\";\n{}",
            app(img)
        ),
        format!("const m = await import(props.name);\n{}", app(img)),
        format!(
            "export const set = (el) => {{ el.draggable = true; }};\n{}",
            app(img)
        ),
    ] {
        assert_eq!(with(Some(""), &source), 0, "{source}");
    }
    // Other `draggable` elements, an ancestor's too, and an anchor around it: the ancestor
    // drags in one state and the element in the other (Chrome, review lane-a F3: `<a href>`,
    // a router `<A>` imported as `RouterLink`, `<div draggable="true">`), so the drag differs.
    for source in [
        format!(
            "const Row = () => <li draggable=\"true\">Row</li>;\nconst Pic = () => <img src=\"/logo.png\" draggable=\"false\" />;\n{}",
            app(img)
        ),
        format!(
            "const Wrap = (p) => <div draggable=\"true\">{{p.children}}</div>;\n{}",
            app(img)
        ),
        app("<a href=\"/\"><img src=\"/logo.png\" draggable={false} /></a>"),
        format!(
            "import {{ A as RouterLink }} from \"@solidjs/router\";\n{}",
            app("<RouterLink href=\"/x\"><img src=\"/logo.png\" draggable={false} /></RouterLink>")
        ),
        app("<ul draggable=\"true\"><li draggable>Item</li></ul>"),
    ] {
        assert_eq!(with(Some(""), &source), 1, "{source}");
    }
    // A size: a positive one on a loaded `<img>` keeps its box, `0` takes it away; a `<div>`
    // maps none (Chrome, review lane-a F3).
    for (jsx, count) in [
        (
            "<img width=\"100\" src=\"/logo.png\" draggable={false} />",
            1,
        ),
        (
            "<img width={100} height=\"40\" src=\"/logo.png\" draggable={false} />",
            1,
        ),
        ("<img width=\"0\" src=\"/logo.png\" draggable={false} />", 0),
        (
            "<img width=\"50%\" src=\"/logo.png\" draggable={false} />",
            0,
        ),
        (
            "<img width={props.w} src=\"/logo.png\" draggable={false} />",
            0,
        ),
        (
            "<div width=\"0\" height=\"0\" draggable={true}>Text</div>",
            1,
        ),
        ("<pre width=\"0\" draggable={true}>Text</pre>", 0),
    ] {
        assert_eq!(with(Some(""), &app(jsx)), count, "{jsx}");
    }
    // `<Dynamic>` whose component is the module's own function, or a plain tag: read; any
    // other (a prop, an alias, a member, a spread): unknown (Chrome: printed 1, keyword 0).
    let pic = "const Chosen = () => <img src=\"/logo.png\" draggable={false} />;\n";
    for (source, count) in [
        (
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{pic}export const App = () => <Dynamic component={{Chosen}} />;\n"
            ),
            1,
        ),
        (
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{pic}export const App = () => <div><Dynamic component=\"span\" /><Chosen /></div>;\n"
            ),
            1,
        ),
        (
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{pic}export const App = (props) => <div><Dynamic component={{props.as}} /><Chosen /></div>;\n"
            ),
            0,
        ),
        (
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{pic}export const App = () => <div><Dynamic component=\"dialog\" /><Chosen /></div>;\n"
            ),
            0,
        ),
        (
            format!(
                "import {{ Dynamic as D }} from \"@solidjs/web\";\n{pic}export const App = () => <D component={{Chosen}} />;\n"
            ),
            0,
        ),
        (
            format!(
                "import * as web from \"@solidjs/web\";\n{pic}export const App = () => <web.Dynamic component={{Chosen}} />;\n"
            ),
            0,
        ),
        (
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{pic}export const App = (props) => <Dynamic component={{Chosen}} {{...props}} />;\n"
            ),
            0,
        ),
        (
            "import { Dynamic } from \"@solidjs/web\";\nlet Chosen = () => <img src=\"/logo.png\" draggable={false} />;\nChosen = () => null;\nexport const App = () => <Dynamic component={Chosen} />;\n".to_owned(),
            0,
        ),
        (
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{pic}const pick = Dynamic;\nexport const App = () => <Chosen />;\n"
            ),
            0,
        ),
    ] {
        assert_eq!(with(Some(""), &source), count, "{source}");
    }
    // Another module of the program: its flags (`ProgramScan::modules`).
    for flags in [
        solid_semantic::program::flags::STYLE,
        solid_semantic::program::flags::DRAGGABLE,
    ] {
        let allocator = Allocator::default();
        let source = app(img);
        let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
        let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
        let render = RenderConfig {
            generate: Known::Known(OutputMode::Dom),
            hydratable: Known::Known(false),
            ..dom_render()
        };
        let mut program = solid_semantic::program::ProgramScan::bare("/app");
        program.images = vec!["/app/public/logo.png".into()];
        program.modules = vec![
            ("/app/src/view.jsx".into(), 0),
            ("/app/src/other.jsx".into(), flags),
        ];
        for (other, count) in [(flags, 0), (0, 1)] {
            program.modules[1].1 = other;
            let options = AnalysisOptions {
                built_ins: &built_ins,
                host: Host {
                    programs: TypeScope::Unchecked,
                    render: &render,
                    program: Some(&program),
                    module_path: Some("/app/src/view.jsx"),
                    ..Host::default()
                },
                ..AnalysisOptions::default()
            };
            let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
            let checked = solid_check::run_typed(
                &module,
                &facts,
                None,
                &options,
                &[solid_check::RuleSetting::new(
                    solid_check::rule(RULE).unwrap(),
                    Severity::Error,
                )],
                &solid_check::Shared::default(),
            );
            assert_eq!(checked.diagnostics.len(), count, "{other}");
        }
    }
    // The element's box: an image that loads (a `data:image/` URL, a project image by its
    // absolute path or its default import beside the module), an element with its own text.
    for jsx in [
        "<img src=\"data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7\" draggable={false} />",
        "<img src=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='100' height='70'/%3E\" draggable={false} />",
        "<img src=\"/logo.png\" draggable={false} />",
        "<img src={logo} draggable={false} />",
        "<div draggable>Drag me</div>",
    ] {
        let source = format!("import logo from \"./logo.png\";\n{}", app(jsx));
        assert_eq!(with(Some(""), &source), 1, "{jsx}");
    }
    for jsx in [
        // No `src`, one that may not load (remote, relative to the page's route, missing, a
        // value not known), a size written on it; an element with no text, or only inserted.
        "<img draggable={false} />",
        "<img src=\"https://example.com/a.png\" draggable={false} />",
        "<img src=\"logo.png\" draggable={false} />",
        "<img src=\"/missing.png\" draggable={false} />",
        "<img src={props.src} draggable={false} />",
        "<img src=\"/logo.png\" width=\"0\" draggable={false} />",
        // Review lane-a B3 (each proven in Chrome: no box, no drag either way): a data URL
        // that decodes to no image or a zero size; another candidate the browser may pick.
        "<img src=\"data:image/png;base64,iVBORw0KGgo=\" draggable={false} />",
        "<img src=\"data:image/png,broken\" draggable={false} />",
        "<img src=\"data:image/gif;base64,R0lGODlhAQABAAAAACw=\" draggable={false} />",
        "<img src=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='0' height='0'/%3E\" draggable={false} />",
        "<img src=\"/logo.png\" srcset=\"https://invalid.example/x.png 1x\" draggable={false} />",
        "<picture><source srcset=\"https://invalid.example/x.png\" /><img src=\"/logo.png\" draggable={false} /></picture>",
        "<div draggable />",
        "<div draggable>{props.label}</div>",
        "<table draggable>x</table>",
    ] {
        assert_eq!(with(Some(""), &app(jsx)), 0, "{jsx}");
    }
}
