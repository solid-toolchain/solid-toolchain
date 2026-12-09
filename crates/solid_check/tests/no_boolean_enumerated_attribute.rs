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
    /// The project's stylesheets the host read (`Host::drag_styles`); `None`: none read.
    styles: Option<&'static str>,
}

const JSX: Setup = Setup {
    dialect: SourceType::jsx(),
    programs: TypeScope::Unchecked,
    generate: Some(OutputMode::Dom),
    accepted: None,
    hydratable: Known::Known(false),
    one_build: false,
    styles: None,
};

const TSX: Setup = Setup {
    dialect: SourceType::tsx(),
    programs: TypeScope::Unknown,
    generate: Some(OutputMode::Dom),
    accepted: None,
    hydratable: Known::Known(false),
    one_build: false,
    styles: None,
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
    let styles = setup.styles.map(|text| {
        let mut styles = solid_semantic::styles::DragStyles::default();
        styles.add_stylesheet(text, true);
        styles.finish();
        styles
    });
    let options = AnalysisOptions {
        built_ins: &built_ins,
        universal: setup.generate == Some(OutputMode::Universal),
        host: Host {
            programs: setup.programs,
            render: &render,
            drag_styles: styles.as_ref(),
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
        ("<div draggable />", "draggable"),
        ("<div draggable={true} />", "draggable={true}"),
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
    reported("<img draggable={false} />", &["draggable={false}"]);
    reported("<img src=\"a.png\" draggable={NO} />", &["draggable={NO}"]);
}

#[test]
fn states_that_agree_are_silent() {
    for jsx in [
        // `auto` is not draggable: the same as `false`.
        "<div draggable={false} />",
        "<div draggable={NO} />",
        // `auto` on an `<img>` is draggable: the same as `true`.
        "<img draggable />",
        "<img draggable={true} />",
        "<embed draggable />",
        // Keywords.
        "<div draggable=\"true\" />",
        "<img draggable=\"false\" />",
        "<div draggable={\"true\"} />",
    ] {
        silent(jsx);
    }
}

#[test]
fn values_not_proven_silent() {
    for jsx in [
        "<div draggable={c()} />",
        "<div draggable={props.d} />",
        "<div draggable={c() ? true : \"true\"} />",
        "<div draggable={isServer && !isServer ? true : \"true\"} />",
        "<div draggable={isServer} />",
        "<img draggable={c() && false} />",
        // A fold through a built-in a program may replace.
        "<div draggable={Boolean(1)} />",
        "<div draggable={String(true) === \"true\"} />",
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
    let plain = "let y = 1; const on = false;\nconst v = <img draggable={on} />;";
    // The premise holds: reported.
    assert_eq!(count("drag.jsx", plain), 1);
    assert_eq!(count("drag.tsx", plain), 1);
    // Not a `.jsx`/`.tsx` file: Solid's plugin does not compile it by default.
    assert_eq!(count("drag.js", plain), 0);
    for source in [
        // Babel reads `false < !--y ? "true" : 0`, and renders `draggable="true"`.
        "let y = 1; const on = false\n<!--y ? \"true\" : 0; const v = <img draggable={on} />;",
        // `-->` at the start of a line: a comment in a script, a syntax error in a module.
        "const on = false;\n--> y\nconst v = <img draggable={on} />;",
        // `await` an identifier in a script, a top-level `await` in a module.
        "const on = false;\nconst t = await + \"\";\nconst v = <img draggable={on} />;",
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
        "<div draggable={props.d as true} />",
        "<div draggable={(props.d as any) satisfies boolean} />",
        "<div draggable={props.d!} />",
    ] {
        assert!(reported_in(&accepted, jsx).is_empty(), "{jsx}");
    }
}

#[test]
fn elements_not_checked() {
    for jsx in [
        // Not breakout tags: their namespace or `auto` state depends on where they are.
        "<a href=\"/\" draggable />",
        "<a HREF=\"/\" draggable />",
        "<button draggable />",
        "<svg><g draggable /></svg>",
        "<svg><path draggable /></svg>",
        "<math><mi draggable /></math>",
        // An HTML element in foreign content: the parser may rebuild the family.
        "<svg><div draggable /></svg>",
        // Custom elements and components.
        "<my-el draggable />",
        "<div is=\"my-el\" draggable />",
        "<Box draggable />",
        // Something else may write the attribute.
        "<div {...props} draggable />",
        "<div draggable {...props} />",
        "<div ref={props.r} draggable />",
        "<div draggable prop:draggable={true} />",
        "<div Draggable draggable />",
        // Not built as written: dropped in a `<textarea>` (which the compile refuses) or after
        // its `value`, in a `<select>`'s `<option>`, replaced by `innerHTML`, inert in a
        // `<template>`, text in a `<noscript>`.
        "<textarea><div draggable /></textarea>",
        "<textarea value=\"ok\"><div draggable /></textarea>",
        "<select><option><b draggable /></option></select>",
        "<div innerHTML={props.h}><b draggable /></div>",
        "<template><b draggable /></template>",
        "<noscript><b draggable /></noscript>",
        // An ancestor's spread may hold content that replaces it; a client property that may
        // replace children makes the family's tree unknown.
        "<div {...props}><b draggable /></div>",
        "<div><select prop:length={0} /><b draggable /></div>",
        // Another spelling.
        "<div Draggable />",
        "<div attr:draggable />",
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
        ("<div><i ref={props.r} /><b draggable /></div>", "draggable"),
        ("<div><my-el /><b draggable /></div>", "draggable"),
        ("<div><i {...props} /><b draggable /></div>", "draggable"),
        // Raw server HTML elsewhere (`MARKUP_RAW`) may keep the element from being built, never
        // give it another value.
        (
            "<div><i innerHTML={props.h} /><b draggable /></div>",
            "draggable",
        ),
        (
            "<div><script>{\"x\"}</script><b draggable /></div>",
            "draggable",
        ),
        ("<div><b is=\"my-b\" /><b draggable /></div>", "draggable"),
        (
            "<div><i ref={(el) => el.parentNode.querySelector(\"b\").setAttribute(\"draggable\", \"true\")} /><b draggable /></div>",
            "draggable",
        ),
        (
            "<><i ref={props.r} /><img draggable={false} /></>",
            "draggable={false}",
        ),
    ] {
        reported(jsx, &[span]);
    }
    for jsx in [
        // An ancestor's own `ref` may write its content (`REF_MAY_WRITE`), which its JSX
        // children then are not.
        "<div ref={props.r}><b draggable /></div>",
        "<div ref={props.r}><b draggable ref={props.s} /></div>",
        "<div><i ref={props.r} /><b {...props} draggable /></div>",
        "<div {...props}><i ref={props.r} /><b draggable /></div>",
        "<div><i ref={props.r} /><select><option><b draggable /></option></select></div>",
        "<div><i ref={props.r} /><template><b draggable /></template></div>",
        "<div><i ref={props.r} /><div innerHTML={props.h}><b draggable /></div></div>",
    ] {
        silent(jsx);
    }
}

#[test]
fn builds_that_never_render_it() {
    let source = format!(
        "{PRELUDE}export const App = () => {{ if (true) return null; return <div draggable />; }};\n"
    );
    assert!(run(&JSX, &source).0.is_empty());
    let source = format!(
        "{PRELUDE}function unused() {{ return <div draggable />; }}\nexport const App = () => null;\n"
    );
    assert!(run(&JSX, &source).0.is_empty());
}

#[test]
fn universal_renderers_silent() {
    let setup = Setup {
        generate: Some(OutputMode::Universal),
        ..JSX
    };
    assert!(reported_in(&setup, "<div draggable />").is_empty());
}

#[test]
fn typescript() {
    // `true` is TS2322 under Solid 2.0.4's types: never reported without the layer's answer.
    assert!(reported_in(&TSX, "<div draggable />").is_empty());
    let accepted = Setup {
        accepted: Some(Answer::Yes),
        ..TSX
    };
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TSX
    };
    assert_eq!(reported_in(&accepted, "<div draggable />"), ["draggable"]);
    assert!(reported_in(&rejected, "<div draggable />").is_empty());
    // `false` written in place goes through the gate too: a project's JSX types may reject it
    // (sol-pr22-r2 B3, `draggable?: "true" | "false"`), and nothing is reported without the
    // layer's answer.
    assert!(reported_in(&TSX, "<img draggable={false} />").is_empty());
    assert!(reported_in(&rejected, "<img draggable={false} />").is_empty());
    assert_eq!(
        reported_in(&accepted, "<img draggable={false} />"),
        ["draggable={false}"]
    );
    // sol-pr22-r2 B3: TS2367 (`1 === 2`) and TS2352 (`false as "false"`) in the attribute are
    // among the codes asked (`REJECTED`, asserted in `run`): a rejected answer is silent.
    for jsx in [
        "<img draggable={1 === 2 ? \"true\" : false} />",
        "<img draggable={(false as \"false\")} />",
    ] {
        assert!(reported_in(&TSX, jsx).is_empty(), "{jsx}");
        assert!(reported_in(&rejected, jsx).is_empty(), "{jsx}");
    }
    // A `false` through a binding goes through the gate.
    assert!(reported_in(&TSX, "<img draggable={NO} />").is_empty());
    assert_eq!(
        reported_in(&accepted, "<img draggable={NO} />"),
        ["draggable={NO}"]
    );
    // Pragmas: the last leading directive is TypeScript's (the coverage fact).
    let source = format!(
        "// @ts-nocheck\n// @ts-check\n{PRELUDE}export const App = () => <div draggable />;\n"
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
        let source = format!("{pragmas}{PRELUDE}export const App = () => <div draggable />;\n");
        assert_eq!(run(&TSX, &source).0.len(), reported, "{pragmas}");
    }
}

#[test]
fn hydration() {
    // sol-pr22-r2 B1: a hydrating client adopts the server's element, which another branch may
    // have printed with the keyword: silent unless the host says nothing hydrates.
    let source = "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <div id=\"t\" draggable>Drag target</div>\n  : <div id=\"t\" draggable=\"true\">Drag target</div>;\n";
    let inverse = "// @ts-nocheck\nexport const App = props => props.hydrating\n  ? <img draggable={false} />\n  : <img draggable=\"false\" />;\n";
    for hydratable in [Known::Known(true), Known::Unknown] {
        let setup = Setup {
            dialect: SourceType::tsx(),
            hydratable: hydratable.clone(),
            ..JSX
        };
        assert!(run(&setup, source).0.is_empty());
        assert!(run(&setup, inverse).0.is_empty());
        // The element's JSX runs whenever its function does, on the server and the client:
        // the server prints this element, the client adopts it (lane A's TRUE rows in apps
        // that render on the server).
        let setup = Setup {
            hydratable: hydratable.clone(),
            ..JSX
        };
        assert_eq!(
            reported_in(&setup, "<div draggable />"),
            ["draggable"],
            "{hydratable:?}"
        );
        assert_eq!(
            reported_in(
                &setup,
                "<section><label><input spellcheck={false} /></label></section>"
            ),
            ["spellcheck={false}"],
            "{hydratable:?}"
        );
        // A condition or a component between them: what the server printed there is not known.
        for jsx in [
            "<div>{c() && <div draggable />}</div>",
            "<div>{c() ? <img draggable={false} /> : null}</div>",
            "<Card><div draggable /></Card>",
        ] {
            assert!(reported_in(&setup, jsx).is_empty(), "{hydratable:?} {jsx}");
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
    // sol-pr22-r2 B2: CSS (`-webkit-user-drag`) may decide the drag either way; the report says
    // only what Solid prints. (Where the styles keep any press from dragging, `user-drag:
    // none`, whether it is draggable changes nothing: silent, `styles_that_keep_a_press_from_dragging`.)
    for (jsx, keyword) in [
        (
            "<div draggable style=\"-webkit-user-drag: element\" />",
            "\"true\"",
        ),
        (
            "<img draggable={false} style=\"opacity: 0.5\" />",
            "\"false\"",
        ),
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
    reported("<div draggable={true} />", &["draggable={true}"]);
    reported("<div draggable />", &["draggable"]);
    silent("<div draggable={false} />");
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
    reported("<div draggable={!c()} />", &["draggable={!c()}"]);
    // Its valid cases.
    for jsx in [
        "<div draggable=\"true\" />",
        "<div draggable=\"false\" />",
        "<span aria-expanded=\"false\" />",
        "<p translate=\"no\" />",
        "<div draggable={c()} />",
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
                    1 => "<img draggable={false} />".to_owned(),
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
    let jsx = "(props.on ? <div draggable={true} /> : null)";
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
        ("<Card><div draggable /></Card>", "draggable"),
        ("<Card header={<div draggable />} />", "draggable"),
        (
            "<Card><ul><li draggable={YES}>a</li></ul></Card>",
            "draggable={YES}",
        ),
        (
            "<Card><img draggable={false} /></Card>",
            "draggable={false}",
        ),
        ("<Local><div draggable /></Local>", "draggable"),
        (
            "<div><Card><span draggable>x</span></Card></div>",
            "draggable",
        ),
        ("<Card><Card><p draggable>x</p></Card></Card>", "draggable"),
        // Review: inserted where an element renders (the parser's rearranging aside: the
        // client inserts through the DOM, the server's foster parenting keeps the element).
        ("<p><Card><div draggable /></Card></p>", "draggable"),
        ("<table><Card><div draggable /></Card></table>", "draggable"),
        (
            "<ul><For each={props.l}>{(i) => <li draggable>{i}</li>}</For></ul>",
            "draggable",
        ),
        ("<Card>{c() && <b draggable />}</Card>", "draggable"),
        ("<Show when={c()}><div draggable /></Show>", "draggable"),
        ("<div>{c() && <b draggable />}</div>", "draggable"),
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
        "<Card><select><option><b draggable /></option></select></Card>",
        "<Card><template><b draggable /></template></Card>",
        "<Card><noscript><b draggable /></noscript></Card>",
        "<Card><div innerHTML={props.h}><b draggable /></div></Card>",
        "<Card><div {...props}><b draggable /></div></Card>",
        // Something else on the element may write it.
        "<Card><div {...props} draggable /></Card>",
        "<Card><div ref={props.r} draggable /></Card>",
        // A value not proven; the states agree.
        "<Card><div draggable={c()} /></Card>",
        "<Card><div draggable={false} /></Card>",
        "<Card><img draggable /></Card>",
        // The component's own prop, not an element's attribute.
        "<Card draggable />",
        // Review: inserted where it may not render as built, as an element written there
        // would not be (an inert `<template>`, a `<noscript>`, a classic `<select>`, SVG
        // content, a custom element that may not slot it, an ancestor's spread, `ref` or
        // content writer), through a component, a conditional or a `<Show>`.
        "<template><Card><div draggable /></Card></template>",
        "<template>{c() && <b draggable />}</template>",
        "<template><Show when={c()}><div draggable /></Show></template>",
        "<noscript><Card><div draggable /></Card></noscript>",
        "<select><Card><li draggable /></Card></select>",
        "<select>{c() && <li draggable />}</select>",
        "<select><Show when={c()}><li draggable /></Show></select>",
        "<select><option>{c() && <b draggable />}</option></select>",
        "<svg>{c() && <div draggable />}</svg>",
        "<svg><g>{c() && <div draggable />}</g></svg>",
        "<svg>{c() && <g>{c() && <div draggable />}</g>}</svg>",
        "<svg><Card><div draggable /></Card></svg>",
        "<my-el><Card><div draggable /></Card></my-el>",
        "<my-el>{c() && <b draggable />}</my-el>",
        "<div {...props}><Card><div draggable /></Card></div>",
        "<div {...props}>{c() && <b draggable />}</div>",
        "<div ref={props.r}><Card><div draggable /></Card></div>",
        "<div ref={props.r}>{c() && <b draggable />}</div>",
        "<div textContent={props.t}><Card><b draggable /></Card></div>",
        "<div textContent={props.t}>{c() && <b draggable />}</div>",
        "<Card><template><Card><b draggable /></Card></template></Card>",
    ] {
        let source = module(jsx);
        assert!(run(&JSX, &source).0.is_empty(), "{jsx}");
    }
    // Where the project may hydrate (a component between: what the server printed there is not
    // known), or no build renders it: silent.
    let source = module("<Card><div draggable /></Card>");
    for hydratable in [Known::Known(true), Known::Unknown] {
        let setup = Setup { hydratable, ..JSX };
        assert!(run(&setup, &source).0.is_empty());
    }
    let source = format!(
        "{PRELUDE}import {{ Card }} from \"./card\";\nexport const App = () => {{ if (true) return null; return <Card><div draggable /></Card>; }};\n"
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
        "<div><tEMPLATE><div draggable /></tEMPLATE></div>",
        "<div><nOSCRIPT><div draggable /></nOSCRIPT></div>",
        "<div><tEXTAREA><div draggable /></tEXTAREA></div>",
        "<div><tITLE><div draggable /></tITLE></div>",
        "<div><pLAINTEXT><div draggable /></pLAINTEXT></div>",
        "<div><sELECT><div draggable /></sELECT></div>",
        "<div><select><oPTION><div draggable /></oPTION></select></div>",
        "<div><sELECT><oPTION><div draggable /></oPTION></sELECT></div>",
        "<div><sVG><b /><div draggable /></sVG></div>",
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
        ("<div draggable={!c()} />", "draggable={!c()}"),
        ("<img draggable={c() > 1} />", "draggable={c() > 1}"),
        (
            "<span draggable={c() === 1 || !c()}>x</span>",
            "draggable={c() === 1 || !c()}",
        ),
    ] {
        reported(jsx, &[span]);
    }
    for jsx in [
        "<div draggable={c() && true} />",
        "<div draggable={c() ? true : false} />",
        "<div draggable={c() ? \"true\" : \"false\"} />",
        "<button draggable={!c()} />",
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
    for (spell_checker, count) in [
        (Known::Unknown, 1),
        (Known::Known(true), 1),
        (Known::Known(false), 0),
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
            "{:?}",
            render.spell_checker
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
    let jsx = "<div draggable><button role=\"radio\" aria-checked={c() === 1} /></div>";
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
        "let input;\nreturn <><i ref={input} /><img ref={input} draggable={false} /></>;",
        // A key of a `const` object literal read only as `r.key`.
        "const r = { current: null };\nreturn <img ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { current: null };\nconst f = () => r.current;\nreturn <img ref={(el) => { r.current = el; }} draggable={false} />;",
        // Below an ancestor whose `ref` only keeps its element: in its children, in a nested
        // root inserted there.
        "let stage;\nreturn <div ref={stage}><img draggable={false} /></div>;",
        // A literal kept in a `let`; the platform's focus, now or from the global timers.
        "let named = false;\nreturn <input ref={(el) => { named = true; }} spellcheck={false} />;",
        "let named = false;\nreturn <input ref={(el) => { named = true; setTimeout(() => el.focus({ preventScroll: true }), 0); }} spellcheck={false} />;",
        "return <input ref={(el) => el.focus()} spellcheck={false} />;",
        "return <input ref={(el) => queueMicrotask(() => { el.select(); })} spellcheck={false} />;",
        "return <input ref={(el) => requestAnimationFrame(() => el.blur())} spellcheck={false} />;",
        "const r = { current: null };\nreturn <div ref={(el) => (r.current = el)}>{c() ? null : <div><img draggable={false} /></div>}</div>;",
        "let a, b;\nreturn <div ref={a}><p ref={b}><Show when={c()}><img draggable={false} /></Show></p></div>;",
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
        // An object that escapes, a key it does not hold, an accessor or a spread in it.
        "const r = { current: null };\nprops.take(r);\nreturn <img ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { current: null };\nreturn <img ref={(el) => (r.other = el)} draggable={false} />;",
        "const r = { set current(v) {} };\nreturn <img ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { ...props.o, current: null };\nreturn <img ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { __proto__: props.p, current: null };\nreturn <img ref={(el) => (r.other = el)} draggable={false} />;",
        "let r = { current: null };\nreturn <img ref={(el) => (r.current = el)} draggable={false} />;",
        "const r = { current: null };\nreturn <img ref={(el) => (r[\"current\"] = el)} draggable={false} />;",
        "const r = { current: null };\nprops.o = { r };\nreturn <img ref={(el) => (r.current = el)} draggable={false} />;",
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
        "return <div ref={props.r}>{c() ? null : <img draggable={false} />}</div>;",
        "let a;\nreturn <div ref={a}><p ref={props.r}>{c() && <img draggable={false} />}</p></div>;",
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
        let source = format!("export function App(props) {{\n{body}\n}}\n");
        run(&JSX, &source).0.len()
    };
    for body in [
        "const tool = () => props.words ? { toolparamdescription: props.words } : {};\nreturn <input type=\"search\" {...tool()} spellcheck={false} />;",
        "const tool = () => { return props.on && { \"data-tool\": props.name }; };\nreturn <input {...tool()} spellcheck={false} />;",
        "return <input type=\"search\" {...{ \"data-x\": \"1\" }} spellcheck={false} />;",
        "return <input spellcheck={false} {...{ \"aria-label\": props.label }} />;",
        "const form = () => (props.tool ? { toolname: props.tool } : {});\nreturn <form {...form()}><input spellcheck={false} /></form>;",
        "return <section {...{ \"data-a\": 1 }}><img draggable={false} /></section>;",
    ] {
        assert_eq!(answers(body), 1, "{body}");
    }
    for body in [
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

/// Recall round's precision: a press never starts a drag on an element whose own (or, for
/// `pointer-events`, an ancestor's) styles say `pointer-events: none` or `user-drag: none`,
/// read from the project's stylesheets (`Host::drag_styles`) and the markup: whether it is
/// draggable changes nothing.
#[test]
fn styles_that_keep_a_press_from_dragging() {
    let with = |css: &'static str, jsx: &str| {
        let setup = Setup {
            styles: Some(css),
            ..JSX
        };
        reported_in(&setup, jsx).len()
    };
    let css = ".chanwin .kplate .kart-img { pointer-events: none }
        .chanwin .kna > * { pointer-events: none }
        .board-card__link { -webkit-user-drag: none }
        @layer c { .frame { .picture { pointer-events: none } } }
        .drag-off { user-drag: none }";
    for jsx in [
        "<img class=\"kart-img\" src={props.s} draggable={false} />",
        "<div class=\"kplate\"><img class=\"kart-img\" draggable={false} /></div>",
        "<a class=\"board-card__link\" href=\"/x\" draggable={false}>x</a>",
        "<div class=\"kna\"><img draggable={false} /></div>",
        "<div class=\"kna\"><Show when={props.s}>{(s) => <img src={s()} draggable={false} />}</Show></div>",
        "<img class={[\"x\", \"kart-img\"]} draggable={false} />",
        "<img class={props.big ? \"kart-img big\" : \"kart-img\"} draggable={false} />",
        "<div class=\"picture\"><img draggable={false} /></div>",
        // The markup's own: a utility class, an inline style.
        "<img class=\"pointer-events-none\" draggable={false} />",
        "<div class=\"pointer-events-none\"><img draggable={false} /></div>",
        "<img style={{ \"pointer-events\": \"none\" }} draggable={false} />",
        "<img style=\"-webkit-user-drag: none\" draggable={false} />",
    ] {
        let source =
            format!("import {{ Show }} from \"solid-js\";\nexport const App = (props) => {jsx};\n");
        let setup = Setup {
            styles: Some(css),
            ..JSX
        };
        assert_eq!(run(&setup, &source).0.len(), 0, "{jsx}");
    }
    for jsx in [
        // A class only some renders write; another parent; `user-drag` is not inherited; a
        // pseudo-element's rule; another class.
        "<img class={props.off ? \"kart-img\" : \"\"} draggable={false} />",
        "<img classList={{ \"kart-img\": props.off }} draggable={false} />",
        "<div class=\"kcard-art\"><img draggable={false} /></div>",
        "<div class=\"drag-off\"><img draggable={false} /></div>",
        "<img class=\"mbx-art\" draggable={false} />",
        "<img style={{ \"pointer-events\": props.p }} draggable={false} />",
        "<img class=\"hover:pointer-events-none\" draggable={false} />",
    ] {
        assert_eq!(with(css, jsx), 1, "{jsx}");
    }
    // A pseudo-element's rule, a state the markup does not show: nothing for the element.
    assert_eq!(
        with(
            ".a::before { pointer-events: none } .b:disabled { pointer-events: none }",
            "<img class=\"a b\" draggable={false} />"
        ),
        1
    );
    // No stylesheet read: the markup alone.
    reported(
        "<img class=\"kart-img\" draggable={false} />",
        &["draggable={false}"],
    );
    // A stylesheet module's class, by its member's name.
    let source = "import styles from \"./Sampler.module.css\";\nexport const App = () => <img class={styles.picture} draggable={false} />;\n";
    let setup = Setup {
        styles: Some(".picture { pointer-events: none }"),
        ..JSX
    };
    assert_eq!(run(&setup, source).0.len(), 0);
    let source = "import styles from \"./Sampler.module.css\";\nexport const App = () => <img class={styles.other} draggable={false} />;\n";
    assert_eq!(run(&setup, source).0.len(), 1);
}
