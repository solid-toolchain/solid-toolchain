//! `solid/prefer-structured-class`: a class list built as a string on a native element
//! (eslint-plugin-solid's rule of the same name).
//!
//! Solid 2's `class` takes arrays and objects (`class={["btn", { active: active() }]}`) and then
//! toggles only the classes that change; a string built from parts that re-run is written again
//! whole on every change. The plugin's trigger is kept as the one syntactic question: a `class`
//! whose value is a template literal or a `+` concatenation holding a conditional, a logical
//! expression or a call, or `.join(…)`. Everything else is read from the facts, and the rule
//! reports only what they prove:
//!
//! - **The element writes it alone** (the writers, FACTS2 W: `Render::writers`, DOM mode): the
//!   attribute is the class's one planned writer and nothing else on the element may write it
//!   (`Sole::Yes`: no spread, no `ref` in any form, no repeated or other spelling, no refused
//!   `classList`/`attr:class`, not a custom element, not a universal renderer's prop), no
//!   class token is written apart, and its one write sends this expression to `class` in the
//!   root's effect.
//! - **It re-runs** (the evaluation fact, FACTS2 E: `CheckCx::reruns`): `Reruns::Yes`, a proven
//!   accessor's, memo's or store's read that runs whenever the expression does. A read through
//!   `untrack`, closed data (`const o = { on: true } as const`, `Object.freeze`, a stylesheet
//!   import under a host that attests its bundler), a parameter, a prop, an unproven call: not
//!   `Yes`, silent.
//! - **The same parts, written as a class array, render the same classes** (the printed text,
//!   FACTS2 P). The value is split into pieces: a template's quasis and parts; a `+` chain's
//!   operands from the first one known to be a string (the operands before it are one piece,
//!   added as numbers or not: `Values` folds them); a `.join`'s items, separated by its
//!   separator, which must be known, non-empty and HTML white space. The structured form is the
//!   array of those pieces (for a join, its receiver, `.filter(Boolean)` kept). Each piece's
//!   outcomes are its result leaves (`Values::leaves`), every one known (`Known`/`OneOf`):
//!   a leaf not known is declined, except where both forms print nothing whatever it is (a
//!   join's nullish leaf, a filtered join's falsy leaf, by its `Admits`). For each outcome, the
//!   text the string form prints (`String`, a join's nullish as nothing) holds clean tokens
//!   (`print::tokens`: no Unicode space or control character JavaScript would split on, no
//!   `undefined`/`__proto__`/`constructor`), and the class array of that one value prints the
//!   same tokens (`print::print`, `Sink::Class`, DOM and SSR: Solid 2.0.4's `className` and
//!   `ssrClassName`). A known array as a piece's value is declined (a string prints its commas).
//! - **Whole class names**: no outcome of a piece starts with a name character where what is
//!   before it may end with one (a piece printing nothing is transparent): `` `btn-${x}` `` and
//!   `"un" + (c ? "defined" : "")` build one name, which no structured form avoids.
//! - **A list**: a piece whose classes may change and may print one, and another piece that
//!   always prints one (`["a", c ? "b" : ""]`; not `[c ? "a" : "", c ? "" : "b"]`, nor a
//!   single class, nor only white space).
//!
//! Cost: one pass over the element's attributes; the trigger walks each `class` value once
//! (iteratively); the analysis runs for that value only, each piece's leaves once (the facts
//! keep their answers by node), each outcome's text once (bounded by the constants' 8 KiB);
//! the render facts are planned on first use, after a candidate passed the cheaper checks.
//!
//! No fix: the string form writes the whole attribute on every change and wipes classes code
//! outside the element adds (a library, another element's `ref`, an effect: the writers do not
//! see them), the array form keeps them; no fact proves which one the page sees.

use oxc_ast::ast::*;
use oxc_span::GetSpan;
use rustc_hash::FxHashSet;
use solid_plan::effective::print::{Printed, html_space, print, tokens};
use solid_plan::effective::{Mode, Sink, Sole, WriteValue};
use solid_semantic::values::{Admits, Const, Value};

use crate::{Check, CheckCx, Visits};

pub struct PreferStructuredClass;

/// The longest text of one piece the rule reads, in bytes: a longer one is declined before it
/// is read, so the work per outcome is bounded whatever the constants hold (up to their 8 KiB),
/// and a module reading one long `const` from many class values costs as many short reads.
const MAX_PIECE_TEXT: usize = 1024;

