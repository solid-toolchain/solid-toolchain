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
//! caller's `leaf` to answer (a bare identifier at the top may be a Promise: the caller's to
//! refuse).
//!
//! **A string at the top** goes out as a `text/plain` body the client reads as UTF-8, which
//! drops a leading U+FEFF and replaces a lone surrogate with U+FFFD: a string literal or a
//! template there must hold neither (nested, JSON or seroval escapes them). The residual: a
//! template's substitution or an operator's operand that brings one in.
//!
//! **Not accepted** (unknown, or rejected): functions, classes, calls, `new`, members, `this`,
//! `await`, `yield`, tagged templates, regular expressions, assignments, JSX: a value the syntax
//! does not settle may be a function, a symbol, or an object holding one.

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_str::JSStr;

/// Whether `expression` always evaluates to a value the server-function runtime encodes, with
/// each identifier but the unbound `undefined`/`NaN`/`Infinity` answered by `leaf`. A worklist
/// over the parts that become the value: no recursion on nesting.
pub fn serializable<'e, 'a: 'e>(
    expression: &'e Expression<'a>,
    scoping: &Scoping,
    mut leaf: impl FnMut(&'e IdentifierReference<'a>) -> bool,
) -> bool {
    // Each part, and whether it is the value itself (not inside an array or object).
    let mut work = vec![(expression, true)];
    while let Some((expression, top)) = work.pop() {
        solid_kernel::work::tick();
        match expression {
            Expression::StringLiteral(string) => {
                if top && !utf8_text(Some(string.value), true) {
                    return false;
                }
            }
            Expression::TemplateLiteral(template) => {
                if top
                    && !template
                        .quasis
                        .iter()
                        .enumerate()
                        .all(|(index, quasi)| utf8_text(quasi.value.cooked, index == 0))
                {
                    return false;
                }
            }
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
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
                        element => work.push((element.to_expression(), false)),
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
                    work.push((&property.value, false));
                }
            }
            Expression::LogicalExpression(logical) => {
                work.push((&logical.left, top));
                work.push((&logical.right, top));
            }
            Expression::ConditionalExpression(conditional) => {
                work.push((&conditional.consequent, top));
                work.push((&conditional.alternate, top));
            }
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => work.push((last, top)),
                None => return false,
            },
            Expression::ParenthesizedExpression(inner) => work.push((&inner.expression, top)),
            Expression::TSAsExpression(inner) => work.push((&inner.expression, top)),
            Expression::TSSatisfiesExpression(inner) => work.push((&inner.expression, top)),
            Expression::TSNonNullExpression(inner) => work.push((&inner.expression, top)),
            Expression::TSTypeAssertion(inner) => work.push((&inner.expression, top)),
            _ => return false,
        }
    }
    true
}

/// Whether text read back as UTF-8 is the same: no lone surrogate (`as_str` is `None` then,
/// an O(1) flag), and no leading U+FEFF where it starts the string.
fn utf8_text(text: Option<JSStr<'_>>, first: bool) -> bool {
    text.and_then(JSStr::as_str)
        .is_some_and(|text| !(first && text.starts_with('\u{FEFF}')))
}
