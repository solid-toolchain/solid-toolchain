//! Kind classification (a positive and a negative case per kind), position-freedom of the hash,
//! re-export recording, and the format: round trip, escaping, versioning.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use solid_summary::{
    Binding, DecodeError, Export, ExportKind, FORMAT_VERSION, Imported, Summary, summarize,
};

fn summary(source: &str) -> Summary {
    summarize(source, "/src/module.tsx").unwrap_or_else(|error| panic!("{error:?}\n{source}"))
}

fn kind(source: &str, name: &str) -> ExportKind {
    match summary(source).export(name).map(|export| &export.binding) {
        Some(Binding::Local(kind)) => *kind,
        other => panic!("`{name}` is {other:?} in\n{source}"),
    }
}

const SOLID: &str = "import { createSignal, createMemo, createStore, createContext, lazy, createResource } from \"solid-js\";\n";

fn with_solid(body: &str) -> String {
    format!("{SOLID}{body}")
}

#[test]
fn components() {
    for source in [
        "export function Button(props) { return <button>{props.label}</button>; }",
        "export const Card = (props) => <div>{props.children}</div>;",
        "export const Card = function () { return null; };",
        // The refresh pass's rule is the shape, not the body.
        "export function Empty() { return null; }",
        "export default function (props) { return <main />; }",
        "export default () => <main />;",
        // Call-shaped, rendered as a tag in the module (D4's refresh registration).
        "import { styled } from \"x\";\nexport const Box = styled(\"div\");\nconst use = <Box />;",
        // Call-shaped with the pragma.
        "import { styled } from \"x\";\n// @refresh component\nexport const Box = styled(\"div\");",
    ] {
        assert_eq!(
            kind(
                source,
                if source.contains("default") {
                    "default"
                } else {
                    source_name(source)
                }
            ),
            ExportKind::Component,
            "{source}"
        );
    }
    assert_eq!(
        kind(
            &with_solid("export const Page = lazy(() => import(\"./page\"));"),
            "Page"
        ),
        ExportKind::Component
    );
    // `@refresh skip` turns the refresh pass off, not the classification.
    assert_eq!(
        kind(
            "// @refresh skip\nexport function Button() { return <button />; }",
            "Button"
        ),
        ExportKind::Component
    );
}

fn source_name(source: &str) -> &str {
    for prefix in ["export function ", "export const "] {
        if let Some(index) = source.find(prefix) {
            let rest = &source[index + prefix.len()..];
            let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap();
            return &rest[..end];
        }
    }
    panic!("no name in {source}")
}

#[test]
fn not_components() {
    // Lowercase, two parameters, async, a generator: functions.
    for (source, name) in [
        ("export function button() { return <button />; }", "button"),
        (
            "export function Button(a, b) { return <button />; }",
            "Button",
        ),
        (
            "export async function Button() { return <button />; }",
            "Button",
        ),
        ("export function* Button() { yield <button />; }", "Button"),
        (
            "export const Handler = async (event) => <div />;",
            "Handler",
        ),
    ] {
        assert_eq!(kind(source, name), ExportKind::Function, "{source}");
    }
    // An anonymous default without JSX is a plain function.
    assert_eq!(
        kind("export default function () { return 1; }", "default"),
        ExportKind::Function
    );
    // A call-shaped binding nobody renders and no pragma: unknown.
    assert_eq!(
        kind(
            "import { styled } from \"x\";\nexport const Box = styled(\"div\");",
            "Box"
        ),
        ExportKind::Unknown
    );
}

#[test]
fn contexts() {
    assert_eq!(
        kind(
            &with_solid("export const Theme = createContext(\"light\");"),
            "Theme"
        ),
        ExportKind::Context
    );
    assert_eq!(
        kind(
            &with_solid("export const theme = createContext();"),
            "theme"
        ),
        ExportKind::Context
    );
    // A local function of the same name is not Solid's.
    assert_eq!(
        kind(
            "function createContext() { return 1; }\nexport const theme = createContext();",
            "theme"
        ),
        ExportKind::Unknown
    );
}

#[test]
fn signals() {
    for (source, name) in [
        ("export const count = createSignal(0);", "count"),
        ("export const [count, setCount] = createSignal(0);", "count"),
        ("export const double = createMemo(() => 2);", "double"),
        ("export const [user] = createResource(fetchUser);", "user"),
    ] {
        assert_eq!(
            kind(&with_solid(source), name),
            ExportKind::Signal,
            "{source}"
        );
    }
    // Aliased and namespace imports, from another Solid package.
    assert_eq!(
        kind(
            "import { createSignal as signal } from \"@solidjs/signals\";\nexport const a = signal(1);",
            "a"
        ),
        ExportKind::Signal
    );
    assert_eq!(
        kind(
            "import * as S from \"solid-js\";\nexport const a = S.createMemo(() => 1);",
            "a"
        ),
        ExportKind::Signal
    );
    // A local alias, and the result of a module's own signal function.
    assert_eq!(
        kind(
            &with_solid("const [c] = createSignal(0);\nexport { c as count };"),
            "count"
        ),
        ExportKind::Signal
    );
    assert_eq!(
        kind(
            &with_solid(
                "function useCount() { return createSignal(0); }\nexport const count = useCount();"
            ),
            "count"
        ),
        ExportKind::Signal
    );
}

