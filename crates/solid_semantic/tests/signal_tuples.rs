//! Signal tuples (`solid_semantic::signal_tuples`): the tuples found and how each half is used.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::origins::Origins;
use solid_semantic::signal_tuples::{Initial, SignalTuple, SignalTuples, TupleKind};
use solid_semantic::{Imports, build_scoping};

fn tuples(body: &str) -> Vec<SignalTuple> {
    let source = format!(
        "import {{ createSignal, createStore, createOptimistic, createMemo }} from \"solid-js\";\n{body}"
    );
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let origins = Origins::find(&module.program, &scoping, &imports);
    SignalTuples::find(&module.program, &scoping, &imports, &|| &origins)
        .iter()
        .cloned()
        .collect()
}

fn one(body: &str) -> SignalTuple {
    let mut found = tuples(body);
    assert_eq!(found.len(), 1, "{body}");
    found.pop().unwrap()
}

#[test]
fn the_tuples() {
    let tuple = one("const [a, setA] = createSignal(0);");
    assert_eq!(tuple.kind, TupleKind::Signal);
    assert_eq!(tuple.initial, Initial::Value);
    assert!(tuple.literal && !tuple.typed && !tuple.exported && tuple.inert_options);
    assert_eq!(one("const [s] = createStore({});").kind, TupleKind::Store);
    assert_eq!(
        one("const [o] = createOptimistic(1);").kind,
        TupleKind::Optimistic
    );
    assert!(one("export const [a, setA] = createSignal(0);").exported);
    assert!(!one("export function f() { const [a] = createSignal(0); }").exported);
    assert!(one("const [a] = createSignal<number>(0);").typed);
    assert!(one("const [a] = createSignal(0) as any;").getter.is_some());
    // Not tuples: another call, a `let`, a pattern with a default, a rest or three elements.
    for body in [
        "const [m] = createMemo(() => 1);",
        "let [a] = createSignal(0);",
        "const [a = 1] = createSignal(0);",
        "const [...a] = createSignal(0);",
        "const [a, b, c] = createSignal(0);",
        "const [{ x }] = createSignal(0);",
        "const t = createSignal(0);",
    ] {
        assert!(tuples(body).is_empty(), "{body}");
    }
}

#[test]
fn initial_values() {
    let initial = |argument: &str| one(&format!("const [a] = createSignal({argument});")).initial;
    assert_eq!(initial(""), Initial::Absent);
    for value in [
        "1",
        "\"a\"",
        "[]",
        "{}",
        "`${x}`",
        "-x",
        "a + b",
        "c ? 1 : 2",
        "undefined",
        "/x/",
    ] {
        assert_eq!(initial(value), Initial::Value, "{value}");
    }
    for function in ["() => 1", "function () { return 1; }"] {
        assert_eq!(initial(function), Initial::Function, "{function}");
    }
    assert_eq!(
        one("const f = () => 1;\nconst [a] = createSignal(f);").initial,
        Initial::Function
    );
    assert_eq!(
        one("const v = { a: 1 };\nconst [a] = createSignal(v);").initial,
        Initial::Value
    );
    // A logical assignment's value may be its target's, a function (`f ??= () => 1`); a
    // compound arithmetic one is a number or a string.
    assert_eq!(initial("(i += 1)"), Initial::Value);
    for unknown in [
        "x",
        "props.a",
        "f()",
        "c ? 1 : f",
        "new Thing()",
        "<div />",
        "(f ??= 1)",
        "(f ||= 1)",
        "(f &&= 1)",
    ] {
        assert_eq!(initial(unknown), Initial::Unknown, "{unknown}");
    }
    let literal = |argument: &str| one(&format!("const [a] = createSignal({argument});")).literal;
    assert!(literal("0") && literal("-1") && literal("null") && literal("`a`"));
    assert!(!literal("[]") && !literal("/x/") && !literal("`${a}`"));
    let fresh = |argument: &str| one(&format!("const [a] = createStore({argument});")).fresh;
    assert!(fresh("{ a: [1, { b: \"c\" }], n: -1 }") && fresh("[]"));
    assert!(!fresh("{ a: list }") && !fresh("{ ...base }") && !fresh("shared") && !fresh("f()"));
}

#[test]
fn options() {
    let inert =
        |options: &str| one(&format!("const [a] = createSignal(0, {options});")).inert_options;
    assert!(inert("{ name: \"a\", equals: false, ownedWrite: true }"));
    for options in [
        "{ equals: (a, b) => a === b }",
        "{ unobserved() {} }",
        "{ ...o }",
        "o",
    ] {
        assert!(!inert(options), "{options}");
    }
}

