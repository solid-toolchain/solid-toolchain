//! Expression evaluation (FACTS2 E): for an expression the compiler places in a tracked
//! position (a JSX attribute value or child it wraps in an effect, a memo's body), when the
//! compiled output runs it, can a reactive source it reads make it run again?
//!
//! Answer: [`Reruns`]: [`Reruns::Yes`] with its [`Evidence`] (the first proven tracked read in
//! evaluation order: an accessor's or a memo's call, a member of a store or of a component's
//! props), [`Reruns::No`] (nothing it evaluates subscribes, with how settled its value is:
//! [`Settled`]), or [`Reruns::Unknown`] with the reason ([`Why`]). Solid 2.0.4 subscribes a
//! computation to a read that runs synchronously inside it, outside `untrack`, of a signal, a
//! memo, a store's property or a props getter; nothing else does.
//!
//! Two layers, kept apart: the **placement** (does the compiler wrap the expression at all: the
//! JSX facts' `Dynamic`, the render facts' `WriteValue::Dynamic { reactive }`, D4's
//! `Evaluation`) is the caller's to ask; this fact is the **subscription**: what the expression
//! itself reads, assuming it runs in a tracked scope. A rule that says "re-runs on every change"
//! reports only on `Yes`; a rule that only needs "it may re-run" is silent on `No`.
//!
//! # The confident core
//!
//! - **`Yes`**: a call of a binding [`Calls::tracked`] proves an accessor or a memo
//!   (`const [x] = createSignal(…)`, `const m = createMemo(…)`; proven primitives under the host,
//!   the standard tuple), or a member read of a binding [`Calls::data`] proves reactive
//!   ([`Data::Open`]: a proven store, the props parameter of a function rendered as a component),
//!   evaluated whenever the expression is (up to it, as for a call's exception: an earlier part
//!   that always throws is outside the premise), in evaluation order: not inside a function, an
//!   `untrack` callback, nor on a branch the module's constants ([`Values`]) do not decide (the
//!   right operand of a logical operator, a conditional's branch: [`Undecided::Conditional`];
//!   a branch they decide is never taken, `false && read()`, is not evaluated at all). So a
//!   write of the evidence's source re-runs the computation.
//! - **`No`**: every leaf is one of: a literal; a function or arrow literal (evaluating it runs
//!   nothing); a binding read as a whole value (reading a module binding runs no code, whatever
//!   it holds), except where its value is converted (a template's part, an arithmetic or
//!   comparison operand, an array item `.join` prints) and may be an object whose `toString`,
//!   `valueOf` or `@@toPrimitive` is user code: there only a binding the constants know (a
//!   primitive), closed data or a function literal's binding is `No`; a member chain rooted at
//!   closed data ([`Data::Closed`], the stylesheet premise included); a Solid import read; the
//!   global `undefined`, `NaN`, `Infinity`; `typeof` of any identifier. Operators, conditionals,
//!   logical operators, templates, sequences, object and array literals (spreads of literals or
//!   closed data), `.join(…)` and `.filter(Boolean)` of an array literal, `String(…)`,
//!   `Boolean(…)` and `Number(…)` of the unshadowed globals, and a proven `untrack(fn)` (its
//!   arguments' own evaluation counts; what `fn` reads does not) add nothing.
//! - **`Unknown`**: any other call (a local `f()`, a candidate `untrack` the host does not
//!   prove, an IIFE, a method of anything else), any member read of a root not decided (an
//!   import, a parameter, `this`, a call's result), a global (it may be a getter), `in` or
//!   `instanceof` over undecided data, an assignment or update, JSX, `new`, a tagged template,
//!   `await`, `yield`, a class. In an opaque module (`eval`, `with`, a classic script, or a
//!   module too deep for the call graph's walk) only the leaves that need no module fact keep
//!   their answer (literals, function literals, the three globals, `typeof`, Solid imports, the
//!   origins' constants); a binding's read is `Unknown` (`with` may resolve it to a getter),
//!   and nothing is closed or tracked.
//!
//! [`Settled::Constant`] narrows `No`: every leaf's value is the same whenever the expression
//! is evaluated (a literal; a binding the constants fold; a `const` never written whose
//! initializer is such an expression, [`Origins::constant`]; a Solid import; closed data no
//! code writes; the three globals; `typeof` of a global), so the expression's value never
//! changes. Any other `No` is [`Settled::Snapshot`]: nothing subscribes, but a leaf may hold a
//! value read once (`const name = props.name`).
//!
//! The core rests on the realm's built-ins being intact (`Object.prototype`,
//! `Array.prototype.join`, `String`), as [`Calls`] and [`Values`] do.
//!
//! # Cost
//!
//! Each expression node is visited once per position (passed through or converted) and its
//! answer kept by node: one explicit stack, no recursion on the expression's nesting. A member
//! chain is walked once from its outermost link (its inner links are answered by the same
//! walk), a logical or conditional asks [`Values`] about its left operand or test only (kept by
//! node there). The walk stops at function boundaries. Asking about every expression of a
//! module is linear in the module.