#[test]
fn not_signals() {
    // The setter is a function; a same-named primitive from elsewhere is unknown; the resource's
    // second element is a value.
    assert_eq!(
        kind(
            &with_solid("export const [count, setCount] = createSignal(0);"),
            "setCount"
        ),
        ExportKind::Function
    );
    assert_eq!(
        kind(
            "import { createSignal } from \"not-solid\";\nexport const count = createSignal(0);",
            "count"
        ),
        ExportKind::Unknown
    );
    assert_eq!(
        kind(
            &with_solid("export const [user, actions] = createResource(f);"),
            "actions"
        ),
        ExportKind::Value
    );
    // A derived accessor is a function: whether it reads a signal is a body fact.
    assert_eq!(
        kind(
            &with_solid("const [c] = createSignal(0);\nexport const double = () => c() * 2;"),
            "double"
        ),
        ExportKind::Function
    );
}

#[test]
fn signal_functions() {
    for source in [
        "export function useCounter() { return createSignal(0); }",
        "export function useCounter() { const [c, s] = createSignal(0); return [c, s]; }",
        "export function useCounter() { const [c, s] = createSignal(0); return { count: c, inc: () => s(c() + 1) }; }",
        "export const useDouble = () => createMemo(() => 2);",
        "export function useCounter(start) { if (start) { const m = createMemo(() => start); return m; } return null; }",
    ] {
        let name = source_name(source);
        assert_eq!(
            kind(&with_solid(source), name),
            ExportKind::SignalFunction,
            "{source}"
        );
    }
}

#[test]
fn not_signal_functions() {
    for source in [
        "export function useCounter() { return 1; }",
        // The signal is created in a nested function, not returned by this one.
        "export function useCounter() { return () => createSignal(0); }",
        "export function useCounter() { const [c] = createSignal(0); return c(); }",
    ] {
        let name = source_name(source);
        assert_eq!(
            kind(&with_solid(source), name),
            ExportKind::Function,
            "{source}"
        );
    }
}

#[test]
fn stores() {
    assert_eq!(
        kind(
            &with_solid("export const [state, setState] = createStore({});"),
            "state"
        ),
        ExportKind::Store
    );
    assert_eq!(
        kind(
            &with_solid("export const [state, setState] = createStore({});"),
            "setState"
        ),
        ExportKind::Function
    );
    assert_eq!(
        kind(
            "import { createStore } from \"solid-js/store\";\nexport const store = createStore({});",
            "store"
        ),
        ExportKind::Store
    );
    assert_eq!(
        kind(
            &with_solid(
                "export function useState() { const [s, set] = createStore({}); return { s, set }; }"
            ),
            "useState"
        ),
        ExportKind::StoreFunction
    );
    // Not a store: an object literal, a store from an unknown module.
    assert_eq!(kind("export const state = {};", "state"), ExportKind::Value);
    assert_eq!(
        kind(
            "import { createStore } from \"zustand\";\nexport const store = createStore({});",
            "store"
        ),
        ExportKind::Unknown
    );
}

#[test]
fn server_functions() {
    assert_eq!(
        kind(
            "export async function save(data) { \"use server\"; return data; }",
            "save"
        ),
        ExportKind::ServerFunction
    );
    assert_eq!(
        kind(
            "export const save = async (data) => { \"use server\"; return data; };",
            "save"
        ),
        ExportKind::ServerFunction
    );
    let module = summary(
        "\"use server\";\nexport async function save() {}\nexport const load = async () => 1;\nexport type Id = string;",
    );
    assert!(module.server());
    for name in ["save", "load"] {
        assert_eq!(
            module.export(name).unwrap().binding,
            Binding::Local(ExportKind::ServerFunction)
        );
    }
    assert_eq!(
        module.export("Id").unwrap().binding,
        Binding::Local(ExportKind::Type)
    );
    // Negative: the directive later in the body, or in a nested function, is not the
    // function's; a module directive after a statement is not one.
    assert_eq!(
        kind(
            "export async function save() { const a = 1; \"use server\"; }",
            "save"
        ),
        ExportKind::Function
    );
    assert_eq!(
        kind(
            "export function outer() { return async () => { \"use server\"; }; }",
            "outer"
        ),
        ExportKind::Function
    );
    let module = summary("import x from \"x\";\n\"use server\";\nexport async function save() {}");
    assert!(!module.server());
    assert_eq!(
        module.export("save").unwrap().binding,
        Binding::Local(ExportKind::Function)
    );
}

