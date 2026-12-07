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
//! parentheses and TypeScript wrappers over accepted values. Any other identifier, and any
//! call, is the caller's `leaf` to answer (a bare identifier at the top may be a Promise, a call
//! may return anything: the caller's to refuse); [`closed_literal`] is what a caller may accept
//! for a `const` it proves holds its initializer.
//!
//! **A string at the top** goes out as a `text/plain` body the client reads as UTF-8, which
//! drops a leading U+FEFF and replaces a lone surrogate with U+FFFD (nested, JSON or seroval
//! escapes them). So a string literal, a template or a `+` chain there is read part by part, in
//! order, through a template's quasis and substitutions, `+`, `? :` and `&&`/`||`/`??` (each
//! branch from the same point), `,` (the last), array literals (each element from the same
//! point: `join`) and wrappers: no literal text may hold a lone surrogate, nor start with U+FEFF
//! while every part before it may be empty (an empty text, a branch, an operand that is no
//! literal; `"\u{FEFF}" + csv`, `` `${""}\u{FEFF}x` ``, `` `${"\u{FEFF}"}x` ``). The parts
//! are an allow-list: those, string, number, bigint, boolean and `null` literals, operators'
//! primitive results, and the residual kinds (an identifier, a call, a member), which may hold
//! any string, such as a parameter's that starts with U+FEFF. Any other kind is refused: an
//! assignment, a class (its static `toString`), an object literal, `new`, a tagged template,
//! `this`, `await`, a spread.
//!
//! **Not accepted** (unknown, or rejected): functions, classes, calls but the `leaf`'s, `new`,
//! members, `this`,
//! `await`, `yield`, tagged templates, regular expressions, assignments, JSX: a value the syntax
//! does not settle may be a function, a symbol, or an object holding one.

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_str::JSStr;

