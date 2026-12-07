//! `solid_semantic::effects::plain_object` (#333): an object literal Solid reads without running
//! code has only plain `key: value` properties under static keys.

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Statement};
use solid_kernel::Document;
use solid_semantic::effects::plain_object;

fn plain(object: &str) -> bool {
    let allocator = Allocator::default();
    let source = format!("({object});");
    let document = Document::new(&source, "probe.ts");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let Some(Statement::ExpressionStatement(statement)) = module.program.body.first() else {
        panic!("an expression statement: {object}");
    };
    let Expression::ObjectExpression(literal) = statement.expression.get_inner_expression() else {
        panic!("an object literal: {object}");
    };
    plain_object(literal)
}

#[test]
fn getters_setters_and_methods_are_not_plain() {
    for object in [
        "{ get key() { throw 0; } }",
        "{ set key(v) {} }",
        "{ key() {} }",
        "{ async key() {} }",
        "{ *key() {} }",
        "{ a: 1, get b() { return 2; } }",
        "{ ...o }",
        "{ [k]: 1 }",
        "{ [\"a\"]: 1 }",
        "{ __proto__: null }",
        "{ \"__proto__\": p }",
    ] {
        assert!(!plain(object), "not plain: {object}");
    }
    for object in [
        "{}",
        "{ a: 1, \"b\": 2, 3: 3 }",
        "{ a }",
        "{ key: () => 0 }",
    ] {
        assert!(plain(object), "plain: {object}");
    }
}
