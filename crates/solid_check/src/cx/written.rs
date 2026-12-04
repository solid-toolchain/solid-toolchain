//! Text the program writes (`solid_semantic::written`): [`CheckCx::written`].
//!
//! Question: can an expression produce a string that is not a constant written in the program?
//! Answer: `Written::{Constant, Dynamic { span, source }, Unknown}`, from the constants' result
//! leaves ([`CheckCx::values`]) and closed data ([`CheckCx::calls`], `Calls::data`). Confident
//! core: the module documentation of `solid_semantic::written` (`Constant` only when every leaf
//! is known to the constants, can be the result only as no string but `""`, or reads closed data
//! no code writes). One answer per node, kept: the same whichever rule asks first. Above the
//! depth gate the constants and the call graph are opaque, and every answer is `Unknown`.

use std::cell::RefCell;

use oxc_ast::ast::Expression;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_semantic::written::Written;

use crate::CheckCx;

pub(crate) type Cells = RefCell<FxHashMap<NodeId, Written>>;

impl CheckCx<'_, '_> {
    /// Whether every string `expression` can produce is one the program writes
    /// (`solid_semantic::written`), kept by node.
    pub fn written(&self, expression: &Expression<'_>) -> Written {
        self.reads_identity();
        let node = expression.node_id();
        if let Some(found) = self.shared.written.borrow().get(&node) {
            return *found;
        }
        let found = solid_semantic::written::written(
            self.values(),
            self.calls(),
            &self.facts.scoping,
            expression,
        );
        self.shared.written.borrow_mut().insert(node, found);
        found
    }
}