use std::cell::RefCell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use crate::calls::{Calls, Data, SolidPrimitive, Tracked};
use crate::imports::{ImportKind, Imports};
use crate::origins::Origins;
use crate::values::{Value, Values};

/// Whether an expression in a tracked position can make it run again (see the module
/// documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reruns {
    Yes(Evidence),
    No(Settled),
    Unknown(Why),
}

impl Reruns {
    pub fn is_yes(self) -> bool {
        matches!(self, Reruns::Yes(_))
    }

    pub fn is_no(self) -> bool {
        matches!(self, Reruns::No(_))
    }

    /// `No` with [`Settled::Constant`]: the value never changes.
    pub fn constant(self) -> bool {
        self == Reruns::No(Settled::Constant)
    }
}

/// The first proven tracked read ([`Reruns::Yes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The read: the call, or the member read.
    pub span: Span,
    pub kind: Tracked,
    /// The binding read through.
    pub symbol: SymbolId,
}

/// How settled a [`Reruns::No`] value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Settled {
    /// A leaf may hold a value read once (a `const` of a prop's value, a parameter).
    Snapshot,
    /// Every leaf's value is the same whenever the expression is evaluated.
    Constant,
}

/// Why [`Reruns::Unknown`]: the first leaf not decided, in evaluation order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Why {
    pub span: Span,
    pub kind: Undecided,
}

/// What a leaf not decided is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undecided {
    /// A call of something not proven: a local function, a method, an unproven primitive.
    Call,
    /// A member read whose root is not decided data.
    Member,
    /// A global (any global may be an accessor of the global object).
    Global,
    /// A binding's value converted to a primitive, where it may be an object whose conversion
    /// runs user code.
    Converted,
    /// JSX (the compiler builds it with effects of its own).
    Jsx,
    /// A proven tracked read on a branch the constants do not decide (the right operand of a
    /// logical operator, a conditional's branch): it may never run.
    Conditional,
    /// An assignment, an update, `delete`, `new`, a tagged template, `await`, `yield`, `this`,
    /// a class, `in` or `instanceof` over undecided data, a spread of anything but a literal or
    /// closed data.
    Other,
    /// The module is opaque, or too deep for the call graph's walk.
    Opaque,
}

/// What the fact reads: the module's call graph, constants, origins and imports, all built on
/// the same tree and `scoping`.
#[derive(Clone, Copy)]
pub struct Inputs<'f> {
    pub scoping: &'f Scoping,
    pub calls: &'f Calls,
    pub values: &'f Values,
    pub origins: &'f Origins,
    pub imports: &'f Imports,
}

/// The answers, kept by node and position (see the module documentation).
#[derive(Debug, Default)]
pub struct Evaluation {
    answers: RefCell<FxHashMap<(NodeId, bool), Reruns>>,
}

