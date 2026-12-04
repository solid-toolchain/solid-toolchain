//! Per-prop constancy (`solid_semantic::prop_constancy`, facts-gaps F12/L7, #145): a component
//! this module alone renders, every tag passing a value the compiler writes plain, a constant,
//! or nothing. Runtime agreement (a dropped
//! case never changes, a kept one goes stale) is `solid_equiv/tests/prop_constancy.rs`.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::evaluation::{Evaluation, Inputs};
use solid_semantic::prop_constancy::{Constancy, PropConstancy, Unproven};
use solid_semantic::{AnalysisOptions, Imports, Needs, Origins, Values, analyze, build_scoping};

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
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let found = PropConstancy::find(
        &module.program,
        &scoping,
        &calls,
        analyzed.jsx(),
        &|expression| evaluation.of(&inputs, expression).constant(),
    );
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
    // A member read, a call, an `in` test, a tagged template, a member inside a literal: the
    // compiler passes a getter, read again at each read.
    for value in [
        "p.x",
        "f()",
        "\"k\" in p",
        "tag`x`",
        "{ a: p.x }",
        "[p.x]",
        "p?.x",
        "p[k]",
    ] {
        let source = format!(
            "function Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = (p) => <Label text={{{value}}} />;\n"
        );
        assert!(
            matches!(unknown(prop(&source, "text")), Some(Unproven::Changing(_))),
            "{value}"
        );
    }
}

#[test]
fn values_the_compiler_passes_plain_never_change() {
    // `{ text: item }`, `{ id: id }`, `{ n: n }`: a data property evaluated once when the tag
    // runs, whatever the binding holds later (#145).
    let source = r#"
import { For, Show } from "solid-js";
let n = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <>
  <For each={p.rows}>{(item) => <Label text={item} n={n} />}</For>
  <Show when={p.cur} keyed>{(id) => <Label text={id} n={n} />}</Show>
</>;
setInterval(() => n++, 1);
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "n"), Constancy::Constant);
    assert_eq!(constancy(source, "C", "text").1, Constancy::Constant);
    // A recursive component forwarding its own value (solid-start's `SerovalViewer`): the
    // root passes an object literal of functions, each level the identifier it read.
    let source = r#"
import { For } from "solid-js";
function Tree(props) {
  /*C*/
  const ctx = props.ctx;
  return <For each={props.node.children}>{(child) => <Tree ctx={ctx} node={child} />}</For>;
}
export const App = (p) => <Tree ctx={{ get: (i) => p.read(i) }} node={p.root} />;
"#;
    assert_eq!(prop(source, "ctx"), Constancy::Constant);
    // `node` is a getter at the root.
    assert!(matches!(
        unknown(prop(source, "node")),
        Some(Unproven::Changing(_))
    ));
    // A member read in the root's literal makes it a getter (`get ctx() { return { … }; }`).
    let source = source.replace(
        "{ get: (i) => p.read(i) }",
        "{ get: (i) => p.read(i), n: p.n }",
    );
    assert!(matches!(
        unknown(prop(&source, "ctx")),
        Some(Unproven::Changing(_))
    ));
    // Functions, operators, `new`, `this`, `void`, `typeof`, a sequence, an array of
    // identifiers: plain.
    for value in [
        "() => p.x",
        "function () { return p.x; }",
        "x + 1",
        "-x",
        "`a${x}`",
        "x ? 1 : 2",
        "x && y",
        "[x]",
        "new Foo()",
        "void 0",
        "typeof x",
        "(x, y)",
    ] {
        let source = format!(
            "let x = 1, y = 2;\nfunction Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = (p) => <Label text={{{value}}} />;\n"
        );
        assert_eq!(prop(&source, "text"), Constancy::Constant, "{value}");
    }
}

#[test]
fn the_static_marker_is_not_honored() {
    // Whether a build reads `/*@static*/` is an option (`staticMarker`): a marked member read
    // may be a getter.
    let source = r#"
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <Label text={/*@static*/ p.x} />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Changing(_))
    ));
}

