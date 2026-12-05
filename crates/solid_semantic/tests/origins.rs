//! Value origins (`solid_semantic::origins`) and the import table they read.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use solid_kernel::Document;
use solid_semantic::origins::{Accessor, Holds, Origins, Primitive, reads_arguments};
use solid_semantic::{Imports, build_scoping};

struct Probe {
    scoping: Scoping,
    imports: Imports,
    origins: Origins,
}

fn with<R>(source: &str, run: impl FnOnce(&Program<'_>, &Probe) -> R) -> R {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.ts");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let origins = Origins::find(&module.program, &scoping, &imports);
    run(
        &module.program,
        &Probe {
            scoping,
            imports,
            origins,
        },
    )
}

/// The symbol of the (only) binding named `name`.
fn symbol(scoping: &Scoping, name: &str) -> SymbolId {
    let mut found = scoping
        .symbol_ids()
        .filter(|&symbol| scoping.symbol_name(symbol) == name);
    let symbol = found.next().unwrap_or_else(|| panic!("no binding {name}"));
    assert!(found.next().is_none(), "several bindings {name}");
    symbol
}

fn holds(source: &str, name: &str) -> Option<Holds> {
    with(source, |_, probe| {
        probe.origins.holds(symbol(&probe.scoping, name))
    })
}

fn accessor(source: &str, name: &str) -> Accessor {
    with(source, |_, probe| {
        probe
            .origins
            .accessor(symbol(&probe.scoping, name), &probe.imports)
    })
}

/// Whether the initializer of `const probe = ...` (anywhere) is an array.
fn array(source: &str) -> bool {
    probed(source, |probe, init| {
        probe.origins.is_array(&probe.scoping, init)
    })
}

/// Whether the initializer of `const probe = ...` (anywhere) is a dense array made there.
fn dense(source: &str) -> bool {
    probed(source, |probe, init| {
        Origins::dense_array(&probe.scoping, init)
    })
}

fn probed(source: &str, ask: fn(&Probe, &Expression<'_>) -> bool) -> bool {
    with(source, |program, probe| {
        struct Find<'p> {
            probe: &'p Probe,
            ask: fn(&Probe, &Expression<'_>) -> bool,
            found: Option<bool>,
        }
        impl<'a> Visit<'a> for Find<'_> {
            fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                    && id.name == "probe"
                {
                    self.found = Some((self.ask)(self.probe, init));
                }
                walk::walk_variable_declarator(self, declarator);
            }
        }
        let mut find = Find {
            probe,
            ask,
            found: None,
        };
        find.visit_program(program);
        find.found.expect("a `probe` declarator")
    })
}

#[test]
fn primitives_from_solid() {
    let source = r#"
        import { createSignal, createMemo as memo, createStore } from "solid-js";
        import { createSignal as other } from "./mine";
        const [count, setCount] = createSignal(0);
        const doubled = memo(() => count() * 2);
        const [state] = createStore({});
        const [mine] = other(0);
        const typed = createSignal(0) as any;
    "#;
    assert_eq!(
        holds(source, "count"),
        Some(Holds::Primitive(Primitive::Accessor))
    );
    assert_eq!(
        holds(source, "doubled"),
        Some(Holds::Primitive(Primitive::Accessor))
    );
    assert_eq!(
        holds(source, "state"),
        Some(Holds::Primitive(Primitive::Store))
    );
    assert_eq!(holds(source, "setCount"), None);
    assert_eq!(holds(source, "mine"), None);
    // A tuple bound whole is not the accessor.
    assert_eq!(holds(source, "typed"), None);
}

#[test]
fn primitives_need_const_and_no_write() {
    let source = r#"
        import { createSignal, createMemo } from "solid-js";
        let [a] = createSignal(0);
        const b = createMemo(() => 1);
        function f() { let createMemo = () => 0; const c = createMemo(); return c; }
    "#;
    assert_eq!(holds(source, "a"), None);
    assert_eq!(
        holds(source, "b"),
        Some(Holds::Primitive(Primitive::Accessor))
    );
    // `createMemo` there is the local, not Solid's.
    assert_eq!(holds(source, "c"), None);
}

#[test]
fn arrays() {
    assert!(array("const probe = [1, 2];"));
    assert!(array("const probe = [...items];"));
    assert!(array("const probe = ([['a', 1]] as const);"));
    assert!(array("const probe = (x as string[]);"));
    assert!(array("const probe = (x as readonly [number, number]);"));
    assert!(array("const probe = <string[]>x;"));
    assert!(array("const probe = Array.from({ length: 3 });"));
    assert!(array("const probe = Array.of(1, 2);"));
    assert!(array("const probe = Array(3);"));
    assert!(array("const probe = new Array(3);"));
    assert!(array("const probe = Object.entries(record);"));
    assert!(array(
        "const probe = Object.keys(record).filter(Boolean).slice(1);"
    ));
    assert!(array("const probe = [3, 1].toSorted()?.map(String);"));
    assert!(array(
        "const list = [1]; const probe = list.filter(Boolean);"
    ));
    assert!(array("const probe = list; const list = [1];"));
    assert!(array("const list: number[] = [1]; const probe = list;"));
    assert!(array(
        "const list = [1] satisfies unknown[]; const probe = list!;"
    ));
    assert!(array(
        "function f() { const rows = [1]; const probe = rows; }"
    ));
}

