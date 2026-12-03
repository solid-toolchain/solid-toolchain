//! Expression evaluation (FACTS2 E, `solid_semantic::evaluation`): [`CheckCx::evaluation`] and
//! [`CheckCx::reruns`].
//!
//! Question: can an expression in a tracked position make it run again? Answer:
//! `Reruns::{Yes(evidence), No(settled), Unknown(why)}`. Confident core: the module
//! documentation of `solid_semantic::evaluation` (`Yes` only from a proven accessor's or memo's
//! call, or a member read of a proven store or of a rendered component's props; `No` only when
//! every leaf is a literal, a binding read as a whole, closed data, a Solid import or the
//! realm's constants). It reads the call graph ([`CheckCx::calls`], closed data included), the
//! constants ([`CheckCx::values`]), the origins and the imports; above the depth gate the call
//! graph is opaque and every answer is `Unknown`.

use std::cell::OnceCell;

use oxc_ast::ast::Expression;
use solid_semantic::evaluation::{Evaluation, Inputs, Reruns};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Evaluation>;

impl CheckCx<'_, '_> {
    /// The evaluation fact's answers, kept by node, built on first use.
    pub fn evaluation(&self) -> &Evaluation {
        self.shared.evaluation.get_or_init(Evaluation::new)
    }

    /// Whether `expression`, in a tracked position, can make it run again
    /// ([`solid_semantic::evaluation::Reruns`]), kept by node.
    pub fn reruns(&self, expression: &Expression<'_>) -> Reruns {
        let inputs = Inputs {
            scoping: &self.facts.scoping,
            calls: self.calls(),
            values: self.values(),
            origins: self.origins(),
            imports: self.imports(),
        };
        self.evaluation().of(&inputs, expression)
    }
}
