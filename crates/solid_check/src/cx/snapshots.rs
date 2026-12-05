//! Values read once in a component's body, re-running computations, and functions that run
//! after the code that wrote them (`solid_semantic::snapshots`): [`CheckCx::captures`],
//! [`CheckCx::placements`], [`CheckCx::stores`], [`CheckCx::settled`], [`CheckCx::timing`].
//!
//! Each is built on first use and kept: a component's captures by its function's node; the
//! module's use index (where each reference is read, its components, what function literals
//! return), its store write paths, its premise-free answers and its timing once. Whether a
//! binding is written is kept by symbol. The fact reads its inputs through
//! `solid_semantic::snapshots::Sources`, so the call graph, the origins, the constants and the
//! evaluation fact are built only when one of its answers needs them.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use oxc_ast::ast::{Expression, JSXAttributeItem, JSXAttributeValue, JSXOpeningElement};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolId};
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::Calls;
use solid_semantic::evaluation::Reruns;
use solid_semantic::imports::Imports;
use solid_semantic::origins::Origins;
use solid_semantic::snapshots::{
    Captures, Imported, Placements, Premises, Settled, Sources, Stores, Timing, may_be_opaque,
    written,
};

use crate::{CheckCx, ComponentFn};

/// The bindings a JSX `ref` assigns ([`CheckCx::ref_assigned`]).
struct RefAssigned<'s> {
    scoping: &'s Scoping,
    symbols: FxHashSet<SymbolId>,
}

impl<'a> Visit<'a> for RefAssigned<'_> {
    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        for item in &element.attributes {
            if let JSXAttributeItem::Attribute(attribute) = item
                && attribute.is_identifier("ref")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(value) = container.expression.as_expression()
                && let Some(target) = solid_plan::assigned_ref(&element.name, value)
                && let Some(reference) = target.reference_id.get()
                && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
            {
                self.symbols.insert(symbol);
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }
}

#[derive(Default)]
pub(crate) struct Cells {
    opaque: OnceCell<bool>,
    imported: OnceCell<Imported>,
    /// Whether each symbol is written, by symbol: 0 not asked, 1 no, 2 yes.
    written: RefCell<Vec<u8>>,
    /// The bindings a JSX `ref` assigns ([`ref_assigned`]); `None` above the depth gate.
    refs: OnceCell<Option<FxHashSet<SymbolId>>>,
    captures: RefCell<FxHashMap<NodeId, Rc<Captures>>>,
    placements: OnceCell<Placements>,
    stores: OnceCell<Stores>,
    settled: OnceCell<Settled>,
    timing: OnceCell<Option<Timing>>,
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

    fn reads_narrowed(&self, expression: &Expression<'_>) -> bool {
        CheckCx::reads_narrowed(self, expression)
    }

    fn written(&self, symbol: SymbolId) -> bool {
        self.reads_identity();
        let mut cells = self.shared.snapshots.written.borrow_mut();
        if cells.is_empty() {
            cells.resize(self.facts.scoping.symbols_len(), 0);
        }
        let Some(cell) = cells.get_mut(symbol.index()) else {
            return written(&self.facts.scoping, symbol) || self.ref_assigned(symbol);
        };
        if *cell == 0 {
            *cell = 1 + u8::from(written(&self.facts.scoping, symbol) || self.ref_assigned(symbol));
        }
        *cell == 2
    }

    fn stores(&self) -> &Stores {
        CheckCx::stores(self)
    }

    fn solid(&self) -> Imported {
        *self
            .shared
            .snapshots
            .imported
            .get_or_init(|| Imported::of(CheckCx::imports(self)))
    }
}

impl CheckCx<'_, '_> {
    /// Whether a JSX `ref={symbol}` assigns `symbol`: the compiler writes the element (or the
    /// component's ref argument) to it (`el = <element>`), which the scopes see as a read. By
    /// `solid_plan::assigned_ref`, the rule `solid/no-unassigned-vars` applies; not a binding
    /// that holds a function when the ref is applied (a `const`, a function or class
    /// declaration, an import), nor a spread's `ref`, which the compiler only applies. One walk
    /// of the module on first use; above the depth gate
    /// ([`CheckCx::depth`]) every other binding counts as written.
    fn ref_assigned(&self, symbol: SymbolId) -> bool {
        let flags = self.facts.scoping.symbol_flags(symbol);
        if flags.is_const_variable() || flags.is_function() || flags.is_class() || flags.is_import()
        {
            return false;
        }
        let refs = self.shared.snapshots.refs.get_or_init(|| {
            if self.depth().is_err() {
                return None;
            }
            let mut refs = RefAssigned {
                scoping: &self.facts.scoping,
                symbols: FxHashSet::default(),
            };
            refs.visit_program(&self.module.program);
            Some(refs.symbols)
        });
        refs.as_ref().is_none_or(|refs| refs.contains(&symbol))
    }

    /// The props objects and snapshots of `component` (`solid_semantic::snapshots::Captures`),
    /// kept by its node. Nothing in a module that may be opaque
    /// (`solid_semantic::snapshots::may_be_opaque`). Above the depth gate ([`CheckCx::depth`])
    /// the call graph and the evaluation fact are opaque, so only the props premise proves a
    /// source, and no use is placed ([`CheckCx::placements`]).
    pub fn captures(&self, component: ComponentFn<'_, '_>) -> Rc<Captures> {
        self.reads_identity();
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

    /// Where each reference of the module is read, its component-shaped functions and what
    /// function literals return (`solid_semantic::snapshots::Placements`): one walk of the
    /// module on first use. Empty above the depth gate ([`CheckCx::depth`]: the walk recurses
    /// on the tree), so nothing is placed there and no rule reports a use.
    pub fn placements(&self) -> &Placements {
        self.reads_identity();
        self.shared.snapshots.placements.get_or_init(|| {
            if self.depth().is_err() {
                return Placements::default();
            }
            Placements::find(&self.module.program, self.facts.jsx(), self)
        })
    }

    /// Which paths of each store the module writes (`solid_semantic::snapshots::Stores`), on
    /// first use: one walk of the module, only when it binds a store's setter. Nothing above
    /// the depth gate (the call graph is opaque there).
    pub fn stores(&self) -> &Stores {
        self.reads_identity();
        self.shared
            .snapshots
            .stores
            .get_or_init(|| Stores::find(&self.module.program, &self.facts.scoping, self.calls()))
    }

    /// The module's premise-free re-runs and tracked positions
    /// (`solid_semantic::snapshots::Settled`), built on first use from the call graph, the
    /// store write paths and the use index.
    pub fn settled(&self) -> &Settled {
        self.reads_identity();
        self.shared
            .snapshots
            .settled
            .get_or_init(|| Settled::find(self.calls(), self.stores(), self.placements()))
    }

    /// The module's re-runs under the props premise and its `After`, strict and detached
    /// answers (`solid_semantic::snapshots::Timing`), built once. `None` when the call graph is
    /// opaque. Premise: under a universal renderer
    /// ([`solid_semantic::AnalysisOptions::universal`]) no event handler is known to run later.
    pub fn timing(&self) -> Option<&Timing> {
        self.reads_identity();
        self.shared
            .snapshots
            .timing
            .get_or_init(|| {
                let calls = self.calls();
                if calls.opaque() {
                    return None;
                }
                Some(Timing::find(
                    calls,
                    self.stores(),
                    self.placements(),
                    self.settled(),
                    Premises {
                        universal: self.options.universal,
                    },
                ))
            })
            .as_ref()
    }
}
