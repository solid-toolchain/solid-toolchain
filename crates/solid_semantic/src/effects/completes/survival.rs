//! Survival after creation, in the client build (fact M6, piece P2): [`Oracle::after`] and
//! [`Completion::delivers`], which `crate::executes::Executes::survives` composes along every
//! site that may run the template's function.
//!
//! **Question.** Once a native template is created (`executes` at its tag, P1 for its parts),
//! does its owner stay alive, so that a change computes its effect again?
//!
//! **Why.** A throw after the template, before the render that created it returns, disposes
//! it (#277): `[<div class={…} />, <Boom />]` computes the class once and never again; so do
//! a statement after the template that throws, a later part of the parent's template, a
//! `finally` that throws. A visible `<Errored>` or `try` changes nothing: completion is
//! required either way, so neither is read.
//!
//! **Answer.** `None` where it is proven, the first step found that may not complete
//! otherwise (an empty span with [`Kind::Unlisted`] where nothing is known). Proven when:
//!
//! - every step of the function holding the template evaluated from the start of the JSX
//!   holding it (the outermost element or fragment: a native template's attributes are
//!   computed after its inserts, whatever their order in the source), the template's own parts
//!   aside (P1's), completes by F1's list ([`Oracle::abrupt`]), a `return` being how the
//!   function completes; a binding of an enclosing function counts as uninitialized (the proof
//!   is not tied to one chain);
//! - what the function returns is a value the renderer takes without running code of the
//!   module's ([`Completion::delivers`]): a primitive literal, `undefined`, a template
//!   literal, a JSX element (a native element's node; a component element's value is the
//!   component's, and a component element after the site is itself a step F1 proves only
//!   where that value is one too: P3a's `Hazard::Component`), a `const` holding a native element, and `?:`, `&&`, `||`, `??` and sequences
//!   over those. An array, a fragment, a function, an object: not proven (an insert walks the
//!   array, calls the function, reads `nodeType`);
//! - recursively, for every site that may run the function (all of them: a component rendered
//!   twice survives only where both renders do), the same of the function holding the site,
//!   from the start of the JSX holding the site, the site's own step (its component tag, its
//!   call) and what it evaluates first aside (`executes`' question), up to an entry: the
//!   module, or an exported component (the importer that renders it is the lifetime premise).
//!   Only a direct call and a component tag are followed, outside a component's props or
//!   children and the places the renderer defers; a function that escapes otherwise, an
//!   `async` function or a generator, a cycle, a compute function or any other callback:
//!   not proven.
//!
//! - both halves of every effect the module's proven steps may create (`createEffect(fn,
//!   effect)`, which F1 proves at creation: its effect half runs at the flush, its compute
//!   half's throw goes to the error handler) are proven to return, the effect half no cleanup
//!   ([`Oracle::effects`]): a throw there disposes the template too, or reaches an unseen
//!   `<Errored>`. [`Oracle::effects`] checks every such effect in the module, those of
//!   unrelated components too, since an unseen `<Errored>` may catch any compute half: more
//!   conservative than the importer-sibling premise needs.
//!
//! **Premises.** The lifetime premise: an exported component's importer, and what renders it,
//! keeps it mounted (an unseen parent's unmount is not this module's). The rest is F1's.
//!
//! **Cost.** A question scans the steps of each function on the way once, from a binary
//! search; each function's callers are judged once per `executes`.