#[test]
fn values_types_unknown() {
    for (source, name, expected) in [
        ("export const a = 1;", "a", ExportKind::Value),
        ("export const a = `x`;", "a", ExportKind::Value),
        ("export const a = [1];", "a", ExportKind::Value),
        ("export class A {}", "A", ExportKind::Value),
        ("export enum E { A }", "E", ExportKind::Value),
        ("export default class {}", "default", ExportKind::Value),
        ("export default 42;", "default", ExportKind::Value),
        ("export type T = string;", "T", ExportKind::Type),
        ("export interface I {}", "I", ExportKind::Type),
        ("type T = 1;\nexport type { T };", "T", ExportKind::Type),
        // #141 B2: a type-only re-export provides no value (TypeScript erases it).
        ("export type { T } from \"./a\";", "T", ExportKind::Type),
        ("export { type T } from \"./a\";", "T", ExportKind::Type),
        (
            "export { type T as U } from \"./a\";",
            "U",
            ExportKind::Type,
        ),
        ("type T = 1;\nexport { type T };", "T", ExportKind::Type),
        ("export const a = foo();", "a", ExportKind::Unknown),
        ("export const a = foo.bar;", "a", ExportKind::Unknown),
        ("export let a;", "a", ExportKind::Unknown),
        ("export const { a } = foo;", "a", ExportKind::Unknown),
        ("export { undeclared };", "undeclared", ExportKind::Unknown),
        // A value and a type under one name: the value.
        (
            "export type A = 1;\nexport const A = 1;",
            "A",
            ExportKind::Value,
        ),
        (
            "export const A = 1;\nexport type A = 1;",
            "A",
            ExportKind::Value,
        ),
        // Overloads: the implementation.
        (
            "export function f(a: string): void;\nexport function f(a) { return createSignal(a); }",
            "f",
            ExportKind::SignalFunction,
        ),
    ] {
        assert_eq!(kind(&with_solid(source), name), expected, "{source}");
    }
}

#[test]
fn re_exports_are_recorded_by_specifier() {
    let module = summary(
        "import Card, { Button as B } from \"./ui\";\nimport * as icons from \"./icons\";\nexport { B as Button, Card, icons };\nexport { Panel, default as Layout } from \"./layout\";\nexport * from \"./a\";\nexport * from \"./b\";\nexport * as forms from \"./forms\";\nexport default B;",
    );
    let reexport = |specifier: &str, imported: Imported| Binding::ReExport {
        specifier: specifier.to_owned(),
        imported,
    };
    let name = |name: &str| Imported::Name(name.to_owned());
    let expect = [
        ("Button", reexport("./ui", name("Button"))),
        ("Card", reexport("./ui", name("default"))),
        ("Layout", reexport("./layout", name("default"))),
        ("Panel", reexport("./layout", name("Panel"))),
        ("default", reexport("./ui", name("Button"))),
        ("forms", reexport("./forms", Imported::Namespace)),
        ("icons", reexport("./icons", Imported::Namespace)),
    ];
    let got: Vec<(&str, &Binding)> = module
        .exports()
        .iter()
        .map(|export| (export.name.as_str(), &export.binding))
        .collect();
    let expect: Vec<(&str, &Binding)> = expect.iter().map(|(n, b)| (*n, b)).collect();
    assert_eq!(got, expect);
    assert_eq!(module.stars(), ["./a", "./b"]);
}

const BASE: &str = r#"import { createSignal, createMemo } from "solid-js";
import { Icon } from "./icon";

export function Counter(props) {
  const [count, setCount] = createSignal(props.start ?? 0);
  return <button onClick={() => setCount(count() + 1)}>{count()}</button>;
}

export const double = createMemo(() => 2);
export { Icon };
"#;

#[test]
fn body_edits_keep_the_hash() {
    let base = summary(BASE);
    for edited in [
        // A body edit, a comment, whitespace, the statements reordered, an import added.
        BASE.replace("count() + 1", "count() + 2"),
        BASE.replace(
            "export function Counter",
            "// a comment\n\n\nexport function Counter",
        ),
        BASE.replace("<button", "<div><button")
            .replace("</button>", "</button></div>"),
        {
            let (head, tail) = BASE.split_at(BASE.find("export const double").unwrap());
            let counter_at = head.find("export function").unwrap();
            format!("{}{}{}", &head[..counter_at], tail, &head[counter_at..])
        },
        BASE.replace(
            "import { Icon }",
            "import { other } from \"./other\";\nimport { Icon }",
        ),
    ] {
        let next = summary(&edited);
        assert_eq!(next, base, "{edited}");
        assert_eq!(next.hash(), base.hash());
        assert_eq!(next.encode(), base.encode());
    }
}

#[test]
fn export_changes_change_the_hash() {
    let base = summary(BASE);
    for edited in [
        // A new export, a removed one, a rename, a changed kind, a re-export moved.
        format!("{BASE}export const extra = 1;\n"),
        BASE.replace("export { Icon };\n", ""),
        BASE.replace("export function Counter", "export function Counter2"),
        BASE.replace("createMemo(() => 2)", "2"),
        BASE.replace("\"./icon\"", "\"./icons\""),
        BASE.replace(
            "export function Counter(props)",
            "export function Counter(props, ref)",
        ),
        format!("{BASE}export * from \"./more\";\n"),
        format!("\"use server\";\n{BASE}"),
    ] {
        let next = summary(&edited);
        assert_ne!(next.hash(), base.hash(), "{edited}");
    }
}

