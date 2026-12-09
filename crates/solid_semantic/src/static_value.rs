//! Compile-time values of expressions: the string or number a JSX child or attribute folds to.
//!
//! This is the evaluation Babel's `path.evaluate()` performs on the shapes the JSX transform
//! relies on, as the legacy compiler approximates it (`shared/utils.rs`). Identifiers are
//! answered by a [`Resolve`], so the same evaluation serves the facts (which resolve a name
//! against the bindings collected so far) and the plan (which reads the facts).

use oxc_ast::ast::*;

/// A string or number an expression folds to.
#[derive(Clone, Debug, PartialEq)]
pub enum StaticValue {
    String(String),
    Number(f64),
}

impl StaticValue {
    /// The text the value contributes to markup: strings as they are, numbers as JavaScript's
    /// `String(number)` prints them.
    pub fn into_text(self) -> String {
        match self {
            StaticValue::String(value) => value,
            StaticValue::Number(value) => format_number(value),
        }
    }
}

/// How an identifier evaluates.
pub trait Resolve {
    /// The string or number the binding visible at `identifier` holds.
    fn value(&self, identifier: &IdentifierReference<'_>) -> Option<StaticValue>;
    /// The boolean the binding visible at `identifier` holds.
    fn flag(&self, identifier: &IdentifierReference<'_>) -> Option<bool>;
}

/// No bindings: only literals and the global number constants evaluate.
pub struct Unbound;

impl Resolve for Unbound {
    fn value(&self, _: &IdentifierReference<'_>) -> Option<StaticValue> {
        None
    }
    fn flag(&self, _: &IdentifierReference<'_>) -> Option<bool> {
        None
    }
}

/// The value of a JSX child or attribute container: a string or number only, so booleans,
/// `null` and `undefined` stay dynamic (Babel's `getStaticExpression`). A top-level `?:` does
/// not fold here; nested inside an operand it does.
pub fn static_jsx_expression(
    expression: &JSXExpression<'_>,
    resolve: &impl Resolve,
) -> Option<StaticValue> {
    match expression {
        JSXExpression::StringLiteral(value) => {
            Some(StaticValue::String(value.value.as_str()?.to_owned()))
        }
        JSXExpression::NumericLiteral(value) => Some(StaticValue::Number(value.value)),
        JSXExpression::Identifier(identifier) => static_identifier(identifier, resolve),
        JSXExpression::UnaryExpression(unary) => {
            static_unary(unary.operator, &unary.argument, resolve)
        }
        JSXExpression::TemplateLiteral(template) => static_template(template, resolve),
        JSXExpression::BinaryExpression(binary) => {
            static_binary(&binary.left, binary.operator, &binary.right, resolve)
        }
        _ => None,
    }
}

/// The value of an expression, as a binding initializer or a nested operand.
pub fn static_expression(
    expression: &Expression<'_>,
    resolve: &impl Resolve,
) -> Option<StaticValue> {
    match expression {
        Expression::StringLiteral(value) => {
            Some(StaticValue::String(value.value.as_str()?.to_owned()))
        }
        Expression::NumericLiteral(value) => Some(StaticValue::Number(value.value)),
        Expression::Identifier(identifier) => static_identifier(identifier, resolve),
        Expression::UnaryExpression(unary) => {
            static_unary(unary.operator, &unary.argument, resolve)
        }
        Expression::TemplateLiteral(template) => static_template(template, resolve),
        Expression::BinaryExpression(binary) => {
            static_binary(&binary.left, binary.operator, &binary.right, resolve)
        }
        Expression::ParenthesizedExpression(parenthesized) => {
            static_expression(&parenthesized.expression, resolve)
        }
        Expression::ConditionalExpression(conditional) => {
            if static_boolean(&conditional.test, resolve)? {
                static_expression(&conditional.consequent, resolve)
            } else {
                static_expression(&conditional.alternate, resolve)
            }
        }
        _ => None,
    }
}

fn static_identifier(
    identifier: &IdentifierReference<'_>,
    resolve: &impl Resolve,
) -> Option<StaticValue> {
    // `path.evaluate()` resolves the global number constants; `undefined` evaluates too, but
    // fails the string-or-number test.
    match identifier.name.as_str() {
        "NaN" => Some(StaticValue::Number(f64::NAN)),
        "Infinity" => Some(StaticValue::Number(f64::INFINITY)),
        _ => resolve.value(identifier),
    }
}

fn static_boolean(expression: &Expression<'_>, resolve: &impl Resolve) -> Option<bool> {
    match expression {
        Expression::BooleanLiteral(value) => Some(value.value),
        Expression::Identifier(identifier) => resolve.flag(identifier),
        Expression::ParenthesizedExpression(parenthesized) => {
            static_boolean(&parenthesized.expression, resolve)
        }
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
            static_boolean(&unary.argument, resolve).map(|value| !value)
        }
        _ => None,
    }
}

fn static_unary(
    operator: UnaryOperator,
    argument: &Expression<'_>,
    resolve: &impl Resolve,
) -> Option<StaticValue> {
    if operator == UnaryOperator::Typeof {
        return static_typeof(argument, resolve).map(|name| StaticValue::String(name.to_owned()));
    }
    match (operator, static_expression(argument, resolve)?) {
        (UnaryOperator::UnaryNegation, StaticValue::Number(value)) => {
            Some(StaticValue::Number(-value))
        }
        (UnaryOperator::UnaryPlus, StaticValue::Number(value)) => Some(StaticValue::Number(value)),
        _ => None,
    }
}

/// `typeof` of a value `path.evaluate()` is confident about, including the literal shapes that
/// are not static child values themselves (booleans, `null`).
fn static_typeof(argument: &Expression<'_>, resolve: &impl Resolve) -> Option<&'static str> {
    match argument {
        Expression::BooleanLiteral(_) => Some("boolean"),
        Expression::NullLiteral(_) => Some("object"),
        Expression::Identifier(identifier) if identifier.name == "undefined" => Some("undefined"),
        Expression::UnaryExpression(unary)
            if unary.operator == UnaryOperator::Void
                && matches!(unary.argument, Expression::NumericLiteral(_)) =>
        {
            Some("undefined")
        }
        _ => match static_expression(argument, resolve)? {
            StaticValue::String(_) => Some("string"),
            StaticValue::Number(_) => Some("number"),
        },
    }
}

fn static_template(template: &TemplateLiteral<'_>, resolve: &impl Resolve) -> Option<StaticValue> {
    let mut result = String::new();
    let mut expressions = template.expressions.iter();
    for (index, quasi) in template.quasis.iter().enumerate() {
        result.push_str(match quasi.value.cooked {
            Some(cooked) => cooked.as_str()?,
            None => quasi.value.raw.as_str(),
        });
        if index < template.quasis.len() - 1 {
            let value = static_expression(expressions.next()?, resolve)?;
            result.push_str(&value.into_text());
        }
    }
    Some(StaticValue::String(result))
}

fn static_binary(
    left: &Expression<'_>,
    operator: BinaryOperator,
    right: &Expression<'_>,
    resolve: &impl Resolve,
) -> Option<StaticValue> {
    let left = static_expression(left, resolve)?;
    let right = static_expression(right, resolve)?;
    match operator {
        BinaryOperator::Addition => match (left, right) {
            (StaticValue::Number(left), StaticValue::Number(right)) => {
                Some(StaticValue::Number(left + right))
            }
            (left, right) => {
                let mut text = left.into_text();
                text.push_str(&right.into_text());
                Some(StaticValue::String(text))
            }
        },
        BinaryOperator::Subtraction | BinaryOperator::Multiplication | BinaryOperator::Division => {
            let (StaticValue::Number(left), StaticValue::Number(right)) = (left, right) else {
                return None;
            };
            Some(StaticValue::Number(match operator {
                BinaryOperator::Subtraction => left - right,
                BinaryOperator::Multiplication => left * right,
                _ => left / right,
            }))
        }
        _ => None,
    }
}

/// The property key `member` names, where no conversion runs to find it: a static name, or a
/// computed key that is a string literal, a number literal (the key `Number::toString`
/// prints: `a[0]` is `a["0"]`) or a template with no substitution, through parentheses and
/// TypeScript's runtime-free wrappers (`a[0 as const]`, `a["k"!]`). `None` for a private
/// field or any other key.
pub fn member_key<'b>(member: &'b MemberExpression<'_>) -> Option<std::borrow::Cow<'b, str>> {
    match member {
        MemberExpression::StaticMemberExpression(member) => {
            Some(std::borrow::Cow::Borrowed(member.property.name.as_str()))
        }
        MemberExpression::ComputedMemberExpression(member) => computed_key(&member.expression),
        MemberExpression::PrivateFieldExpression(_) => None,
    }
}

/// The property key a computed key `expression` names where no conversion runs
/// ([`member_key`]): `ToPropertyKey` of a primitive literal, a negated number or bigint literal
/// included (review 4 of lane B, R4-F3: `s[-0]` and `s[0n]` are `s["0"]`, `s[-1n]` is
/// `s["-1"]`; the string `"-0"` and `"00"` stay their own keys).
pub fn computed_key<'b>(expression: &'b Expression<'_>) -> Option<std::borrow::Cow<'b, str>> {
    match expression.get_inner_expression() {
        Expression::StringLiteral(key) => key.value.as_str().map(std::borrow::Cow::Borrowed),
        Expression::NumericLiteral(key) => Some(std::borrow::Cow::Owned(format_number(key.value))),
        Expression::BigIntLiteral(key) => Some(std::borrow::Cow::Borrowed(key.value.as_str())),
        Expression::UnaryExpression(unary)
            if unary.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation =>
        {
            match unary.argument.get_inner_expression() {
                Expression::NumericLiteral(key) => {
                    Some(std::borrow::Cow::Owned(format_number(-key.value)))
                }
                Expression::BigIntLiteral(key) => {
                    let digits = key.value.as_str();
                    Some(std::borrow::Cow::Owned(if digits == "0" {
                        "0".to_owned()
                    } else {
                        format!("-{digits}")
                    }))
                }
                _ => None,
            }
        }
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            let [quasi] = &template.quasis[..] else {
                return None;
            };
            quasi
                .value
                .cooked
                .as_ref()
                .and_then(|cooked| cooked.as_str())
                .map(std::borrow::Cow::Borrowed)
        }
        _ => None,
    }
}

/// JavaScript's `Number::toString` (ECMA-262 §6.1.6.1.20): the shortest digits that round-trip,
/// in plain decimal when the exponent is in `-7 < e < 21` and in exponent form otherwise.
pub fn format_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == 0.0 {
        // -0 prints as "0".
        return "0".to_owned();
    }
    if value < 0.0 {
        return format!("-{}", format_number(-value));
    }
    if value.is_infinite() {
        return "Infinity".to_owned();
    }
    // `{:e}` gives `d[.ddd]e[-]x` with the shortest round-trip digits.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("LowerExp output has an exponent");
    let exponent: i32 = exponent.parse().expect("LowerExp exponent is an integer");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let digits = even_tie(value, digits, exponent);
    let k = digits.len() as i32;
    // The value is `0.<digits> * 10^n`.
    let n = exponent + 1;
    if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        let (integer, fraction) = digits.split_at(n as usize);
        format!("{integer}.{fraction}")
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        let (first, rest) = digits.split_at(1);
        if rest.is_empty() {
            format!("{first}e{sign}{}", exponent.abs())
        } else {
            format!("{first}.{rest}e{sign}{}", exponent.abs())
        }
    }
}

