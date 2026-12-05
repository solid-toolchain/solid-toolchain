//! Text the program writes (FACTS C and D together): can an expression produce a string that is
//! not a constant written in the program?
//!
//! Question: for an expression, is every string it can produce one the module writes itself (a
//! literal, a template of literals, a module `const` of them, the data literal a closed binding
//! holds), or may it produce a string that comes from elsewhere (a prop, an import, a call, a
//! `let`, a member of an object other code can write)? A security rule (`solid/no-innerhtml`)
//! needs exactly this: markup the module does not write may come from outside the program.
//!
//! Answer: [`Written`], from the result leaves of the constants ([`Values::each_leaf`]: the
//! operands of `&&`, `||`, `??`, `?:` and the comma operator that can be the result, each with
//! the kinds of values it can be the result as):
//!
//! - [`Written::Constant`] when every leaf is
//!   - known to the constants ([`Value::Known`], [`Value::OneOf`]: literals, templates and
//!     operators of them, the module's never-written `const`s), or
//!   - the result only as a value that is no string and no object, or the empty string
//!     ([`Admits`] without `TEXT` and `OTHER`: the left of `&&` is its result only when
//!     falsy, so `c() && "<b>a</b>"` writes `false`, `0`, `""`... or the constant), whose text
//!     JavaScript fixes (`"false"`, digits), or
//!   - a member read of closed data ([`Calls::data`], [`Data::Closed`] never written): a chain of
//!     member reads, static or computed, through parentheses and TypeScript wrappers, rooted at
//!     an identifier bound to a `const` data literal no code writes, passes on or converts
//!     (FACTS2 D), or to a stylesheet import under a known bundler. Every value such a chain
//!     reads is a primitive or a template of the literal, a function or a nested literal of
//!     it, or what `Object.prototype` gives every object (the realm's built-ins are intact,
//!     the constants' premise): text the program or the platform writes, never another
//!     module's. A closed binding whose members are written ([`Closed::written`]: with a
//!     primitive that may be computed from anything) is not; or
//!   - one member read (static or computed, through parentheses and TypeScript wrappers) of an
//!     array literal written in place whose every element is a string, number, boolean or
//!     `null` literal or a template with no substitution (`(["<b>x</b>", "<i>x</i>"] as
//!     const)[i]`): an element, `undefined`, or what `Array.prototype` gives every array; or
//!   - a literal the constants do not hold (a string or a template with no substitution longer
//!     than [`MAX_TEXT`](crate::values::MAX_TEXT), or a read of a `const` bound to one,
//!     [`Values::long_text`]; a bigint or regular expression literal; any literal in an opaque
//!     module): text written in place; or
//!   - a `+` or a template the constants do not fold (a part too long to hold) whose every
//!     operand is, by these same rules, a constant: the text is made of texts the module
//!     writes;
//! - [`Written::Dynamic`] with the first other leaf (its span) and its [`Source`] (a parameter, a
//!   member read, a call, an import, a `let`...): the constants do not know its value. A `+`
//!   or a template the constants call dynamic is looked into: the first such operand is the
//!   leaf (`ICONS.home + H` is a constant, `H + props.html` is `props.html`'s). It says
//!   where the value comes from, not that it varies (`f()` may always return the same text).
//!   An operand of a `+` or a template the constants do not fold is looked at too, so a text
//!   too long to hold never hides the dynamic operand beside it (`LONG + read()`);
//! - [`Written::Unknown`] with the reason ([`Unwritten`]) when no leaf is dynamic and the facts
//!   say nothing of one: the module is opaque ([`Unwritten::Opaque`]: a classic script, `eval`,
//!   nesting past the depth gate: every answer but that of literals and of `+`, templates and
//!   result operators over them), or one leaf is not folded
//!   ([`Unwritten::Unfolded`], its span: a read that can only throw, a `const` whose
//!   initializer is not folded), or one leaf reads the module's own data literal that the call
//!   graph neither proves closed nor shows written ([`Unwritten::Unclosed`], its span:
//!   [`Calls::data`] is `Unknown(Exported)`: the binding is exported, and the module neither
//!   passes it on nor writes a member of it with a value that may come from elsewhere, so
//!   only another module could write it). Not a proof of anything either way: neither that
//!   the value is the module's text nor that it comes from elsewhere. Data the module passes
//!   on (`Unknown(Escapes)`: an alias, a call, `Object.assign`) or writes (`Unknown(Written)`)
//!   is a member read the constants call dynamic: code of the module may write through it.
//!
//! Cost: one walk of the operator spine (the constants' own, kept by node), per leaf that
//! is a member read one walk up its chain of objects (and once over an array literal's
//! elements at its root), and each operand of an unfolded `+` or template once (an explicit
//! stack; each operand's value is the constants', kept by node): linear in the expression. The
//! constants and the call graph are the module's, computed once.

