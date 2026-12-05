//! The effects oracle (`solid_semantic::effects`, research C5): what is pure, the first step of
//! each kind, the forms the #181 review found missed, the module's context (a classic script,
//! `with`), the steps a caller accepts, and cost on long bodies.

use oxc_allocator::Allocator;
use oxc_ast::ast::{Program, Statement};
use solid_kernel::Document;
use solid_semantic::build_scoping;
use solid_semantic::effects::{Allow, Context, Effect, Kind, Oracle, Runs};
use solid_semantic::modes::Run;

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// How a test asks.
#[derive(Clone, Copy, Default)]
struct Asked {
    /// Count a suspension (`Oracle::suspends`).
    suspends: bool,
    /// A file with no `export {}` appended (it may be a classic script).
    script: bool,
    /// Accept every call of a function named `accessor` (`Oracle::allow`).
    allow_accessor: bool,
}

/// The answer for the body of the function named `probe` in `source` (every branch taken as
/// run), as `None` for pure or the kind and the text of the first step.
fn first_with(source: &str, name: &str, asked: Asked) -> Option<(Kind, String)> {
    let accessor = |kind: &Kind, expression: &oxc_ast::ast::Expression<'_>| {
        matches!(kind, Kind::Call)
            && matches!(expression, oxc_ast::ast::Expression::CallExpression(call)
                if matches!(&call.callee, oxc_ast::ast::Expression::Identifier(callee)
                    if callee.name == "accessor"))
    };
    let allow: Option<&Allow> = if asked.allow_accessor {
        Some(&accessor)
    } else {
        None
    };
    first_in(source, name, asked, allow)
}

/// [`first`] with the steps `allow` accepts.
fn first_allowing(source: &str, allow: &Allow) -> Option<(Kind, String)> {
    first_in(source, "test.tsx", Asked::default(), Some(allow))
}

fn first_in(
    source: &str,
    name: &str,
    asked: Asked,
    allow: Option<&Allow>,
) -> Option<(Kind, String)> {
    let source = if asked.script {
        source.to_owned()
    } else {
        format!("{source}\nexport {{}};")
    };
    let allocator = Allocator::default();
    let document = Document::new(&source, name);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let reach = |_| Run::Runs;
    let ready = |_| false;
    let oracle = Oracle {
        scoping: &scoping,
        context: Context::of(&module.program, &scoping),
        reach: &reach,
        ready: &ready,
        suspends: asked.suspends,
        allow,
    };
    let body = probe(&module.program).expect("a function named `probe`");
    match oracle.body(body) {
        Effect::Pure => None,
        Effect::Runs(Runs { span, kind }) => Some((
            kind,
            source[span.start as usize..span.end as usize].to_owned(),
        )),
    }
}

fn first(source: &str) -> Option<(Kind, String)> {
    first_with(source, "test.tsx", Asked::default())
}

/// The body of the top-level function named `probe`.
fn probe<'b, 'a>(program: &'b Program<'a>) -> Option<&'b oxc_ast::ast::FunctionBody<'a>> {
    program.body.iter().find_map(|statement| match statement {
        Statement::FunctionDeclaration(function)
            if function.id.as_ref().is_some_and(|id| id.name == "probe") =>
        {
            function.body.as_deref()
        }
        _ => None,
    })
}

/// Each body is pure: the confident core (module documentation).
#[test]
fn pure_core() {
    for body in [
        "",
        ";",
        "1; 'a'; null; true; 10n; /x/;",
        "var a; a;",
        "let a = 1; a;",
        "const a = 1, b = a; b;",
        "function f() {} f;",
        "(function g() {}); (() => 1);",
        "`a${1}b${'c'}`;",
        "var a; typeof a;",
        "var a; void a; !a;",
        "var a, b; a === b; a !== b;",
        "var a, b; a && b; a || b; a ?? b; a ? b : a;",
        "var a; (a, a);",
        "var a; [a, , a];",
        "var a; ({ a, b: a, [1]: a, ['k']: a, m() {}, get g() { return 1; }, set s(v) {}, __proto__: a });",
        "await 1;",
        "undefined; NaN; Infinity;",
        "var a; if (a) { a; } else a;",
        "{ var a; a; }",
        "var a; (a as any); (a satisfies unknown); a!;",
        "type T = 1; interface I {} declare const d: number; declare function e(): void;",
    ] {
        let source = format!("async function probe(p) {{ {body} }}");
        assert_eq!(first(&source), None, "{body}");
    }
}