#[test]
fn getter_reads() {
    let getter = |body: &str| one(body).getter.unwrap();
    let read = getter("const [a, setA] = createSignal(0);\nlog(a());");
    assert_eq!((read.reads, read.own_reads, read.calls_only), (1, 0, true));
    assert!(!getter("const [a] = createSignal(0);\nlog(a);").calls_only);
    // Own reads: in its own write, untracked.
    let own = getter(
        "const [a, setA] = createSignal(0);\nconst C = () => <b onClick={() => setA(a() + 1)} />;",
    );
    assert_eq!((own.reads, own.own_reads), (0, 1));
    let own = getter("const [a, setA] = createSignal(0);\nsetA(a() * 2 + a());");
    assert_eq!((own.reads, own.own_reads), (0, 2));
    let store =
        getter("const [s, setS] = createStore({ n: 0 });\nsetS((d) => { d.n = s.n + 1; });");
    assert_eq!((store.reads, store.own_reads), (0, 1));
    // Not own reads: tracked code, another tuple's setter, a value flowing out.
    for body in [
        "const [a, setA] = createSignal(0);\nfunction f() { setA(a() + 1); }",
        "const [a, setA] = createSignal(0);\nconst [b, setB] = createSignal(0);\nsetB(a());\nsetA(1);",
        "const [a, setA] = createSignal(0);\nsetA(f(a()));",
        "const [a, setA] = createSignal(0);\nconst x = setA(a() + 1);",
        // A JSX expression container (an effect) and a class field initializer, at the top
        // level too.
        "const [a, setA] = createSignal(0);\nconst el = <p>{(setA(a() + 1), 1)}</p>;",
        "const [a, setA] = createSignal(0);\nconst el = <p title={(setA(a() + 1), \"\")} />;",
        "const [a, setA] = createSignal(0);\nclass K { x = (setA(a() + 1), 1); }",
        "const [a, setA] = createSignal(0);\nclass K { static x = (setA(a() + 1), 1); }",
        "const [a, setA] = createSignal(0);\nclass K { accessor x = (setA(a() + 1), 1); }",
    ] {
        let tuple = tuples(body).remove(0);
        assert_eq!(tuple.getter.unwrap().own_reads, 0, "{body}");
    }
}

#[test]
fn setter_uses() {
    let contained = |body: &str| one(body).setter.unwrap().contained;
    for body in [
        "const [, s] = createSignal(0);\ns(1);",
        "const [, s] = createSignal(0);\ns((p) => p + 1);",
        "const [, s] = createSignal(0);\ns(function (p) { return !p; });",
        "const [, s] = createStore({ a: [] });\ns((d) => { d.a.push(1); d.b = 2; });",
        "const [, s] = createSignal(0);\nconst C = () => <i onInput={() => s(1)} />;",
        "const [, s] = createSignal(0);\n(s(1), s(2), 0);",
    ] {
        assert!(contained(body), "{body}");
    }
    for body in [
        "const [, s] = createSignal(0);\nuse(s);",
        "const [, s] = createSignal(0);\nconst v = s(1);",
        "const [, s] = createSignal(0);\ns(x);",
        "const [, s] = createSignal(0);\ns(async (p) => p);",
        "const [, s] = createSignal(0);\ns((p) => { log(p); return p; });",
        "const [, s] = createSignal(0);\ns((p, q) => p);",
        "const [, s] = createSignal(0);\ns?.(1);",
        "const [, s] = createSignal(0);\nconst C = () => <Comp onInput={() => s(1)} />;",
        "const [, s] = createSignal(0);\nexport { s };",
        "const [, s] = createStore({ n: 0 });\ns({ n: 1 });",
        // A draft that is a shared object, a shared value written into it, a signal's previous
        // value mutated.
        "const shared = { n: 0 };\nconst [, s] = createStore(shared);\ns((d) => { d.n++; });",
        "const [, s] = createStore({ a: [] });\ns((d) => { d.a = list; });",
        "const [, s] = createStore({ a: [] });\ns((d) => { d.a.push(item); });",
        "const [, s] = createStore({ a: [] });\ns(() => shared);",
        "const [, s] = createSignal({ n: 0 });\ns((p) => { p.n++; return p; });",
    ] {
        assert!(!contained(body), "{body}");
    }
}

#[test]
fn opaque_scopes_have_no_tuples() {
    assert!(tuples("const [a] = createSignal(0);\neval(\"a\");").is_empty());
}
