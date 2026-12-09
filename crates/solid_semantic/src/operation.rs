//! What an operator does over literals (review 4 of lane B, R4-B2): whether a compound
//! assignment's operation completes over the literal a key holds and the right-hand side's,
//! exactly as ECMAScript's `ApplyStringOrNumericBinaryOperator` does, before any write. Shared
//! by the completion walk ([`crate::effects`]) and `solid/no-store-mutation-outside-setter`.

use oxc_ast::ast::{
    ArrayExpressionElement, AssignmentOperator, Expression, ObjectPropertyKind, PropertyKey,
    UnaryOperator,
};

/// A property's key where it is static: an identifier, a string literal or a number literal (the
/// key `Number::toString` prints: `{ 0: v }` defines `"0"`).
pub fn property_key<'a>(key: &PropertyKey<'a>) -> Option<std::borrow::Cow<'a, str>> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(std::borrow::Cow::Borrowed(key.name.as_str())),
        PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
            key.value.as_str().map(std::borrow::Cow::Borrowed)
        }
        PropertyKey::StaticNumericLiteral(key) | PropertyKey::NumericLiteral(key) => Some(
            std::borrow::Cow::Owned(crate::static_value::format_number(key.value)),
        ),
        _ => None,
    }
}

/// A primitive literal, as an operator converts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Literal {
    /// A string (`"a"`, a template with no substitution).
    Str,
    /// A number, a boolean or `null`.
    Other,
    /// A bigint: its value where it fits in an `i128` (`None`: larger, and so not zero).
    BigInt(Option<i128>),
}

/// The keys `Object.prototype` holds: a store key the seed lacks reads one of them.
pub const OBJECT_PROTOTYPE: [&str; 12] = [
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

/// The most bits a bigint result may have before V8 throws a `RangeError` (`kMaxLengthBits`,
/// 2^30), kept well below it.
const BIGINT_BITS: i128 = 1 << 24;

impl Literal {
    /// The literal `value` is, as an operator converts it: a primitive literal, or an object or
    /// array literal whose conversion runs only built-ins ([`converts_to_string`]).
    pub fn of(value: &Expression<'_>) -> Option<Literal> {
        match value.get_inner_expression() {
            Expression::StringLiteral(_) => Some(Literal::Str),
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                Some(Literal::Str)
            }
            Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => Some(Literal::Other),
            // An object or array literal whose conversion runs only built-ins converts to a
            // string (`"[object Object]"`, the elements joined), through the store's proxy too
            // (twin `store-object-operand`).
            Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                if converts_to_string(value, 0) =>
            {
                Some(Literal::Str)
            }
            Expression::BigIntLiteral(literal) => {
                Some(Literal::BigInt(literal.value.as_str().parse().ok()))
            }
            Expression::UnaryExpression(unary)
                if unary.operator == UnaryOperator::UnaryNegation =>
            {
                match unary.argument.get_inner_expression() {
                    Expression::NumericLiteral(_) => Some(Literal::Other),
                    Expression::BigIntLiteral(literal) => Some(Literal::BigInt(
                        literal
                            .value
                            .as_str()
                            .parse::<i128>()
                            .ok()
                            .map(|value| -value),
                    )),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Whether `ToPrimitive` of the object or array literal `value` runs only built-ins: an object
/// of plain static keys, none `Object.prototype`'s (no `toString`, `valueOf`, `__proto__`), no
/// method, accessor, spread or computed key (no `Symbol.toPrimitive`); an array (holes
/// allowed, no spread) whose elements are primitive literals or such literals themselves
/// (`join` converts each).
pub fn converts_to_string(value: &Expression<'_>, depth: u32) -> bool {
    if depth > 8 {
        return false;
    }
    match value.get_inner_expression() {
        Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return false;
            };
            property_key(&property.key).is_some_and(|key| !OBJECT_PROTOTYPE.contains(&&*key))
        }),
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            element => element.as_expression().is_some_and(|element| {
                match element.get_inner_expression() {
                    Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => {
                        converts_to_string(element, depth + 1)
                    }
                    _ => Literal::of(element).is_some(),
                }
            }),
        }),
        _ => false,
    }
}

/// Whether `left op= right` completes over the primitive literals `left` and `right`
/// (ECMAScript's `ApplyStringOrNumericBinaryOperator`): `+` with a string on either side
/// concatenates; a bigint with anything but a bigint throws a `TypeError`; two bigints complete
/// unless `/` or `%` by zero, `**` by a negative exponent, `>>>` (always a `TypeError`), or a
/// result too large (a `RangeError`: `**` and `<<` are bounded here); anything else converts to
/// numbers and completes.
pub fn operation_completes(operator: AssignmentOperator, left: Literal, right: Literal) -> bool {
    use AssignmentOperator as Op;
    if operator == Op::Addition && (left == Literal::Str || right == Literal::Str) {
        return true;
    }
    let (left, right) = match (left, right) {
        (Literal::BigInt(left), Literal::BigInt(right)) => (left, right),
        (Literal::BigInt(_), _) | (_, Literal::BigInt(_)) => return false,
        _ => return true,
    };
    // The bits of `left`'s magnitude (`None`: larger than an `i128`).
    let bits = left.map(|left| 128 - i128::from(left.unsigned_abs().leading_zeros()));
    // Review 5 of lane B, R5-B7: checked arithmetic throughout (an overflow is a result past
    // any engine's bound: the operation throws a `RangeError`, the write never completes).
    let shifted = |by: Option<i128>| match (left, bits, by) {
        (Some(0), _, _) => true,
        (_, _, None) => false,
        (_, Some(bits), Some(by)) => {
            by < 0
                || bits
                    .checked_add(by)
                    .is_some_and(|total| total < BIGINT_BITS)
        }
        (_, None, Some(by)) => by <= 0,
    };
    match operator {
        Op::Addition
        | Op::Subtraction
        | Op::Multiplication
        | Op::BitwiseAnd
        | Op::BitwiseOR
        | Op::BitwiseXOR => true,
        Op::Division | Op::Remainder => right != Some(0),
        Op::Exponential => match (left, right) {
            (_, Some(exponent)) if exponent < 0 => false,
            (Some(-1..=1), Some(_)) => true,
            (Some(_), Some(exponent)) => bits
                .and_then(|bits| bits.checked_mul(exponent))
                .is_some_and(|total| total < BIGINT_BITS),
            _ => false,
        },
        Op::ShiftLeft => right.is_some_and(|by| shifted(Some(by))),
        Op::ShiftRight => right.is_some_and(|by| shifted(by.checked_neg())),
        _ => false,
    }
}
