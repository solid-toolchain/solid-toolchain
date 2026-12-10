mod support;
use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use support::scaling::assert_linear;
use support::*;

const RULE: &str = "solid/event-handlers";

/// A file TypeScript does not check: `support::check` parses TSX, so these sources open with
/// `// @ts-nocheck`.
const NOCHECK: &str = "// @ts-nocheck\n";

fn unchecked(source: &str) -> String {
    format!("{NOCHECK}{source}")
}

/// The rule on `source` parsed as `source_type`, with the host's `checkJs`; the same when the
/// host gives it only when asked (`Host::ask_programs`, round 4).
fn check_as(source: &str, source_type: SourceType, checks_js: bool) -> Vec<Diagnostic> {
    let programs = solid_semantic::host::TypeScope::from_option(Some(checks_js));
    let given = run_under(source, source_type, programs, None);
    let ask = || programs;
    let asked = run_under(
        source,
        source_type,
        programs,
        Some(solid_semantic::host::AskPrograms(&ask)),
    );
    assert_eq!(given, asked, "{source}");
    given
}

fn run_under(
    source: &str,
    source_type: SourceType,
    programs: solid_semantic::host::TypeScope,
    ask_programs: Option<solid_semantic::host::AskPrograms<'_>>,
) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let options = AnalysisOptions {
        host: solid_semantic::host::Host {
            programs: if ask_programs.is_some() {
                solid_semantic::host::TypeScope::Unknown
            } else {
                programs
            },
            ask_programs,
            ..Default::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// Reported, with no fix: the fix-offer gate (#232 part A) withholds it where the module
/// visibly replaces or observes a built-in, or may run code from a string (fact F4). Each
/// caller names the reason F4 finds.
fn withheld(source: &str) {
    let source = unchecked(source);
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
}

fn renamed(source: &str) -> String {
    fixed(RULE, &unchecked(source))
        .strip_prefix(NOCHECK)
        .expect("the header")
        .to_owned()
}

#[test]
fn a_function_written_as_an_attribute() {
    for (source, expected) in [
        (
            "const a = <button onclick={() => go()} />;",
            "const a = <button onClick={() => go()} />;",
        ),
        (
            "const a = <div onclick={function (e) { go(e); }} />;",
            "const a = <div onClick={function (e) { go(e); }} />;",
        ),
        (
            "const go = () => {};\nconst a = <div oncLICK={go} />;",
            "const go = () => {};\nconst a = <div onClick={go} />;",
        ),
        (
            "function go() {}\nconst a = <input oninput={go} />;",
            "function go() {}\nconst a = <input onInput={go} />;",
        ),
        // The declared spelling, or the event capitalized.
        (
            "const a = <div ondblclick={() => {}} />;",
            "const a = <div onDblClick={() => {}} />;",
        ),
        (
            "const a = <div ondoubleclick={() => {}} />;",
            "const a = <div onDblClick={() => {}} />;",
        ),
        // An SVG element, an object literal spread: the same attribute.
        (
            "const a = <circle onclick={() => {}} />;",
            "const a = <circle onClick={() => {}} />;",
        ),
        (
            "const a = <div {...{ id: \"x\" }} onclick={() => {}} />;",
            "const a = <div {...{ id: \"x\" }} onClick={() => {}} />;",
        ),
    ] {
        assert_eq!(renamed(source), expected, "{source}");
    }
    // The fix-offer gate (#232 part A): Solid's bound form written as an attribute is an
    // array, whose string `setAttribute` runs as an inline handler (F4: code from a string);
    // a custom element touches the DOM group (it may observe its attributes).
    withheld("const a = <div onmousedown={[(id, e) => pick(id, e), 1]} />;");
    withheld("const a = <my-el onselect={() => {}} />;");
    let source = unchecked("const a = <div onclick={() => go()} />;");
    let diagnostics = check(RULE, &source);
    assert_eq!(spans(&source, &diagnostics), ["onclick={() => go()}"]);
    assert!(diagnostics[0].message.contains("never runs"));
}

#[test]
fn a_capture_spelling_has_no_fix() {
    let source = unchecked("const a = <div onclickcapture={() => {}} />;");
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    assert!(
        diagnostics[0]
            .message
            .contains("addEventListener(\"click\"")
    );
}

#[test]
fn no_rename_onto_a_name_already_there() {
    let source = unchecked("const a = <div onClick={a} onclick={() => {}} />;");
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn a_value_not_known_to_be_a_function() {
    for source in [
        // The inline handler attribute: code the browser runs.
        r#"const a = <div onclick="go()" />;"#,
        r#"const a = <div onclick={"go()"} />;"#,
        "const code = \"go()\";\nconst a = <div onclick={code} />;",
        // It may hold code.
        "const a = <div onclick={props.handler} />;",
        "const a = <div onclick={make()} />;",
        "import { go } from \"./go\";\nconst a = <div onclick={go} />;",
        "let go = () => {};\ngo = other;\nconst a = <div onclick={go} />;",
        "const a = <div onclick />;",
        // Solid's names.
        "const a = <div onClick={() => {}} />;",
        "const a = <div onClIcK={() => {}} />;",
    ] {
        assert_none(RULE, &unchecked(source));
    }
}

#[test]
fn not_a_native_element_the_dom_output_lays_out() {
    for source in [
        // A component's props are its own.
        "const a = <Button onclick={() => {}} onDoubleClick={() => {}} />;",
        "const a = <ui.Button onclick={() => {}} />;",
        // The compiler's error (`on:` was removed in Solid 2).
        "const a = <div on:click={() => {}} />;",
        "const a = <svg:rect onclick={() => {}} />;",
    ] {
        assert_none(RULE, &unchecked(source));
    }
    let source = unchecked("const a = <mesh onclick={() => {}} />;");
    assert!(check_with(RULE, &source, true).is_empty());
    // A DOM compile (`check_with`'s): `<mesh>` is an `HTMLUnknownElement`, reported. The
    // output mode unknown: `a_host_s_universal_output`.
    assert_eq!(check_with(RULE, &source, false).len(), 1);
}

/// Audit 3, g2 FP-5 (#147): a project host's `render.generate` (not the compile's `universal`
/// option, which a project's analysis never sets): under `"universal"` every native element is
/// the custom renderer's, whose `createElement` receives `{ onDoubleClick: h }` as written (a
/// Three-style renderer uses React's spellings); under `{ dynamic }`, every tag the list leaves
/// out. No DOM advice, no rename. Unknown output (review of #150, B4): silent on a lower-case
/// name no HTML, SVG or MathML element has (`mesh`); reported on the DOM's elements.
#[test]
fn a_host_s_universal_output() {
    use solid_semantic::host::{Known, OutputMode, RenderConfig};
    let source = unchecked(
        "export function Scene() { const h = () => {}; return <group><mesh onDoubleClick={h} onClickCapture={h} onclick={h} /><div onclick={h} /></group>; }",
    );
    let run = |render: &RenderConfig| {
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
        let options = AnalysisOptions {
            host: solid_semantic::host::Host {
                render,
                ..Default::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(RULE).expect("a rule");
        let diagnostics = solid_check::run(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(check, Severity::Warning)],
        );
        diagnostics
            .iter()
            .map(|diagnostic| {
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect::<Vec<_>>()
    };
    let universal = RenderConfig {
        generate: Known::Known(OutputMode::Universal),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(run(&universal), Vec::<String>::new());
    let dynamic = RenderConfig {
        generate: Known::Known(OutputMode::Dynamic(vec!["div".to_owned()])),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(run(&dynamic), ["onclick={h}"]);
    // Unknown output (review of #150, B4): `<mesh>` is no HTML, SVG or MathML element, so
    // most likely a universal renderer's: silent. `<div>` is the DOM's in any DOM build.
    assert_eq!(run(&RenderConfig::UNKNOWN), ["onclick={h}"]);
    // A DOM build, stated: `<mesh>` is an `HTMLUnknownElement` there, its handlers as written.
    let dom = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        ..RenderConfig::UNKNOWN
    };
    assert_eq!(
        run(&dom),
        [
            "onDoubleClick={h}",
            "onClickCapture={h}",
            "onclick={h}",
            "onclick={h}"
        ]
    );
}

#[test]
fn react_spellings() {
    assert_eq!(
        renamed("const a = <div onDoubleClick={() => {}} />;"),
        "const a = <div onDblClick={() => {}} />;"
    );
    // A value not known to be a handler may be code: reported, no rename.
    let source = unchecked("const a = <div onDoubleClick={props.onDoubleClick} />;");
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    // A constant with a spread is bound as a listener: the attribute's name would be the
    // fix, withheld by the fix-offer gate (#232 part A): F4 takes a string on an `on…`
    // attribute for code.
    withheld(r#"const a = <div {...{ id: "x" }} onDoubleClick="go()" />;"#);
    for source in [
        "const a = <div onClickCapture={() => {}} />;",
        "const a = <div onMouseDownCapture={handlers.down} />;",
    ] {
        let source = unchecked(source);
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty());
    }
    for source in [
        // A declared event that ends in `capture`.
        "const a = <div onGotPointerCapture={() => {}} />;",
        "const a = <div onLostPointerCapture={() => {}} />;",
        // A custom element may fire such an event itself.
        "const a = <my-el onDoubleClick={() => {}} />;",
        "const a = <button is=\"my-button\" onClickCapture={() => {}} />;",
        // A constant is written as an attribute, not bound.
        r#"const a = <div onDoubleClick="go()" />;"#,
        // Not known to be bound: a local the compiler may fold.
        "const a = <div onDoubleClick={handler} />;",
    ] {
        assert_none(RULE, &unchecked(source));
    }
}

#[test]
fn a_constant_bound_as_a_listener_with_a_spread() {
    // The rename to the inline handler attribute is withheld by the fix-offer gate (#232
    // part A): F4 takes a string, or a constant folded under an `on…` name, for code.
    for source in [
        r#"const a = <div {...{ id: "x" }} onClick="go()" />;"#,
        "const a = <div {...{ id: \"x\" }} onClick={5} />;",
    ] {
        withheld(source);
    }
    // Reported without a fix: a spread the rule cannot see (it may carry the handler), a
    // name that is no declared event.
    for source in [
        r#"const a = <div {...rest} onClick="go()" />;"#,
        "const a = <div {...rest} onClick={5} />;",
        "const a = <div onFoo />;\nconst b = <div {...{ id: \"x\" }} onFoo />;",
    ] {
        let source = unchecked(source);
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        assert!(diagnostics[0].message.contains("it throws"), "{source}");
    }
    for source in [
        // Without a spread the compiler writes the inline handler attribute, as `onclick` would.
        r#"const a = <div onClick="go()" />;"#,
        "const a = <div onClick={5} />;",
        // Falsy: never bound.
        r#"const a = <div {...rest} onClick="" />;"#,
        "const a = <div {...rest} onClick={0} />;",
        "const a = <div {...rest} onClick={false} />;",
        "const a = <div {...rest} onClick={() => {}} />;",
    ] {
        assert_none(RULE, &unchecked(source));
    }
}

#[test]
fn object_literal_spreads() {
    // TypeScript does not check a spread's undeclared props: reported in a checked file too.
    for (source, expected) in [
        (
            "const go = () => {};\nconst a = <div {...{ onclick: go }} />;",
            "const go = () => {};\nconst a = <div {...{ onClick: go }} />;",
        ),
        (
            "const onclick = () => {};\nconst a = <div {...{ onclick }} />;",
            "const onclick = () => {};\nconst a = <div {...{ onClick: onclick }} />;",
        ),
        (
            "const a = <div {...{ \"onclick\": () => {} }} />;",
            "const a = <div {...{ \"onClick\": () => {} }} />;",
        ),
        (
            "const a = <div {...{ onclick() {} }} />;",
            "const a = <div {...{ onClick() {} }} />;",
        ),
        (
            "const a = <div {...{ onDoubleClick: () => {} }} />;",
            "const a = <div {...{ onDblClick: () => {} }} />;",
        ),
    ] {
        assert_eq!(fixed(RULE, source), expected, "{source}");
    }
    // An undeclared name: reported, no rename.
    let diagnostics = check(RULE, "const a = <div {...{ onFoo: \"go()\" }} />;");
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    // A declared handler's value is checked by TypeScript in a spread.
    let source = "const a = <div {...{ onClick: \"go()\" }} />;";
    assert_none(RULE, source);
    assert_eq!(check(RULE, &unchecked(source)).len(), 1);
    // Getters and computed keys are not read.
    for source in [
        "const a = <div {...{ get onclick() { return () => {}; } }} />;",
        "const a = <div {...{ [name]: () => {} }} />;",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn only_where_typescript_does_not_check_attributes() {
    let source = "const a = <div onclick={() => {}} onDoubleClick={() => {}} />;";
    // TypeScript's errors (TS2322): neither attribute is declared.
    assert!(check_as(source, SourceType::tsx(), false).is_empty());
    assert_eq!(check_as(source, SourceType::jsx(), false).len(), 2);
    // `checkJs`, `// @ts-check`: TypeScript checks the JavaScript file.
    assert!(check_as(source, SourceType::jsx(), true).is_empty());
    assert!(check_as(&format!("// @ts-check\n{source}"), SourceType::jsx(), false).is_empty());
    // `// @ts-nocheck` turns it off in any dialect.
    assert_eq!(
        check_as(
            &format!("// @ts-nocheck\n{source}"),
            SourceType::tsx(),
            false
        )
        .len(),
        2
    );
    assert_eq!(
        check_as(
            &format!("// @ts-nocheck\n{source}"),
            SourceType::jsx(),
            true
        )
        .len(),
        2
    );
}

#[test]
fn an_any_spread_in_a_checked_file_is_asked() {
    let source = "const a = <div {...props} onclick={() => {}} />;";
    let (diagnostics, pending) = check_typed(RULE, source, |ask, token| {
        assert_eq!((ask, token), (Ask::Any, "props"));
        Answer::Yes
    });
    assert_eq!(spans(source, &diagnostics), ["onclick={() => {}}"]);
    assert_eq!(pending.len(), 1);
    // A typed spread, or no type layer: TypeScript's.
    let (diagnostics, _) = check_typed(RULE, source, |_, _| Answer::No);
    assert!(diagnostics.is_empty());
    assert_none(RULE, source);
    // A member's name is the token.
    let source = "const a = <div {...props.rest} onDoubleClick={() => {}} />;";
    let (diagnostics, _) = check_typed(RULE, source, |ask, token| {
        assert_eq!((ask, token), (Ask::Any, "rest"));
        Answer::Yes
    });
    assert_eq!(diagnostics.len(), 1);
    // Two spreads, or one that is no identifier or member: not asked.
    for source in [
        "const a = <div {...a} {...b} onclick={() => {}} />;",
        "const a = <div {...f()} onclick={() => {}} />;",
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |_, _| Answer::Yes);
        assert!(diagnostics.is_empty() && pending.is_empty(), "{source}");
    }
    // A spread's declared handler with a constant: asked too.
    let source = "const a = <div {...props} {...{ onClick: \"go()\" }} />;";
    let (diagnostics, _) = check_typed(RULE, source, |_, _| Answer::Yes);
    assert_eq!(diagnostics.len(), 1);
}

/// eslint-plugin-solid 0.20.1's `event-handlers` suite (MIT), in a file TypeScript does not
/// check. Every valid case is silent; each invalid one is reported (with the plugin's fix) or
/// listed as an intentional non-report with its reason.
#[test]
fn eslint_plugin_solid_suite() {
    let valid = [
        "const onfoo = () => 42;\nlet el = <div onClick={onfoo} />;",
        "const string = 'string' + some_func();\nlet el = <div onLy={string} />",
        "function Component(props) {\n  return <div onClick={props.onClick} />;\n}",
        "function Component(props) {\n  return <div onFoo={props.onFoo} />;\n}",
        "let el = <div onLy={() => {}} />;",
        "let el = <foo.bar only=\"true\" />;",
        "let el = <div onDblClick={() => {}} />;",
        "const onClick = () => 42;\nlet el = <div {...{ onClick }} />;",
        "let el = <div onclick={onclick} />",
        "let el = <div only={only} />",
        "let el = <button onClick={() => setCount(count() + 1)} />;",
        "let el = <div onclick=\"alert('hi')\" />;",
        "let el = <div only=\"static\" />;",
    ];
    for source in valid {
        assert_none(RULE, &unchecked(source));
    }
    // `attr:` and `on:` are the compiler's errors in Solid 2 (removed namespaces).
    for source in [
        "let el = <div attr:only={() => {}} />;",
        "let el = <div on:ly={() => {}} />;",
    ] {
        assert_none(RULE, &unchecked(source));
    }
    let fixed_to = [
        (
            "let el = <div onclick={() => setCount(1)} />;",
            "let el = <div onClick={() => setCount(1)} />;",
        ),
        (
            "let el = <div ondoubleclick={() => {}} />;",
            "let el = <div onDblClick={() => {}} />;",
        ),
        (
            "let el = <div onDoubleClick={() => {}} />;",
            "let el = <div onDblClick={() => {}} />;",
        ),
        // Its Solid 1 cases that are Solid 2 bugs too.
        (
            "let el = <div onclick={() => {}} />",
            "let el = <div onClick={() => {}} />",
        ),
        (
            "let el = <div oncLICK={() => {}} />",
            "let el = <div onClick={() => {}} />",
        ),
        (
            "let el = <div ondblclick={() => {}} />;",
            "let el = <div onDblClick={() => {}} />;",
        ),
    ];
    for (source, expected) in fixed_to {
        assert_eq!(renamed(source), expected, "{source}");
    }
    // `only`, `onfoobar` (invalid #1, #18): no event Solid's JSX types declare, but the function
    // is written as the attribute's text (lane A, proven on Solid 2.0.4): reported, no fix.
    for source in [
        "let el = <div only={() => {}} />",
        "let el = <div onfoobar={() => {}} />;",
    ] {
        // Placed in a page (review 7 B7): unplaced, silent.
        assert_none(RULE, &unchecked(source));
        let diagnostics = check(RULE, &mounted(&unchecked(source)));
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // Intentionally not reported.
    for source in [
        // `static-handler-v2`: without a spread the compiler writes the constant into the
        // template as the attribute, which the browser lower-cases: the inline handler
        // `onclick="alert('hi')"`, the plugin's own fix. Behaves the same (fuzzer's oracle).
        "let el = <div onClick=\"alert('hi')\" />;",
        // Solid 1's `detected-attr`: in Solid 2 an attribute, as written.
        "let el = <div only />",
        "let el = <div onLy />",
        "let el = <div onLy=\"string\" />",
        "let el = <div onLy={5} />",
        "let el = <div onLy={\"string\"} />",
        "const string = 'string';\nlet el = <div onLy={string} />",
        // Solid 1's `capitalization`: Solid 2 binds `click` for any upper-case third letter.
        "let el = <div onClIcK={() => {}} />",
        // `warnOnSpread` (Solid < 1.6): a spread's handlers are bound in Solid 2.
        "const handleClick = () => 42;\nlet el = <div {...{ onClick: handleClick, foo }} />;",
    ] {
        assert_none(RULE, &unchecked(source));
    }
}

/// Review M1: the pragmas TypeScript ignores (a block comment, one after a directive, an
/// earlier `@ts-nocheck` overridden by a later `@ts-check`) leave a `.tsx` file checked: the
/// attribute is TypeScript's error (TS2322), not the rule's.
#[test]
fn pragmas_typescript_ignores() {
    for source in [
        "/* @ts-nocheck */\nexport const a = <div onclick={() => {}} />;",
        "\"use client\";\n// @ts-nocheck\nexport const a = <div onclick={() => {}} />;",
        "// @ts-nocheck\n// @ts-check\nexport const a = <div onclick={() => {}} />;",
    ] {
        assert!(
            check_as(source, SourceType::tsx(), false).is_empty(),
            "{source}"
        );
    }
    // The last pragma wins the other way too.
    let source = "// @ts-check\n// @ts-nocheck\nexport const a = <div onclick={() => {}} />;";
    assert_eq!(check_as(source, SourceType::tsx(), false).len(), 1);
}

/// A name that merely starts with `on` and names no event (`once`, `online`, `onfoobar`) is an
/// attribute: a function written there is its source text, whatever the author meant the name
/// as (lane A of the eslint-plugin-solid evaluation, which overrides review L2's silence: the
/// attribute never holds anything but the function's text). Reported with no fix (no declared
/// name to write). Silent on a custom element (its code may read a property), for a value not
/// known to be a function, and for a string (the attribute's text, as written).
#[test]
fn names_that_are_no_event() {
    for (source, count) in [
        (
            "const go = () => {};\nconst a = <div once={go} online={go} />;",
            2,
        ),
        ("const a = <div onfoobar={() => {}} />;", 1),
        ("let el = <div only={() => {}} />", 1),
        ("function go() {}\nlet el = <span onfoo={go} />", 1),
        ("let el = <div onfoo={[() => {}, 1]} />", 1),
        ("let el = <div {...{ onfoo: () => {} }} />", 1),
    ] {
        // Placed in a page (review 7 B7).
        let source = mounted(&unchecked(source));
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), count, "{source}");
        for diagnostic in &diagnostics {
            assert!(diagnostic.suggestions.is_empty(), "{source}");
            assert!(
                diagnostic.message.contains("as text, and it never runs"),
                "{}",
                diagnostic.message
            );
        }
    }
    for source in [
        "const a = <my-el oncustom={() => {}} />;",
        "const a = <div is=\"my-el\" oncustom={() => {}} />;",
        "let el = <div only={only} />",
        "let el = <div only={props.f} />",
        "let el = <div only=\"() => {}\" />",
        "let el = <div on:foobar={() => {}} />",
        "let el = <div onFoobar={() => {}} />",
        "let el = <Comp onfoobar={() => {}} />",
        // Review-a B3 (twin `overrides.jsx`): a later writer of the name is what the element
        // keeps (the last wins), so the function is never written: a later literal spread's
        // key (in any case), a later attribute, a later spread the rule cannot see.
        "const handler = () => \"f\";\nlet el = <div {...{ onfoo: handler }} {...{ onfoo: \"configured\" }} />",
        "const handler = () => \"f\";\nlet el = <div onfoo={handler} {...{ ONFOO: \"configured\" }} />",
        "const handler = () => \"f\";\nlet el = <div onfoo={handler} {...props} />",
        "const handler = () => \"f\";\nlet el = <div onclick={handler} {...{ onclick: \"go()\" }} />",
    ] {
        assert_none(RULE, &mounted(&unchecked(source)));
    }
    // Review lane-a F2: `prop:onclick` sets the handler property, which reflects no
    // attribute: the attribute keeps the function's text, which never runs.
    let source = mounted(&unchecked(
        "const handler = () => \"f\";\nlet el = <div onclick={handler} prop:onclick={null} />",
    ));
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // An earlier writer is replaced by the function: still reported. (A string there is
    // inline handler code the module holds, which may reach any element: review 8.)
    let source = mounted(&unchecked(
        "const handler = () => \"f\";\nlet el = <div {...{ onfoo: 1 }} onfoo={handler} />",
    ));
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
}

/// Review L3: a spread that is no object literal may carry the handler itself, so a rename
/// could replace (or add to) its handler: reported, never fixed.
#[test]
fn no_fix_with_a_spread_that_may_carry_the_handler() {
    for source in [
        "const go = () => {};\nconst a = <div {...props} onclick={go} />;",
        // Base floor (review 6 B2): a later spread the rule cannot read is no proven writer,
        // so base's report stands.
        "const a = <div onclick={() => {}} {...props} />;",
        "const a = <div {...rest} onDoubleClick={() => {}} />;",
        r#"const a = <div {...rest} onDoubleClick="go()" />;"#,
        r#"const a = <div {...rest} onClick="go()" />;"#,
        r#"const a = <div onClick="track()" {...props} />;"#,
    ] {
        let source = unchecked(source);
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // A later spread may supply the handler: the constant is then never bound.
    let source = unchecked(r#"const a = <div onClick="track()" {...props} />;"#);
    let message = &check(RULE, &source)[0].message;
    assert!(message.contains("unless the spread after it"), "{message}");
    let source = unchecked(r#"const a = <div {...props} onClick="track()" />;"#);
    let message = &check(RULE, &source)[0].message;
    assert!(!message.contains("unless"), "{message}");
    // A later object literal spread that sets the same name replaces the constant.
    assert_none(
        RULE,
        &unchecked(r#"const a = <div onClick="track()" {...{ onClick: go }} />;"#),
    );
    // Only object literal spreads: the rename would be safe, but the fix-offer gate (#232
    // part A) withholds it: F4 takes the string on an `on…` attribute for code.
    withheld(r#"const a = <div {...{ id: "x" }} onClick="go()" />;"#);
}

/// Review L4: Solid binds `onBegin`/`onEnd`/`onRepeat` to `begin`/`end`/`repeat`, while SVG
/// animations fire `beginEvent`/`endEvent`/`repeatEvent`: a rename would never fire.
#[test]
fn svg_animation_events_have_no_fix() {
    for (name, event) in [
        ("onbegin", "beginEvent"),
        ("onend", "endEvent"),
        ("onrepeat", "repeatEvent"),
    ] {
        let source = unchecked(&format!("const a = <animate {name}={{() => {{}}}} />;"));
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        assert!(
            diagnostics[0].message.contains(&format!("\"{event}\"")),
            "{}",
            diagnostics[0].message
        );
    }
}

/// Merge gate B2: each fix alone checks the names already there, so two findings renaming to
/// the same name each passed, and a fix-all applying both left two `onDblClick` (the first
/// handler dropped). A rename is withheld (the report kept) when another finding on the element
/// renames to the same name, or the target is on the element in any spelling (an ASCII case
/// variant binds the same event).
#[test]
fn no_fix_when_two_renames_meet() {
    for source in [
        "const a = <div ondblclick={() => a()} onDoubleClick={() => b()} />;",
        "const a = <div ondoubleclick={() => a()} ondblclick={() => b()} />;",
        "const a = <div {...{ ondblclick: () => a() }} {...{ onDoubleClick: () => b() }} />;",
    ] {
        let source = unchecked(source);
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 2, "{source}");
        for diagnostic in &diagnostics {
            assert!(
                diagnostic.suggestions.is_empty(),
                "{source}: {diagnostic:?}"
            );
        }
    }
    // One attribute in two spellings: in a client-only build the later is what the element
    // keeps (review-a B3), and its rename meets the earlier one's name in another case:
    // reported once, no fix. Where a server's markup may be hydrated (`check`'s unknown
    // `hydratable`), each spelling is printed and the parser keeps the first: both reported
    // (review 10 B3).
    for source in [
        "const a = <div onclick={() => a()} oncLick={() => b()} />;",
        "const a = <div {...{ onclick: () => a(), oncLick: () => b() }} />;",
    ] {
        let source = unchecked(source);
        let diagnostics = check_spa(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 2, "{source}");
        assert!(
            diagnostics.iter().all(|found| found.suggestions.is_empty()),
            "{source}"
        );
    }
    // The target in another spelling: `onCLICK` is a listener for `click` too.
    for source in [
        "const a = <div onclick={() => a()} onCLICK={() => b()} />;",
        "const a = <div ondoubleclick={() => a()} onDBLCLICK={() => b()} />;",
        r#"const a = <div {...{ id: "x" }} onClick="go()" ONCLICK="x()" />;"#,
    ] {
        let source = unchecked(source);
        let diagnostics = check(RULE, &source);
        assert!(!diagnostics.is_empty(), "{source}");
        for diagnostic in &diagnostics {
            assert!(
                diagnostic.suggestions.is_empty(),
                "{source}: {diagnostic:?}"
            );
        }
    }
    // One finding alone still gets its fix, its own spelling aside.
    assert_eq!(
        renamed("const a = <div ondblClick={() => a()} id=\"x\" />;"),
        "const a = <div onDblClick={() => a()} id=\"x\" />;"
    );
}

/// Merge gate B1: the clash check and the later-spread check are hash lookups, built once per
/// element, not scans per finding (quadratic took ~2 s for 32k in a release build). N
/// attributes on one element, one per line. Counted work (`solid_kernel::work`: the walk and
/// each attribute the rule looks at), never timed.
#[test]
fn many_attributes_on_one_element_stay_linear() {
    let renames = |n: usize| {
        let mut source = String::from("const h = () => {};\nconst a = <div\n");
        for index in 0..n {
            source.push_str(&format!("  onClick{index}={{h}}\n  onmousedown={{h}}\n"));
        }
        source.push_str("/>;\n");
        unchecked(&source)
    };
    let spreads = |n: usize| {
        let mut source = String::from("const a = <div\n  {...p}\n");
        for index in 0..n {
            source.push_str(&format!(
                "  onClick=\"x{index}\"\n  {{...{{ a{index}: 1 }}}}\n"
            ));
        }
        source.push_str("/>;\n");
        unchecked(&source)
    };
    for (what, make) in [
        ("renames", &renames as &dyn Fn(usize) -> String),
        ("spreads", &spreads),
    ] {
        assert_linear(
            &format!("attributes on one element, {what}"),
            2_048,
            |n| (Analyzed::new(make(n), SourceType::tsx(), dom_options()), n),
            // Every `onmousedown`, every `onClick` but the last is replaced by the next one (the
            // last writer wins, review-a B3; the compile merges a spread's props into one
            // object literal, whose last key is kept: review lane-a B5): one report, the
            // writers found once per element.
            |(analyzed, _)| assert_eq!(analyzed.run(RULE).len(), 1, "{what}"),
        );
    }
}

/// Round 4: JavaScript with no pragma is read as unchecked until an element has a finding; the
/// host's coverage (which may cost a search of the workspace's configs) is asked only then.
#[test]
fn coverage_is_asked_only_for_a_finding() {
    use solid_semantic::host::{AskPrograms, TypeScope};
    let asked = std::cell::Cell::new(0);
    let ask = || {
        asked.set(asked.get() + 1);
        TypeScope::Unchecked
    };
    let run = |source: &str| {
        run_under(
            source,
            SourceType::jsx(),
            TypeScope::Unknown,
            Some(AskPrograms(&ask)),
        )
        .len()
    };
    assert_eq!(run("const a = <button onClick={() => go()} />;"), 0);
    assert_eq!(asked.get(), 0);
    assert_eq!(run("const a = <button onclick={() => go()} />;"), 1);
    assert_eq!(asked.get(), 1);
    // TypeScript's dialect decides alone.
    let module = "const a = <button onclick={() => go()} />;";
    assert_eq!(
        run_under(
            module,
            SourceType::tsx(),
            TypeScope::Unknown,
            Some(AskPrograms(&ask))
        )
        .len(),
        0
    );
    assert_eq!(asked.get(), 1);
}

/// Review lane-a B5, F2: one last-writer model in the compiler's order (`solid_check::writers`).
/// Each case run in the official compiler's DOM output (dev and prod, `rt/events.jsx`,
/// `p/my/order`): a constant replaced by a later writer binds `h` (a click runs it once, no
/// error); a React spelling replaced by `null` binds nothing; a static attribute is written by
/// the template before the dynamic one, whatever the source order; SVG keeps the case; a
/// `prop:` on a name with no reflecting property writes an expando; a `const` object's keys
/// are known.
#[test]
fn the_last_writer_in_the_compiler_s_order() {
    for source in [
        // B5.
        "const h = () => {};\nlet el = <div {...{ onClick: 1, onClick: h }} />",
        "const h = () => {};\nlet el = <div {...{ onClick: 1 }} onClick={h} />",
        "const h = () => {};\nlet el = <div onClick={1} {...{ title: \"t\" }} {...{ ...{ onClick: h } }} />",
        "const h = () => {};\nlet el = <div {...{ onDoubleClick: h }} {...{ onDoubleClick: null }} />",
        "const h = () => {};\nlet el = <div {...{ onDoubleClick: h }} {...{ onDoubleClick: undefined }} />",
        "const h = () => {};\nconst later = { onClick: h };\nlet el = <div {...{ onClick: 1 }} {...later} />",
        // Replaced in any case on an HTML element.
        "const h = () => \"f\";\nlet el = <div onfoo={h} {...{ ONFOO: \"configured\" }} />",
    ] {
        assert_none(RULE, &mounted(&unchecked(source)));
    }
    for source in [
        // F2: the template's static attribute is written first; the dynamic write wins.
        "const h = () => \"f\";\nlet el = <div onfoo={h} ONFOO=\"configured\" />",
        "const h = () => \"f\";\nlet el = <div onfoo={h} ONFOO />",
        // An expando property, no attribute.
        "const h = () => \"f\";\nlet el = <div onfoo={h} prop:onfoo=\"configured\" />",
        // SVG keeps the case: `ONFOO` is another attribute.
        "const h = () => \"f\";\nlet el = <svg onfoo={h} ONFOO=\"configured\" />",
        "const h = () => \"f\";\nlet el = <svg {...{ onfoo: h }} {...{ ONFOO: \"configured\" }} />",
        // A `const` object whose keys are known and hold no `onfoo`.
        // (`onbar: 0`: a string there is inline handler code, which may reach any element.)
        "const h = () => \"f\";\nconst text = { onbar: 0, title: \"c\" };\nlet el = <div onfoo={h} {...text} />",
        // The constant is the last writer: reported.
        "let el = <div {...{ onClick: h, onClick: 1 }} />",
        "const h = () => {};\nlet el = <div onClick={h} {...{ onClick: 1 }} />",
    ] {
        // Placed in a page: a report base never made needs it (review 7 B7).
        assert_eq!(
            check(RULE, &mounted(&unchecked(source))).len(),
            1,
            "{source}"
        );
    }
    // Review 3 B3 (p/r3/refw e1; runtime dom, dev and prod: `onfoo="c"`): the element's own
    // `ref` may write the attribute after every other; review 3 nit (p/r3/writers w13): a
    // spread key no attribute may be named makes `setAttribute` throw and stops the render.
    for source in [
        "const h = () => \"f\";\nlet el = <div onfoo={h} ref={(el) => { el.setAttribute(\"onfoo\", \"c\"); }} />",
        "const h = () => \"f\";\nconst w = (el) => { el.setAttribute(\"onfoo\", \"c\"); };\nlet el = <div onfoo={h} ref={w} />",
        "const h = () => \"f\";\nlet el = <div onfoo={h} ref={props.r} />",
        "const h = () => \"f\";\nlet el = <div onfoo={h} {...{ \"title \": \"c\" }} />",
        "const h = () => \"f\";\nlet el = <div onfoo={h} {...{ \"1x\": \"c\" }} />",
    ] {
        assert_none(RULE, &mounted(&unchecked(source)));
    }
    for source in [
        "const h = () => \"f\";\nlet kept;\nlet el = <div onfoo={h} ref={kept} />",
        "const h = () => \"f\";\nlet kept;\nlet el = <div onfoo={h} ref={(el) => { kept = el; }} />",
        "const h = () => \"f\";\nlet el = <div onfoo={h} {...{ \"data-x\": \"c\", \"xlink:title\": \"c\" }} />",
    ] {
        assert_eq!(
            check(RULE, &mounted(&unchecked(source))).len(),
            1,
            "{source}"
        );
    }
    // A `const` object another statement may change: its keys are not known.
    for source in [
        "const h = () => \"f\";\nconst text = { title: \"c\" };\ntext.onfoo = \"x\";\nlet el = <div onfoo={h} {...text} />",
        "const h = () => \"f\";\nconst text = { title: \"c\" };\nprops.f(text);\nlet el = <div onfoo={h} {...text} />",
        "const h = () => \"f\";\nconst text = { [props.k]: \"c\" };\nlet el = <div onfoo={h} {...text} />",
    ] {
        assert_none(RULE, &mounted(&unchecked(source)));
    }
}
