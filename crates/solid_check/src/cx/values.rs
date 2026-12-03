//! The module's folded constants (`solid_semantic::values`): [`CheckCx::values`] and
//! [`CheckCx::value`].

use std::cell::OnceCell;

use oxc_ast::ast::Expression;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::Values>;

impl CheckCx<'_, '_> {
    /// The module's constants, folded once (`solid_semantic::values`), computed on first use:
    /// what JavaScript computes for an expression at compile time ([`solid_semantic::Value`]:
    /// `Known`, `OneOf`, `Dynamic` with its source, or `Unknown`), in the confident core the
    /// module documents. Imports are `Dynamic` (no host passes constants from the module
    /// summaries yet), and an opaque module (`eval`, a classic script) answers `Unknown`. So
    /// does a module deeper than [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH), as for
    /// [`CheckCx::render`], with the reason [`CheckCx::depth`]: the constants' walk recurses on
    /// the tree, and a rule asks from inside the check's own walk, as deep as the node it checks.
    pub fn values(&self) -> &solid_semantic::Values {
        self.shared.values.get_or_init(|| {
            if self.depth().is_err() {
                return solid_semantic::Values::unknown();
            }
            solid_semantic::Values::find(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                None,
            )
        })
    }

    /// The value of `expression` ([`CheckCx::values`]), kept by node.
    pub fn value(&self, expression: &Expression<'_>) -> solid_semantic::Value {
        self.values().of(&self.facts.scoping, expression)
    }
}
