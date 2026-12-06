//! The only value use of a function (`Calls::sole_use`, fact F3): proven, or `None`.
//!
//! Each case asks of the function whose body holds `/*f*/`, and expects the offset of the
//! reference the fact names (`Some`) or no answer.

use oxc_allocator::Allocator;
use oxc_ast::ast::IdentifierReference;
use oxc_ast_visit::Visit;
use oxc_syntax::node::NodeId;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::{Imports, build_scoping};

/// What `sole_use` answers for the function holding `/*f*/` in `source` (an ES module), as the
/// start of the reference it names.
fn sole(source: &str) -> Option<u32> {
    sole_at(&format!("{source}\nexport {{}};"), "test.tsx")
}

fn sole_at(source: &str, path: &str) -> Option<u32> {
    let allocator = Allocator::default();
    let document = Document::new(source, path);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let marker = source.find("/*f*/").expect("no /*f*/") as u32;
    let id = calls.enclosing(marker);
    assert_ne!(id.index(), 0, "/*f*/ is in no function");
    let node = calls.sole_use(&scoping, id)?;
    let mut find = Find { node, start: None };
    find.visit_program(&module.program);
    Some(find.start.expect("the node is an identifier reference"))
}

struct Find {
    node: NodeId,
    start: Option<u32>,
}

impl<'a> Visit<'a> for Find {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if identifier.node_id() == self.node {
            self.start = Some(identifier.span.start);
        }
    }
}

/// The offset right after the first `prefix` in `source`.
fn after(source: &str, prefix: &str) -> Option<u32> {
    Some((source.find(prefix).expect("no prefix") + prefix.len()) as u32)
}

// ---- Proven -------------------------------------------------------------------------------

#[test]
fn a_const_arrow_given_to_a_timer() {
    let source = "const tick = () => {/*f*/}; setTimeout(tick);";
    assert_eq!(sole(source), after(source, "setTimeout("));
}

#[test]
fn a_declaration_given_to_a_jsx_attribute() {
    let source = "function h() {/*f*/}; <div onClick={h} />;";
    assert_eq!(sole(source), after(source, "onClick={"));
}

#[test]
fn a_const_function_expression_and_an_unread_inner_name() {
    let source = "const tick = function () {/*f*/}; setTimeout(tick, 10);";
    assert_eq!(sole(source), after(source, "setTimeout("));
    let source = "const t = function tick() {/*f*/}; setTimeout(t);";
    assert_eq!(sole(source), after(source, "setTimeout("));
}

#[test]
fn a_hoisted_declaration_read_once_before_it() {
    let source = "setTimeout(h); function h() {/*f*/}";
    assert_eq!(sole(source), after(source, "setTimeout("));
}

#[test]
fn a_direct_call_a_tag_a_tagged_template_and_typeof() {
    let source = "function h() {/*f*/} h();";
    assert_eq!(sole(source), after(source, "} "));
    let source = "function Probe() {/*f*/ return null; } <Probe />;";
    assert_eq!(sole(source), after(source, "<"));
    let source = "function tick(s) {/*f*/} tick`x`;";
    assert_eq!(sole(source), after(source, "} "));
    let source = "function tick() {/*f*/} typeof tick;";
    assert_eq!(sole(source), after(source, "typeof "));
}

#[test]
fn a_lowercase_jsx_tag_is_no_use() {
    // Every JSX transform makes `<tick />` a native element named "tick": no read of the
    // binding, and scoping holds no reference for it.
    let source = "function tick() {/*f*/} setTimeout(tick); <tick />;";
    assert_eq!(sole(source), after(source, "setTimeout("));
}

#[test]
fn passed_through_a_callee_s_arguments_is_the_callee_s_business() {
    // The function reaches an `arguments` object only as an argument: the use is that
    // argument. But a module reading `arguments` anywhere is declined (below).
    let source = "const tick = () => {/*f*/}; setTimeout(tick); const n = (...xs) => xs;";
    assert_eq!(sole(source), after(source, "setTimeout("));
}

// ---- A second use -------------------------------------------------------------------------

/// `use` after `const tick = () => {/*f*/}; setTimeout(tick);`.
fn with_timer(second: &str) -> Option<u32> {
    sole(&format!(
        "const tick = () => {{/*f*/}}; setTimeout(tick);\n{second}"
    ))
}

#[test]
fn every_second_reference_declines() {
    for second in [
        "tick();",
        "typeof tick;",
        "export { tick };",
        "export { tick as other };",
        "export { tick as default };",
        "export default tick;",
        "const o = { tick };",
        "const { a = tick } = globalThis;",
        "const [b = tick] = [];",
        "function f(c = tick) { return c; }",
        "const g = tick;",
        "const g = tick; g();",
        "[tick].forEach((f) => f());",
        "tick.call(null);",
        "tick.name;",
        "tick`x`;",
        "new tick();",
        "delete tick.x;",
        "x instanceof tick;",
        "<div onClick={tick} />;",
        "<Probe f={tick} />;",
        "<div>{tick}</div>;",
        "type T = typeof tick;",
        "const p = { get t() { return tick; } };",
        "class C { static t = tick; }",
    ] {
        assert_eq!(with_timer(second), None, "{second}");
    }
}

