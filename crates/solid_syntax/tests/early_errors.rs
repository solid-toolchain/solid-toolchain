//! The `arguments` and `super` early errors oxc's parser leaves to its semantic checker: a
//! parse error, with the checker's wording, at the offending word.

use oxc_allocator::Allocator;
use oxc_span::SourceType;
use solid_syntax::parse_source;

fn error(source: &str) -> Option<(String, String)> {
    let allocator = Allocator::default();
    parse_source(&allocator, source, SourceType::ts())
        .err()
        .map(|diagnostic| {
            let span = diagnostic.span;
            (
                diagnostic.message,
                source[span.start as usize..span.end as usize].to_owned(),
            )
        })
}

#[track_caller]
fn rejected(source: &str, message: &str, at: &str) {
    assert_eq!(
        error(source),
        Some((message.to_owned(), at.to_owned())),
        "{source}"
    );
}

#[test]
fn arguments_in_a_field_initializer_or_static_block() {
    let field = "'arguments' is not allowed in class field initializer";
    let block = "'arguments' is not allowed in static initialization block";
    rejected("class C { f = arguments; }", field, "arguments");
    rejected(
        "class C { f = async () => { \"use server\"; return arguments.length } }",
        field,
        "arguments",
    );
    rejected(
        "class C { static f = () => arguments; }",
        field,
        "arguments",
    );
    rejected("class C { accessor f = arguments; }", field, "arguments");
    rejected("class C { static { arguments; } }", block, "arguments");
    rejected(
        "class C { static { const f = async () => { \"use server\"; return arguments.length }; } }",
        block,
        "arguments",
    );
    // A computed key inside an initializer is still in it.
    rejected(
        "class C { f = class { [arguments[0]]() {} }; }",
        field,
        "arguments",
    );
}

#[test]
fn super_outside_a_member() {
    let reference = "'super' can only be referenced in members of derived classes or object literal expressions.";
    let call = "Super calls are not permitted outside constructors or in nested functions inside constructors.";
    rejected("super.x;", reference, "super");
    rejected(
        "export const f = async () => { \"use server\"; return super.x };",
        reference,
        "super",
    );
    rejected("function f() { return super.x; }", reference, "super");
    rejected(
        "const o = { m: function () { return super.x; } };",
        reference,
        "super",
    );
    rejected(
        "class C extends B { m() { function f() { super.x; } } }",
        reference,
        "super",
    );
    rejected("class C extends B { [super.x]() {} }", reference, "super");
    rejected("class C extends super.x {}", reference, "super");
    rejected("class C extends B { m() { super(); } }", call, "super");
    rejected("class C extends B { f = super(); }", call, "super");
    rejected(
        "class C extends B { constructor() { function f() { super(); } } }",
        call,
        "super",
    );
    rejected("class C { constructor() { super(); } }", call, "super");
}

#[test]
fn valid_arguments_and_super_parse() {
    for source in [
        "function f() { return arguments; }",
        "class C { f = function () { return arguments; }; }",
        "class C { static { function g() { return arguments; } } }",
        "class C { m() { return arguments; } [arguments]() {} }",
        "function f() { class C { [arguments[0]] = 1; } }",
        "class C extends B { constructor() { super(); const f = () => super(); } }",
        "class C extends B { m() { return super.m(); } get g() { return () => super.g; } }",
        "class C extends B { f = super.x; accessor a = super.y; static s = () => super.z; static { super.w; } }",
        "const o = { m() { return super.x; }, get g() { return super.y; }, set s(v) { super.z = v; } };",
        "class O { m() { class I extends super.x { [super.y]() {} } } }",
        "const o = { m() { return class { [super.k] = 1 }; } };",
        "class C { f: typeof arguments; }",
        "const arguments_ = 1; const superb = 2;",
        "export const f = async () => { \"use server\"; return arguments; };",
    ] {
        assert_eq!(error(source), None, "{source}");
    }
}