use oxc_ast::ast::{ArrayExpressionElement, BinaryOperator, Expression};
use oxc_semantic::Scoping;
use oxc_span::Span;

use crate::calls::{Calls, Closed, Data, Undecided};
use crate::values::{Admits, Source, Value, Values};

/// Whether every string an expression can produce is one the program writes (see the module
/// documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Constant,
    /// The first leaf the facts do not tie to a constant, and where its value comes from.
    Dynamic {
        span: Span,
        source: Source,
    },
    Unknown(Unwritten),
}

/// Why [`Written::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unwritten {
    /// The module is opaque to the constants ([`Values::opaque`]) and a leaf is no literal:
    /// they say nothing of any binding, member or call.
    Opaque,
    /// The first leaf (its span) the constants do not fold, which is no text written in place.
    Unfolded { span: Span },
    /// The first leaf (its span) that reads, through static or computed members, a `const`
    /// bound to a data literal of the module that is exported and that the module neither
    /// passes on nor writes ([`Calls::data`]: `Unknown(Exported)`): the literal's text unless
    /// another module writes it.
    Unclosed { span: Span },
}

/// What `expression` writes (see the module documentation).
pub fn written(
    values: &Values,
    calls: &Calls,
    scoping: &Scoping,
    expression: &Expression<'_>,
) -> Written {
    let mut dynamic: Option<(Span, Source)> = None;
    let mut unfolded: Option<Span> = None;
    let mut unclosed: Option<Span> = None;
    // The expressions whose result leaves are still to read: the expression, then the operands
    // of each `+` or template the constants do not fold.
    let mut pending: Vec<&Expression<'_>> = vec![expression];
    let mut parts: Vec<&Expression<'_>> = Vec::new();
    while let Some(expression) = pending.pop() {
        if dynamic.is_some() {
            break;
        }
        values.each_leaf(scoping, expression, |leaf_expression, leaf| {
            if dynamic.is_some() {
                return;
            }
            match leaf.value {
                Value::Known(_) | Value::OneOf(_) => {}
                _ if leaf.admits.and(Admits::TEXT).is_empty()
                    && leaf.admits.and(Admits::OTHER).is_empty() => {}
                Value::Unknown => parts.push(leaf_expression),
                // A `+` or a template: its operands say where its text comes from.
                Value::Dynamic(_) if concatenation(leaf_expression) => parts.push(leaf_expression),
                Value::Dynamic(Source::Member) => {
                    match member_read(calls, scoping, leaf_expression) {
                        Read::Closed => {}
                        Read::Unclosed => {
                            unclosed.get_or_insert(leaf.span);
                        }
                        Read::Other => dynamic = Some((leaf.span, Source::Member)),
                    }
                }
                Value::Dynamic(source) => dynamic = Some((leaf.span, source)),
            }
        });
        for part in parts.drain(..) {
            solid_kernel::work::tick();
            match unfolded_part(values, scoping, part) {
                Part::Text => {}
                Part::Operands(left, right) => {
                    pending.push(right);
                    pending.push(left);
                }
                Part::Template(expressions) => pending.extend(expressions.iter().rev()),
                Part::Unfolded(span) => {
                    unfolded.get_or_insert(span);
                }
            }
        }
    }
    match (dynamic, unfolded, unclosed) {
        (Some((span, source)), _, _) => Written::Dynamic { span, source },
        (None, Some(_), _) if values.opaque() => Written::Unknown(Unwritten::Opaque),
        (None, Some(span), _) => Written::Unknown(Unwritten::Unfolded { span }),
        (None, None, Some(span)) => Written::Unknown(Unwritten::Unclosed { span }),
        (None, None, None) => Written::Constant,
    }
}