/// The first step that may run code, by kind, with its text.
#[test]
fn first_step_by_kind() {
    let cases: &[(&str, Kind, &str)] = &[
        ("var f; f();", Kind::Call, "f()"),
        ("var f, a; f(a, a.b);", Kind::Getter, "a.b"),
        ("var C; new C();", Kind::New, "new C()"),
        ("var t; t`x`;", Kind::TaggedTemplate, "t`x`"),
        ("var o; o.k;", Kind::Getter, "o.k"),
        ("var o; o['k'];", Kind::Getter, "o['k']"),
        ("var o; o?.k;", Kind::Getter, "o?.k"),
        ("var o; o?.[k()];", Kind::Getter, "o?.[k()]"),
        ("var o, f; o?.m(f());", Kind::Getter, "o?.m"),
        ("var f; f?.(g());", Kind::Call, "f?.(g())"),
        ("var o; o.k = 1;", Kind::Setter, "o.k = 1"),
        ("var o; o.k += 1;", Kind::Getter, "o.k += 1"),
        ("var a; a = 1;", Kind::Write, "a = 1"),
        ("var a; a += 1;", Kind::Conversion, "a += 1"),
        ("var a; a ||= 1;", Kind::Write, "a ||= 1"),
        ("var a; [a] = [1];", Kind::Iterator, "[a] = [1]"),
        ("var a; ({ a } = {});", Kind::Getter, "{ a } = {}"),
        ("var a; a++;", Kind::Conversion, "a++"),
        ("var o; o.k++;", Kind::Getter, "o.k++"),
        ("var a; a + 1;", Kind::Conversion, "a + 1"),
        ("var a; a == 1;", Kind::Conversion, "a == 1"),
        ("var a; a < 1;", Kind::Conversion, "a < 1"),
        ("var a, o; a in o;", Kind::Conversion, "a in o"),
        ("var a, C; a instanceof C;", Kind::Call, "a instanceof C"),
        ("var a; -a;", Kind::Conversion, "-a"),
        ("var a; `${a}`;", Kind::Conversion, "a"),
        ("var a; [...a];", Kind::Iterator, "...a"),
        ("var a, f; f(...a);", Kind::Iterator, "...a"),
        ("var a; ({ ...a });", Kind::Getter, "...a"),
        ("var a; ({ [a]: 1 });", Kind::Conversion, "a"),
        ("var a; const [b] = a;", Kind::Iterator, "[b] = a"),
        ("var a; const { b } = a;", Kind::Getter, "{ b } = a"),
        (
            "var a, g; const { b = g() } = a;",
            Kind::Getter,
            "{ b = g() } = a",
        ),
        ("var a; await a;", Kind::Thenable, "await a"),
        ("var o; delete o.k;", Kind::Delete, "delete o.k"),
        ("eval('1');", Kind::Eval, "eval('1')"),
        ("document;", Kind::Global("document".into()), "document"),
        (
            "globalThis;",
            Kind::Global("globalThis".into()),
            "globalThis",
        ),
        ("typeof document;", Kind::Getter, "document"),
        ("var o; typeof o.k;", Kind::Unlisted, "typeof o.k"),
        ("x; let x = 1;", Kind::Uninitialized, "x"),
        ("declare var d: number; d;", Kind::Uninitialized, "d"),
        ("class A { x = f(); }", Kind::Class, "class A { x = f(); }"),
        (
            "(class { static x = 1 });",
            Kind::Class,
            "class { static x = 1 }",
        ),
        ("<div />;", Kind::Jsx, "<div />"),
        ("import('x');", Kind::Import, "import('x')"),
        ("return 1;", Kind::Leaves, "return 1;"),
        ("throw 1;", Kind::Leaves, "throw 1;"),
        ("for (;;) {}", Kind::Control, "for (;;) {}"),
        (
            "var a; for (const b of a) {}",
            Kind::Control,
            "for (const b of a) {}",
        ),
        (
            "var a; switch (a) { case 1: }",
            Kind::Control,
            "switch (a) { case 1: }",
        ),
        ("var a, b; switch (a) { case b(): }", Kind::Call, "b()"),
        ("this;", Kind::Unlisted, "this"),
        ("var a; using b = a;", Kind::Unlisted, "using b = a;"),
    ];
    for (body, kind, text) in cases {
        let source = format!("async function probe() {{ {body} }}");
        assert_eq!(
            first(&source),
            Some((kind.clone(), (*text).to_owned())),
            "{body}"
        );
    }
    // A TypeScript assertion in a `.ts` file.
    assert_eq!(
        first_with(
            "function probe(a) { (<any>a); }",
            "test.ts",
            Asked::default()
        ),
        None
    );
    // A generator's `yield`.
    assert_eq!(
        first("function* probe() { yield 1; }"),
        Some((Kind::Suspends, "yield 1".to_owned()))
    );
}