const MESSAGE: &str = "Manually building class strings re-runs the whole expression on every change. In Solid 2.0, `class` accepts arrays and objects directly: `class={[base, { active: active() }]}`.";

impl Check for PreferStructuredClass {
    fn rule(&self) -> &'static str {
        "solid/prefer-structured-class"
    }

    fn description(&self) -> &'static str {
        "A class list built as a string from parts that re-run: Solid 2's `class` takes arrays and objects"
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        if !matches!(opening.name, JSXElementName::Identifier(_)) {
            return;
        }
        // The trigger, then the text and the evaluation (constants and call graph), before the
        // render facts: a check-only run plans a module only for a candidate that passed them.
        let mut candidates = Vec::new();
        for item in &opening.attributes {
            solid_kernel::work::tick();
            if let JSXAttributeItem::Attribute(attribute) = item
                && attribute.is_identifier("class")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(expression) = container.expression.as_expression()
                && trigger(expression)
            {
                candidates.push(expression);
            }
        }
        // A repeated `class` is never the sole writer: the writers say so below; analysing only
        // when there is one candidate keeps this linear in the attributes.
        let [expression] = candidates.as_slice() else {
            return;
        };
        if cx.depth().is_err() || !structured(cx, expression) || !cx.reruns(expression).is_yes() {
            return;
        }
        let Some(render) = cx.render() else {
            return;
        };
        let node = element.node_id();
        let Some(writers) = render.writers(node, Mode::Dom) else {
            return;
        };
        let Sole::Yes(index) = writers.of(&Sink::Class).sole() else {
            return;
        };
        // A class token written apart (`classList`-style toggles) is another class writer.
        if writers
            .sinks()
            .any(|sink| matches!(sink, Sink::ClassToken(_)))
        {
            return;
        }
        let Some(effective) = render.effective(node, Mode::Dom) else {
            return;
        };
        let Some(attribute) = effective.attributes.get(index) else {
            return;
        };
        let [write] = attribute.writes.as_slice() else {
            return;
        };
        let ours = matches!(
            &write.value,
            WriteValue::Dynamic { source: Some(source), reactive: true, marked: false }
                if source.0 == expression.node_id()
        );
        if ours && write.target == "class" {
            cx.report(expression.span(), MESSAGE, Vec::new());
        }
    }
}

/// The plugin's trigger: a template or `+` holding a dynamic part, or a `.join(…)` call.
fn trigger(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::TemplateLiteral(template) => template.expressions.iter().any(dynamic_part),
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            dynamic_part(expression)
        }
        Expression::CallExpression(call) => matches!(
            &call.callee,
            Expression::StaticMemberExpression(member) if member.property.name == "join"
        ),
        _ => false,
    }
}

/// The plugin's "dynamic part": a conditional, a logical expression, a call, or a `+` or
/// template holding one (through parentheses). Iterative: a long `+` chain is deep on the left.
fn dynamic_part(expression: &Expression<'_>) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        solid_kernel::work::tick();
        match expression {
            Expression::ConditionalExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::CallExpression(_) => return true,
            Expression::ParenthesizedExpression(inner) => pending.push(&inner.expression),
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                pending.push(&binary.right);
                pending.push(&binary.left);
            }
            Expression::TemplateLiteral(template) => pending.extend(template.expressions.iter()),
            _ => {}
        }
    }
    false
}

/// How a piece's value reaches the string: converted (a template's part, a `+` operand), or a
/// join's item (`join` prints `null` and `undefined` as nothing), filtered first
/// (`.filter(Boolean)` drops every falsy item, in both forms).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Converted,
    Joined,
    Filtered,
}

impl Context {
    /// The leaves both forms print nothing for, whatever their value.
    fn dropped(self) -> Admits {
        match self {
            Context::Converted => Admits::ALL.without(Admits::ALL),
            Context::Joined => Admits::NULLISH,
            Context::Filtered => Admits::FALSY,
        }
    }

    /// Whether both forms print nothing for `value`.
    fn drops(self, value: &Const) -> bool {
        match self {
            Context::Converted => false,
            Context::Joined => value.nullish(),
            Context::Filtered => !value.truthy(),
        }
    }
}

/// One piece of the class string: what it may print, and how.
#[derive(Default)]
struct Piece {
    /// The texts the string form prints for it (an empty one: nothing).
    texts: Vec<String>,
    /// At least one class token in every outcome.
    always: bool,
    /// A class token in some outcome.
    may: bool,
    /// Outcomes with different tokens.
    varies: bool,
}