/// Whether `expression` always evaluates to a value the server-function runtime encodes, with
/// each identifier but the unbound `undefined`/`NaN`/`Infinity`, and each call, answered by
/// `leaf` (given the identifier or the call expression). A worklist over the parts that become
/// the value: no recursion on nesting.
pub fn serializable<'e, 'a: 'e>(
    expression: &'e Expression<'a>,
    scoping: &Scoping,
    mut leaf: impl FnMut(&'e Expression<'a>) -> bool,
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
                if !global && !leaf(expression) {
                    return false;
                }
            }
            // A call at the top may be a string (`String(…)`): read back as one.
            Expression::CallExpression(_) => {
                if !leaf(expression) || top && !reads_back(expression) {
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

/// Whether `init`, the initializer of a `const` that holds it, is a primitive literal
/// (`crate::module_closed`'s: a string, a number, a boolean, `null`, a big integer, a template
/// with no substitution, through parentheses and TypeScript's wrappers) that also reads back
/// whole at the top (no lone surrogate, no leading U+FEFF): its every read then gives a value
/// the runtime encodes, at the top or nested, alone or as a part of a string (where it is read
/// as the residual: possibly empty, never a lone surrogate nor a leading U+FEFF of its own).
pub fn closed_literal(init: &Expression<'_>) -> bool {
    crate::module_closed::literal(init) && reads_back(init)
}

/// Whether a string at the top reads back the same as UTF-8 (the module documentation): its
/// parts in order, a worklist.
fn reads_back(expression: &Expression<'_>) -> bool {
    /// A part to read: an expression, a template's quasi, or the point to go back to once a
    /// branch is read.
    enum Item<'e, 'a> {
        Part(&'e Expression<'a>),
        Text(Option<JSStr<'a>>),
        Restore(bool),
    }
    /// Each of `parts` read from the current point `start`, restored after it (a branch may be
    /// the one not taken, or empty). Pushed in reverse, as the worklist pops.
    fn branches<'e, 'a>(
        work: &mut Vec<Item<'e, 'a>>,
        start: bool,
        parts: impl DoubleEndedIterator<Item = &'e Expression<'a>>,
    ) {
        for part in parts.rev() {
            work.push(Item::Restore(start));
            work.push(Item::Part(part));
        }
    }
    // Whether every part so far may be empty (so the next text may start the string).
    let mut start = true;
    let mut work = vec![Item::Part(expression)];
    while let Some(item) = work.pop() {
        solid_kernel::work::tick();
        let expression = match item {
            Item::Restore(point) => {
                start = point;
                continue;
            }
            Item::Text(value) => {
                // `None`: a lone surrogate (`as_str` checks a flag) or an invalid escape.
                let Some(value) = value.and_then(JSStr::as_str) else {
                    return false;
                };
                if start && value.starts_with('\u{FEFF}') {
                    return false;
                }
                start &= value.is_empty();
                continue;
            }
            Item::Part(expression) => expression,
        };
        match expression {
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                work.push(Item::Part(&binary.right));
                work.push(Item::Part(&binary.left));
            }
            Expression::ParenthesizedExpression(inner) => work.push(Item::Part(&inner.expression)),
            Expression::TSAsExpression(inner) => work.push(Item::Part(&inner.expression)),
            Expression::TSSatisfiesExpression(inner) => work.push(Item::Part(&inner.expression)),
            Expression::TSNonNullExpression(inner) => work.push(Item::Part(&inner.expression)),
            Expression::TSTypeAssertion(inner) => work.push(Item::Part(&inner.expression)),
            Expression::SequenceExpression(sequence) => {
                if let Some(last) = sequence.expressions.last() {
                    work.push(Item::Part(last));
                }
            }
            Expression::StringLiteral(string) => work.push(Item::Text(Some(string.value))),
            // Quasi, substitution, quasi, …, in order (pushed in reverse).
            Expression::TemplateLiteral(template) => {
                for (index, quasi) in template.quasis.iter().enumerate().rev() {
                    work.push(Item::Text(quasi.value.cooked));
                    if let Some(substitution) = index
                        .checked_sub(1)
                        .and_then(|before| template.expressions.get(before))
                    {
                        work.push(Item::Part(substitution));
                    }
                }
            }
            Expression::ConditionalExpression(conditional) => branches(
                &mut work,
                start,
                [&conditional.consequent, &conditional.alternate].into_iter(),
            ),
            Expression::LogicalExpression(logical) => {
                branches(
                    &mut work,
                    start,
                    [&logical.left, &logical.right].into_iter(),
                );
            }
            // A spread's elements are not read.
            Expression::ArrayExpression(array)
                if array
                    .elements
                    .iter()
                    .any(|element| matches!(element, ArrayExpressionElement::SpreadElement(_))) =>
            {
                return false;
            }
            // `join`: each element, a hole, `null` or `undefined` as `""`.
            Expression::ArrayExpression(array) => branches(
                &mut work,
                start,
                array
                    .elements
                    .iter()
                    .filter_map(ArrayExpressionElement::as_expression),
            ),
            // Never an empty text, never a U+FEFF or a lone surrogate: a number's, a bigint's, a
            // boolean's or `null`'s text, an operator's primitive result (`typeof`'s names, `void`'s
            // `undefined`, digits, `NaN`, `true`/`false`; a `+` is read above).
            Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::BinaryExpression(_) => start = false,
            // `String(x)` (a conversion a caller may accept) is `x`'s text: its first argument
            // is read as a substitution is (`String("\u{FEFF}x")` as `${"\u{FEFF}x"}`), whatever
            // the name is bound to (that only refuses more); a spread is not read.
            Expression::CallExpression(call) if matches!(&call.callee, Expression::Identifier(callee) if callee.name == "String") => {
                match call.arguments.first().map(Argument::as_expression) {
                    None => {}
                    Some(None) => return false,
                    Some(Some(argument)) => work.push(Item::Part(argument)),
                }
            }
            // The residual: a binding, a call or a member may hold any string, empty too (`start`
            // stays).
            Expression::Identifier(_)
            | Expression::CallExpression(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_) => {}
            // Anything else may carry literal text or a conversion method of its own: an
            // assignment's value, a class's static `toString`, an object literal, `new`, a tag's
            // result, `this`, `await`: refused (an allow-list, not a list of exclusions).
            _ => return false,
        }
    }
    true
}
