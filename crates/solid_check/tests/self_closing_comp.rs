mod support;

use oxc_allocator::Allocator;
use solid_check::{Check, SelfClosingComp};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;

const RULE: &str = "solid/self-closing-comp";

fn run(rule: &'static SelfClosingComp, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check: &'static dyn Check = rule;
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

fn options(component: Option<&str>, html: Option<&str>) -> &'static SelfClosingComp {
    SelfClosingComp::with_options(component, html).unwrap()
}

/// `source` with every diagnostic's fix applied; the result reports nothing.
fn fixed_with(rule: &'static SelfClosingComp, source: &str) -> String {
    let diagnostics = run(rule, source);
    assert!(!diagnostics.is_empty(), "{source}");
    let mut fixed = source.to_owned();
    for diagnostic in diagnostics.iter().rev() {
        assert_eq!(diagnostic.code, RULE);
        assert_eq!(diagnostic.suggestions.len(), 1);
        fixed = diagnostic.suggestions[0].apply(&fixed);
    }
    assert!(run(rule, &fixed).is_empty(), "{fixed}");
    fixed
}

fn fixed(source: &str) -> String {
    fixed_with(&SelfClosingComp::DEFAULT, source)
}

#[test]
fn registered_with_the_defaults() {
    let rule = solid_check::rule(RULE).unwrap();
    assert_eq!(rule.rule(), RULE);
    assert!(std::ptr::eq(
        options(None, None),
        options(Some("all"), Some("all"))
    ));
    assert!(SelfClosingComp::with_options(Some("some"), None).is_err());
    assert!(SelfClosingComp::with_options(None, Some("custom")).is_err());
}

#[test]
fn empty_elements_self_close() {
    assert_eq!(fixed("const a = <div></div>;"), "const a = <div />;");
    assert_eq!(
        fixed("const a = <Comp a={1} b=\"x\"></Comp>;"),
        "const a = <Comp a={1} b=\"x\" />;"
    );
    assert_eq!(
        fixed("const a = <ui.Dialog></ui.Dialog>;"),
        "const a = <ui.Dialog />;"
    );
    assert_eq!(
        fixed("const a = (\n  <div>\n    \t\n  </div>\n);"),
        "const a = (\n  <div />\n);"
    );
    // Nested: both, applied together.
    assert_eq!(
        fixed("const a = <Comp><div></div></Comp>;"),
        "const a = <Comp><div /></Comp>;"
    );
    // A comment in the tag stays.
    assert_eq!(
        fixed("const a = <div /* c */></div>;"),
        "const a = <div /* c */ />;"
    );
    // `\r\n`, tabs.
    assert_eq!(
        fixed("const a = <div>\r\n\t\r\n</div>;"),
        "const a = <div />;"
    );
    // Generic components and namespaced names.
    assert_eq!(
        fixed("const a = <Comp<string>></Comp>;"),
        "const a = <Comp<string> />;"
    );
    assert_eq!(
        fixed("const a = <svg:rect></svg:rect>;"),
        "const a = <svg:rect />;"
    );
}

#[test]
fn children_kept() {
    for source in [
        "const a = <div> </div>;",
        "const a = <div>&nbsp;</div>;",
        "const a = <div>{' '}</div>;",
        "const a = <div>{/* note */}</div>;",
        "const a = <div>\n  text\n</div>;",
        "const a = <Comp><img /></Comp>;",
        "const a = <></>;",
        "const a = <div />;",
        // A non-breaking space the trim drops, but SSR reads as an `<option>`'s value.
        "const a = <option>\n\u{a0}\n</option>;",
        // A spread ignores `children` when the element has any, whitespace included.
        "const a = <div {...p}>\n</div>;",
        "const a = <my-el a=\"1\" {...p}>\n</my-el>;",
        // So does a child property.
        "const a = <div children={x}>\n</div>;",
        "const a = <p innerHTML={x}>\n</p>;",
        "const a = <view textContent={x}>\n</view>;",
        "const a = <b innerText=\"t\">\n</b>;",
    ] {
        assert!(
            run(&SelfClosingComp::DEFAULT, source).is_empty(),
            "{source}"
        );
    }
}

