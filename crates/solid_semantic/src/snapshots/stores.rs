//! Which paths of a store the module writes ([`Stores`]): the difference between "the store
//! changes" ([`Calls::changes`]: its setter is used) and "the value read at this path changes".
//!
//! Question: for a member chain read from a store (`state.user.name`), does the module show a
//! write that replaces the value at that path? Answer: [`Changes`].
//!
//! # Confident core
//!
//! A store is decided when it is the binding of a proven `createStore` or
//! `createOptimisticStore` given a value first (not a function: a derived store writes its own
//! draft whenever its function runs, [`Unwritten::Computed`]), and its setter is bound.
//!
//! Each use of the setter is a write:
//!
//! - a call with one function literal (not `async`, not a generator, a block body with no
//!   `return` of a value, one plain parameter: the draft): every member chain rooted at the
//!   draft, anywhere in the literal, is a write
//!   - **at** the path when the chain is assigned, updated or deleted and every member is
//!     static (`d.user.name = …`, `d.count++`, `delete d.tmp`): the value there is replaced,
//!     and so is every value under it;
//!   - **under** the path otherwise: a method call (`d.list.push(x)` writes under `list`), a
//!     computed member (`d.items[i] = x` writes under `items`), a chain read or passed on
//!     (whoever receives `d.user` may write its members). The object at the path keeps its
//!     identity; what is under it may change;
//! - anything else (the draft itself passed on, returned, aliased or spread; a callback that
//!   returns a value, which Solid 2.0.4 adopts as a replacement root; a setter passed on,
//!   exported, called with anything but one such literal) may write **every** path.
//!
//! [`Stores::changes`] for the path `p` read from the store: `Yes` when a write at a prefix of
//! `p` (or at `p`) exists, or a write under a strict prefix of `p`. A write deeper than `p`
//! (`d.user.name = …` for the read `state.user`) leaves the value at `p` what it was: the same
//! object, whose members stay reactive however they are reached (identity, not field
//! liveness). The module's member chains rooted at a decided store are kept by their root's
//! position ([`Stores::read`]), for the uses the call graph lists by span.
//!
//! Paths longer than [`MAX_PATH`] members are not decided ([`Unwritten::Deep`]).
//!
//! # Cost
//!
//! Nothing unless the module binds a store's setter. Then one walk of the module: a constant
//! amount per node and per member of a chain rooted at a store or a draft (each chain is walked
//! once, from its outermost member; at most [`MAX_PATH`] members are kept). An answer hashes at
//! most [`MAX_PATH`] prefixes of at most [`MAX_PATH`] members.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::strip;
use crate::calls::{Calls, SolidPrimitive};

/// The longest path decided.
pub const MAX_PATH: usize = 8;

/// Whether the value read at a path of a store can change ([`Stores::changes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
    /// The module shows a write that replaces it.
    Yes,
    /// Not shown, and why.
    Unknown(Unwritten),
}

/// Why [`Changes::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unwritten {
    /// Not a store this fact decides: not a proven `createStore`/`createOptimisticStore`
    /// binding with its setter bound, or the module is opaque.
    NotStore,
    /// A derived store (given a function first): its function writes its own draft.
    Computed,
    /// No write of the module replaces the value at this path (writes elsewhere, or deeper).
    Path,
    /// The path is longer than [`MAX_PATH`], or empty (the store itself).
    Deep,
}

/// What the module writes of one store.
#[derive(Debug, Default)]
struct Writes {
    /// Some use of the setter may write every path.
    all: bool,
    /// Paths written at (joined).
    at: FxHashSet<String>,
    /// Paths written under (joined; the empty path: under the store itself).
    under: FxHashSet<String>,
}

/// A member chain rooted at a store ([`Stores::read`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    pub store: SymbolId,
    /// The static members from the root, at most [`MAX_PATH`].
    pub path: Vec<String>,
    /// Every member of the chain is static and kept: `path` is the whole chain.
    pub whole: bool,
}

/// The store write paths of a module (see the module documentation).
#[derive(Debug, Default)]
pub struct Stores {
    writes: FxHashMap<SymbolId, Writes>,
    computed: FxHashSet<SymbolId>,
    /// Each member chain rooted at a decided store, by its root identifier's start.
    reads: FxHashMap<u32, Chain>,
}

fn joined(path: &[impl AsRef<str>]) -> String {
    let mut text = String::new();
    for member in path {
        text.push_str(member.as_ref());
        text.push('\0');
    }
    text
}