#[test]
fn an_exported_declaration_declines() {
    assert_eq!(
        sole("export const tick = () => {/*f*/}; setTimeout(tick);"),
        None
    );
    assert_eq!(sole("export const tick = () => {/*f*/};"), None);
    assert_eq!(
        sole("export function tick() {/*f*/} setTimeout(tick);"),
        None
    );
    assert_eq!(
        sole("export default function tick() {/*f*/} setTimeout(tick);"),
        None
    );
    assert_eq!(sole("export default () => {/*f*/};"), None);
}

#[test]
fn a_named_expression_reading_itself_declines() {
    assert_eq!(
        sole("const t = function tick() {/*f*/ setTimeout(tick); }; setTimeout(t);"),
        None
    );
    assert_eq!(
        sole("const t = function tick() {/*f*/ return tick; }; t();"),
        None
    );
}

#[test]
fn arguments_anywhere_declines() {
    // Strict code throws on `arguments.callee`, but a bundle may drop strict mode.
    assert_eq!(
        sole("function tick() {/*f*/ setTimeout(arguments.callee); } setTimeout(tick);"),
        None
    );
    assert_eq!(
        with_timer("function other() { return arguments.length; }"),
        None
    );
    assert_eq!(
        with_timer("function run() { use(arguments); } run(1);"),
        None
    );
}

#[test]
fn eval_and_with_decline() {
    assert_eq!(with_timer("eval('tick()');"), None);
    // `with` is a module's syntax error; a classic script is opaque anyway.
    let script = "function tick() {/*f*/} setTimeout(tick); with (o) { tick; }";
    assert_eq!(sole_at(script, "test.js"), None);
    let script = "function tick() {/*f*/} setTimeout(tick);";
    assert_eq!(sole_at(script, "test.js"), None);
}

#[test]
fn a_hoisted_declaration_read_before_it_and_after() {
    assert_eq!(sole("h(); function h() {/*f*/} <div onClick={h} />;"), None);
}

#[test]
fn a_redeclared_or_reassigned_binding_declines() {
    assert_eq!(
        sole("var tick = () => {/*f*/}; var tick; setTimeout(tick);"),
        None
    );
    assert_eq!(sole("var tick = () => {/*f*/}; setTimeout(tick);"), None);
    assert_eq!(
        sole("function tick() {/*f*/} var tick; setTimeout(tick);"),
        None
    );
    assert_eq!(
        sole("function tick() {/*f*/} function tick() {} setTimeout(tick);"),
        None
    );
    assert_eq!(sole("let tick = () => {/*f*/}; setTimeout(tick);"), None);
    // Scoping flags `using` as constant; its scope's end calls `tick[Symbol.dispose]` with
    // `tick` as `this` (a replaceable `Function.prototype` member).
    assert_eq!(
        sole("{ using tick = () => {/*f*/}; setTimeout(tick); }"),
        None
    );
    assert_eq!(
        sole("async function f() { await using tick = () => {/*f*/}; setTimeout(tick); }"),
        None
    );
    assert_eq!(
        sole("let tick = () => {/*f*/}; tick = () => {}; setTimeout(tick);"),
        None
    );
    assert_eq!(
        sole("function tick() {/*f*/} tick = null; setTimeout(tick);"),
        None
    );
    // A block's declaration is never plain.
    assert_eq!(sole("{ function tick() {/*f*/} setTimeout(tick); }"), None);
}

#[test]
fn a_method_or_getter_declines() {
    // Reached through `this`, by no binding.
    assert_eq!(
        sole("class A { tick() {/*f*/} run() { setTimeout(this.tick); } }"),
        None
    );
    assert_eq!(sole("class A { get tick() {/*f*/ return 1; } }"), None);
    assert_eq!(
        sole("const o = { tick() {/*f*/}, run() { setTimeout(this.tick); } };"),
        None
    );
    assert_eq!(sole("const o = { get tick() {/*f*/ return 1; } };"), None);
}

#[test]
fn a_literal_written_in_place_declines() {
    assert_eq!(sole("setTimeout(() => {/*f*/});"), None);
    assert_eq!(sole("setTimeout(function tick() {/*f*/});"), None);
    assert_eq!(
        sole("const t = cond ? () => {/*f*/} : null; setTimeout(t);"),
        None
    );
}

// ---- One use that hands the function on (the hostile set, alone) --------------------------

