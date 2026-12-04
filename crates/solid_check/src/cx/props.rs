//! Per-prop constancy (facts-gaps F12, `solid_semantic::prop_constancy`):
//! [`CheckCx::prop_constancy`].
//!
//! Question: does `props.key` of a component read the same value at every read, at every render
//! site? Answer: `Constancy::{Constant, Unknown(why)}`, `Constant` only when every render site
//! is a tag of this module (the component neither escapes nor is called: an exported component
//! is `Unknown`, its other modules' tags unseen) and every tag passes there a value the compiler
//! writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a
//! forwarded `ctx={ctx}`), a constant, or nothing (no spread, no namespaced attribute). Built on
//! first use, by a rule about to report on the props premise (never before its cheaper checks),
//! from the call graph ([`CheckCx::calls`]), the JSX facts (the compiler's plain-or-getter
//! decision) and the evaluation fact ([`CheckCx::reruns`]); one walk of the module, skipped when
//! no function qualifies. The same whichever rule asks first.
//!
//! A value passed plain is a data property of the props object, which the component's own code
//! could assign (`props.text = …`, `solid/reactivity`'s writes kind): a later read then returns
//! the new value. So a component is asked about only while its own code writes no member of any
//! of its props objects (`Calls::uses`' `Member { write: true }`, at any key and depth) and,
//! for a `function`, never reads its `arguments` (`arguments[0]` is the props object:
//! `solid_semantic::origins::reads_arguments`' rule) ([`CheckCx::props_unwritten`]). A write in a
//! function the props object is passed to is not seen: the answer then stays `Constant` where
//! a later read may differ, a miss of the rule asking, never a report it makes.

use std::cell::{OnceCell, RefCell};

use rustc_hash::{FxHashMap, FxHashSet};

use oxc_semantic::{ScopeId, SymbolId};
use solid_semantic::calls::{FnId, UseKind};
use solid_semantic::prop_constancy::{Constancy, PropConstancy, Unproven};
use solid_semantic::snapshots::{Captures, Snapshot};

use crate::{CheckCx, ComponentFn};

#[derive(Default)]
pub(crate) struct Cells {
    constancy: OnceCell<PropConstancy>,
    /// [`CheckCx::renders_alone`]'s answers, by function: each asked once.
    alone: RefCell<FxHashMap<FnId, bool>>,
    /// [`CheckCx::props_unwritten`]'s answers, by function: each asked once.
    unwritten: RefCell<FxHashMap<FnId, bool>>,
    /// The scopes of the `function`s whose code reads their `arguments`, found once.
    arguments: OnceCell<FxHashSet<ScopeId>>,
}

impl CheckCx<'_, '_> {
    /// The module's per-prop constancy, built on first use.
    pub fn prop_constancy(&self) -> &PropConstancy {
        self.shared.props.constancy.get_or_init(|| {
            PropConstancy::find(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                self.facts.jsx(),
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
        self.renders_alone(id)
            && self.props_unwritten(component, id, captures)
            && captures.props_constant(object, key, &mut |key| {
                self.prop_constant(id, key).is_constant()
            })
    }

    /// Whether `component`'s own code (`id` in the call graph) writes no member of any of its
    /// props objects (`captures`': the parameter, its aliases, `merge`/`omit` of it; any key,
    /// any depth) and does not read its `arguments` (a `function`'s, which arrows inside it
    /// share): a prop passed plain then keeps the value the tag passed. Kept by function; linear
    /// in the props objects' uses.
    pub fn props_unwritten(
        &self,
        component: ComponentFn<'_, '_>,
        id: FnId,
        captures: &Captures,
    ) -> bool {
        if let Some(&unwritten) = self.shared.props.unwritten.borrow().get(&id) {
            return unwritten;
        }
        let calls = self.calls();
        let written = captures.props().iter().any(|object| {
            calls.uses(object.symbol).iter().any(|(_, used)| {
                solid_kernel::work::tick();
                matches!(used.kind, UseKind::Member { write: true })
            })
        });
        let arguments = matches!(component, ComponentFn::Function(_))
            && component
                .scope()
                .is_none_or(|scope| self.reads_arguments().contains(&scope));
        let unwritten = !written && !arguments;
        self.shared
            .props
            .unwritten
            .borrow_mut()
            .insert(id, unwritten);
        unwritten
    }

    /// The scopes of the `function`s whose code reads their `arguments`: each reference to
    /// `arguments` no binding resolves belongs to the nearest enclosing `function` (arrows have
    /// none of their own: [`solid_semantic::origins::reads_arguments`]' rule). Once per module,
    /// each scope climbed once (the owner found from a scope is kept for every scope below it on
    /// the way); then a lookup per function.
    fn reads_arguments(&self) -> &FxHashSet<ScopeId> {
        self.shared.props.arguments.get_or_init(|| {
            let scoping = &self.facts.scoping;
            let mut found = FxHashSet::default();
            let Some(references) = scoping.root_unresolved_references().get("arguments") else {
                return found;
            };
            // Each scope climbed: the `function` owning its `arguments` (`None`: the module's).
            let mut owners: FxHashMap<ScopeId, Option<ScopeId>> = FxHashMap::default();
            let mut path: Vec<ScopeId> = Vec::new();
            for &reference in references {
                let mut scope = Some(scoping.get_reference(reference).scope_id());
                let owner = loop {
                    solid_kernel::work::tick();
                    let Some(current) = scope else { break None };
                    if let Some(&owner) = owners.get(&current) {
                        break owner;
                    }
                    let flags = scoping.scope_flags(current);
                    if flags.is_function() && !flags.is_arrow() {
                        break Some(current);
                    }
                    path.push(current);
                    scope = scoping.scope_parent_id(current);
                };
                for climbed in path.drain(..) {
                    owners.insert(climbed, owner);
                }
                found.extend(owner);
            }
            found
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
