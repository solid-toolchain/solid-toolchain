//! Per-prop constancy (`solid_semantic::prop_constancy`, facts-gaps F12/L7): a component this
//! module alone renders, every tag passing a constant or nothing. Runtime agreement (a dropped
//! case never changes, a kept one goes stale) is `solid_equiv/tests/prop_constancy.rs`.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::evaluation::{Evaluation, Inputs};
use solid_semantic::prop_constancy::{Constancy, PropConstancy, Unproven};
use solid_semantic::{Imports, Origins, Values, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The answer for `key` of the function whose body holds the comment `/*name*/`, and every
/// prop's ([`PropConstancy::every`]).
fn constancy(source: &str, name: &str, key: &str) -> (Constancy, Constancy) {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
    };
    let evaluation = Evaluation::new();
    let found = PropConstancy::find(&module.program, &scoping, &calls, &|expression| {
        evaluation.of(&inputs, expression).constant()
    });
    let at = source
        .find(&format!("/*{name}*/"))
        .unwrap_or_else(|| panic!("no /*{name}*/")) as u32;
    let id = calls.enclosing(at);
    (found.prop(id, key), found.every(id))
}

fn prop(source: &str, key: &str) -> Constancy {
    constancy(source, "C", key).0
}

fn unknown(constancy: Constancy) -> Option<Unproven> {
    match constancy {
        Constancy::Constant => None,
        Constancy::Unknown(why) => Some(why),
    }
}

#[test]
fn literals_at_every_tag_are_constant() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text="hello" /><Label text="world" on n={1} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    // Absent at one tag: `undefined` there, constant everywhere.
    assert_eq!(prop(source, "on"), Constancy::Constant);
    assert_eq!(prop(source, "n"), Constancy::Constant);
    // Never passed: `undefined`.
    assert_eq!(prop(source, "other"), Constancy::Constant);
    assert_eq!(constancy(source, "C", "text").1, Constancy::Constant);
}

#[test]
fn constants_the_evaluation_fact_proves() {
    let source = r#"
const LABEL = "x";
const SIZE = 2 * 3;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text={LABEL} size={SIZE} t={`a${LABEL}`} /><Label text={"y"} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "size"), Constancy::Constant);
    assert_eq!(prop(source, "t"), Constancy::Constant);
}

#[test]
fn one_expression_at_one_tag_is_unknown() {
    let source = r#"
import { createSignal } from "solid-js";
const [name, setName] = createSignal("a");
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text="a" /><Label text={name()} other="b" /></>;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Changing(_))
    ));
    // The other keys stay constant.
    assert_eq!(prop(source, "other"), Constancy::Constant);
    assert!(matches!(
        unknown(constancy(source, "C", "x").1),
        Some(Unproven::Changing(_))
    ));
    // A parameter (a row's item), a `let`: not constant.
    let source = r#"
let n = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label text={p.x} /><Label n={n} /></>;
"#;
    assert!(unknown(prop(source, "text")).is_some());
    assert!(unknown(prop(source, "n")).is_some());
}

#[test]
fn a_spread_makes_every_prop_unknown() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label text="a" /><Label {...p} /></>;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Spread(_))
    ));
    assert!(matches!(
        unknown(prop(source, "other")),
        Some(Unproven::Spread(_))
    ));
    // A literal of plain data properties at static keys: its keys are attributes.
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label {...{ text: "a", "data-x": 1 }} /><Label {...{ n: p.n }} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "data-x"), Constancy::Constant);
    assert!(matches!(
        unknown(prop(source, "n")),
        Some(Unproven::Changing(_))
    ));
    // A getter, a computed key, `__proto__`, a nested spread: unknown.
    for spread in [
        "{ get text() { return 1; } }",
        "{ [k]: 1 }",
        "{ __proto__: { text: 1 } }",
        "{ ...o }",
    ] {
        let source = format!(
            "const k = 'text'; const o = {{}};\nfunction Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = () => <Label {{...{spread}}} />;\n"
        );
        assert!(
            matches!(unknown(prop(&source, "text")), Some(Unproven::Spread(_))),
            "{spread}"
        );
    }
}

#[test]
fn a_namespaced_attribute_makes_every_prop_unknown() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <Label text="a" prop:x="b" />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Namespaced(_))
    ));
}