#[test]
fn one_use_that_hands_the_function_on_declines() {
    for (source, why) in [
        ("export { tick };", "exported"),
        ("const o = { tick };", "stored"),
        ("[tick].forEach((f) => f());", "stored in an array"),
        (
            "tick.call(null);",
            "a member: Function.prototype.call receives it",
        ),
        ("tick.name;", "a member read"),
        ("tick.prototype.constructor;", "the prototype holds it"),
        ("delete tick.x;", "a member write"),
        ("x instanceof tick;", "@@hasInstance receives it"),
        ("new tick();", "the instance's constructor holds it"),
        ("const g = tick;", "an alias"),
        ("return_(tick)", "baseline: an argument"),
        ("<div>{tick}</div>;", "a JSX child"),
    ] {
        let source = format!("function tick() {{/*f*/}}\n{source}");
        let expected = (why == "baseline: an argument")
            .then(|| after(&source, "return_("))
            .flatten();
        assert_eq!(sole(&source), expected, "{why}");
    }
    // `delete tick` itself is a module's syntax error (strict mode).
}

#[test]
fn an_imported_function_is_no_function_of_the_module() {
    let source = "import { tick } from './tick';\nsetTimeout(tick);\n";
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let tick = scoping
        .symbol_ids()
        .find(|&symbol| scoping.symbol_name(symbol) == "tick")
        .unwrap();
    assert_eq!(calls.bound(tick), None);
    assert!(calls.ids().all(|id| calls.sole_use(&scoping, id).is_none()));
}

// ---- Self-review: a second use the binding's references might not show -------------------

#[test]
fn self_review_hidden_second_uses() {
    for (source, why) in [
        (
            "namespace N { export const tick = () => {/*f*/}; setTimeout(tick); } N.tick;",
            "a namespace's export: N.tick reads it",
        ),
        (
            "namespace N { export function tick() {/*f*/} setTimeout(tick); } N.tick;",
            "a namespace's exported declaration",
        ),
        (
            "function tick() {/*f*/} namespace tick { export const x = 1; } setTimeout(tick);",
            "merged with a namespace",
        ),
        (
            "function _tick() {/*f*/} setTimeout(_tick); <_tick />;",
            "a `_` tag: Solid renders it as a component",
        ),
        (
            "function $tick() {/*f*/} setTimeout($tick); <$tick />;",
            "a `$` tag: Solid renders it as a component",
        ),
        (
            "function tick() {/*f*/} setTimeout(tick); <tick.a />;",
            "a member tag reads the binding",
        ),
        (
            "function tick() {/*f*/} class A extends tick {}",
            "a superclass: A's [[Prototype]]",
        ),
        ("function tick() {/*f*/} export = tick;", "export ="),
        (
            "function tick() {/*f*/} setTimeout(tick); export = tick;",
            "export = and a use",
        ),
        ("function tick() {/*f*/} <div {...tick} />;", "a JSX spread"),
        (
            "function tick() {/*f*/} const t = tick as any; setTimeout(t);",
            "an alias through `as`",
        ),
        ("function tick() {/*f*/} (0, tick)();", "a sequence's value"),
        (
            "const tick = () => {/*f*/}; setTimeout(tick); export { tick as \"t-k\" };",
            "a string-named export",
        ),
    ] {
        assert_eq!(sole(source), None, "{why}");
    }
}

#[test]
fn another_jsx_transform_declines() {
    // A classic transform calls its factory at every element, and hands the fragment's value on,
    // with no reference there (review of #F3).
    assert_eq!(
        sole(
            "/** @jsx tick */\nfunction tick(...a: any[]) {/*f*/} tick('div', null); const e = <div />;"
        ),
        None
    );
    assert_eq!(
        sole(
            "/** @jsx tick */\nfunction tick(...a: any[]) {/*f*/} setTimeout(tick); const e = <div />;"
        ),
        None
    );
    assert_eq!(
        sole(
            "/** @jsx h @jsxFrag tick */\nimport { h } from 'x'; function tick(...a: any[]) {/*f*/} setTimeout(tick); const e = <></>;"
        ),
        None
    );
}

#[test]
fn a_host_without_solid_jsx_declines() {
    let source =
        "function tick(...a: any[]) {/*f*/} tick('div', null); const e = <div />;\nexport {};";
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let host = Host {
        solid_jsx: false,
        ..Host::SOLID
    };
    let calls = Calls::find(&module.program, &scoping, &imports, host);
    let id = calls.enclosing(source.find("/*f*/").unwrap() as u32);
    assert_eq!(calls.sole_use(&scoping, id), None);
}

#[test]
fn async_functions_and_generators_decline() {
    // Their bodies run wherever the promise or iterator resumes, not at the one use.
    assert_eq!(sole("function* tick() {/*f*/} tick();"), None);
    assert_eq!(sole("async function load() {/*f*/} load();"), None);
    assert_eq!(
        sole("const load = async () => {/*f*/}; setTimeout(load);"),
        None
    );
    // The control: a plain declaration called once.
    assert!(sole("function tick() {/*f*/} tick();").is_some());
}