impl Stores {
    /// The store write paths of `program`. A call of a setter whose callee `ineffective` rules
    /// out, given the store (the host's: fact M1, code proven dead in every build where the
    /// store's creation is not) writes nothing.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        ineffective: &dyn Fn(SymbolId, Span) -> bool,
    ) -> Stores {
        let mut found = Stores::default();
        if calls.opaque() {
            return found;
        }
        // The setter of each decided store.
        let mut setters: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
        for (_, call) in calls.primitive_calls() {
            if !call.proven
                || !matches!(
                    call.primitive,
                    SolidPrimitive::CreateStore | SolidPrimitive::CreateOptimisticStore
                )
            {
                continue;
            }
            let Some(store) = call.getter else {
                continue;
            };
            if !call.value_first {
                found.computed.insert(store);
                continue;
            }
            if let Some(setter) = call.setter {
                setters.insert(setter, store);
                found.writes.insert(store, Writes::default());
            }
        }
        if setters.is_empty() {
            return found;
        }
        let mut walk = Walk {
            scoping,
            ineffective,
            setters,
            drafts: FxHashMap::default(),
            called: FxHashMap::default(),
            found,
        };
        walk.visit_program(program);
        // A setter used anywhere but as the callee of a call seen: it may write anything.
        let Walk {
            setters,
            called,
            mut found,
            ..
        } = walk;
        for (setter, store) in setters {
            let uses = scoping.get_resolved_reference_ids(setter).len();
            if called.get(&setter).copied().unwrap_or(0) != uses
                && let Some(writes) = found.writes.get_mut(&store)
            {
                writes.all = true;
            }
        }
        found
    }

    /// Whether the value read at `path` of `store` can change (see the module documentation).
    pub fn changes(&self, store: SymbolId, path: &[impl AsRef<str>]) -> Changes {
        if self.computed.contains(&store) {
            return Changes::Unknown(Unwritten::Computed);
        }
        let Some(writes) = self.writes.get(&store) else {
            return Changes::Unknown(Unwritten::NotStore);
        };
        if path.is_empty() || path.len() > MAX_PATH {
            return Changes::Unknown(Unwritten::Deep);
        }
        if writes.all {
            return Changes::Yes;
        }
        for length in 0..=path.len() {
            let prefix = joined(&path[..length]);
            if (length > 0 && writes.at.contains(&prefix))
                || (length < path.len() && writes.under.contains(&prefix))
            {
                return Changes::Yes;
            }
        }
        Changes::Unknown(Unwritten::Path)
    }

    /// The member chain whose root identifier starts at `root`, when it is rooted at a decided
    /// store.
    pub fn read(&self, root: u32) -> Option<&Chain> {
        self.reads.get(&root)
    }

    /// Whether a computation that reads the chain rooted at `root` can be run again by a write
    /// of the module: the value at the chain's static path can change.
    pub fn read_changes(&self, root: u32) -> bool {
        self.read(root)
            .is_some_and(|chain| self.changes(chain.store, &chain.path) == Changes::Yes)
    }
}

/// How a member chain is used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Usage {
    /// Assigned, updated or deleted.
    Write,
    /// The callee of a call.
    Callee,
    /// Read or passed on.
    Other,
}

struct Walk<'s> {
    scoping: &'s Scoping,
    /// A setter's call that writes nothing (see [`Stores::find`]).
    ineffective: &'s dyn Fn(SymbolId, Span) -> bool,
    /// Each decided store's setter, and the store.
    setters: FxHashMap<SymbolId, SymbolId>,
    /// Each draft parameter of a setter's function literal, and the store.
    drafts: FxHashMap<SymbolId, SymbolId>,
    /// The calls seen of each setter.
    called: FxHashMap<SymbolId, usize>,
    found: Stores,
}

