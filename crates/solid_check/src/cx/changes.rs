//! Effective change (fact M1): [`CheckCx::changes`] and [`CheckCx::unchanging`].
//!
//! Question: can a plain signal (a proven `createSignal` given a value, its setter used)
//! change, by a write that runs and writes another value? Answer: [`Calls::changes`]' answer,
//! `Changes::NotShown(Unshown::Ineffective)` where [`Calls::ineffective`] rules out every use
//! of the setter, a silent answer (never `Changes::Never`: nothing is granted on it, no branch
//! folded by it). A setter use is ruled out when:
//!
//! - it may not run (the call graph, as for `Never::Inert`), or it is proven dead in both
//!   builds ([`CheckCx::dead`], D0–D4: a branch the constants never take, after a certain
//!   throw, a literal `<Show when={false}>`'s children, a slot a local component never reads,
//!   an empty array's callback) where the signal's creation is not (a component nothing
//!   renders is dead whole: its signal and its reads with it, and the rule's own reach decides
//!   it, not this fact);
//! - it is a direct call that writes the value held: the initial literal (or a run of literal
//!   writes netting to it, as for `Never::Inert`, #166), or, for a signal given one value and
//!   no options (Solid's default `equals`, `===`), the signal's own read (`set(s())`: the
//!   committed value, which a write of it leaves as it is) or an identity updater
//!   (`set((p) => p)`). Such a write leaves the value as it is; it may still notify (a `NaN`
//!   seed: `NaN !== NaN`), and what re-runs then reads the same `NaN`, so no reader of this
//!   fact sees a change.
//!
//! A use kept (passed on, exported, aliased, given anything else) still shows a change: that
//! whatever it is handed to calls it with another value is the premise. Whether the event that
//! would run a handler is delivered (a `disabled` element, a listener that stops it, an element
//! never mounted) is not asked here. A write before the read in the same run is no exception:
//! Solid 2.0.4 stages the write, the read returns the committed value, and the flush commits
//! the new one (`if ((setS(true), s()))` reads `false`, then `s` changes: it goes stale).
//!
//! Only a reader whose subject is the source itself reads it: a part every leaf of which is
//! invariant or such a read (`Slots::never`, [`CheckCx::unchanging`]: `components-return-once`'s
//! test, `reactivity`'s snapshot, `prefer-structured-class`'s value), and `reactivity`'s
//! after-await read of one signal. The evaluation fact, the memos and the premise-free re-runs
//! keep [`Calls::changes`]: they summarise a part by its first changing read, and a read ruled
//! out there would hide another beside or behind it (`a() || m()`, a memo's `a() ? b() : 0`:
//! #166). A store's setter call dead in both builds writes no path ([`CheckCx::stores`]).
//!
//! Cost: nothing until asked; on the first ask, one walk of the module for the same-value
//! writes (only where such a signal's setter is called), then [`CheckCx::dead`] for each
//! setter use left (built once). Constant time after.

use std::cell::OnceCell;

use oxc_ast::ast::{Argument, BindingPattern, CallExpression, Expression, Program};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{Calls, Changes, SolidPrimitive, Unshown, UseKind};
use solid_semantic::host::Build;

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    ineffective: OnceCell<FxHashSet<SymbolId>>,
    /// Where each signal and store is created, by accessor or store.
    created: OnceCell<FxHashMap<SymbolId, Span>>,
}

impl CheckCx<'_, '_> {
    /// Whether the plain signal `symbol` can change by a write that runs and writes another
    /// value (see the module documentation): [`Calls::changes`], narrowed by fact M1 to
    /// `NotShown(Unshown::Ineffective)`. For a reader whose subject is that one source.
    pub fn changes(&self, symbol: SymbolId) -> Changes {
        let calls = self.calls();
        let changes = calls.changes(symbol);
        if calls.may_be_inert(symbol) && self.ineffective().contains(&symbol) {
            return Changes::NotShown(Unshown::Ineffective);
        }
        changes
    }

    /// Whether the plain signal `getter` never changes: [`Calls::never`], or no write of it is
    /// effective (fact M1). For [`solid_semantic::evaluation::Unchanging::holds_by`]: a part
    /// every leaf of which never changes.
    pub fn unchanging(&self, getter: SymbolId) -> bool {
        self.calls().never(getter).is_some()
            || (self.calls().may_be_inert(getter) && self.ineffective().contains(&getter))
    }