#[test]
fn encodes_canonically_and_round_trips() {
    let module = summary(
        "\"use server\";\nexport async function save() {}\nexport { a as \"odd name\\\\\", b as \"*\", c as \"\" } from \"./with space\";\nexport * as ns from \"./ns\";\nexport * from \"./x\";",
    );
    let text = module.encode();
    assert_eq!(
        text,
        format!(
            "solid-summary {FORMAT_VERSION}\nserver\nreexport \\e ./with\\sspace c\nreexport \\* ./with\\sspace b\nreexport ns ./ns *\nreexport odd\\sname\\\\ ./with\\sspace a\nexport save server-function\nstar ./x\nplain save\nesm\nhoisted save\n"
        )
    );
    let decoded = Summary::decode(&text).unwrap();
    assert_eq!(decoded, module);
    assert_eq!(decoded.hash(), module.hash());
    // A re-export of a name spelled `*` stays a name.
    let star_name = Summary::new(
        false,
        vec![Export {
            name: "x".into(),
            binding: Binding::ReExport {
                specifier: "./y".into(),
                imported: Imported::Name("*".into()),
            },
        }],
        Vec::new(),
    );
    assert_eq!(Summary::decode(&star_name.encode()).unwrap(), star_name);
}

#[test]
fn versioning() {
    let module = summary(BASE);
    let text = module.encode();
    // A newer minor's unknown line tags and kind names are read, not refused.
    let newer_minor = text
        .replacen(
            &format!("solid-summary {FORMAT_VERSION}"),
            "solid-summary 1.7",
            1,
        )
        .replace("export double signal", "export double hologram")
        + "future-tag something\n";
    let decoded = Summary::decode(&newer_minor).unwrap();
    assert_eq!(
        decoded.export("double").unwrap().binding,
        Binding::Local(ExportKind::Unknown)
    );
    assert_eq!(decoded.export("Counter"), module.export("Counter"));
    // A newer major is refused, so is an older one and a text that is not a summary.
    assert_eq!(
        Summary::decode(&text.replacen(
            &format!("solid-summary {FORMAT_VERSION}"),
            "solid-summary 2.0",
            1
        )),
        Err(DecodeError::NewerMajor(2))
    );
    assert_eq!(
        Summary::decode(&text.replacen(
            &format!("solid-summary {FORMAT_VERSION}"),
            "solid-summary 0.9",
            1
        )),
        Err(DecodeError::OlderMajor(0))
    );
    assert_eq!(Summary::decode("hello"), Err(DecodeError::Header));
    assert_eq!(
        Summary::decode("solid-summary 1.0\nexport onlyname\n"),
        Err(DecodeError::Line(2))
    );
    // The hash is of the canonical text: fixed for a fixed summary.
    let fixed = Summary::new(
        false,
        vec![Export {
            name: "A".into(),
            binding: Binding::Local(ExportKind::Component),
        }],
        Vec::new(),
    );
    assert_eq!(
        fixed.encode(),
        format!("solid-summary {FORMAT_VERSION}\nexport A component\n")
    );
    // An older minor's text (1.0: no `plain` lines) is read, with no export plain.
    let older = Summary::decode("solid-summary 1.0\nexport A component\n").unwrap();
    assert_eq!(older, fixed);
    assert!(!older.plain("A"));
    assert_eq!(
        fixed.hash(),
        solid_summary::fnv1a64(fixed.encode().as_bytes())
    );
}

#[test]
fn errors() {
    assert!(summarize("export const = ;", "/a.ts").is_err());
    assert!(summarize("export const a = 1;", "/a.css").is_err());
    // A module the JSX transform refuses still has a summary.
    let refused = "export function A() { return <div {...a} {...b} />; }";
    assert!(summarize(refused, "/a.tsx").is_ok());
}

#[test]
fn recursion_is_bounded() {
    // Local functions calling each other, bindings naming each other.
    let source = "export function useA() {\n  function a() { return b(); }\n  function b() { return a(); }\n  return a();\n}\nconst x = y;\nconst y = x;\nexport { x };\nexport function useB() { const p = q; const q = p; return p; }";
    let module = summary(source);
    assert_eq!(
        module.export("useA").unwrap().binding,
        Binding::Local(ExportKind::Function)
    );
    assert_eq!(
        module.export("x").unwrap().binding,
        Binding::Local(ExportKind::Unknown)
    );
    assert_eq!(
        module.export("useB").unwrap().binding,
        Binding::Local(ExportKind::Function)
    );
}

