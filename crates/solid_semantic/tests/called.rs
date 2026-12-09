//! Mode reachability through the call graph (`solid_semantic::called`): each probe marks nodes
//! with `m("name")` and states each one's answer in both builds as two letters (client,
//! server), as `tests/modes.rs` does: `R` runs, `N` never, `D` unknown for runtime data, `E`
//! unknown for the environment, `X` entangled, `B` a fold through a built-in, `T` too deep.
//! The runtime's agreement is `solid_equiv`'s `tests/modes.rs` (`called_*`).

use oxc_allocator::Allocator;
use oxc_ast::ast::{CallExpression, Expression};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::called::Called;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::host::Known;
use solid_semantic::modes::{Modes, Reach, Run, Why};
use solid_semantic::{Imports, build_scoping};

fn letter(run: Run) -> char {
    match run {
        Run::Runs => 'R',
        Run::Never => 'N',
        Run::Unknown(Why::Data(_)) => 'D',
        Run::Unknown(Why::Environment(_)) => 'E',
        Run::Unknown(Why::Entangled(_)) => 'X',
        Run::Unknown(Why::Builtins(_)) => 'B',
        Run::Unknown(Why::TooDeep) => 'T',
        Run::Unknown(Why::Iterates(_)) => 'I',
        Run::Unknown(Why::Component {
            entangled: false, ..
        }) => 'C',
        Run::Unknown(Why::Component {
            entangled: true, ..
        }) => 'Y',
    }
}

fn code(reach: Reach) -> String {
    format!("{}{}", letter(reach.client), letter(reach.server))
}

/// The answers at each `m("name")` call of `source` (`path`), in source order, with the
/// host's server-function directive `directive`.
fn marks_in(source: &str, path: &str, directive: Known<Option<&str>>) -> Vec<(String, String)> {
    let allocator = Allocator::default();
    let document = Document::new(source, path);
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let modes = Modes::find(&module.program, &scoping, &imports, None);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let called = Called::find(&module.program, &modes, &calls, directive);
    struct Find<'m> {
        modes: &'m Modes,
        calls: &'m Calls,
        called: Option<&'m Called>,
        found: Vec<(String, String)>,
    }
    impl<'a> Visit<'a> for Find<'_> {
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            if let Expression::Identifier(callee) = &call.callee
                && callee.name == "m"
                && let Some(Expression::StringLiteral(name)) = call
                    .arguments
                    .first()
                    .and_then(|argument| argument.as_expression())
            {
                let reach = self.modes.of(call.span);
                let reach = match self.called {
                    Some(called) => called.reach(self.modes, self.calls, call.span.start, reach),
                    None => reach,
                };
                self.found
                    .push((name.value.display().to_string(), code(reach)));
            }
            walk::walk_call_expression(self, call);
        }
    }
    let mut find = Find {
        modes: &modes,
        calls: &calls,
        called: called.as_ref(),
        found: Vec::new(),
    };
    find.visit_program(&module.program);
    find.found
}

#[track_caller]
fn check(source: &str, expected: &[(&str, &str)]) {
    check_in(source, "probe.tsx", Known::Known(None), expected);
}

#[track_caller]
fn check_in(source: &str, path: &str, directive: Known<Option<&str>>, expected: &[(&str, &str)]) {
    let source = format!("{WEB}{source}");
    let found = marks_in(&source, path, directive);
    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|(name, code)| (name.as_str(), code.as_str()))
        .collect();
    assert_eq!(found, expected, "\n{source}");
}

const WEB: &str = "import { isServer } from \"@solidjs/web\";\ndeclare function m(name: string): void;\ndeclare const data: any;\n";

#[test]
fn a_helper_called_only_on_one_side_never_runs_on_the_other() {
    check(
        "function server() { m(\"s\"); }\nconst client = () => { m(\"c\"); };\nif (isServer) server(); else client();\n",
        &[("s", "NR"), ("c", "RN")],
    );
    // Every site counts: one on each side runs in both.
    check(
        "function both() { m(\"b\"); }\nif (isServer) both();\nif (!isServer) both();\n",
        &[("b", "RR")],
    );
    // A site on runtime data keeps the helper's own answer (`Runs` claims nothing of the call).
    check(
        "function maybe() { m(\"d\"); }\nif (data) maybe();\n",
        &[("d", "RR")],
    );
}

#[test]
fn reach_flows_through_chains_and_nested_functions() {
    check(
        "function leaf() { m(\"leaf\"); }\nfunction mid() { leaf(); const inner = () => m(\"inner\"); return inner; }\nif (isServer) mid();\n",
        &[("leaf", "NR"), ("inner", "NR")],
    );
    // A site in a function created only on the server.
    check(
        "function leaf() { m(\"leaf\"); }\nif (isServer) { [1].forEach(() => leaf()); }\n",
        &[("leaf", "NR")],
    );
    // An entangled module: the helper's data condition is entangled, its sites still decide.
    check(
        "let flag = 0;\nif (isServer) flag = 1;\nfunction helper() { if (data) m(\"x\"); }\nif (isServer) helper();\n",
        &[("x", "NX")],
    );
}