/// A step of the walk.
enum Step<'e, 'a> {
    /// Evaluate an expression, its value converted to a primitive or not.
    Enter(&'e Expression<'a>, bool),
    /// Combine the answers of `children` (on the stack, in evaluation order) with the node's own
    /// contribution, and keep it for `keep` (the node and its inner chain links).
    Exit {
        keep: Vec<(NodeId, bool)>,
        children: usize,
        /// The children from this index on run only on a branch the constants do not decide
        /// (a logical operator's right operand, a conditional's branches).
        conditional: usize,
        own: Option<Reruns>,
    },
}

/// A part evaluated only on a branch not decided: its proven read may never run, so it is no
/// evidence (`Unknown`, [`Undecided::Conditional`]).
fn conditional(answer: Reruns) -> Reruns {
    match answer {
        Reruns::Yes(evidence) => unknown(evidence.span, Undecided::Conditional),
        answer => answer,
    }
}

/// The combination of answers in evaluation order: the first `Yes`; else the first `Unknown`;
/// else `No`, as settled as the least settled.
fn combine(answers: impl IntoIterator<Item = Reruns>) -> Reruns {
    let mut unknown = None;
    let mut settled = Settled::Constant;
    for answer in answers {
        match answer {
            Reruns::Yes(_) => return answer,
            Reruns::Unknown(_) => {
                unknown.get_or_insert(answer);
            }
            Reruns::No(how) => settled = settled.min(how),
        }
    }
    unknown.unwrap_or(Reruns::No(settled))
}

fn unknown(span: Span, kind: Undecided) -> Reruns {
    Reruns::Unknown(Why { span, kind })
}

/// `expression` without parentheses and TypeScript wrappers: what the runtime evaluates.
fn strip<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSInstantiationExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// `props.a.b`, `user().a.b`: the base a chain of plain static members starts at (an
/// identifier or a call, through nothing else) and the first member's name. `None` when a link
/// is optional or not a static member, or the base is anything else. Iterative: the one walk
/// of such a chain the rules share (`solid/reactivity`, `solid/no-destructure`).
pub fn static_chain<'b, 'a>(
    member: &'b StaticMemberExpression<'a>,
) -> Option<(&'b Expression<'a>, &'b str)> {
    if member.optional {
        return None;
    }
    let mut first = member.property.name.as_str();
    let mut object = &member.object;
    loop {
        match object {
            Expression::StaticMemberExpression(inner) if !inner.optional => {
                first = inner.property.name.as_str();
                object = &inner.object;
            }
            Expression::Identifier(_) | Expression::CallExpression(_) => {
                return Some((object, first));
            }
            _ => return None,
        }
    }
}

/// One link of a member chain: its object, and its computed key.
fn link<'b, 'a>(
    expression: &'b Expression<'a>,
) -> Option<(&'b Expression<'a>, Option<&'b Expression<'a>>)> {
    match expression {
        Expression::StaticMemberExpression(member) => Some((&member.object, None)),
        Expression::ComputedMemberExpression(member) => {
            Some((&member.object, Some(&member.expression)))
        }
        Expression::PrivateFieldExpression(member) => Some((&member.object, None)),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(member) => Some((&member.object, None)),
            ChainElement::ComputedMemberExpression(member) => {
                Some((&member.object, Some(&member.expression)))
            }
            ChainElement::PrivateFieldExpression(member) => Some((&member.object, None)),
            _ => None,
        },
        _ => None,
    }
}

impl Evaluation {
    pub fn new() -> Evaluation {
        Evaluation::default()
    }

    /// Whether `expression` (of the module the inputs were built on) can make the tracked
    /// computation it is evaluated in run again; its value used as it is (not converted). Kept
    /// by node, with every part's answer.
    pub fn of(&self, inputs: &Inputs<'_>, expression: &Expression<'_>) -> Reruns {
        let key = (expression.node_id(), false);
        if let Some(answer) = self.answers.borrow().get(&key) {
            return *answer;
        }
        let mut walk = Walk {
            inputs,
            answers: &mut self.answers.borrow_mut(),
        };
        walk.run(expression)
    }
}

