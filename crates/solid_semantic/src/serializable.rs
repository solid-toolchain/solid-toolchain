//! Whether an expression's value is one Solid 2.0.4's server-function runtime sends to the
//! client: what `@solidjs/web/server-functions` encodes as a result (`encodeResult`: a string as
//! is, a JSON-safe value as JSON, anything else through seroval 1.8, behind `guardFailures`,
//! which reads every getter). Seroval rejects a function or a symbol anywhere in the value, so
//! the client's call *rejects* ("could not be encoded") where the server's returns the value
//! (probed in `solid_equiv/tests/require_async_server_function.rs`).
//!
//! **Accepted**, by the value's syntax alone: literals but regular expressions (`null`,
//! booleans, numbers, `-0`, `NaN`, bigints, strings); a template literal (a string), unary,
//! binary and update results (primitives: their operands are not the value); unbound
//! `undefined`, `NaN`, `Infinity`; an array literal whose every element is accepted (holes too,
//! no spread); an object literal whose every property is a plain data property (`a: v`, `a`,
//! a literal key but `__proto__`, no method, getter, setter, spread or computed key) with an
//! accepted value; `&&`/`||`/`??` (either side), `? :` (either branch), `,` (the last),
//! parentheses and TypeScript wrappers over accepted values. Any other identifier is the
//! caller's `leaf` to answer.
//!
//! **Not accepted** (unknown, or rejected): functions, classes, calls, `new`, members, `this`,
//! `await`, `yield`, tagged templates, regular expressions, assignments, JSX: a value the syntax
//! does not settle may be a function, a symbol, or an object holding one.

use oxc_ast::ast::*;
use oxc_semantic::Scoping;

/// Whether `expression` always evaluates to a value the server-function runtime encodes, with
/// each identifier but the unbound `undefined`/`NaN`/`Infinity` answered by `leaf`. A worklist
/// over the parts that become the value: no recursion on nesting.
pub fn serializable<'e, 'a: 'e>(
    expression: &'e Expression<'a>,
    scoping: &Scoping,
    mut leaf: impl FnMut(&'e IdentifierReference<'a>) -> bool,
) -> bool {
    let mut work = vec![expression];
    while let Some(expression) = work.pop() {
        solid_kernel::work::tick();
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_) => {}
            Expression::Identifier(identifier) => {
                let global = matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity")
                    && identifier.reference_id.get().is_some_and(|reference| {
                        scoping.get_reference(reference).symbol_id().is_none()
                    });
                if !global && !leaf(identifier) {
                    return false;
                }
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::Elision(_) => {}
                        ArrayExpressionElement::SpreadElement(_) => return false,
                        element => work.push(element.to_expression()),
                    }
                }
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    // A method, getter or setter, or a spread, is no data property.
                    let ObjectPropertyKind::ObjectProperty(property) = property else {
                        return false;
                    };
                    // A computed key has no literal name.
                    if property
                        .key
                        .literal_name()
                        .is_none_or(|name| name == "__proto__")
                    {
                        return false;
                    }
                    work.push(&property.value);
                }
            }
            Expression::LogicalExpression(logical) => {
                work.push(&logical.left);
                work.push(&logical.right);
            }
            Expression::ConditionalExpression(conditional) => {
                work.push(&conditional.consequent);
                work.push(&conditional.alternate);
            }
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => work.push(last),
                None => return false,
            },
            Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
            Expression::TSAsExpression(inner) => work.push(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => work.push(&inner.expression),
            Expression::TSNonNullExpression(inner) => work.push(&inner.expression),
            Expression::TSTypeAssertion(inner) => work.push(&inner.expression),
            _ => return false,
        }
    }
    true
}