#[test]
fn an_unseen_site_claims_nothing() {
    let server_only = "if (isServer) f();\n";
    for (setup, why) in [
        ("export function f() { m(\"x\"); }\n", "exported"),
        (
            "function f() { m(\"x\"); }\nexport { f };\n",
            "exported by name",
        ),
        (
            "function f() { m(\"x\"); }\nexport default f;\n",
            "default export",
        ),
        (
            "function f() { m(\"x\"); }\nsetTimeout(f);\n",
            "passed as a value",
        ),
        ("function f() { m(\"x\"); }\n[1].map(f);\n", "a callback"),
        ("function f() { m(\"x\"); }\nf.call(null);\n", ".call"),
        ("function f() { m(\"x\"); }\nf.apply(null, []);\n", ".apply"),
        (
            "function f() { m(\"x\"); }\nconst g = f.bind(null);\n",
            ".bind",
        ),
        (
            "function f() { m(\"x\"); }\nconst o = { f };\n",
            "an object member",
        ),
        (
            "function f() { m(\"x\"); }\nconst o: any = {};\no.f = f;\n",
            "assigned to a member",
        ),
        (
            "let f = () => { m(\"x\"); };\nf = () => {};\n",
            "reassigned",
        ),
        (
            "function f() { m(\"x\"); }\nnew (f as any)();\n",
            "constructed",
        ),
        ("async function f() { m(\"x\"); }\n", "async"),
        ("function* f() { m(\"x\"); }\n", "a generator"),
        (
            "function f() { m(\"x\"); }\nconst g = f;\nexport { g };\n",
            "an exported alias",
        ),
        (
            "function f() { m(\"x\"); }\nconst list = [f];\n",
            "stored in an array",
        ),
        (
            "function f() { m(\"x\"); }\nconst g = data ? f : null;\n",
            "chosen",
        ),
        (
            "function f() { m(\"x\"); }\nfunction g() { return f; }\ng();\n",
            "returned",
        ),
        // A use at the top that runs it in both builds, a site or not.
        ("function f(...a: any[]) { m(\"x\"); }\nf`t`;\n", "a tag"),
        ("function f() { m(\"x\"); }\nf?.();\n", "an optional call"),
        ("function f() { m(\"x\"); }\n(0, f)();\n", "a sequence"),
        ("function f() { m(\"x\"); }\n(f as any)();\n", "a cast"),
        ("function f() { m(\"x\"); }\n(f!)();\n", "a non-null"),
        ("function f() { m(\"x\"); }\n[f][0]();\n", "an element"),
        (
            "function f(...a: any[]): any { m(\"x\"); }\n@f class C {}\n",
            "a decorator",
        ),
        (
            "function f(...a: any[]): any { m(\"x\"); }\nclass C { @f method() {} }\n",
            "a member decorator",
        ),
        (
            "function f() { m(\"x\"); }\nclass C { static { f(); } }\n",
            "a static block",
        ),
        (
            "function f() { m(\"x\"); }\nclass C { static x = f(); }\n",
            "a static field",
        ),
        (
            "function f() { m(\"x\"); }\nconst o = { get x() { return f(); } };\no.x;\n",
            "a getter",
        ),
        (
            "function f() { m(\"x\"); }\nconst g = { [f()]: 1 };\n",
            "a computed key",
        ),
        (
            "function f(): any { m(\"x\"); }\nconst { a = f() } = {} as any;\n",
            "a default",
        ),
        (
            "function f(): any { m(\"x\"); }\nfunction g(a = f()) {}\ng();\n",
            "a parameter default",
        ),
        (
            "function f() { m(\"x\"); }\nconst e = <div onClick={f} />;\n",
            "a handler",
        ),
        (
            "function f() { m(\"x\"); }\nconst e = <div ref={f} />;\n",
            "a ref",
        ),
        ("function f() { m(\"x\"); }\nawait f;\n", "awaited"),
        (
            "function f() { m(\"x\"); }\nconst g = `${f}`;\n",
            "a template",
        ),
        (
            "function f() { m(\"x\"); }\nconst o = { valueOf: f };\n+o;\n",
            "valueOf",
        ),
        (
            "function f() { m(\"x\"); }\nlabel: { f(); }\n",
            "a labelled block",
        ),
        (
            "function f() { m(\"x\"); }\nfunction h() { return f(); }\nh.call(null);\n",
            "a caller run by .call",
        ),
        (
            "function f() { m(\"x\"); }\nfunction h() { f(); }\nexport default h;\n",
            "a caller exported",
        ),
        (
            "function f() { m(\"x\"); }\nconst h = () => f();\nsetTimeout(h);\n",
            "a caller passed",
        ),
    ] {
        let source = format!("{WEB}{setup}{server_only}");
        let found = marks_in(&source, "probe.tsx", Known::Known(None));
        assert_eq!(
            found,
            [("x".to_owned(), "RR".to_owned())],
            "{why}\n{source}"
        );
    }
}

#[test]
fn reading_its_type_hands_nothing_out() {
    // `typeof f` neither runs nor hands out the function.
    check(
        "function f() { m(\"x\"); }\nconsole.log(typeof f);\nif (isServer) f();\n",
        &[("x", "NR")],
    );
}