impl Piece {
    /// A piece the string form prints only as its separator (a join's separator): no item of
    /// the array form.
    fn separator(text: &str) -> Piece {
        Piece {
            texts: vec![text.to_owned()],
            ..Piece::default()
        }
    }

    /// The piece `expression` (its result leaves, in `context`), when every outcome has an
    /// array form that prints the same classes; `None` otherwise.
    fn of(cx: &CheckCx<'_, '_>, expression: &Expression<'_>, context: Context) -> Option<Piece> {
        let mut values: Vec<Const> = Vec::new();
        let mut nothing = false;
        for leaf in cx.values().leaves(&cx.facts.scoping, expression) {
            solid_kernel::work::tick();
            match leaf.value.candidates() {
                Some(candidates) => values.extend(candidates.iter().cloned()),
                // Not known: only where both forms print nothing whatever it is.
                None if !context.dropped().is_empty()
                    && context.dropped().contains(leaf.admits) =>
                {
                    nothing = true;
                }
                None => return None,
            }
        }
        let mut piece = Piece::default();
        let mut first: Option<Vec<String>> = None;
        let mut counted = 0usize;
        let mut add = |piece: &mut Piece, text: String, names: Vec<String>| {
            let has = !names.is_empty();
            piece.may |= has;
            if counted == 0 {
                piece.always = has;
            } else {
                piece.always &= has;
            }
            counted += 1;
            match &first {
                None => first = Some(names),
                Some(first) => piece.varies |= *first != names,
            }
            piece.texts.push(text);
        };
        if nothing {
            add(&mut piece, String::new(), Vec::new());
        }
        for value in values {
            solid_kernel::work::tick();
            if matches!(value, Const::Array(_)) {
                return None;
            }
            if context.drops(&value) {
                add(&mut piece, String::new(), Vec::new());
                continue;
            }
            if value
                .as_str()
                .is_some_and(|text| text.len() > MAX_PIECE_TEXT)
            {
                return None;
            }
            let text = value.to_js_string();
            let names = same_classes(&text, value)?;
            add(&mut piece, text, names);
        }
        (counted > 0).then_some(piece)
    }
}

/// The class names `text` prints as a string, sorted and once each, when the class array
/// holding `value` (whose string is `text`) prints the same ones in the DOM and on the server
/// (Solid 2.0.4's `className` and `ssrClassName`), and the text's tokens are ones JavaScript
/// splits the same and the array and object forms keep; `None` otherwise.
fn same_classes(text: &str, value: Const) -> Option<Vec<String>> {
    let string = tokens(text);
    if !string.clean || string.quirky {
        return None;
    }
    let names = sorted(string.list.iter().map(String::as_str));
    let array = Value::Known(Const::Array(vec![value].into()));
    for mode in [Mode::Dom, Mode::Ssr] {
        let printed = match print(&Sink::Class, mode, &array) {
            Printed::Text(text) => sorted(tokens(&text).list.iter().map(String::as_str)),
            Printed::Absent => Vec::new(),
            _ => return None,
        };
        if printed != names {
            return None;
        }
    }
    Some(names)
}

/// `names` sorted, once each.
fn sorted<'n>(names: impl Iterator<Item = &'n str>) -> Vec<String> {
    let set: FxHashSet<&str> = names.collect();
    let mut names: Vec<String> = set.into_iter().map(str::to_owned).collect();
    names.sort_unstable();
    names
}

/// Whether `expression` builds a class list by hand that the same parts, written as a class
/// array, render the same (see the module documentation).
fn structured(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    let Some(pieces) = pieces(cx, expression) else {
        return false;
    };
    whole_names(&pieces) && listed(&pieces)
}