/// Local functions returning arrays of calls to each other: each function is classified once,
/// not once per path to it (four ways down 30 levels would be 4^16 reads before the nesting
/// cap; a real 55 KB bundle took 4.6 s). Counted work (`solid_kernel::work`: each function
/// question), never timed: linear in the levels.
#[test]
fn local_function_chains_are_linear() {
    let chain = |levels: usize| {
        let mut body = String::from(
            "import { createSignal } from 'solid-js';\nexport function outer() {\n  function f0() { const [s] = createSignal(0); return s; }\n",
        );
        for level in 1..levels {
            let previous = level - 1;
            body.push_str(&format!(
                    "  function f{level}() {{ return [f{previous}(), f{previous}(), f{previous}(), f{previous}()]; }}\n"
                ));
        }
        body.push_str(&format!("  return f{}();\n}}\n", levels - 1));
        body
    };
    scaling::assert_linear("summary, local function chains", 4, chain, |body| {
        kind(body, "outer")
    });
    // Past the nesting cap the getter is out of reach: a plain function.
    assert_eq!(kind(&chain(30), "outer"), ExportKind::Function);
}

#[test]
fn plain_exports() {
    let module = summary(
        r#"import { createSignal } from "solid-js";
import { other } from "./other";
import type { Accessor } from "solid-js";
export function useThing() { return 1; }
export const arrow = () => 1;
export const annotated: () => number = () => 1;
export const asserted = (() => 1) as Accessor<number>;
export const satisfied = (() => 1) satisfies () => number;
export const label = `x`;
export const list = [1];
export const [count] = createSignal(0);
export const called = other();
export let reassignable = () => 1;
export class Model {}
export enum Mode { A }
const local = () => 2;
export { local as renamed, other };
export type T = number;
export default function () { return 1; }
"#,
    );
    for name in [
        "useThing",
        "arrow",
        "satisfied",
        "label",
        "list",
        "Model",
        "Mode",
        "renamed",
        "default",
    ] {
        assert!(module.plain(name), "{name}");
    }
    for name in [
        "annotated",
        "asserted",
        "count",
        "called",
        "reassignable",
        "other",
        "T",
        "missing",
    ] {
        assert!(!module.plain(name), "{name}");
    }
    // A default export of an expression, a named one, and one of a call.
    assert!(summary("export default () => 1;").plain("default"));
    assert!(summary("const f = () => 1; export default f;").plain("default"));
    assert!(!summary("export default make();").plain("default"));
    // Whether an export is plain is part of the summary: an annotation added changes its hash,
    // a body edit does not.
    let base = summary("export const f = () => 1;");
    assert_ne!(
        summary("export const f: () => number = () => 1;").hash(),
        base.hash()
    );
    assert_eq!(summary("export const f = () => 2;").hash(), base.hash());
    assert_eq!(Summary::decode(&base.encode()).unwrap(), base);
}

/// D8's `const` lines: an exported top-level `const` the module's own constants fold to a
/// bounded primitive, or a read of the build's environment; nothing an importer could see
/// otherwise.
#[test]
fn exported_constants() {
    use solid_summary::Constant;
    let module = summary(
        r#"import { other } from "./other";
export const FLAG = false;
export const NAME = `solid`;
export const HREF = "javascript:" + "void(0)";
export const COUNT = -1.5;
export const NOTHING = null;
export const UNSET = undefined;
export const MODE = import.meta.env.MODE;
export const TYPED = import.meta.env.VITE_X as string;
const LOCAL = NAME + "!";
export { LOCAL as RENAMED, LOCAL };
export const CHAINED = LOCAL === "solid!" && FLAG;
export let LIVE = true;
export var OLD = true;
export declare const AMBIENT: boolean;
export const LIST = [1, 2];
export const OBJECT = { a: 1 };
export const CALLED = other();
export const FORWARDED = other;
export { other };
export const [A, B] = [1, 2];
export function f() {}
export type T = 1;
export default NAME;
"#,
    );
    let constant = |name: &str| module.constant(name).cloned();
    assert_eq!(constant("FLAG"), Some(Constant::Bool(false)));
    assert_eq!(constant("NAME"), Some(Constant::String("solid".into())));
    assert_eq!(
        constant("HREF"),
        Some(Constant::String("javascript:void(0)".into()))
    );
    assert_eq!(constant("COUNT"), Some(Constant::number(-1.5)));
    assert_eq!(constant("NOTHING"), Some(Constant::Null));
    assert_eq!(constant("UNSET"), Some(Constant::Undefined));
    assert_eq!(constant("MODE"), Some(Constant::Environment));
    assert_eq!(constant("TYPED"), Some(Constant::Environment));
    assert_eq!(constant("RENAMED"), Some(Constant::String("solid!".into())));
    assert_eq!(constant("LOCAL"), Some(Constant::String("solid!".into())));
    assert_eq!(constant("CHAINED"), Some(Constant::Bool(false)));
    assert_eq!(constant("default"), Some(Constant::String("solid".into())));
    // A live binding, an ambient one, an object, an import's value, a destructured binding,
    // a function, a type: nothing.
    for name in [
        "LIVE",
        "OLD",
        "AMBIENT",
        "LIST",
        "OBJECT",
        "CALLED",
        "FORWARDED",
        "other",
        "A",
        "B",
        "f",
        "T",
    ] {
        assert_eq!(constant(name), None, "{name}");
    }
    // `export default <expression>`: its value once; an object never.
    assert_eq!(
        summary("export default 1 + 1;").constant("default"),
        Some(&Constant::number(2.0))
    );
    assert_eq!(summary("export default [1];").constant("default"), None);
    assert_eq!(
        summary("export default import.meta.env.DEV;").constant("default"),
        Some(&Constant::Environment)
    );
    // A declaration file's declarations are ambient, whatever they are written as.
    for path in ["/src/flags.d.ts", "/src/flags.d.mts", "/src/flags.d.css.ts"] {
        let module = summarize("export const FLAG = false;", path).unwrap();
        assert_eq!(module.constant("FLAG"), None, "{path}");
    }
    // Members of a namespace or a module declaration are no top-level `const`.
    let nested = summary(
        "export namespace N { export const A = 1; }\ndeclare module \"m\" { export const B = 2; }",
    );
    assert!(nested.constants().is_empty());
    // A string past the bound is left out.
    let long = "x".repeat(solid_summary::constants::MAX_CONSTANT_TEXT + 1);
    assert_eq!(
        summary(&format!("export const LONG = \"{long}\";")).constant("LONG"),
        None
    );
    // Part of the summary: a changed value changes its hash, and the text round trips.
    assert_ne!(
        summary("export const FLAG = false;").hash(),
        summary("export const FLAG = true;").hash()
    );
    let text = module.encode();
    assert!(
        text.contains("const HREF string javascript:void(0)\n"),
        "{text}"
    );
    assert!(text.contains("const MODE env\n"), "{text}");
    assert!(text.contains("const COUNT number -1.5\n"), "{text}");
    let decoded = Summary::decode(&text).unwrap();
    assert_eq!(decoded, module);
    assert_eq!(decoded.hash(), module.hash());
    let odd = summary("export const Z = -0; export const N = 0 / 0; export const S = \"a b\\n\";");
    assert_eq!(Summary::decode(&odd.encode()).unwrap(), odd);
    assert_eq!(odd.constant("Z"), Some(&Constant::number(-0.0)));
    for constant in odd.constants().iter().map(|(_, constant)| constant) {
        assert_eq!(
            Constant::decode(&constant.encode()).as_ref(),
            Some(constant)
        );
    }
    // A module with no candidate builds no scopes: its summary is the syntax's alone.
    assert!(summary("export function f() {}").constants().is_empty());
}