#[test]
fn recursion_and_cycles_claim_nothing() {
    check(
        "function walk(n: number) { m(\"x\"); if (n) walk(n - 1); }\nif (isServer) walk(3);\n",
        &[("x", "RR")],
    );
    check(
        "function even(n: number): boolean { m(\"e\"); return n ? odd(n - 1) : true; }\nfunction odd(n: number): boolean { m(\"o\"); return n ? even(n - 1) : false; }\nif (isServer) even(2);\n",
        &[("e", "RR"), ("o", "RR")],
    );
    // A cycle's own site ruled out by the mode facts: proven.
    check(
        "function walk() { m(\"x\"); if (isServer) walk(); }\nif (isServer) walk();\n",
        &[("x", "NR")],
    );
}

#[test]
fn a_function_with_no_site_never_runs() {
    check(
        "const unused = () => { m(\"x\"); };\nif (isServer) m(\"s\");\n",
        &[("x", "NN"), ("s", "NR")],
    );
}

#[test]
fn the_head_runs_where_the_function_is_created() {
    // The function expression itself (its own start) is where it is written, not its body.
    let allocator = Allocator::default();
    let source = format!(
        "{WEB}function server() {{ const inner = async () => 1; return inner; }}\nif (isServer) server();\nconst top = (x: number) => x;\ntop(1);\n"
    );
    let document = Document::new(&source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let modes = Modes::find(&module.program, &scoping, &imports, None);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let called = Called::find(&module.program, &modes, &calls, Known::Known(None)).expect("read");
    let at = |needle: &str| source.find(needle).expect("in the source") as u32;
    let reach = |offset: u32| called.reach(&modes, &calls, offset, modes.at(offset));
    // `function server` itself is created at the module's start, in both builds.
    assert_eq!(reach(at("function server")), Reach::RUNS);
    // Its body never runs on the client; so neither does `inner`'s creation.
    assert_eq!(reach(at("async () =>")).client, Run::Never);
    assert_eq!(reach(at("async () =>")).server, Run::Runs);
    // `top`'s own start is the arrow expression, created at the module's top.
    assert_eq!(reach(at("(x: number) =>")), Reach::RUNS);
}

#[test]
fn a_directive_that_crosses_builds_keeps_the_module_out() {
    // A server function runs on the server when the client calls it.
    check(
        "function save() { \"use server\"; m(\"x\"); }\nif (!isServer) save();\n",
        &[("x", "RR")],
    );
    check(
        "function save() { m(\"x\"); }\nif (!isServer) save();\n// \"use client\"\n",
        &[("x", "RR")],
    );
    check_in(
        "function save() { \"use rpc\"; m(\"x\"); }\nif (!isServer) save();\n",
        "probe.tsx",
        Known::Known(Some("use rpc")),
        &[("x", "RR")],
    );
    // No pass runs on the module: a directive is only text.
    check(
        "function save() { \"use rpc\"; m(\"x\"); }\nif (!isServer) save();\n",
        &[("x", "RN")],
    );
    // The host's directive not known: any directive but `"use strict"` may be the pass's.
    for (source, expected) in [
        (
            "function save() { \"use rpc\"; m(\"x\"); }\nif (!isServer) save();\n",
            "RR",
        ),
        (
            "const save = () => { 'server-only'; m(\"x\"); };\nif (!isServer) save();\n",
            "RR",
        ),
        (
            "function save() { m(\"x\"); }\nif (!isServer) save();\nconst o = { method() { \"rpc\"; } };\n",
            "RR",
        ),
        (
            "function save() { \"use strict\"; m(\"x\"); }\nif (!isServer) save();\n",
            "RN",
        ),
    ] {
        check_in(source, "probe.tsx", Known::Unknown, &[("x", expected)]);
    }
}

#[test]
fn an_opaque_module_claims_nothing() {
    check(
        "function f() { m(\"x\"); }\nif (isServer) f();\neval(\"f\");\n",
        &[("x", "RR")],
    );
    // `arguments.callee` hands a function out unnamed (sloppy scripts; a module's throws).
    check(
        "function f() { m(\"x\"); return arguments.callee; }\nif (isServer) f();\n",
        &[("x", "RR")],
    );
    // A classic script (no import or export): opaque.
    let found = marks_in(
        "function m(name) {}\nfunction f() { m(\"x\"); }\nif (typeof window === \"undefined\") f();\n",
        "probe.js",
        Known::Known(None),
    );
    assert_eq!(found, [("x".to_owned(), "RR".to_owned())]);
}

#[test]
fn solid_s_own_sites_count() {
    // A component rendered by tag only on the server.
    check(
        "function Row() { m(\"x\"); return <div />; }\nexport const App = () => (isServer ? <Row /> : null);\n",
        &[("x", "NR")],
    );
    // `createRoot(fn)`: run where the call runs.
    check(
        "import { createRoot } from \"solid-js\";\nif (isServer) createRoot(() => { m(\"x\"); });\n",
        &[("x", "NR")],
    );
}