/// The six forms the #181 review found `no-destructure`'s hand-off walk missed: each runs code.
#[test]
fn review_181_forms_run() {
    let cases: &[(&str, Kind, &str)] = &[
        // A member tag: the server build calls it as a method of its object.
        (
            "var props; <p><props.inbox.View /></p>;",
            Kind::Jsx,
            "<p><props.inbox.View /></p>",
        ),
        // A `var` redeclaration whose initializer hands a value on.
        (
            "var box = 1; var box = mutate(box);",
            Kind::Global("mutate".into()),
            "mutate",
        ),
        (
            "var mutate, box = 1; var box = mutate(box);",
            Kind::Call,
            "mutate(box)",
        ),
        // A handler object: the renderer calls its `handleEvent`.
        (
            "var inbox; <button onClick={inbox} />;",
            Kind::Jsx,
            "<button onClick={inbox} />",
        ),
        // `await` of a thenable: its `then` runs.
        ("var inbox; await inbox;", Kind::Thenable, "await inbox"),
        // An array pattern: the iterator runs.
        (
            "var inbox; const [first] = inbox;",
            Kind::Iterator,
            "[first] = inbox",
        ),
        // Conversions.
        ("var inbox; `${inbox}`;", Kind::Conversion, "inbox"),
        ("var inbox; '' + inbox;", Kind::Conversion, "'' + inbox"),
        ("var inbox; inbox == 1;", Kind::Conversion, "inbox == 1"),
        (
            "var inbox; String(inbox);",
            Kind::Global("String".into()),
            "String",
        ),
    ];
    for (body, kind, text) in cases {
        let source = format!("async function probe() {{ {body} }}");
        assert_eq!(
            first(&source),
            Some((kind.clone(), (*text).to_owned())),
            "{body}"
        );
    }
}

/// Built-ins a program can replace are never pure: a member read or a global lookup.
#[test]
fn replaceable_builtins_run() {
    for (body, kind, text) in [
        ("[1].map(f);", Kind::Getter, "[1].map"),
        (
            "Array.prototype.map;",
            Kind::Global("Array".into()),
            "Array",
        ),
        (
            "globalThis.x;",
            Kind::Global("globalThis".into()),
            "globalThis",
        ),
        (
            "Object.entries(o);",
            Kind::Global("Object".into()),
            "Object",
        ),
        ("Math.max(1, 2);", Kind::Global("Math".into()), "Math"),
    ] {
        let source = format!("function probe(f, o) {{ {body} }}");
        assert_eq!(first(&source), Some((kind, text.to_owned())), "{body}");
    }
}

/// An `await` that resumes counts only when the question asks (`Oracle::suspends`).
#[test]
fn suspensions_count_when_asked() {
    let source = "async function probe() { await 1; }";
    assert_eq!(first(source), None);
    assert_eq!(
        first_with(
            source,
            "test.tsx",
            Asked {
                suspends: true,
                ..Asked::default()
            }
        ),
        Some((Kind::Suspends, "await 1".to_owned()))
    );
}

