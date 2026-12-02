//! Signal tuples (`solid_semantic::signal_tuples`): the tuples found and how each half is used.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::origins::Origins;
use solid_semantic::signal_tuples::{SignalTuple, SignalTuples};
use solid_semantic::{Calls, Host, Imports, build_scoping};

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
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let found: Vec<SignalTuple> =
        SignalTuples::find(&module.program, &scoping, &imports, &calls, &|| &origins)
            .iter()
            .cloned()
            .collect();
    // The light pre-check is a necessary condition: it never rules out a tuple the facts would
    // report (never written and read, or never read and written).
    let reportable = found.iter().any(|tuple| {
        !tuple.exported
            && ((tuple.never_written() && tuple.getter.as_ref().is_some_and(|g| g.reads > 0))
                || (tuple.never_read()
                    && tuple.setter.as_ref().is_some_and(|s| s.binding.uses > 0)))
    });
    if reportable {
        assert!(
            SignalTuples::may_report(&module.program, &scoping, &imports),
            "{body}"
        );
    }
    found
}

fn one(body: &str) -> SignalTuple {
    let mut found = tuples(body);
    assert_eq!(found.len(), 1, "{body}");
    found.pop().unwrap()
}

#[test]
fn the_tuples() {
    let tuple = one("const [a, setA] = createSignal(0);");
    assert!(!tuple.exported && !tuple.dev_visible);
    assert!(one("export const [a, setA] = createSignal(0);").exported);
    assert!(!one("export function f() { const [a] = createSignal(0); }").exported);
    assert!(one("const [a] = createSignal<number>(0);").getter.is_some());
    assert!(one("const [a] = createSignal(0) as any;").getter.is_some());
    // Not tuples: another primitive, a `let`, a pattern with a default, a rest or three
    // elements, options.
    for body in [
        "const [m] = createMemo(() => 1);",
        "const [s] = createStore({});",
        "const [o] = createOptimistic(1);",
        "let [a] = createSignal(0);",
        "const [a = 1] = createSignal(0);",
        "const [...a] = createSignal(0);",
        "const [a, b, c] = createSignal(0);",
        "const [{ x }] = createSignal(0);",
        "const t = createSignal(0);",
        "const [a] = createSignal(0, { name: \"a\" });",
        "const [a] = createSignal(0, {});",
    ] {
        assert!(tuples(body).is_empty(), "{body}");
    }
}

#[test]
fn initial_values() {
    let found =
        |argument: &str| !tuples(&format!("const [a] = createSignal({argument});")).is_empty();
    for literal in [
        "",
        "1",
        "-1",
        "\"a\"",
        "'a'",
        "`a`",
        "true",
        "null",
        "1n",
        "-1n",
        "(0)",
        "0 as const",
    ] {
        assert!(found(literal), "{literal}");
    }
    for other in [
        "[]",
        "{}",
        "`${x}`",
        "-x",
        "a + b",
        "undefined",
        "/x/",
        "() => 1",
        "x",
        "f()",
        "new Thing()",
        "<div />",
    ] {
        assert!(!found(other), "{other}");
    }
}

#[test]
fn the_dev_tools() {
    for imported in ["DEV", "getOwner"] {
        let source = format!(
            "import {{ {imported} }} from \"solid-js\";\nconst [, s] = createSignal(0);\ns(1);"
        );
        let tuple = one(&source);
        assert!(tuple.dev_visible && !tuple.never_read() && !tuple.never_written());
    }
    let tuple = one("const [a] = createSignal(0);\nlog(a(), owner.sourceMap);");
    assert!(tuple.dev_visible && !tuple.never_written());
}