/// A `+` or a template with substitutions, through parentheses and TypeScript wrappers.
fn concatenation(expression: &Expression<'_>) -> bool {
    let mut current = expression;
    loop {
        solid_kernel::work::tick();
        current = match current {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::BinaryExpression(binary) => {
                return binary.operator == BinaryOperator::Addition;
            }
            Expression::TemplateLiteral(template) => return !template.expressions.is_empty(),
            _ => return false,
        };
    }
}

/// A leaf the constants do not fold.
enum Part<'e, 'a> {
    /// A text written in place, or a read of a `const` bound to one.
    Text,
    /// A `+`: its operands.
    Operands(&'e Expression<'a>, &'e Expression<'a>),
    /// A template: its substitutions.
    Template(&'e [Expression<'a>]),
    Unfolded(Span),
}

fn unfolded_part<'e, 'a>(
    values: &Values,
    scoping: &Scoping,
    expression: &'e Expression<'a>,
) -> Part<'e, 'a> {
    let mut current = expression;
    loop {
        current = match current {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                return Part::Operands(&binary.left, &binary.right);
            }
            // A literal is text the module writes, whatever the constants hold of it (one too
            // long for them, a bigint, a pattern; any literal in an opaque module).
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_) => return Part::Text,
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                return Part::Text;
            }
            Expression::TemplateLiteral(template) => return Part::Template(&template.expressions),
            Expression::Identifier(identifier) => {
                let long = scoping
                    .get_reference(identifier.reference_id())
                    .symbol_id()
                    .is_some_and(|symbol| values.long_text(symbol));
                return if long {
                    Part::Text
                } else {
                    Part::Unfolded(identifier.span)
                };
            }
            other => return Part::Unfolded(oxc_span::GetSpan::span(other)),
        };
    }
}

/// What a member read leaf reads ([`member_read`]).
enum Read {
    /// Closed data, or one member of an array of literals written in place.
    Closed,
    /// An exported `const` data literal the module neither passes on nor writes
    /// ([`Unwritten::Unclosed`]).
    Unclosed,
    Other,
}

/// A chain of member reads rooted at a binding the call graph proves closed and never written,
/// or one member read of an array literal of literals written in place ([`Read::Closed`]);
/// rooted at an exported data literal the module neither passes on nor writes
/// ([`Read::Unclosed`]).
fn member_read(calls: &Calls, scoping: &Scoping, expression: &Expression<'_>) -> Read {
    let closed = |closed: bool| if closed { Read::Closed } else { Read::Other };
    let mut current = expression;
    let mut members = 0usize;
    loop {
        solid_kernel::work::tick();
        current = match current {
            Expression::StaticMemberExpression(member) => {
                members += 1;
                &member.object
            }
            Expression::ComputedMemberExpression(member) => {
                members += 1;
                &member.object
            }
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::Identifier(identifier) if members > 0 => {
                let Some(symbol) = scoping.get_reference(identifier.reference_id()).symbol_id()
                else {
                    return Read::Other;
                };
                return match calls.data(symbol) {
                    Data::Closed(Closed { written: false, .. }) => Read::Closed,
                    // Exported, and no use of the module's own passes it on or writes it
                    // (`Escapes` and `Written` win over `Exported`): only another module may.
                    Data::Unknown(Undecided::Exported) => Read::Unclosed,
                    _ => Read::Other,
                };
            }
            // One read of an array of literals written in place: an element, `undefined`, or
            // what `Array.prototype` gives every array.
            Expression::ArrayExpression(array) if members == 1 => {
                return closed(array.elements.iter().all(|element| {
                    solid_kernel::work::tick();
                    match element {
                        ArrayExpressionElement::StringLiteral(_)
                        | ArrayExpressionElement::NumericLiteral(_)
                        | ArrayExpressionElement::BooleanLiteral(_)
                        | ArrayExpressionElement::NullLiteral(_) => true,
                        ArrayExpressionElement::TemplateLiteral(template) => {
                            template.expressions.is_empty()
                        }
                        _ => false,
                    }
                }));
            }
            _ => return Read::Other,
        };
    }
}