/// The shortest round-trip `digits` (of `d.ddd × 10^exponent`) as ECMA-262 picks them when two
/// candidates of that length are equally close to `value`: the even one. Rust's shortest
/// digits break such a tie the other way (`1000000000000000.25` is `1000000000000000.3` to
/// Rust, `1000000000000000.2` to JavaScript). A tie is decided exactly: `value`'s exact decimal
/// expansion ([`exact_significand`]) is the candidates' midpoint, `digits` with a `5` appended
/// or the digit below with one, and both candidates round-trip. Constant work but for a value
/// past 2^127 (the expansion written out).
fn even_tie(value: f64, digits: String, exponent: i32) -> String {
    let last = digits.as_bytes()[digits.len() - 1] - b'0';
    if last.is_multiple_of(2) {
        return digits;
    }
    // At most 17 shortest digits, so a midpoint has at most 18.
    let Some((significant, exact_exponent)) = exact_significand(value, digits.len() + 1) else {
        return digits;
    };
    if exact_exponent != exponent
        || significant.len() != digits.len() + 1
        || !significant.ends_with('5')
    {
        return digits;
    }
    let significant = significant.as_str();
    let below = &significant[..digits.len()];
    // The midpoint lies above `digits` (the candidate is the next one up) or below it.
    let other = if below == digits {
        // `digits` + 1 in the last place, never a carry: `digits` ends odd.
        let mut other = digits.clone().into_bytes();
        *other.last_mut().expect("digits") += 1;
        String::from_utf8(other).expect("ASCII digits")
    } else {
        let mut lower = digits.clone().into_bytes();
        *lower.last_mut().expect("digits") -= 1;
        let lower = String::from_utf8(lower).expect("ASCII digits");
        if lower != below {
            return digits;
        }
        lower
    };
    let round_trips = |candidate: &str| {
        let (first, rest) = candidate.split_at(1);
        format!("{first}.{rest}e{exponent}")
            .parse::<f64>()
            .is_ok_and(|parsed| parsed == value)
    };
    if round_trips(&other) && round_trips(&digits) {
        other
    } else {
        digits
    }
}