impl<'a> Walk<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    fn all(&mut self, store: SymbolId) {
        if let Some(writes) = self.found.writes.get_mut(&store) {
            writes.all = true;
        }
    }

    /// The draft of a setter's function literal: `Some` when the literal is one this fact
    /// reads (see the module documentation).
    fn draft(&self, argument: &Expression<'_>) -> Option<SymbolId> {
        let (params, body, plain): (&FormalParameters<'_>, &FunctionBody<'_>, bool) =
            match strip(argument) {
                Expression::ArrowFunctionExpression(arrow) => (
                    &arrow.params,
                    arrow.body.as_function_body()?,
                    !arrow.r#async,
                ),
                Expression::FunctionExpression(function) => (
                    &function.params,
                    function.body.as_ref()?,
                    !function.r#async && !function.generator,
                ),
                _ => return None,
            };
        if !plain || params.rest.is_some() || returns_value(&body.statements) {
            return None;
        }
        let [parameter] = params.items.as_slice() else {
            return None;
        };
        let BindingPattern::BindingIdentifier(draft) = &parameter.pattern else {
            return None;
        };
        if parameter.initializer.is_some() {
            return None;
        }
        draft.symbol_id.get()
    }

    /// The chain `member` heads: its members from the root, and the root expression. Visits
    /// the computed keys and a root that is no identifier.
    fn chain(&mut self, member: &MemberExpression<'a>, usage: Usage) {
        // Outermost first: collected, then reversed.
        let mut names: Vec<Option<&str>> = Vec::new();
        let mut current = member;
        let root = loop {
            solid_kernel::work::tick();
            let object = match current {
                MemberExpression::StaticMemberExpression(member) => {
                    names.push((!member.optional).then_some(member.property.name.as_str()));
                    &member.object
                }
                MemberExpression::ComputedMemberExpression(member) => {
                    names.push(None);
                    self.visit_expression(&member.expression);
                    &member.object
                }
                MemberExpression::PrivateFieldExpression(member) => {
                    names.push(None);
                    &member.object
                }
            };
            match strip(object).as_member_expression() {
                Some(inner) => current = inner,
                None => break object,
            }
        };
        let Expression::Identifier(root) = strip(root) else {
            self.visit_expression(root);
            return;
        };
        let Some(symbol) = self.symbol(root) else {
            return;
        };
        names.reverse();
        // The static prefix, capped.
        let statics = names.iter().take_while(|name| name.is_some()).count();
        let kept = statics.min(MAX_PATH);
        let path: Vec<&str> = names[..kept].iter().flatten().copied().collect();
        let whole = kept == names.len();
        if let Some(&store) = self.drafts.get(&symbol) {
            let Some(writes) = self.found.writes.get_mut(&store) else {
                return;
            };
            match usage {
                Usage::Write if whole => {
                    writes.at.insert(joined(&path));
                }
                // A method call writes under its receiver.
                Usage::Callee if whole => {
                    writes.under.insert(joined(&path[..path.len() - 1]));
                }
                _ => {
                    writes.under.insert(joined(&path));
                }
            }
        } else if self.found.writes.contains_key(&symbol) {
            self.found.reads.insert(
                root.span.start,
                Chain {
                    store: symbol,
                    path: path.into_iter().map(str::to_owned).collect(),
                    whole,
                },
            );
        }
    }
}

/// Whether the function's own code returns a value (an explicit stack; no expression entered).
fn returns_value(statements: &[Statement<'_>]) -> bool {
    let mut stack: Vec<&Statement<'_>> = statements.iter().collect();
    while let Some(statement) = stack.pop() {
        solid_kernel::work::tick();
        match statement {
            Statement::ReturnStatement(statement) => {
                if statement.argument.is_some() {
                    return true;
                }
            }
            Statement::BlockStatement(block) => stack.extend(block.body.iter()),
            Statement::IfStatement(branch) => {
                stack.extend(&branch.alternate);
                stack.push(&branch.consequent);
            }
            Statement::ForStatement(each) => stack.push(&each.body),
            Statement::ForInStatement(each) => stack.push(&each.body),
            Statement::ForOfStatement(each) => stack.push(&each.body),
            Statement::WhileStatement(each) => stack.push(&each.body),
            Statement::DoWhileStatement(each) => stack.push(&each.body),
            Statement::LabeledStatement(labeled) => stack.push(&labeled.body),
            Statement::SwitchStatement(switch) => {
                for case in &switch.cases {
                    stack.extend(case.consequent.iter());
                }
            }
            Statement::TryStatement(tried) => {
                stack.extend(tried.block.body.iter());
                if let Some(handler) = &tried.handler {
                    stack.extend(handler.body.body.iter());
                }
                if let Some(finalizer) = &tried.finalizer {
                    stack.extend(finalizer.body.iter());
                }
            }
            _ => {}
        }
    }
    false
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        match strip(&call.callee) {
            Expression::Identifier(callee) => {
                if let Some(setter) = self.symbol(callee)
                    && let Some(&store) = self.setters.get(&setter)
                {
                    *self.called.entry(setter).or_insert(0) += 1;
                    if (self.ineffective)(store, callee.span) {
                        // Its arguments are read as any code, no draft among them.
                        for argument in &call.arguments {
                            self.visit_argument(argument);
                        }
                        return;
                    }
                    let draft = match call.arguments.as_slice() {
                        [argument] if !call.optional => {
                            argument.as_expression().and_then(|it| self.draft(it))
                        }
                        _ => None,
                    };
                    match draft {
                        Some(draft) => {
                            self.drafts.insert(draft, store);
                        }
                        None => self.all(store),
                    }
                }
            }
            callee => match callee.as_member_expression() {
                Some(member) => self.chain(member, Usage::Callee),
                None => self.visit_expression(&call.callee),
            },
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        match assignment.left.as_member_expression() {
            Some(member) => self.chain(member, Usage::Write),
            None => self.visit_assignment_target(&assignment.left),
        }
        self.visit_expression(&assignment.right);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        match update.argument.as_member_expression() {
            Some(member) => self.chain(member, Usage::Write),
            None => walk::walk_update_expression(self, update),
        }
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = strip(&unary.argument).as_member_expression()
        {
            self.chain(member, Usage::Write);
            return;
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        self.chain(member, Usage::Other);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        // A draft used whole (passed on, returned, aliased, spread): it may be written anywhere.
        if let Some(symbol) = self.symbol(identifier)
            && let Some(&store) = self.drafts.get(&symbol)
        {
            self.all(store);
        }
    }
}