    /// Whether the use of `source`'s setter at `span` is proven dead in both builds where the
    /// source's creation is not (in a component nothing renders, both are, and nothing is
    /// shown of either: the rule's own reach decides it, not this fact).
    pub(crate) fn dead_write(&self, source: SymbolId, span: Span) -> bool {
        let created = self.shared.changes.created.get_or_init(|| {
            self.calls()
                .primitive_calls()
                .filter_map(|(_, call)| Some((call.getter?, call.span)))
                .collect()
        });
        created.get(&source).is_some_and(|&created| {
            [Build::Client, Build::Server]
                .into_iter()
                .all(|build| self.dead(span, build) && !self.dead(created, build))
        })
    }

    /// [`Calls::ineffective`] with this module's ruled-out uses, built once.
    fn ineffective(&self) -> &FxHashSet<SymbolId> {
        self.shared.changes.ineffective.get_or_init(|| {
            let calls = self.calls();
            let same = Same::find(&self.module.program, &self.facts.scoping, calls);
            calls.ineffective(&|getter, used| {
                (matches!(used.kind, UseKind::Call { .. }) && same.contains(&used.span.start))
                    || self.dead_write(getter, used.span)
            })
        })
    }
}

/// The calls of a plain signal's setter that write the value held: its own accessor's read
/// (`set(s())`) or an identity updater (`set((p) => p)`), by their callee's start.
struct Same<'s> {
    scoping: &'s Scoping,
    /// Each plain signal's setter, to its accessor.
    setters: FxHashMap<SymbolId, SymbolId>,
    found: FxHashSet<u32>,
}

impl Same<'_> {
    fn find(program: &Program<'_>, scoping: &Scoping, calls: &Calls) -> FxHashSet<u32> {
        let setters: FxHashMap<SymbolId, SymbolId> = calls
            .primitive_calls()
            .filter(|(_, call)| {
                call.proven
                    && call.primitive == SolidPrimitive::CreateSignal
                    && call.value_first
                    && call.arity == Some(1)
            })
            .filter_map(|(_, call)| Some((call.setter?, call.getter?)))
            .filter(|(setter, _)| !calls.uses(*setter).is_empty())
            .collect();
        if setters.is_empty() || calls.opaque() {
            return FxHashSet::default();
        }
        let mut same = Same {
            scoping,
            setters,
            found: FxHashSet::default(),
        };
        same.visit_program(program);
        same.found
    }

    fn symbol(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = expression.get_inner_expression() else {
            return None;
        };
        self.scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    /// `argument` writes what `getter`'s signal holds: `getter()` (no argument, no `?.`), or
    /// an arrow (not `async`) of one plain parameter whose expression body is that parameter.
    fn writes_held(&self, argument: &Argument<'_>, getter: SymbolId) -> bool {
        match argument
            .as_expression()
            .map(Expression::get_inner_expression)
        {
            Some(Expression::CallExpression(read)) => {
                !read.optional
                    && read.arguments.is_empty()
                    && self.symbol(&read.callee) == Some(getter)
            }
            Some(Expression::ArrowFunctionExpression(arrow)) => {
                let [parameter] = arrow.params.items.as_slice() else {
                    return false;
                };
                let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
                    return false;
                };
                !arrow.r#async
                    && arrow.params.rest.is_none()
                    && parameter.initializer.is_none()
                    && binding.symbol_id.get().is_some_and(|parameter| {
                        arrow
                            .get_expression()
                            .is_some_and(|body| self.symbol(body) == Some(parameter))
                    })
            }
            _ => false,
        }
    }
}

impl<'a> Visit<'a> for Same<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Expression::Identifier(callee) = call.callee.get_inner_expression()
            && let Some(setter) = self.symbol(&call.callee)
            && let Some(&getter) = self.setters.get(&setter)
            && let [argument] = call.arguments.as_slice()
            && !call.optional
            && self.writes_held(argument, getter)
        {
            self.found.insert(callee.span.start);
        }
        walk::walk_call_expression(self, call);
    }
}