/// The steps a caller accepts: the walk goes on past them, through their arguments.
#[test]
fn allowed_steps_continue() {
    let source = "function probe(accessor, other) { accessor(); accessor(other.k); other(); }";
    assert_eq!(first(source), Some((Kind::Call, "accessor()".to_owned())));
    let allowed = Asked {
        allow_accessor: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with(source, "test.tsx", allowed),
        Some((Kind::Getter, "other.k".to_owned()))
    );
    // JSX accepted: its parts are the caller's to judge, the walk goes on after it.
    let jsx = |kind: &Kind, _: &oxc_ast::ast::Expression<'_>| matches!(kind, Kind::Jsx);
    assert_eq!(
        first_allowing("function probe(o) { <div onClick={o.k} />; o.k; }", &jsx),
        Some((Kind::Getter, "o.k".to_owned()))
    );
    assert_eq!(
        first_allowing(
            "function probe(o) { <div onClick={o.k} />; o.k; }",
            &|_, _| false
        ),
        Some((Kind::Jsx, "<div onClick={o.k} />".to_owned()))
    );
    assert_eq!(
        first_with(
            "function probe(accessor, other) { accessor(); other(); }",
            "test.tsx",
            allowed
        ),
        Some((Kind::Call, "other()".to_owned()))
    );
}

/// A classic script's top-level `var` is the global object's property: its read is a getter,
/// its initializer a setter. In a module it is a plain binding.
#[test]
fn classic_script_vars_are_global_properties() {
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with("var name; function probe() { name; }", "a.js", script),
        Some((Kind::Getter, "name".to_owned()))
    );
    assert_eq!(
        first_with("function probe() { name; } var name;", "a.js", script),
        Some((Kind::Getter, "name".to_owned()))
    );
    // A function's own `var`, a top-level `let` or function: plain bindings.
    assert_eq!(
        first_with(
            "function g() {} function probe() { var v = 1; v; g; }",
            "a.js",
            script
        ),
        None
    );
    assert_eq!(first("var name; function probe() { name; }"), None);
}

/// The answer is a function of the range: asking in another order, or twice, changes nothing.
#[test]
fn answers_do_not_depend_on_order() {
    let source = "var o; async function probe() { let a = 1; a; o.k; }";
    let once = first(source);
    assert_eq!(once, first(source));
    assert_eq!(once, Some((Kind::Getter, "o.k".to_owned())));
}

/// A body of `n` declarations then a read, and a body nesting `n` levels: linear work in `n`
/// (the scaling kit's counter). The nesting stops at the depth bound.
#[test]
fn long_bodies_are_linear() {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            scaling::assert_linear(
                "effects, long body",
                256,
                |n| {
                    let mut source = String::from("function probe() {\n");
                    for index in 0..n {
                        source.push_str(&format!("const v{index} = `${{1}}` === 'a' && !1;\n"));
                    }
                    source.push_str("document;\n}");
                    source
                },
                |source| {
                    assert_eq!(
                        first(source),
                        Some((Kind::Global("document".into()), "document".to_owned()))
                    );
                },
            );
            scaling::assert_linear(
                "effects, nested sequence",
                64,
                |n| {
                    let mut source = String::from("function probe() {\n");
                    for _ in 0..n {
                        source.push_str("(1, ");
                    }
                    source.push('1');
                    for _ in 0..n {
                        source.push(')');
                    }
                    source.push_str(";\n}");
                    source
                },
                |source| first(source),
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

/// In a module with a `with` (sloppy code), any identifier read may be a property of its
/// object: a getter, a proxy's `has` and `get`.
#[test]
fn with_makes_every_read_a_trap() {
    let script = Asked {
        script: true,
        ..Asked::default()
    };
    assert_eq!(
        first_with(
            "var o = {}; function probe(a) { a; } with (o) {}",
            "a.js",
            script
        ),
        Some((Kind::ProxyTrap, "a".to_owned()))
    );
}
