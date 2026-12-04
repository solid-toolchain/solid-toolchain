//! Context constancy (facts-gaps F5, L3; `solid_semantic::context_constancy`):
//! [`CheckCx::context_constancy`] and [`CheckCx::context_read`].
//!
//! Question: does a read of a context value at a key (`useContext(C).k`, `ctx.k` through a
//! `const` holding it, or a key destructured from it) hold the same value at every read, under
//! every provider? Answer: `ContextRead::{Constant, Unknown(why)}`, `Constant` only when the
//! context is this module's own (`const C = createContext(…)`, not exported, every reference of
//! `C` a provider tag or a `useContext(C)` argument), every provider's `value` and the default
//! are object literals holding the key as a constant (the evaluation fact,
//! [`CheckCx::reruns`]), and no value `useContext` returns is written, has a method called or
//! escapes. Built on first use, by a rule about to report (never before its cheaper checks);
//! nothing is walked when the module declares no context. The same whichever rule asks first.

use std::cell::OnceCell;

use oxc_ast::ast::Expression;
use solid_semantic::context_constancy::{ContextConstancy, ContextRead};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<ContextConstancy>;

impl CheckCx<'_, '_> {
    /// The module's contexts and the bindings holding their values, built on first use.
    pub fn context_constancy(&self) -> &ContextConstancy {
        self.shared.contexts.get_or_init(|| {
            ContextConstancy::find(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                self.imports(),
                self.solid_host(),
                &|expression| self.reruns(expression).constant(),
            )
        })
    }

    /// Whether `expression` reads a context value at a key that never changes
    /// ([`ContextConstancy::read`]).
    pub fn context_read(&self, expression: &Expression<'_>) -> ContextRead {
        self.context_constancy()
            .read(&self.facts.scoping, expression)
    }
}