#[test]
fn every_render_site_must_be_a_tag_of_this_module() {
    for (why, source) in [
        (
            "exported",
            "export function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\" />;",
        ),
        (
            "exported later",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\" />;\nexport { Label };",
        ),
        (
            "default export",
            "export default function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\" />;",
        ),
        (
            "called directly",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\" />{Label({ text: p.x })}</>;",
        ),
        (
            "a row callback",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\" />{p.items.map(Label)}</>;",
        ),
        (
            "passed",
            "import { Dynamic } from \"@solidjs/web\";\nfunction Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <><Label text=\"a\" /><Dynamic component={Label} text={1} /></>;",
        ),
        (
            "stored",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const forms = { Label };\nexport const App = () => <Label text=\"a\" />;",
        ),
        (
            "never rendered",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => null;",
        ),
        // With a closing tag (the call graph counts its name as an escaping use, and keeps the
        // first escape only): every other use is still seen.
        (
            "closing tag, exported later",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\">t</Label>;\nexport { Label };",
        ),
        (
            "closing tag, default export",
            "export default function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = () => <Label text=\"a\">t</Label>;",
        ),
        (
            "closing tag, called directly",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\">t</Label>{Label({ text: p.x })}</>;",
        ),
        (
            "closing tag, passed",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nexport const App = (p) => <><Label text=\"a\">t</Label>{p.wrap(Label)}</>;",
        ),
        (
            "closing tag, aliased",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\nconst L = Label;\nexport const App = (p) => <><Label text=\"a\">t</Label><L text={p.x} /></>;",
        ),
        (
            "eval",
            "function Label(props) { /*C*/ return <b>{props.text}</b>; }\neval(\"\");\nexport const App = () => <Label text=\"a\" />;",
        ),
    ] {
        assert_eq!(
            unknown(prop(source, "text")),
            Some(Unproven::Sites),
            "{why}"
        );
    }
}

#[test]
fn children_are_a_prop() {
    let source = r#"
function Box(props) { /*C*/ return <div>{props.children}</div>; }
export const App = (p) => <><Box title="a">text</Box><Box title="b" /></>;
"#;
    assert_eq!(prop(source, "children"), Constancy::Constant);
    assert_eq!(prop(source, "title"), Constancy::Constant);
    let source = r#"
function Box(props) { /*C*/ return <div>{props.children}</div>; }
export const App = (p) => <><Box title="a">{p.x}</Box><Box title="b">"x"</Box></>;
"#;
    assert!(matches!(
        unknown(prop(source, "children")),
        Some(Unproven::Changing(_))
    ));
    // The other keys stay constant.
    assert_eq!(prop(source, "title"), Constancy::Constant);
    // An element, a function child: not constant.
    for child in ["<i />", "{() => 1}", "{\"x\"}"] {
        let source = format!(
            "function Box(props) {{ /*C*/ return <div>{{props.children}}</div>; }}\nexport const App = () => <Box>{child}</Box>;\n"
        );
        assert!(unknown(prop(&source, "children")).is_some(), "{child}");
    }
}

#[test]
fn ref_and_jsx_values_are_never_constant() {
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <Label ref={() => {}} text={<i />} />;
"#;
    assert!(unknown(prop(source, "ref")).is_some());
    assert!(unknown(prop(source, "text")).is_some());
}

/// A module of `components` components, each rendered by `tags` tags passing `props` props.
fn module(components: usize, tags: usize, props: usize) -> String {
    let mut source = String::new();
    for c in 0..components {
        source.push_str(&format!(
            "function C{c}(props) {{ /*C{c}*/ const p = props.p0; return <b>{{p}}</b>; }}\n"
        ));
    }
    source.push_str("export const App = () => <>");
    for c in 0..components {
        for _ in 0..tags {
            source.push_str(&format!("<C{c}"));
            for p in 0..props {
                source.push_str(&format!(" p{p}=\"v\""));
            }
            source.push_str(" />");
        }
    }
    source.push_str("</>;\n");
    source
}

/// Builds the fact and asks every component about every key.
fn ask_all(source: &str, components: usize, props: usize) {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None);
    let origins = Origins::find(&module.program, &scoping, &imports);
    let inputs = Inputs {
        scoping: &scoping,
        calls: &calls,
        values: &values,
        origins: &origins,
        imports: &imports,
    };
    let evaluation = Evaluation::new();
    let found = PropConstancy::find(&module.program, &scoping, &calls, &|expression| {
        evaluation.of(&inputs, expression).constant()
    });
    for c in 0..components {
        let at = source.find(&format!("/*C{c}*/")).unwrap() as u32;
        let id = calls.enclosing(at);
        for p in 0..props {
            assert_eq!(found.prop(id, &format!("p{p}")), Constancy::Constant);
        }
        assert_eq!(found.every(id), Constancy::Constant);
    }
}

/// n components × n tags × n props, each grown alone (the others fixed at 4), every component
/// asked about every key: one walk of the module, the answers hash lookups. A version that
/// walked the module per component, rescanned a component's tags per key, or matched each tag
/// against every site would be quadratic in one of them.
#[test]
fn components_tags_and_props_cost_linear_work() {
    scaling::assert_linear(
        "prop constancy: n components",
        64,
        |n| (module(n, 4, 4), n),
        |(source, n)| ask_all(source, *n, 4),
    );
    scaling::assert_linear(
        "prop constancy: n tags",
        64,
        |n| module(4, n, 4),
        |source| ask_all(source, 4, 4),
    );
    scaling::assert_linear(
        "prop constancy: n props",
        64,
        |n| (module(4, 4, n), n),
        |(source, n)| ask_all(source, 4, *n),
    );
}
