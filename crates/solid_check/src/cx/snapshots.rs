//! Values read once in a component's body, re-running computations, and functions that run
//! after the code that wrote them (`solid_semantic::snapshots`): [`CheckCx::captures`],
//! [`CheckCx::settled`], [`CheckCx::timing`].
//!
//! Each is built on first use and kept: a component's captures and timing by its function's
//! node, the module's premise-free answers once. The fact reads its inputs through
//! `solid_semantic::snapshots::Sources`, so the call graph, the origins, the constants and the
//! evaluation fact are built only when one of its answers needs them.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use oxc_ast::ast::Expression;
use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_semantic::calls::Calls;
use solid_semantic::evaluation::Reruns;
use solid_semantic::imports::Imports;
use solid_semantic::origins::Origins;
use solid_semantic::snapshots::{Captures, Premises, Settled, Sources, Timing, may_be_opaque};

use crate::{CheckCx, ComponentFn};

#[derive(Default)]
pub(crate) struct Cells {
    opaque: OnceCell<bool>,
    captures: RefCell<FxHashMap<NodeId, Rc<Captures>>>,
    settled: OnceCell<Settled>,
    timing: RefCell<FxHashMap<NodeId, Rc<Timing>>>,
}

impl Sources for CheckCx<'_, '_> {
    fn scoping(&self) -> &Scoping {
        &self.facts.scoping
    }

    fn imports(&self) -> &Imports {
        CheckCx::imports(self)
    }

    fn origins(&self) -> &Origins {
        CheckCx::origins(self)
    }

    fn calls(&self) -> &Calls {
        CheckCx::calls(self)
    }

    fn reruns(&self, expression: &Expression<'_>) -> Reruns {
        CheckCx::reruns(self, expression)
    }
}

impl CheckCx<'_, '_> {
    /// The props objects and snapshots of `component` (`solid_semantic::snapshots::Captures`),
    /// kept by its node. Nothing in a module that may be opaque
    /// (`solid_semantic::snapshots::may_be_opaque`). Above the depth gate ([`CheckCx::depth`])
    /// the call graph and the evaluation fact are opaque, so only the props premise proves a
    /// source, and no function is known to run later.
    pub fn captures(&self, component: ComponentFn<'_, '_>) -> Rc<Captures> {
        let node = component.node_id();
        if let Some(found) = self.shared.snapshots.captures.borrow().get(&node) {
            return Rc::clone(found);
        }
        let opaque = *self
            .shared
            .snapshots
            .opaque
            .get_or_init(|| may_be_opaque(&self.module.program, &self.facts.scoping));
        let found = Rc::new(Captures::find(
            component.params(),
            component.statements(),
            self,
            opaque,
        ));
        self.shared
            .snapshots
            .captures
            .borrow_mut()
            .insert(node, Rc::clone(&found));
        found
    }

    /// The module's premise-free re-runs and tracked positions
    /// (`solid_semantic::snapshots::Settled`), built on first use from the call graph.
    pub fn settled(&self) -> &Settled {
        self.shared
            .snapshots
            .settled
            .get_or_init(|| Settled::find(self.calls()))
    }

    /// `component`'s re-runs and `After` answers (`solid_semantic::snapshots::Timing`), with its
    /// props objects (the props premise), kept by its node. `None` when the call graph does not
    /// know the function (an opaque module). Premise: under a universal renderer
    /// ([`solid_semantic::AnalysisOptions::universal`]) no event handler is known to run later.
    pub fn timing(&self, component: ComponentFn<'_, '_>) -> Option<Rc<Timing>> {
        let node = component.node_id();
        if let Some(found) = self.shared.snapshots.timing.borrow().get(&node) {
            return Some(Rc::clone(found));
        }
        let calls = self.calls();
        if calls.opaque() {
            return None;
        }
        let id = calls.function(node)?;
        let captures = self.captures(component);
        let found = Rc::new(Timing::find(
            calls,
            self.settled(),
            id,
            captures.props(),
            Premises {
                universal: self.options.universal,
            },
        ));
        self.shared
            .snapshots
            .timing
            .borrow_mut()
            .insert(node, Rc::clone(&found));
        Some(found)
    }
}