#[test]
fn not_arrays() {
    assert!(!array("const probe = items;"));
    assert!(!array("const probe = items.filter(Boolean);"));
    assert!(!array("const probe = (x as Collection);"));
    assert!(!array("const probe = ([1] as Collection);"));
    assert!(!array("const probe = getItems();"));
    assert!(!array("const probe = Object.assign({}, a);"));
    assert!(!array("const probe = [1].keys();"));
    // Shadowed globals are not the built-ins.
    assert!(!array("const Array = make(); const probe = Array.from(x);"));
    assert!(!array(
        "function f(Object) { const probe = Object.keys(x); }"
    ));
    // A binding whose annotation is not an array type's, one that is written, a cycle.
    assert!(!array("const list: Collection = [1]; const probe = list;"));
    assert!(!array("let list = [1]; list = other; const probe = list;"));
    assert!(!array("const a = b; const b = a; const probe = a;"));
}

/// The cycle path of the array chase (#111): every alias of a longer ring, and of a tail into
/// one, is decided "not an array", whichever binding the chase starts from (the order it visits
/// the bindings in is a hash map's), and the ring decides no binding outside it.
#[test]
fn alias_cycles_are_not_arrays() {
    let ring = "const r0 = r4; const r1 = r0; const r2 = r1; const r3 = r2; const r4 = r3;";
    for name in ["r0", "r1", "r2", "r3", "r4"] {
        assert!(!array(&format!("{ring} const probe = {name};")), "{name}");
    }
    let tail = "const t0 = r2; const t1 = t0; const t2 = t1; const t3 = t2;";
    for name in ["t0", "t1", "t2", "t3", "r0", "r3"] {
        assert!(
            !array(&format!("{ring} {tail} const probe = {name};")),
            "{name}"
        );
    }
    // A chain into the ring's tail is not an array either, and one beside it still is.
    assert!(!array(&format!(
        "{ring} {tail} const u = t3; const probe = u;"
    )));
    assert!(array(&format!(
        "{ring} {tail} const list = [1]; const w = list; const probe = w;"
    )));
    // A cycle reached from a binding that holds something else is not an array either.
    assert!(!array(&format!(
        "{ring} const s: Collection = r1; const probe = s;"
    )));
}

#[test]
fn accessors() {
    let source = r#"
        import { createSignal, createUniqueId } from "solid-js";
        import { useThing } from "./thing";
        import type { Accessor } from "solid-js";
        const [count] = createSignal(0);
        function helper() {}
        class Model {}
        const plain = () => 1;
        const typed: Accessor<number> = () => 1;
        const asserted = (() => 1) as Accessor<number>;
        const label = `id-${1}`;
        const record = { a: 1 };
        const called = useThing();
        let reassigned = () => 1;
        reassigned = count;
        function Component(props) { return props; }
    "#;
    assert_eq!(accessor(source, "count"), Accessor::Yes);
    for name in [
        "helper",
        "Model",
        "plain",
        "label",
        "record",
        "createUniqueId",
        "createSignal",
    ] {
        assert_eq!(accessor(source, name), Accessor::No, "{name}");
    }
    for name in [
        "typed",
        "asserted",
        "called",
        "useThing",
        "reassigned",
        "props",
    ] {
        assert_eq!(accessor(source, name), Accessor::Unknown, "{name}");
    }
}

#[test]
fn imports_by_symbol() {
    with(
        r#"
            import def, { a as b, type T } from "solid-js";
            import * as ns from "./ns";
            import type { U } from "./u";
            function f(b) { return b; }
        "#,
        |_, probe| {
            let scoping = &probe.scoping;
            let root = scoping.root_scope_id();
            let b = scoping.get_binding(root, "b".into()).unwrap();
            let import = probe.imports.get(b).unwrap();
            assert_eq!(
                (&*import.source, import.imported.as_str()),
                ("solid-js", "a")
            );
            assert!(probe.imports.is_solid(b, "a"));
            let default = scoping.get_binding(root, "def".into()).unwrap();
            assert_eq!(probe.imports.get(default).unwrap().imported, "default");
            let ns = scoping.get_binding(root, "ns".into()).unwrap();
            assert!(probe.imports.get(ns).unwrap().is_namespace());
            assert!(!probe.imports.from_solid(ns));
            assert!(probe.imports.imports_solid(&["a"]));
            assert!(!probe.imports.imports_solid(&["b"]));
            // Type-only imports bind nothing at runtime.
            assert!(
                scoping
                    .get_binding(root, "U".into())
                    .is_none_or(|symbol| probe.imports.get(symbol).is_none())
            );
        },
    );
}