/// The pieces of `expression` (see the module documentation); `None` when one has no array
/// form of the same classes, or the expression is no form the rule reads.
fn pieces(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    match expression {
        Expression::TemplateLiteral(template) => {
            for (index, quasi) in template.quasis.iter().enumerate() {
                let text = quasi.value.cooked.as_ref()?.as_str()?;
                if text.len() > MAX_PIECE_TEXT {
                    return None;
                }
                let value = Const::String(text.into());
                let names = same_classes(text, value)?;
                pieces.push(Piece {
                    texts: vec![text.to_owned()],
                    always: !names.is_empty(),
                    may: !names.is_empty(),
                    varies: false,
                });
                if let Some(part) = template.expressions.get(index) {
                    pieces.push(Piece::of(cx, part, Context::Converted)?);
                }
            }
        }
        Expression::BinaryExpression(_) => {
            // The operands left to right, along the left spine (iterative), with the spine node
            // ending at each (`spine[k]`: the operands `0..=k + 1`).
            let mut operands = Vec::new();
            let mut spine = Vec::new();
            let mut node = expression;
            while let Expression::BinaryExpression(binary) = crate::rules::unwrap_ts(node)
                && binary.operator == BinaryOperator::Addition
            {
                solid_kernel::work::tick();
                spine.push(crate::rules::unwrap_ts(node));
                operands.push(&binary.right);
                node = &binary.left;
            }
            operands.push(node);
            operands.reverse();
            spine.reverse();
            // String concatenation from the first operand known to be a string; the operands
            // before it are one piece (`1 + n + " btn"`), whatever they add up to.
            let first = operands.iter().position(|operand| {
                cx.value(operand)
                    .candidates()
                    .is_some_and(|values| values.iter().all(|v| matches!(v, Const::String(_))))
            })?;
            let prefix = match first {
                0 => None,
                1 => Some(operands[0]),
                _ => Some(spine[first - 2]),
            };
            if let Some(prefix) = prefix {
                pieces.push(Piece::of(cx, prefix, Context::Converted)?);
            }
            for operand in &operands[first..] {
                pieces.push(Piece::of(cx, operand, Context::Converted)?);
            }
        }
        Expression::CallExpression(call) => {
            let Expression::StaticMemberExpression(member) = &call.callee else {
                return None;
            };
            if member.optional || call.optional {
                return None;
            }
            // The separator: known, not empty, HTML white space only (`.join()` prints commas).
            let [separator] = call.arguments.as_slice() else {
                return None;
            };
            let Value::Known(Const::String(separator)) = cx.value(separator.as_expression()?)
            else {
                return None;
            };
            if separator.is_empty()
                || separator.len() > MAX_PIECE_TEXT
                || !separator.chars().all(html_space)
            {
                return None;
            }
            return joined(cx, &member.object, &separator);
        }
        _ => return None,
    }
    Some(pieces)
}

/// The pieces of `receiver.join(separator)`: an array literal, through `.filter(Boolean)` of
/// the global `Boolean` (written as calls in place, no spread).
fn joined(cx: &CheckCx<'_, '_>, receiver: &Expression<'_>, separator: &str) -> Option<Vec<Piece>> {
    let mut receiver = crate::rules::unwrap_ts(receiver);
    let mut context = Context::Joined;
    while let Expression::CallExpression(call) = receiver {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        let [Argument::Identifier(boolean)] = call.arguments.as_slice() else {
            return None;
        };
        let global = boolean.reference_id.get().is_some_and(|reference| {
            cx.facts
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_none()
        });
        if member.property.name != "filter"
            || member.optional
            || call.optional
            || boolean.name != "Boolean"
            || !global
        {
            return None;
        }
        context = Context::Filtered;
        receiver = crate::rules::unwrap_ts(&member.object);
    }
    let Expression::ArrayExpression(array) = receiver else {
        return None;
    };
    let mut pieces = Vec::with_capacity(array.elements.len() * 2);
    for (index, element) in array.elements.iter().enumerate() {
        solid_kernel::work::tick();
        if index > 0 {
            pieces.push(Piece::separator(separator));
        }
        match element {
            ArrayExpressionElement::SpreadElement(_) => return None,
            // A hole prints nothing, and the array form skips it.
            ArrayExpressionElement::Elision(_) => pieces.push(Piece::separator("")),
            element => pieces.push(Piece::of(cx, element.as_expression()?, context)?),
        }
    }
    Some(pieces)
}

/// Whether no outcome of a piece glues a name to what is before it: where the string may end
/// in a name character so far, the next text that prints something starts with HTML white
/// space. A piece printing nothing passes what is before it on. One pass.
fn whole_names(pieces: &[Piece]) -> bool {
    let mut open = false;
    for piece in pieces {
        let mut next = false;
        for text in &piece.texts {
            solid_kernel::work::tick();
            let (Some(first), Some(last)) = (text.chars().next(), text.chars().next_back()) else {
                next |= open;
                continue;
            };
            if open && !html_space(first) {
                return false;
            }
            next |= !html_space(last);
        }
        open = next;
    }
    true
}

/// Whether the pieces are a list: one whose classes may change and that may print one, and
/// another that always prints one.
fn listed(pieces: &[Piece]) -> bool {
    let always = pieces.iter().filter(|piece| piece.always).count();
    pieces
        .iter()
        .any(|piece| piece.varies && piece.may && always > usize::from(piece.always))
}