/// n exported constants: one fold of the module, linear in it.
#[test]
fn exported_constants_are_linear() {
    let module = |n: usize| {
        let mut text = String::new();
        for index in 0..n {
            text.push_str(&format!("export const C{index} = \"v{index}\";\n"));
        }
        text
    };
    scaling::assert_linear("summary, n exported constants", 64, module, |text| {
        summary(text).constants().len()
    });
}

fn in_place(source: &str) -> Vec<(String, Vec<String>)> {
    summary(source).in_place_exports().to_vec()
}

fn entry(name: &str, keys: &[&str]) -> (String, Vec<String>) {
    (
        name.to_owned(),
        keys.iter().map(|key| (*key).to_owned()).collect(),
    )
}

/// #134: the props each exported component inserts in place (#118's rule, the module's own
/// functions only), and what is never listed.
#[test]
fn components_inserting_in_place() {
    assert_eq!(
        in_place(
            "import { Show } from \"solid-js\";\nexport function Container(props) { return <div class=\"c\">{props.children}</div>; }\nexport const Row = (props) => <div>{props.children}<span>{props.title}</span></div>;\nfunction Inner(props) { return <section>{props.children}</section>; }\nexport const Outer = (props) => <Inner><Show when={props.on}>{props.children}</Show></Inner>;\nexport default (props) => <p>{props.children}</p>;\nconst Card = (props) => <article><header>{props.header}</header>{props.children}</article>;\nexport { Card as Panel };\n",
        ),
        [
            entry("Container", &["children"]),
            entry("Outer", &["children"]),
            entry("Panel", &["children", "header"]),
            entry("Row", &["children", "title"]),
            entry("default", &["children"]),
        ]
    );
    for source in [
        // Read twice, or elsewhere too; printed; through `arguments`; destructured; spread.
        "export function Box(props) { return <div>{props.children}{props.children}</div>; }",
        "export function Box(props) { return <div title={String(props.children)} />; }",
        "export function Box(props) { const c = props.children; return <div>{props.children}</div>; }",
        "export function Box(props) { return <div>{props.children}{String(arguments[0].children)}</div>; }",
        "export const Box = function (props) { const [p] = arguments; return <div>{props.children}</div>; };",
        "export function Box({ children }) { return <div>{children}</div>; }",
        "export function Box(props) { return <div {...props}>{props.children}</div>; }",
        "export function Box(props) { return <div>{(() => props.children)()}</div>; }",
        // Not in place: a fragment's or a built-in's direct child, JSX not returned.
        "export function Box(props) { return <>{props.children}</>; }",
        "import { Show } from \"solid-js\";\nexport function Box(props) { return <div><Show when>{props.children}</Show></div>; }",
        "export function Box(props) { const x = <div>{props.children}</div>; return <p />; }",
        // Deferred; rebound; an overload; another JSX transform; `eval`; a server module.
        "export async function Box(props) { return <div>{props.children}</div>; }",
        "export function Box(props) { return <div>{props.children}</div>; }\nBox = null;",
        "/** @jsxImportSource preact */\nexport function Box(props) { return <div>{props.children}</div>; }",
        "export function Box(props) { eval(\"\"); return <div>{props.children}</div>; }",
        "\"use server\";\nexport function Box(props) { return <div>{props.children}</div>; }",
        // Local transitivity only: an import proves nothing here.
        "import { Inner } from \"./inner\";\nexport const Box = (props) => <Inner>{props.children}</Inner>;",
        // A component no export names; a member tag.
        "const Box = (props) => <div>{props.children}</div>;\nexport const Other = 1;",
        "import * as ui from \"./ui\";\nexport const Box = (props) => <ui.Inner>{props.children}</ui.Inner>;",
    ] {
        let found = in_place(source);
        assert!(
            found.iter().all(|(name, _)| name != "Box"),
            "{source}: {found:?}"
        );
    }
    // #141 B1: a named default function exports its binding, which the module rebinds; an
    // anonymous one, or a named one never written, keeps its proof.
    assert_eq!(
        in_place(
            "export default function Box(props) { return <div>{props.children}</div>; }\nBox = (props) => <div title={String(props.children)} />;",
        ),
        []
    );
    assert_eq!(
        in_place("export default function Box(props) { return <div>{props.children}</div>; }"),
        [entry("default", &["children"])]
    );
    // Deeper than `MAX_DEPTH`: the walk stops there and lists nothing for that function (a
    // shallow one beside it is still proven).
    let deep = format!(
        "export const Box = (props) => <div>{{props.children}}{{{}1{}}}</div>;\nexport const Row = (props) => <p>{{props.children}}</p>;",
        "[".repeat(300),
        "]".repeat(300)
    );
    assert_eq!(in_place(&deep), [entry("Row", &["children"])]);
    // A declaration file and a module with no JSX record nothing.
    assert!(
        summarize("export declare function Box(props: any): any;", "/a.d.ts")
            .unwrap()
            .in_place_exports()
            .is_empty()
    );
}