/// Each function's own scope, by its name (`f` for `function f` or `const f = function`).
fn reads(source: &str, name: &str) -> bool {
    with(source, |program, probe| {
        struct Find<'n> {
            name: &'n str,
            next_name: Option<String>,
            found: Option<oxc_syntax::scope::ScopeId>,
        }
        impl<'a> Visit<'a> for Find<'_> {
            fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                    self.next_name = Some(id.name.to_string());
                }
                walk::walk_variable_declarator(self, declarator);
            }
            fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
                let name = function
                    .id
                    .as_ref()
                    .map(|id| id.name.to_string())
                    .or_else(|| self.next_name.take());
                if name.as_deref() == Some(self.name) {
                    self.found = function.scope_id.get();
                }
                walk::walk_function(self, function, flags);
            }
            fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
                if self.next_name.take().as_deref() == Some(self.name) {
                    self.found = arrow.scope_id.get();
                }
                walk::walk_arrow_function_expression(self, arrow);
            }
        }
        let mut find = Find {
            name,
            next_name: None,
            found: None,
        };
        find.visit_program(program);
        reads_arguments(&probe.scoping, find.found.expect("the function"))
    })
}

#[test]
fn arguments_reads() {
    assert!(reads("function f() { return arguments.length; }", "f"));
    assert!(reads(
        "const f = function () { return () => arguments[0]; };",
        "f"
    ));
    assert!(!reads(
        "function f() { function g() { return arguments; } }",
        "f"
    ));
    assert!(reads(
        "function f() { function g() { return arguments; } }",
        "g"
    ));
    assert!(!reads("function f(arguments) { return arguments; }", "f"));
    assert!(!reads(
        "function f() { const s = 'arguments'; return s; }",
        "f"
    ));
    assert!(!reads(
        "const f = () => 1; function g() { return arguments; }",
        "f"
    ));
}

/// An import's kind, once per declaration (FACTS2 D): stylesheets and assets by the path before
/// any query or fragment, case aside; any character in a specifier (a corpus file imports
/// `./컴포넌트/민`).
#[test]
fn import_kinds() {
    use solid_semantic::imports::ImportKind;
    for (specifier, kind) in [
        ("./x.module.css", ImportKind::Stylesheet),
        ("./x.SCSS?inline", ImportKind::Stylesheet),
        ("./x.css#hash", ImportKind::Stylesheet),
        ("./logo.svg?url", ImportKind::Asset),
        ("./font.woff2", ImportKind::Asset),
        ("./x.ts", ImportKind::Value),
        ("solid-js", ImportKind::Value),
        ("./컴포넌트/민", ImportKind::Value),
        ("./민.css", ImportKind::Stylesheet),
        ("css", ImportKind::Value),
        ("", ImportKind::Value),
    ] {
        assert_eq!(ImportKind::of(specifier), kind, "{specifier}");
    }
}

/// #171: a dense array made where it is written, by its syntax alone: no hole, no type
/// trusted, no binding followed (`.map` skips a hole, Solid's `<For>` renders it).
#[test]
fn dense_arrays() {
    for init in [
        "[a, b]",
        "[...xs]",
        "[...xs, a]",
        "[]",
        "Array.from(xs)",
        "Array.from({ length: 3 })",
        "Object.keys(o)",
        "Object.values(o)",
        "Object.entries(o)",
        "Array.of(a, b)",
        "Array()",
        "new Array(a, b)",
        "[...xs].filter(Boolean)",
        "Array.from(xs).map((x) => x).slice(1)",
        "([a, b] as string[])",
        "[a, b] satisfies string[]",
        "[a, b] as const",
        "<string[]>[a, b]",
    ] {
        assert!(dense(&format!("const probe = {init};")), "{init}");
    }
    for init in [
        "[a, , b]",
        "Array(3)",
        "new Array(n)",
        "Array.of(n)",
        "Array(...xs)",
        "rows",
        "rows()",
        "rows() as string[]",
        "JSON.parse(text)",
        "[a].concat(xs)",
        "xs.filter(Boolean)",
        "[...xs]?.filter(Boolean)",
        // An assertion to anything but an array type: TypeScript then types the receiver as
        // that, which `For` may not accept (opus-170-171-round3).
        "([a, b] as unknown as Bag)",
        "([...xs] as any)",
        "<Bag><unknown>[a, b]",
    ] {
        assert!(!dense(&format!("const probe = {init};")), "{init}");
    }
    // A binding holding a literal is no proof: code may make it sparse.
    assert!(!dense(
        "const rows = [a, b]; rows.length = 3; const probe = rows;"
    ));
    // Not the globals.
    assert!(!dense(
        "const Array = { from: (x) => x }; const probe = Array.from(xs);"
    ));
}