#[test]
fn getter_reads() {
    let getter = |body: &str| one(body).getter.unwrap();
    let read = getter("const [a, setA] = createSignal(0);\nlog(a());");
    assert_eq!((read.reads, read.own_reads), (1, 0));
    // Own reads: in its own write, in the module body outside JSX, a primitive.
    let own = getter("const [a, setA] = createSignal(0);\nsetA(a() * 2 + a());");
    assert_eq!((own.reads, own.own_reads), (0, 2));
    // Among other writes, before and after (the pre-check finds each read's write by binary
    // search).
    let own = getter(
        "const [a, setA] = createSignal(0);\nsetA(1);\nsetA(a() + 1);\nsetA(2);\nsetA(a() - 1);\nsetA(3);",
    );
    assert_eq!((own.reads, own.own_reads), (0, 2));
    // Not own reads: tracked code, another tuple's setter, a value flowing out, a member read.
    for body in [
        "const [a, setA] = createSignal(0);\nfunction f() { setA(a() + 1); }",
        // A native handler (merge gate 3): JSX in it compiles into effects, and a computation
        // may dispatch it synchronously.
        "const [a, setA] = createSignal(0);\nconst C = () => <b onClick={() => setA(a() + 1)} />;",
        "const [a, setA] = createSignal(0);\nexport const el = <b onClick={() => setA(a() + 1)} />;",
        "const [a, setA] = createSignal(0);\nconst [b, setB] = createSignal(0);\nsetB(a());\nsetA(1);",
        "const [a, setA] = createSignal(0);\nsetA(f(a()));",
        "const [a, setA] = createSignal(0);\nconst x = setA(a() + 1);",
        "const [a, setA] = createSignal(0);\nsetA(a().length);",
        "const [a, setA] = createSignal(0);\nsetA([a()]);",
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
        "const [, s] = createSignal(0);\ns({ a: 1 });",
        "const [, s] = createSignal(0);\ns((p) => p + 1);",
        "const [, s] = createSignal(0);\ns(() => 2);",
        "const [, s] = createSignal(false);\ns(function (p) { return !p; });",
        "const [, s] = createSignal(0);\nconst C = () => <i onInput={() => s(1)} />;",
        "const [, s] = createSignal(0);\n(s(1), s(2), 0);",
        "const [, s] = createSignal(1n);\ns(2n);",
        // A compound arithmetic assignment is a number or a string.
        "let i = 0;\nconst [, s] = createSignal(0);\ns((i += 1));",
    ] {
        assert!(contained(body), "{body}");
    }
    for body in [
        "const [, s] = createSignal(0);\nuse(s);",
        "const [, s] = createSignal(0);\nconst v = s(1);",
        "const [, s] = createSignal(0);\ns(x);",
        "const [, s] = createSignal(0);\ns(async (p) => p);",
        "const [, s] = createSignal(0);\ns((p) => { log(p); return p; });",
        "const [, s] = createSignal(0);\ns((p) => p.n);",
        "const [, s] = createSignal(0);\ns((p, q) => p);",
        "const [, s] = createSignal(0);\ns?.(1);",
        "const [, s] = createSignal(0);\nconst C = () => <Comp onInput={() => s(1)} />;",
        "const [, s] = createSignal(0);\nexport { s };",
        // A logical assignment's value may be its target's, a function.
        "let g;\nconst [, s] = createSignal(0);\ns((g ??= next));",
        "let g;\nconst [, s] = createSignal(0);\ns((g ||= next));",
        "let g = 1;\nconst [, s] = createSignal(0);\ns((g &&= next));",
        // The previous value read while the state may hold an object or a bigint.
        "const [, s] = createSignal(0);\ns({ valueOf() { return 1; } });\ns((p) => p + 1);",
        "const [, s] = createSignal(1n);\ns((p) => p + 1n);",
        "const [a, s] = createSignal(0);\ns(box);\ns(a() + 1);",
    ] {
        assert!(!contained(body), "{body}");
    }
}

#[test]
fn opaque_scopes_have_no_tuples() {
    assert!(tuples("const [a] = createSignal(0);\neval(\"a\");").is_empty());
}