use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_syntax::{operator::AssignmentOperator, reference::ReferenceId, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use super::super::{Ask, Kind, Oracle, Runs};
use super::{Completion, Items, within};
use crate::calls::FnId;

/// What a `return` hands the caller ([`Completion::delivers`]).
#[derive(Clone, Copy, Debug)]
pub(super) enum Value {
    Safe,
    Unsafe,
    /// A binding's value: safe where every value written to it is ([`Outputs::safe`]).
    Binding(SymbolId),
}

/// What the walk records for P2.
#[derive(Default)]
pub(super) struct Outputs {
    /// What each function's `return`s (an arrow's expression body) hand its caller.
    returns: FxHashMap<FnId, Vec<Value>>,
    /// The values each variable declared by a plain identifier is initialized with (`Safe` for
    /// none: `undefined`), and those a plain `=` writes, by the write's reference.
    declared: FxHashMap<SymbolId, Vec<Value>>,
    assigned: FxHashMap<ReferenceId, Value>,
    /// The bindings a `for … in`/`for … of` head declares (written by the loop).
    heads: FxHashSet<SymbolId>,
    /// The bindings whose every write is a [`Value::Safe`] value, every write of theirs one
    /// the walk saw ([`Items::bindings`]).
    safe: FxHashSet<SymbolId>,
    /// A native element's child expression container holding a plain binding, by its span.
    inserts: FxHashMap<Span, SymbolId>,
    /// Every JSX element and fragment (the outermost only, in source order, once the walk ends).
    pub(super) jsx: Vec<Span>,
    /// The start of each component element, by its tag's start.
    pub(super) tags: FxHashMap<u32, u32>,
}

impl Items<'_> {
    /// Records what the current function's `return` (or expression body) `value` hands the
    /// caller.
    pub(super) fn returned(&mut self, value: Option<&Expression<'_>>) {
        let Some(Some(function)) = self.stack.last().copied() else {
            return;
        };
        let mut leaves = Vec::new();
        match value {
            Some(value) => self.leaves(value, &mut leaves),
            None => leaves.push(Value::Safe),
        }
        self.record
            .outputs
            .returns
            .entry(function)
            .or_default()
            .extend(leaves);
    }

    /// Records the value the declarator `declarator` initializes a plain identifier with.
    pub(super) fn declared(&mut self, declarator: &VariableDeclarator<'_>) {
        if let BindingPattern::BindingIdentifier(identifier) = &declarator.id
            && let Some(symbol) = identifier.symbol_id.get()
        {
            let value = declarator
                .init
                .as_ref()
                .map_or(Value::Safe, |init| self.value(init));
            self.record
                .outputs
                .declared
                .entry(symbol)
                .or_default()
                .push(value);
        }
    }

    /// Records the value a plain `=` to an identifier writes.
    pub(super) fn assigned(&mut self, assignment: &AssignmentExpression<'_>) {
        if assignment.operator == AssignmentOperator::Assign
            && let AssignmentTarget::AssignmentTargetIdentifier(identifier) = &assignment.left
        {
            let value = self.value(&assignment.right);
            self.record
                .outputs
                .assigned
                .insert(identifier.reference_id(), value);
        }
    }

    /// Records the bindings a `for … in`/`for … of` head `left` declares.
    pub(super) fn head(&mut self, left: &ForStatementLeft<'_>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = left {
            for declarator in &declaration.declarations {
                for identifier in declarator.id.get_binding_identifiers() {
                    if let Some(symbol) = identifier.symbol_id.get() {
                        self.record.outputs.heads.insert(symbol);
                    }
                }
            }
        }
    }

    /// Records the native element's child `container` when it holds a plain identifier.
    pub(super) fn insert(&mut self, container: &JSXExpressionContainer<'_>) {
        if let Some(Expression::Identifier(identifier)) = container.expression.as_expression()
            && let Some(symbol) = self.symbol(identifier)
        {
            self.record.outputs.inserts.insert(container.span, symbol);
        }
    }

    /// Decides [`Outputs::safe`] once the walk ends: a variable declared by plain identifiers
    /// only, outside a `for … in`/`for … of` head, every declarator's initializer and every
    /// write reference's value (a plain `=` the walk recorded: any other write is none) a
    /// [`Value::Safe`] one.
    pub(super) fn bindings(&mut self) {
        let outputs = &mut self.record.outputs;
        let scoping = self.scoping;
        let safe = outputs
            .declared
            .iter()
            .filter(|(symbol, values)| {
                solid_kernel::work::tick();
                !outputs.heads.contains(symbol)
                    && values.iter().all(|value| matches!(value, Value::Safe))
                    && scoping
                        .get_resolved_reference_ids(**symbol)
                        .iter()
                        .all(|&reference| {
                            !scoping.get_reference(reference).is_write()
                                || matches!(outputs.assigned.get(&reference), Some(Value::Safe))
                        })
            })
            .map(|(symbol, _)| *symbol)
            .collect();
        outputs.safe = safe;
    }

    /// The value `value` may be, as one: a binding among its leaves counts as unsafe (a
    /// binding's writes are judged one level deep).
    fn value(&self, value: &Expression<'_>) -> Value {
        let mut leaves = Vec::new();
        self.leaves(value, &mut leaves);
        if leaves.iter().all(|leaf| matches!(leaf, Value::Safe)) {
            Value::Safe
        } else {
            Value::Unsafe
        }
    }

    /// The values `value` may be, leaf by leaf, into `leaves`.
    fn leaves(&self, value: &Expression<'_>, leaves: &mut Vec<Value>) {
        solid_kernel::work::tick();
        match value.get_inner_expression() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::JSXElement(_) => leaves.push(Value::Safe),
            Expression::Identifier(identifier) => leaves.push(match self.symbol(identifier) {
                Some(symbol) => Value::Binding(symbol),
                None if identifier.name == "undefined" => Value::Safe,
                None => Value::Unsafe,
            }),
            Expression::ConditionalExpression(conditional) => {
                self.leaves(&conditional.consequent, leaves);
                self.leaves(&conditional.alternate, leaves);
            }
            // A falsy left operand is a primitive.
            Expression::LogicalExpression(logical) if logical.operator.is_and() => {
                self.leaves(&logical.right, leaves);
            }
            Expression::LogicalExpression(logical) => {
                self.leaves(&logical.left, leaves);
                self.leaves(&logical.right, leaves);
            }
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => self.leaves(last, leaves),
                None => leaves.push(Value::Unsafe),
            },
            _ => leaves.push(Value::Unsafe),
        }
    }
}