#[test]
fn in_place_lines_round_trip() {
    let module = summary(
        "export const Row = (props) => <div>{props.children}<span>{props.title}</span></div>;\nexport const LABEL = \"x\";",
    );
    let text = module.encode();
    assert!(
        text.ends_with("const LABEL string x\ninplace Row children\ninplace Row title\n"),
        "{text}"
    );
    let decoded = Summary::decode(&text).unwrap();
    assert_eq!(decoded, module);
    assert_eq!(decoded.hash(), module.hash());
    assert_eq!(
        decoded.fact("Row"),
        Some(solid_summary::Fact::InPlace(vec![
            "children".into(),
            "title".into()
        ]))
    );
    for fact in [
        solid_summary::Fact::InPlace(vec!["children".into(), "a".into()]),
        solid_summary::Fact::InPlace(Vec::new()),
        solid_summary::Fact::Constant(solid_summary::Constant::String("inplace".into())),
    ] {
        assert_eq!(solid_summary::Fact::decode(&fact.encode()), Some(fact));
    }
    // An older minor (no `inplace` lines) reads with none; a body edit that keeps the proof
    // keeps the hash, one that breaks it changes it.
    let keep = summary(
        "export const Row = (props) => <div class=\"other\">{props.children}<span>{props.title}</span></div>;\nexport const LABEL = \"x\";",
    );
    assert_eq!(keep.hash(), module.hash());
    let broken = summary(
        "export const Row = (props) => <div title={props.children}><span>{props.title}</span></div>;\nexport const LABEL = \"x\";",
    );
    assert_ne!(broken.hash(), module.hash());
}

/// Bounded: at most `MAX_IN_PLACE` entries, whatever the module exports.
#[test]
fn in_place_entries_are_bounded_and_linear() {
    let module = |n: usize| {
        let mut text = String::new();
        for index in 0..n {
            text.push_str(&format!(
                "export const C{index} = (props) => <div>{{props.children}}<i>{{props.a}}</i></div>;\n"
            ));
        }
        text
    };
    let many = summary(&module(200));
    let entries: usize = many
        .in_place_exports()
        .iter()
        .map(|(_, keys)| keys.len())
        .sum();
    assert_eq!(entries, solid_summary::in_place::MAX_IN_PLACE);
    scaling::assert_linear("summary, n exported components", 32, module, |text| {
        summary(text).in_place_exports().len()
    });
}