struct Walk<'w, 'f> {
    inputs: &'w Inputs<'f>,
    answers: &'w mut FxHashMap<(NodeId, bool), Reruns>,
}

impl Walk<'_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.inputs
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    fn global(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier.reference_id.get().is_some_and(|reference| {
            self.inputs
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_none()
        })
    }

    fn value(&self, expression: &Expression<'_>) -> Value {
        self.inputs.values.of(self.inputs.scoping, expression)
    }

    /// Whether `symbol` is closed data no code writes.
    fn closed(&self, symbol: SymbolId) -> Option<bool> {
        match self.inputs.calls.data(symbol) {
            Data::Closed(closed) => Some(!closed.written),
            _ => None,
        }
    }

    fn run<'e, 'a>(&mut self, root: &'e Expression<'a>) -> Reruns {
        let mut work: Vec<Step<'e, 'a>> = vec![Step::Enter(root, false)];
        let mut done: Vec<Reruns> = Vec::new();
        while let Some(step) = work.pop() {
            match step {
                Step::Enter(expression, converted) => {
                    solid_kernel::work::tick();
                    let key = (expression.node_id(), converted);
                    if let Some(answer) = self.answers.get(&key) {
                        done.push(*answer);
                        continue;
                    }
                    self.enter(expression, converted, &mut work, &mut done);
                }
                Step::Exit {
                    keep,
                    children,
                    conditional: from,
                    own,
                } => {
                    let at = done.len() - children;
                    let parts = done.drain(at..).enumerate().map(|(index, answer)| {
                        if index >= from {
                            conditional(answer)
                        } else {
                            answer
                        }
                    });
                    let answer = combine(parts.chain(own));
                    for key in keep {
                        self.answers.insert(key, answer);
                    }
                    done.push(answer);
                }
            }
        }
        done.pop()
            .unwrap_or_else(|| unknown(root.span(), Undecided::Other))
    }

    /// Schedules `expression`'s parts, or answers a leaf.
    fn enter<'e, 'a>(
        &mut self,
        expression: &'e Expression<'a>,
        converted: bool,
        work: &mut Vec<Step<'e, 'a>>,
        done: &mut Vec<Reruns>,
    ) {
        let outer = (expression.node_id(), converted);
        let stripped = strip(expression);
        let mut keep = vec![outer];
        if !std::ptr::eq(stripped, expression) {
            keep.push((stripped.node_id(), converted));
        }
        let span = stripped.span();
        // Children in evaluation order, each with its position.
        let mut children: Vec<(&'e Expression<'a>, bool)> = Vec::new();
        let mut conditional_from = usize::MAX;
        let own: Option<Reruns> = match stripped {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_) => {
                return self.leaf(&keep, Reruns::No(Settled::Constant), done);
            }
            Expression::Identifier(identifier) => {
                let answer = self.identifier(identifier, converted);
                return self.leaf(&keep, answer, done);
            }
            Expression::TemplateLiteral(template) => {
                children.extend(template.expressions.iter().map(|part| (part, true)));
                None
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::Typeof
                    if matches!(strip(&unary.argument), Expression::Identifier(_)) =>
                {
                    // `typeof x` reads `x` as a whole (no conversion); a global's type is
                    // whether it exists.
                    let Expression::Identifier(identifier) = strip(&unary.argument) else {
                        unreachable!()
                    };
                    let answer = if self.global(identifier) {
                        Reruns::No(Settled::Constant)
                    } else {
                        self.identifier(identifier, false)
                    };
                    return self.leaf(&keep, answer, done);
                }
                UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void => {
                    children.push((&unary.argument, false));
                    None
                }
                UnaryOperator::Delete => {
                    children.push((&unary.argument, false));
                    Some(unknown(span, Undecided::Other))
                }
                _ => {
                    children.push((&unary.argument, true));
                    None
                }
            },
            Expression::BinaryExpression(binary) => {
                let null =
                    |side: &Expression<'_>| matches!(strip(side), Expression::NullLiteral(_));
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {
                        children.push((&binary.left, false));
                        children.push((&binary.right, false));
                        None
                    }
                    BinaryOperator::Equality | BinaryOperator::Inequality
                        if null(&binary.left) || null(&binary.right) =>
                    {
                        children.push((&binary.left, false));
                        children.push((&binary.right, false));
                        None
                    }
                    BinaryOperator::In => {
                        children.push((&binary.left, true));
                        children.push((&binary.right, false));
                        // A `has` trap (a store, props) is a tracked read.
                        let decided = match strip(&binary.right) {
                            Expression::Identifier(identifier) => self
                                .symbol(identifier)
                                .is_some_and(|symbol| self.closed(symbol).is_some()),
                            _ => false,
                        };
                        (!decided).then(|| unknown(span, Undecided::Other))
                    }
                    BinaryOperator::Instanceof => {
                        children.push((&binary.left, false));
                        children.push((&binary.right, false));
                        Some(unknown(span, Undecided::Other))
                    }
                    _ => {
                        children.push((&binary.left, true));
                        children.push((&binary.right, true));
                        None
                    }
                }
            }
            Expression::LogicalExpression(logical) => {
                // The left operand is the result when `&&` finds it falsy (a primitive, never
                // converted with user code), when `||` finds it truthy, when `??` finds it not
                // nullish.
                let left_converted = converted && logical.operator != LogicalOperator::And;
                children.push((&logical.left, left_converted));
                let left = self.value(&logical.left);
                let skipped = match logical.operator {
                    LogicalOperator::And => left.truthy() == Some(false),
                    LogicalOperator::Or => left.truthy() == Some(true),
                    LogicalOperator::Coalesce => left
                        .candidates()
                        .is_some_and(|values| values.iter().all(|value| !value.nullish())),
                };
                if !skipped {
                    // Decided by the left operand at run time: taken only when the constants
                    // say so (`Some(true)` for `&&`).
                    let taken = match logical.operator {
                        LogicalOperator::And => left.truthy() == Some(true),
                        LogicalOperator::Or => left.truthy() == Some(false),
                        LogicalOperator::Coalesce => left
                            .candidates()
                            .is_some_and(|values| values.iter().all(|value| value.nullish())),
                    };
                    if !taken {
                        conditional_from = children.len();
                    }
                    children.push((&logical.right, converted));
                }
                None
            }
            Expression::ConditionalExpression(conditional) => {
                children.push((&conditional.test, false));
                match self.value(&conditional.test).truthy() {
                    Some(true) => children.push((&conditional.consequent, converted)),
                    Some(false) => children.push((&conditional.alternate, converted)),
                    None => {
                        conditional_from = children.len();
                        children.push((&conditional.consequent, converted));
                        children.push((&conditional.alternate, converted));
                    }
                }
                None
            }
            Expression::SequenceExpression(sequence) => {
                let last = sequence.expressions.len().saturating_sub(1);
                for (index, part) in sequence.expressions.iter().enumerate() {
                    children.push((part, converted && index == last));
                }
                None
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::Elision(_) => {}
                        ArrayExpressionElement::SpreadElement(spread) => {
                            children.push((&spread.argument, converted));
                            if !matches!(strip(&spread.argument), Expression::ArrayExpression(_)) {
                                // The iterator protocol of anything else (a store's is tracked).
                                children.clear();
                                return self.leaf(
                                    &keep,
                                    unknown(spread.span, Undecided::Other),
                                    done,
                                );
                            }
                        }
                        element => {
                            if let Some(element) = element.as_expression() {
                                children.push((element, converted));
                            }
                        }
                    }
                }
                None
            }
            Expression::ObjectExpression(object) => {
                let mut own = None;
                for property in &object.properties {
                    match property {
                        ObjectPropertyKind::ObjectProperty(property) => {
                            if let Some(key) = property.key.as_expression() {
                                children.push((key, true));
                            }
                            if converted
                                && property.key.static_name().is_some_and(|name| {
                                    matches!(name.as_str(), Some("toString" | "valueOf"))
                                })
                            {
                                own.get_or_insert(unknown(property.span, Undecided::Converted));
                            }
                            children.push((&property.value, false));
                        }
                        ObjectPropertyKind::MethodProperty(method) => {
                            if let Some(key) = method.key.as_expression() {
                                children.push((key, true));
                            }
                            if converted {
                                own.get_or_insert(unknown(method.span, Undecided::Converted));
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            // Copying runs the source's getters (a store's, the props').
                            let closed = match strip(&spread.argument) {
                                Expression::ObjectExpression(_) => true,
                                Expression::Identifier(identifier) => self
                                    .symbol(identifier)
                                    .is_some_and(|symbol| self.closed(symbol).is_some()),
                                _ => false,
                            };
                            children.push((&spread.argument, false));
                            if !closed {
                                own.get_or_insert(unknown(spread.span, Undecided::Other));
                            }
                        }
                    }
                }
                own
            }
            Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_) => {
                if let Expression::ChainExpression(chain) = stripped
                    && let ChainElement::CallExpression(call) = &chain.expression
                {
                    self.call(call, converted, &mut children)
                } else {
                    self.member(stripped, converted, &mut keep, &mut children)
                }
            }
            Expression::CallExpression(call) => self.call(call, converted, &mut children),
            Expression::AssignmentExpression(assignment) => {
                children.push((&assignment.right, converted));
                Some(unknown(span, Undecided::Other))
            }
            Expression::JSXElement(_) | Expression::JSXFragment(_) => {
                return self.leaf(&keep, unknown(span, Undecided::Jsx), done);
            }
            Expression::ClassExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::NewExpression(_)
            | Expression::TaggedTemplateExpression(_)
            | Expression::ImportExpression(_)
            | Expression::AwaitExpression(_)
            | Expression::YieldExpression(_)
            | Expression::ThisExpression(_)
            | Expression::Super(_)
            | Expression::ImportMeta(_)
            | Expression::NewTarget(_)
            | Expression::PrivateInExpression(_)
            | Expression::V8IntrinsicExpression(_) => {
                return self.leaf(&keep, unknown(span, Undecided::Other), done);
            }
            Expression::ParenthesizedExpression(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSInstantiationExpression(_) => unreachable!("stripped"),
        };
        work.push(Step::Exit {
            keep,
            children: children.len(),
            conditional: conditional_from,
            own,
        });
        for (child, converted) in children.into_iter().rev() {
            work.push(Step::Enter(child, converted));
        }
    }

    /// Answers a leaf (and keeps the answer for its node).
    fn leaf(&mut self, keep: &[(NodeId, bool)], answer: Reruns, done: &mut Vec<Reruns>) {
        for key in keep {
            self.answers.insert(*key, answer);
        }
        done.push(answer);
    }

    /// A binding (or global) read as a whole value.
    fn identifier(&self, identifier: &IdentifierReference<'_>, converted: bool) -> Reruns {
        let span = identifier.span;
        let Some(reference) = identifier.reference_id.get() else {
            return unknown(span, Undecided::Other);
        };
        let Some(symbol) = self.inputs.scoping.get_reference(reference).symbol_id() else {
            return if matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity") {
                Reruns::No(Settled::Constant)
            } else {
                unknown(span, Undecided::Global)
            };
        };
        let inputs = self.inputs;
        if inputs.imports.from_solid(symbol) {
            return Reruns::No(Settled::Constant);
        }
        let known = matches!(
            inputs.values.binding(symbol),
            Some(Value::Known(_) | Value::OneOf(_))
        );
        if known || inputs.origins.constant(symbol) {
            return Reruns::No(Settled::Constant);
        }
        if let Some(unwritten) = self.closed(symbol) {
            return Reruns::No(if unwritten {
                Settled::Constant
            } else {
                Settled::Snapshot
            });
        }
        if inputs.calls.opaque() {
            // `with` may resolve the name to an object's getter; nothing else is proven.
            return unknown(span, Undecided::Opaque);
        }
        if inputs.imports.kind(symbol) == Some(ImportKind::Asset) {
            return Reruns::No(Settled::Snapshot);
        }
        if converted && inputs.calls.bound(symbol).is_none() {
            // Its value may be an object whose conversion runs user code.
            return unknown(span, Undecided::Converted);
        }
        Reruns::No(Settled::Snapshot)
    }

    /// A member chain from its outermost link: its root, its computed keys (converted to
    /// property keys), the read itself.
    fn member<'e, 'a>(
        &self,
        outermost: &'e Expression<'a>,
        converted: bool,
        keep: &mut Vec<(NodeId, bool)>,
        children: &mut Vec<(&'e Expression<'a>, bool)>,
    ) -> Option<Reruns> {
        let span = outermost.span();
        let mut keys: Vec<&'e Expression<'a>> = Vec::new();
        let mut expression = outermost;
        let root = loop {
            let Some((object, key)) = link(expression) else {
                break expression;
            };
            keys.extend(key);
            let object = strip(object);
            if link(object).is_some() {
                // An inner link: the same read of the same root (passed through: it is the
                // object of the next link).
                keep.push((object.node_id(), false));
            }
            expression = object;
        };
        if let Expression::Identifier(identifier) = root
            && let Some(symbol) = self.symbol(identifier)
        {
            children.extend(keys.into_iter().rev().map(|key| (key, true)));
            let inputs = self.inputs;
            return match inputs.calls.data(symbol) {
                Data::Closed(closed) => Some(Reruns::No(if closed.written {
                    Settled::Snapshot
                } else {
                    Settled::Constant
                })),
                Data::Open(kind) => Some(Reruns::Yes(Evidence {
                    span: Span::new(identifier.span.start, span.end),
                    kind,
                    symbol,
                })),
                Data::Unknown(_) => {
                    if inputs.imports.from_solid(symbol) {
                        // A namespace's member (`S.isServer`): an export of Solid.
                        Some(Reruns::No(Settled::Constant))
                    } else if self.length(outermost) {
                        Some(Reruns::No(Settled::Constant))
                    } else {
                        Some(unknown(span, Undecided::Member))
                    }
                }
            };
        }
        // Any other root is evaluated first.
        children.push((root, false));
        children.extend(keys.into_iter().rev().map(|key| (key, true)));
        if self.length(outermost) {
            return None;
        }
        let _ = converted;
        Some(unknown(span, Undecided::Member))
    }

    /// Whether `member` is a `.length` the constants know (a string's).
    fn length(&self, member: &Expression<'_>) -> bool {
        matches!(member, Expression::StaticMemberExpression(read) if read.property.name == "length")
            && matches!(self.value(member), Value::Known(_) | Value::OneOf(_))
    }

    /// A call: a tracked accessor's, a proven `untrack`, a conversion of the globals, `.join`
    /// or `.filter(Boolean)` of an array literal, `.trim()` of a known string; anything else
    /// is not decided.
    fn call<'e, 'a>(
        &self,
        call: &'e CallExpression<'a>,
        converted: bool,
        children: &mut Vec<(&'e Expression<'a>, bool)>,
    ) -> Option<Reruns> {
        let span = call.span;
        let arguments = |children: &mut Vec<(&'e Expression<'a>, bool)>, converted: bool| {
            for argument in &call.arguments {
                match argument {
                    Argument::SpreadElement(spread) => children.push((&spread.argument, false)),
                    argument => {
                        if let Some(argument) = argument.as_expression() {
                            children.push((argument, converted));
                        }
                    }
                }
            }
        };
        let spread = call
            .arguments
            .iter()
            .any(|argument| matches!(argument, Argument::SpreadElement(_)));
        match strip(&call.callee) {
            Expression::Identifier(callee) => {
                let Some(symbol) = self.symbol(callee) else {
                    let conversion = match callee.name.as_str() {
                        "String" | "Number" => Some(true),
                        "Boolean" => Some(false),
                        _ => None,
                    };
                    if let Some(conversion) = conversion
                        && !spread
                        && self.global(callee)
                    {
                        arguments(children, conversion);
                        return None;
                    }
                    arguments(children, false);
                    return Some(unknown(span, Undecided::Call));
                };
                if let Some(kind @ (Tracked::Accessor | Tracked::Memo)) =
                    self.inputs.calls.tracked(symbol)
                {
                    arguments(children, false);
                    return Some(Reruns::Yes(Evidence { span, kind, symbol }));
                }
                if self
                    .inputs
                    .calls
                    .primitive(call.node_id())
                    .is_some_and(|primitive| {
                        primitive.proven && primitive.primitive == SolidPrimitive::Untrack
                    })
                {
                    // What the callback reads is untracked; what it returns is read once.
                    arguments(children, false);
                    return Some(Reruns::No(Settled::Snapshot));
                }
                arguments(children, false);
                Some(unknown(span, Undecided::Call))
            }
            Expression::StaticMemberExpression(member) if !member.optional && !spread => {
                let receiver = strip(&member.object);
                match member.property.name.as_str() {
                    // `join` converts each item but `null` and `undefined`; its separator too.
                    "join" if self.array_literal(receiver) => {
                        children.push((receiver, true));
                        arguments(children, true);
                        None
                    }
                    "filter" if self.array_literal(receiver) && self.boolean_filter(call) => {
                        children.push((receiver, converted));
                        None
                    }
                    "trim" | "trimStart" | "trimEnd"
                        if call.arguments.is_empty()
                            && self.value(receiver).candidates().is_some_and(|values| {
                                values.iter().all(|value| value.as_str().is_some())
                            }) =>
                    {
                        children.push((receiver, false));
                        None
                    }
                    _ => {
                        children.push((&member.object, false));
                        arguments(children, false);
                        Some(unknown(span, Undecided::Call))
                    }
                }
            }
            callee => {
                // The callee's own evaluation (a member chain's root reads) comes first.
                match callee {
                    Expression::StaticMemberExpression(member) => {
                        children.push((&member.object, false))
                    }
                    Expression::ComputedMemberExpression(member) => {
                        children.push((&member.object, false));
                        children.push((&member.expression, true));
                    }
                    callee => children.push((callee, false)),
                }
                arguments(children, false);
                Some(unknown(span, Undecided::Call))
            }
        }
    }

    /// An array literal, or `.filter(Boolean)` of one (what `.join` may print).
    fn array_literal(&self, receiver: &Expression<'_>) -> bool {
        let mut receiver = strip(receiver);
        loop {
            match receiver {
                Expression::ArrayExpression(_) => return true,
                Expression::CallExpression(call) => match strip(&call.callee) {
                    Expression::StaticMemberExpression(member)
                        if !member.optional
                            && member.property.name == "filter"
                            && self.boolean_filter(call) =>
                    {
                        receiver = strip(&member.object);
                    }
                    _ => return false,
                },
                _ => return false,
            }
        }
    }

    /// `….filter(Boolean)` with the unshadowed global.
    fn boolean_filter(&self, call: &CallExpression<'_>) -> bool {
        matches!(call.arguments.as_slice(), [Argument::Identifier(boolean)]
            if boolean.name == "Boolean" && self.global(boolean))
            && !call.optional
    }
}