#[test]
fn typescript_wrappers_keep_a_plain_value() {
    let source = r#"
let x: string | undefined = "a";
function Label(props: { text: string }) { /*C*/ return <b>{props.text}</b>; }
export const App = () => <><Label text={x!} /><Label text={x as string} /><Label text={x satisfies unknown as string} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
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
    // A literal the compiler passes plain is one source object, read at each access: its
    // values are the ones the tag evaluated. One with a member read is behind a function
    // (`mergeProps(() => ({ … }))`), evaluated again at each read: only its constants count.
    let source = r#"
let x = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label {...{ text: x, el: <i /> }} n={x} /><Label {...{ m: x, u: p.u, k: "k" }} /></>;
"#;
    assert_eq!(prop(source, "text"), Constancy::Constant);
    assert_eq!(prop(source, "el"), Constancy::Constant);
    assert_eq!(prop(source, "n"), Constancy::Constant);
    assert_eq!(prop(source, "k"), Constancy::Constant);
    for key in ["m", "u"] {
        assert!(
            matches!(unknown(prop(source, key)), Some(Unproven::Changing(_))),
            "{key}"
        );
    }
    // A spread literal holding an accessor (opus-pr151 S2): no member inside, so the literal is
    // "plain" to the compiler, but `get text()` runs at every read. Not a data property: the
    // literal is no source of attributes, and every key is unknown.
    for accessor in [
        "{ get text() { return v; } }",
        "{ set text(x) {}, other: 1 }",
        "{ text() { return v; } }",
    ] {
        let source = format!(
            "let v = 1;\nfunction Label(props) {{ /*C*/ return <b>{{props.text}}</b>; }}\nexport const App = () => <Label {{...{accessor}}} />;\n"
        );
        assert!(
            matches!(unknown(prop(&source, "text")), Some(Unproven::Spread(_))),
            "{accessor}"
        );
    }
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
        // The same holes with a value every visible tag passes plain: still not seen.
        let plain = format!("let v = 1;\n{}", source.replace("text=\"a\"", "text={v}"));
        assert!(
            why == "never rendered" || plain.contains("text={v}"),
            "{why}"
        );
        assert_eq!(
            unknown(prop(&plain, "text")),
            Some(Unproven::Sites),
            "{why}, plain"
        );
    }
    // A spread at one tag hides the key: a value passed plain elsewhere does not help.
    let source = r#"
let v = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <><Label text={v} /><Label {...p.rest} /></>;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Spread(_))
    ));
    // A plain value after the spread does not either (a spread may define getters for any key).
    let source = r#"
let v = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <Label {...p.rest} text={v} />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Spread(_))
    ));
    // A plain value and a getter for the same key at one tag: the last one wins, a getter.
    let source = r#"
let v = 1;
function Label(props) { /*C*/ return <b>{props.text}</b>; }
export const App = (p) => <Label text={v} text={p.x} />;
"#;
    assert!(matches!(
        unknown(prop(source, "text")),
        Some(Unproven::Changing(_))
    ));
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
    // An element, a getter child, several children (a getter of an array: text around an
    // expression, a comment container beside it): not constant.
    for child in [
        "<i />",
        "<>x</>",
        "{p.x}",
        "{f()}",
        " {x} ",
        "a{x}",
        "{x}{/* c */}",
        "{x}{x}",
    ] {
        let source = format!(
            "let x = 1;\nfunction Box(props) {{ /*C*/ return <div>{{props.children}}</div>; }}\nexport const App = (p) => <Box>{child}</Box>;\n"
        );
        assert!(unknown(prop(&source, "children")).is_some(), "{child}");
    }
    // One expression the compiler passes plain (`children: value`): a function, a literal, an
    // identifier.
    for child in [
        "{() => <i />}",
        "{(row) => row.name}",
        "{\"x\"}",
        "{x}",
        "{[x]}",
    ] {
        let source = format!(
            "let x = 1;\nfunction Box(props) {{ /*C*/ return <div>{{props.children}}</div>; }}\nexport const App = (p) => <Box>{child}</Box>;\n"
        );
        assert_eq!(prop(&source, "children"), Constancy::Constant, "{child}");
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
    let analyzed = analyze(&module, Needs::JSX, &AnalysisOptions::default());
    let found = PropConstancy::find(
        &module.program,
        &scoping,
        &calls,
        analyzed.jsx(),
        &|expression| evaluation.of(&inputs, expression).constant(),
    );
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