/// The summary walks an export and, round by round, the local components its proofs pass
/// through: a chain of n is n walks, each read once (counted work), whatever its length.
#[test]
fn in_place_callee_rounds_are_linear() {
    let module = |n: usize| {
        let mut text = String::from("export const C0 = (props) => <C1>{props.children}</C1>;\n");
        for index in 1..n {
            text.push_str(&format!(
                "const C{index} = (props) => <C{}>{{props.children}}</C{}>;\n",
                index + 1,
                index + 1
            ));
        }
        text.push_str(&format!(
            "const C{n} = (props) => <div>{{props.children}}</div>;\n"
        ));
        text
    };
    // Within `MAX_HOPS`, proven through the chain.
    assert_eq!(in_place(&module(4)), [entry("C0", &["children"])]);
    scaling::assert_linear(
        "summary, a chain of n local components",
        32,
        module,
        |text| summary(text).in_place_exports().len(),
    );
}

/// What an importer's read rests on (`solid_summary::shape`): whether every host compiles the
/// module as an ES module, whether it may load a module its import list does not name, which
/// exports are function declarations, and whether its default export is a snapshot.
#[test]
fn shape_lines() {
    let lines = |source: &str, path: &str| -> Vec<String> {
        let module = solid_summary::summarize(source, path).unwrap();
        let mut lines = Vec::new();
        if module.esm() {
            lines.push("esm".to_owned());
        }
        if module.hidden() {
            lines.push("hidden".to_owned());
        }
        if module.snapshot_default() {
            lines.push("snapshot-default".to_owned());
        }
        for export in module.exports() {
            if module.hoisted(&export.name) {
                lines.push(format!("hoisted {}", export.name));
            }
        }
        lines
    };
    assert_eq!(
        lines(
            "export function f() {}\nfunction g() {}\nexport { g, g as h };\nexport const c = () => {};\nexport class K {}\nexport default function () {}\n",
            "/m.js"
        ),
        [
            "esm",
            "hoisted default",
            "hoisted f",
            "hoisted g",
            "hoisted h"
        ]
    );
    // The byte scan that spares the walk: a member named so, a longer word, a stylesheet's
    // name are no reference; a spread, a shorthand property, `import (…)`, `import .meta` are.
    assert_eq!(
        lines(
            "import \"./a.module.css\";\nexport const c = [x.module, x?.exports, modules, required];\n",
            "/m.js"
        ),
        ["esm"]
    );
    for source in [
        "export const c = [...module];\n",
        "export const c = { exports };\n",
        "export const c = () => import (\"./a.js\" + x);\n",
        "export const c = import .meta[x];\n",
        "export const c = /* */ require;\n",
    ] {
        assert_ne!(lines(source, "/m.js"), ["esm"], "{source}");
    }
    // `export default f` is the module's own binding, set when the statement runs.
    assert_eq!(
        lines("function f() {}\nexport default f;\n", "/m.js"),
        ["esm", "snapshot-default"]
    );
    // No body: an overload, `declare`.
    assert_eq!(
        lines(
            "export function f(a: string): void;\nexport function f(a: unknown) {}\nexport declare function g(): void;\n",
            "/m.ts"
        ),
        ["esm", "hoisted f"]
    );
    // CommonJS: by extension, by name, by `export =`; no module syntax at all.
    assert_eq!(lines("exports.a = 1;\n", "/m.cjs"), Vec::<String>::new());
    assert_eq!(
        lines("export const a = 1;\nexports.b = 2;\n", "/m.js"),
        Vec::<String>::new()
    );
    assert_eq!(lines("const a = 1;\nexport = a;\n", "/m.ts"), ["hidden"]);
    assert_eq!(lines("const a = 1;\n", "/m.js"), Vec::<String>::new());
    // Hidden imports.
    for hidden in [
        "const m = require(\"./a\");\n",
        "const pages = import.meta.glob(\"./*.js\");\n",
        "export const load = (name) => import(name);\n",
        "export const load = (name) => import(`./${name}.js`);\n",
    ] {
        assert!(
            lines(&format!("export const a = 1;\n{hidden}"), "/m.js")
                .contains(&"hidden".to_owned()),
            "{hidden}"
        );
    }
    assert_eq!(
        lines("export const load = () => import(\"./a.js\");\n", "/m.js"),
        ["esm"]
    );
    // The scan for `import(…)` and `import.meta` skips the import declarations, which hold
    // neither: one before, between or after them is found all the same.
    for source in [
        "export const load = (n) => import(n);\nimport a from \"./a.js\";\n",
        "import a from \"./a.js\";\nexport const p = import.meta.glob(\"./*.js\");\nimport b from \"./b.js\";\n",
        "import a from \"./a.js\";\nimport b from \"./b.js\";\nexport const load = (n) => import(n);\n",
        "import a from \"./a.js\";\nexport const load = (n) => import /* c */ (n);\n",
        "import a from \"./a.js\";\nexport const p = import\n  .meta[n];\n",
    ] {
        assert_eq!(lines(source, "/m.js"), ["esm", "hidden"], "{source}");
    }
    assert_eq!(
        lines(
            "import /* c */ a from \"./a.js\";\nimport { b } from \"./import(.js\";\nexport const c = 1;\n",
            "/m.js"
        ),
        ["esm"]
    );
}