#[test]
fn options_html_and_component() {
    let void = options(None, Some("void"));
    let none = options(None, Some("none"));
    let components_none = options(Some("none"), None);
    assert_eq!(
        fixed_with(void, "const a = <div/>;"),
        "const a = <div></div>;"
    );
    assert_eq!(
        fixed_with(void, "const a = <div />;"),
        "const a = <div></div>;"
    );
    assert_eq!(
        fixed_with(void, "const a = <img></img>;"),
        "const a = <img />;"
    );
    assert_eq!(
        fixed_with(none, "const a = <img />;"),
        "const a = <img></img>;"
    );
    assert_eq!(
        fixed_with(none, "const a = <div /* c */ / >;"),
        "const a = <div /* c */></div>;"
    );
    assert_eq!(
        fixed_with(components_none, "const a = <ui.Comp a={1} />;"),
        "const a = <ui.Comp a={1}></ui.Comp>;"
    );
    // Not the other kind.
    assert!(run(components_none, "const a = <div></div>;").len() == 1);
    assert!(run(none, "const a = <Comp></Comp>;").len() == 1);
    assert!(run(none, "const a = <div></div>;").is_empty());
    assert!(run(components_none, "const a = <Comp></Comp>;").is_empty());
    // A namespaced name always self-closes.
    assert!(run(none, "const a = <svg:rect />;").is_empty());
}

#[test]
fn server_only_code() {
    let source = "async function f() { \"use server\"; return <div></div>; }\nconst a = <p></p>;";
    let diagnostics = run(&SelfClosingComp::DEFAULT, source);
    assert_eq!(support::spans(source, &diagnostics), ["<p>"]);
}

/// eslint-plugin-solid 0.20.1's suite, with its options: every valid case silent, every
/// invalid one reported with the plugin's output.
#[test]
fn eslint_plugin_solid() {
    let default = &SelfClosingComp::DEFAULT;
    for (valid, rule) in [
        ("let el = <Component name=\"Foo\" />;", default),
        ("let el = <Compound.Component name=\"Foo\" />;", default),
        (
            "let el = <Component><img src=\"picture.png\" /></Component>;",
            default,
        ),
        (
            "let el = <Compound.Component><img src=\"picture.png\" /></Compound.Component>;",
            default,
        ),
        (
            "let el = <Component>\n      <Component name=\"Foo\" />\n    </Component>;",
            default,
        ),
        (
            "let el = <Compound.Component>\n      <Compound.Component />\n    </Compound.Component>",
            default,
        ),
        ("let el = <Component name=\"Foo\"> </Component>;", default),
        (
            "let el = <Compound.Component name=\"Foo\"> </Compound.Component>;",
            default,
        ),
        (
            "let el = <Component name=\"Foo\">            </Component>;",
            default,
        ),
        ("let el = <div>&nbsp;</div>", default),
        ("let el = <div>{' '}</div>", default),
        ("let el = <div></div>;", options(None, Some("none"))),
        ("let el = <img></img>;", options(None, Some("none"))),
        ("let el = <div></div>;", options(None, Some("void"))),
        (
            "let el = (\n        <div>\n        </div>\n      )",
            options(None, Some("none")),
        ),
        (
            "let el = <Component></Component>",
            options(Some("none"), None),
        ),
    ] {
        assert!(run(rule, valid).is_empty(), "{valid}");
    }
    for (invalid, rule, output) in [
        ("let el = <div></div>;", default, "let el = <div />;"),
        ("let el = <img></img>;", default, "let el = <img />;"),
        (
            "let el = <div/>;",
            options(None, Some("void")),
            "let el = <div></div>;",
        ),
        (
            "let el = <div />;",
            options(None, Some("void")),
            "let el = <div></div>;",
        ),
        (
            "let el = <img/>;",
            options(None, Some("none")),
            "let el = <img></img>;",
        ),
        (
            "let el = <img />;",
            options(None, Some("none")),
            "let el = <img></img>;",
        ),
        (
            "let el = (\n        <div>\n        </div>\n      );",
            default,
            "let el = (\n        <div />\n      );",
        ),
        (
            "let el = (\n        <Component>\n        </Component>\n      );",
            default,
            "let el = (\n        <Component />\n      );",
        ),
        (
            "let el = <Component />;",
            options(Some("none"), None),
            "let el = <Component></Component>;",
        ),
    ] {
        assert_eq!(run(rule, invalid).len(), 1, "{invalid}");
        assert_eq!(fixed_with(rule, invalid), output, "{invalid}");
    }
}

/// Review fix (#30): comments written in the closing tag (or among the whitespace children's
/// line) are kept, moved before ` />`.
#[test]
fn comments_in_the_closing_tag_are_kept() {
    assert_eq!(
        fixed("const a = <div></div /* keep */>;"),
        "const a = <div /* keep */ />;"
    );
    assert_eq!(
        fixed("const a = <Comp>\n</Comp /* a */ /* b */>;"),
        "const a = <Comp /* a */ /* b */ />;"
    );
    assert_eq!(
        fixed("const a = <div></ /* @ts-expect-error */ div>;"),
        "const a = <div /* @ts-expect-error */ />;"
    );
    assert_eq!(
        fixed("const a = <div></div // why\n>;"),
        "const a = <div // why\n />;"
    );
}
