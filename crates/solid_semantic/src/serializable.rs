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
//! drops a leading U+FEFF and replaces a lone surrogate with U+FFFD (nested, JSON or seroval
//! escapes them). So a string literal, a template or a `+` chain there is read part by part, in
//! order: no literal text (a string literal's, a template's quasi) may hold a lone surrogate, nor
//! start with U+FEFF while every part before it may be empty (an empty text, a substitution or
//! an operand that is no literal; `"\u{FEFF}" + csv`, `` `${""}\u{FEFF}x` ``). The residual: a
//! substitution or an operand that is no literal and brings one in (a parameter's string that
//! starts with U+FEFF).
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
            Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::BinaryExpression(_) => {
                if top && !reads_back(expression) {
                    return false;
                }
            }
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::UnaryExpression(_)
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

/// Whether a string at the top reads back the same as UTF-8 (the module documentation): its
/// parts in order through `+`, parentheses and TypeScript wrappers, a worklist.
fn reads_back(expression: &Expression<'_>) -> bool {
    // Whether every part so far may be empty (so the next text may start the string).
    let mut start = true;
    let text = |value: Option<JSStr<'_>>, start: &mut bool| {
        let Some(value) = value.and_then(JSStr::as_str) else {
            // A lone surrogate (`as_str` checks a flag), or a template's invalid escape.
            return false;
        };
        if *start && value.starts_with('\u{FEFF}') {
            return false;
        }
        *start &= value.is_empty();
        true
    };
    let mut work = vec![expression];
    while let Some(expression) = work.pop() {
        solid_kernel::work::tick();
        match expression {
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                work.push(&binary.right);
                work.push(&binary.left);
            }
            Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
            Expression::TSAsExpression(inner) => work.push(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => work.push(&inner.expression),
            Expression::TSNonNullExpression(inner) => work.push(&inner.expression),
            Expression::TSTypeAssertion(inner) => work.push(&inner.expression),
            Expression::StringLiteral(string) => {
                if !text(Some(string.value), &mut start) {
                    return false;
                }
            }
            // The substitutions between the quasis may be empty: `start` stays.
            Expression::TemplateLiteral(template) => {
                for quasi in &template.quasis {
                    if !text(quasi.value.cooked, &mut start) {
                        return false;
                    }
                }
            }
            // Never an empty text.
            Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => start = false,
            // Not a literal: it may be empty (the residual: it may bring either in).
            _ => {}
        }
    }
    true
}
