//! Per-prop constancy (facts-gaps F12, `solid_semantic::prop_constancy`):
//! [`CheckCx::prop_constancy`].
//!
//! Question: does `props.key` of a component read the same value at every read, at every render
//! site? Answer: `Constancy::{Constant, Unknown(why)}`, `Constant` only when every render site
//! is a tag of this module (the component neither escapes nor is called) and every tag passes a
//! constant there or nothing (no spread, no namespaced attribute). Built on first use, by a rule
//! about to report on the props premise (never before its cheaper checks), from the call graph
//! ([`CheckCx::calls`]) and the evaluation fact ([`CheckCx::reruns`]); one walk of the module,
//! skipped when no function qualifies. The same whichever rule asks first.

use std::cell::{OnceCell, RefCell};

use rustc_hash::FxHashMap;

use oxc_semantic::SymbolId;
use solid_semantic::calls::FnId;
use solid_semantic::prop_constancy::{Constancy, PropConstancy, Unproven};
use solid_semantic::snapshots::{Captures, Snapshot};

use crate::{CheckCx, ComponentFn};

#[derive(Default)]
pub(crate) struct Cells {
    constancy: OnceCell<PropConstancy>,
    /// [`CheckCx::renders_alone`]'s answers, by function: each asked once.
    alone: RefCell<FxHashMap<FnId, bool>>,
}

impl CheckCx<'_, '_> {
    /// The module's per-prop constancy, built on first use.
    pub fn prop_constancy(&self) -> &PropConstancy {
        self.shared.props.constancy.get_or_init(|| {
            PropConstancy::find(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                &|expression| self.reruns(expression).constant(),
            )
        })
    }

    /// Whether the prop `key` of the component `id` never changes
    /// ([`PropConstancy::prop`]). The module's walk is built only for a component this module
    /// renders alone ([`CheckCx::renders_alone`]).
    pub fn prop_constant(&self, id: FnId, key: &str) -> Constancy {
        if !self.renders_alone(id) {
            return Constancy::Unknown(Unproven::Sites);
        }
        self.prop_constancy().prop(id, key)
    }

    /// Whether every render site of `id` is a tag of this module, from the call graph alone
    /// ([`PropConstancy::qualifies`]): the cheap test before the walk, kept by function.
    pub fn renders_alone(&self, id: FnId) -> bool {
        if let Some(&alone) = self.shared.props.alone.borrow().get(&id) {
            return alone;
        }
        let alone = PropConstancy::qualifies(self.calls(), id);
        self.shared.props.alone.borrow_mut().insert(id, alone);
        alone
    }

    /// Whether the member `key` of `object`, one of `component`'s props objects (`captures`':
    /// the parameter, an alias, `merge`/`omit` of it), never changes
    /// ([`Captures::props_constant`] over [`CheckCx::prop_constant`]). `false` when the
    /// component is not one of the call graph's functions.
    pub fn props_member_constant(
        &self,
        component: ComponentFn<'_, '_>,
        captures: &Captures,
        object: SymbolId,
        key: &str,
    ) -> bool {
        let Some(id) = self.calls().function(component.node_id()) else {
            return false;
        };
        captures.props_constant(object, key, &mut |key| {
            self.prop_constant(id, key).is_constant()
        })
    }

    /// Whether nothing `snapshot` (one of `captures`', `component`'s) holds can change: every
    /// read its initializer makes is a member of a props object ([`Snapshot::props`]: no
    /// signal, memo, store or candidate read, no read declined), and every one of them never
    /// changes ([`CheckCx::props_member_constant`]). Asked by a rule about to report the
    /// snapshot on the props premise, never before.
    pub fn snapshot_constant(
        &self,
        component: ComponentFn<'_, '_>,
        captures: &Captures,
        snapshot: &Snapshot,
    ) -> bool {
        let Some(reads) = &snapshot.props else {
            return false;
        };
        if reads.is_empty() || snapshot.pending.is_some() || !snapshot.candidates.is_empty() {
            return false;
        }
        reads
            .iter()
            .all(|(object, key)| self.props_member_constant(component, captures, *object, key))
    }
}
