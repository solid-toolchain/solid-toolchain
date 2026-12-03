//! The ids semantic analysis writes into the tree, recorded so that a fresh parse of the same
//! source can take them without being analyzed again (ARCHITECTURE.md D3).
//!
//! Oxc's `SemanticBuilder` (what [`crate::build_scoping`] runs) does not only return a
//! [`crate::Scoping`]: it numbers the tree's nodes (`node_id`) and fills the id cells of the
//! scopes, bindings, references and labels it resolves. Facts and plans refer to the tree by
//! those ids, and the emitters read them back from the nodes. A cached analysis therefore lines
//! up with a fresh parse of the same source only once that parse carries the same ids:
//! [`Stamps::record`] reads every id cell of an analyzed tree in visit order, and
//! [`Stamps::apply`] writes them, in the same order, into a tree that has not been analyzed.
//!
//! The two walks are the same `Visit` traversal, so the n-th id recorded is the n-th cell
//! written; a tree with a different shape is caught by the counts not matching (`apply` then
//! returns `false` and writes nothing that would be read: the caller analyzes the tree
//! instead). Parsing is deterministic, so the same source, source type and attribute-value
//! normalization give the same shape.

use oxc_ast::AstKind;
use oxc_ast::ast::Program;
use oxc_ast_visit::Visit;
use oxc_syntax::label::LabelId;
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use std::cell::Cell;

/// Every semantic id cell of one tree, in visit order: each node's id, followed by its
/// binding's, reference's or label's id when it is an identifier of that kind, and each scope's
/// id where the walk enters it (`u32::MAX` for an empty cell). One sequence, so recording is a
/// push per cell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stamps {
    ids: Vec<u32>,
}

const EMPTY: u32 = u32::MAX;

/// A cell's id as recorded (the ids are `NonMaxU32`, so `EMPTY` is free).
macro_rules! raw {
    ($id:expr) => {
        $id.map_or(EMPTY, |id| id.index() as u32)
    };
}

/// A recorded id as the cell's type.
macro_rules! id {
    ($type:ty, $raw:expr) => {{
        let raw = $raw;
        (raw != EMPTY).then(|| <$type>::from_usize(raw as usize))
    }};
}

impl Stamps {
    /// The ids of `program` as semantic analysis left them; `nodes_hint` sizes the record (an
    /// estimate of the tree's node count, say from the source length).
    pub fn record(program: &Program<'_>, nodes_hint: usize) -> Self {
        let mut record = Record(Self {
            ids: Vec::with_capacity(nodes_hint),
        });
        record.visit_program(program);
        record.0
    }

    /// Writes the recorded ids into `program`, a tree of the same shape that semantic analysis
    /// has not numbered. `false` (with some cells possibly written) when the shapes differ: the
    /// caller must then analyze the tree, which writes every cell again.
    pub fn apply(&self, program: &Program<'_>) -> bool {
        let mut apply = Apply {
            ids: &self.ids,
            next: 0,
            fits: true,
        };
        apply.visit_program(program);
        apply.fits && apply.next == self.ids.len()
    }

    /// The heap bytes the record holds (for a cache's size bound).
    pub fn heap_bytes(&self) -> usize {
        self.ids.capacity() * size_of::<u32>()
    }

    /// How many cells the record holds.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

struct Record(Stamps);

impl<'a> Visit<'a> for Record {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        let ids = &mut self.0.ids;
        ids.push(kind.node_id().index() as u32);
        match kind {
            AstKind::BindingIdentifier(it) => ids.push(raw!(it.symbol_id.get())),
            AstKind::IdentifierReference(it) => ids.push(raw!(it.reference_id.get())),
            AstKind::LabelIdentifier(it) => ids.push(raw!(it.label_id.get())),
            _ => {}
        }
    }

    fn enter_scope(&mut self, _flags: ScopeFlags, scope_id: &Cell<Option<ScopeId>>) {
        self.0.ids.push(raw!(scope_id.get()));
    }
}

struct Apply<'s> {
    ids: &'s [u32],
    next: usize,
    fits: bool,
}

impl Apply<'_> {
    /// The next recorded cell; `EMPTY` (and `fits` false) past the end.
    fn next(&mut self) -> u32 {
        let raw = self.ids.get(self.next).copied();
        self.next += 1;
        self.fits &= raw.is_some();
        raw.unwrap_or(EMPTY)
    }
}

impl<'a> Visit<'a> for Apply<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        let node = self.next();
        if node == EMPTY {
            return;
        }
        kind.set_node_id(NodeId::from_usize(node as usize));
        match kind {
            AstKind::BindingIdentifier(it) => it.symbol_id.set(id!(SymbolId, self.next())),
            AstKind::IdentifierReference(it) => it.reference_id.set(id!(ReferenceId, self.next())),
            AstKind::LabelIdentifier(it) => it.label_id.set(id!(LabelId, self.next())),
            _ => {}
        }
    }

    fn enter_scope(&mut self, _flags: ScopeFlags, scope_id: &Cell<Option<ScopeId>>) {
        scope_id.set(id!(ScopeId, self.next()));
    }
}