/// The significant digits of a positive finite `value`'s exact decimal expansion (no trailing
/// zero) and its decimal exponent (`d.ddd × 10^exponent`), when they are at most `limit`
/// digits; `None` when they are more. From the binary form `m × 2^e` with `m` odd: for
/// `e < 0` the value is `m × 5^-e × 10^e`, whose significand `m × 5^-e` is odd and ends in 5
/// (no trailing zero), so it has more than 18 digits once `-e > 26` (`5^27 > 10^18`); for
/// `0 <= e <= 74` it is the integer `m × 2^e`. Past that (a value past 2^127) the expansion is
/// written out (at most 309 digits).
fn exact_significand(value: f64, limit: usize) -> Option<(String, i32)> {
    let bits = value.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1u64 << 52) - 1);
    let (mut m, mut e) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1u64 << 52), biased - 1075)
    };
    if m == 0 {
        return None;
    }
    let zeros = m.trailing_zeros();
    m >>= zeros;
    e += zeros as i32;
    let (digits, exponent) = if e < 0 {
        if -e > 26 {
            return None;
        }
        let n = u128::from(m) * 5u128.pow(e.unsigned_abs());
        let digits = n.to_string();
        let exponent = digits.len() as i32 - 1 + e;
        (digits, exponent)
    } else if e <= 74 {
        let digits = (u128::from(m) << e).to_string();
        let exponent = digits.len() as i32 - 1;
        (digits.trim_end_matches('0').to_owned(), exponent)
    } else {
        let digits = format!("{value:.0}");
        let exponent = digits.len() as i32 - 1;
        (digits.trim_end_matches('0').to_owned(), exponent)
    };
    (digits.len() <= limit).then_some((digits, exponent))
}

#[cfg(test)]
mod tests {
    use super::format_number;

    #[test]
    fn numbers_print_like_javascript() {
        for (value, text) in [
            (1.0, "1"),
            (-0.0, "0"),
            (0.5, "0.5"),
            (1e21, "1e+21"),
            (123456789012345680000.0, "123456789012345680000"),
            (1.5e-7, "1.5e-7"),
            (0.000001, "0.000001"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
            // A tie between two shortest candidates: the even one (review of #73/#65).
            (1e15 + 0.25, "1000000000000000.2"),
            (-(1e15 + 0.25), "-1000000000000000.2"),
            (1e15 + 0.75, "1000000000000000.8"),
            (0.1 + 0.2, "0.30000000000000004"),
        ] {
            assert_eq!(format_number(value), text);
        }
    }
}