impl Completion {
    /// Whether every value `function` returns is one the renderer takes without running code
    /// of the module's (module documentation): an `async` function or a generator never.
    pub fn delivers(&self, function: FnId) -> bool {
        if function == FnId::MODULE {
            return true;
        }
        !self.lazy[function.index()]
            && self.outputs.returns.get(&function).is_none_or(|values| {
                values.iter().all(|value| match value {
                    Value::Safe => true,
                    Value::Unsafe => false,
                    Value::Binding(symbol) => self.outputs.safe.contains(symbol),
                })
            })
    }

    /// Whether `item` is a native element's insert of a binding whose every value is one the
    /// renderer takes as is ([`Outputs::safe`]): F1 does not prove it, this fact does (the
    /// binding's read is a step of its own).
    fn inserts(&self, item: &super::Item) -> bool {
        matches!(item.hazard, super::Hazard::Always(Kind::Jsx))
            && self
                .outputs
                .inserts
                .get(&item.span)
                .is_some_and(|symbol| self.outputs.safe.contains(symbol))
    }

    /// The start of the outermost JSX holding `span`, or `span`'s own start.
    pub fn jsx_start(&self, span: Span) -> u32 {
        let jsx = &self.outputs.jsx;
        if !within(jsx, span.start) {
            return span.start;
        }
        let after = jsx.partition_point(|region| region.start <= span.start);
        jsx[after - 1].start.min(span.start)
    }

    /// The component element whose tag starts at `tag`, to the end of the element.
    pub fn tag(&self, tag: u32, end: u32) -> Option<Span> {
        self.outputs
            .tags
            .get(&tag)
            .map(|&start| Span::new(start, end))
    }

    /// The span of template `index`'s root element.
    pub fn template_root(&self, index: usize) -> Span {
        self.templates.root(index)
    }
}

impl Oracle<'_> {
    /// The first `createEffect(fn, effect)` of the module, which F1 proves at creation in the
    /// client build, whose halves are not both proven to return (the effect half a value that
    /// is no cleanup: [`Completion::delivers`]): the effect half runs at the flush, after the
    /// render returned, and its throw disposes the template (`solid_equiv`'s `structured_class`
    /// probes: one class computation); the compute half's throw is caught, but handed to the
    /// error handler, which an unseen parent's `<Errored>` answers with its fallback. Only an
    /// effect a proven step creates runs so: any other creation is a step F1 does not prove.
    pub fn effects(&self, completion: &Completion, ask: Ask) -> Option<Runs> {
        let mut proving = Vec::new();
        for items in &completion.items {
            for item in items {
                solid_kernel::work::tick();
                let super::Hazard::Call(super::Callee::Primitive(super::Primitive::Effect(
                    compute,
                    effect,
                ))) = &item.hazard
                else {
                    continue;
                };
                if (self.reach)(item.span) == crate::modes::Run::Never {
                    continue;
                }
                let proven = [compute, effect].into_iter().all(|half| {
                    half.is_some_and(|half| {
                        self.prove(completion, half, ask, &mut proving)
                            .is_some_and(|proof| proof.returns())
                            && (Some(half) == *compute || completion.delivers(half))
                    })
                });
                if !proven {
                    return Some(Runs {
                        span: item.span,
                        kind: Kind::Call,
                    });
                }
            }
        }
        None
    }

    /// The first step of `function`'s own code (module documentation) evaluated from `from`
    /// that may complete abruptly in `ask`'s build, but the steps inside `inside` and the step
    /// at exactly `own`; a `return` is how it completes, and a binding of an enclosing function
    /// counts as uninitialized. Then, what it returns ([`Completion::delivers`]). An empty
    /// span with [`Kind::Unlisted`] for a function the walk did not record.
    pub fn after(
        &self,
        completion: &Completion,
        function: FnId,
        from: u32,
        inside: Span,
        own: Option<Span>,
        ask: Ask,
    ) -> Option<Runs> {
        if !completion.walked[function.index()] || completion.lazy[function.index()] {
            return Some(Runs {
                span: Span::empty(0),
                kind: Kind::Unlisted,
            });
        }
        let items = &completion.items[function.index()];
        let mut proving = Vec::new();
        let first = items.partition_point(|item| item.span.end <= from);
        for item in &items[first..] {
            solid_kernel::work::tick();
            if (item.span.start >= inside.start && item.span.end <= inside.end)
                || Some(item.span) == own
                || completion.inserts(item)
            {
                continue;
            }
            if self
                .abrupt(completion, function, item, None, ask, &mut proving)
                .unwrap_or(true)
            {
                return Some(Runs {
                    span: item.span,
                    kind: item.kind(),
                });
            }
        }
        (!completion.delivers(function)).then_some(Runs {
            span: inside,
            kind: Kind::Leaves,
        })
    }
}
