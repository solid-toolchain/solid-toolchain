//! Removes the bindings the client build's replaced server functions orphaned, and what those
//! removals orphan in turn, on the tree.
//!
//! Each round removes every candidate binding with no read or write left, and the value of one
//! only written (the writes need the binding, not its value: `let f;`), then counts what the
//! removed code read and wrote off its symbols and makes the names it referenced candidates,
//! until a round changes nothing. A binding a candidate name only shadows goes too, as in the
//! reference transform: nothing reads or writes it, so nothing misses it. The counts start from
//! [`DceFacts`] (the transformed tree, counted on the original) and are kept up to date by hand:
//! there is no second semantic analysis and no printing in between, and the one final print
//! maps every kept node to the source.
//!
//! A use is subtracted once if, and only if, the code holding it leaves the tree: whoever
//! detaches a subtree accounts for it, once, after detaching it, and nothing accounts for code
//! that stays (#206: a pattern default was counted by its element and again by its parent).
//! Each reference is subtracted at most once besides. A count that would go below zero means
//! the facts missed a use: its symbol is kept from then on, as is the generated import, since
//! keeping a binding is always safe and dropping a used one is a `ReferenceError`.

use oxc_allocator::Vec as ArenaVec;
use oxc_ast::{ast::*, builder::AstBuilder};
use oxc_ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::{node::NodeId, reference::ReferenceId, scope::ScopeFlags, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::dce::{DceFacts, Removal};

use crate::server_fns::UniqueNames;

/// A binding the server-function pass generated, which the facts know nothing about: the
/// `createServerReference` import, read once by each reference.
pub(crate) struct Generated<'g> {
    pub name: &'g str,
    pub reads: u32,
}

/// What removal knows between rounds.
struct State<'n, 'f> {
    scoping: &'f Scoping,
    facts: &'f DceFacts,
    candidates: FxHashSet<&'n str>,
    /// The symbols the replaced functions and the removed code referenced, exactly.
    reached: FxHashSet<SymbolId>,
    /// Reads left of each symbol (by index): they keep its declaration whole.
    reads: Vec<u32>,
    /// Write-only references left of each symbol (by index): they keep its binding.
    writes: Vec<u32>,
    /// Declarators whose initializer went.
    stripped: FxHashSet<NodeId>,
    /// Declaring nodes already removed, directly or inside removed code.
    removed: FxHashSet<NodeId>,
    /// References already subtracted: each is, at most once.
    accounted: FxHashSet<ReferenceId>,
    /// Symbols whose count would have gone below zero: the facts missed a use, so they stay.
    unsure: FxHashSet<SymbolId>,
    generated: Generated<'n>,
    /// The generated import's count would have gone below zero: it stays.
    generated_unsure: bool,
    /// Names for the bindings this pass mints: a removed object rest's (#422).
    names: UniqueNames<'n>,
}

/// One round's removals.
#[derive(Default)]
struct Removals {
    /// Declarators, import specifiers and class declarations.
    nodes: FxHashSet<NodeId>,
    /// Declarators of bindings only written: their initializer goes (a `const`'s becomes `void
    /// 0`, its write still a TypeError).
    initializers: FxHashSet<NodeId>,
    /// Bubbled function declarations and class declarations only written, by symbol and
    /// declaring node: the binding stays, as `let f;` where the declaration was (a function's
    /// hoisted to the top of its list, a class's in its temporal dead zone's place), and the
    /// function or class goes (a server function's generated binding loses its value).
    written: FxHashMap<SymbolId, NodeId>,
    /// Bubbled function declarations: their symbol, and its first declaration (the function,
    /// or an overload signature of it), removed by the symbol (a server function's `const`, or
    /// the declaration itself).
    bubbled: FxHashMap<SymbolId, NodeId>,
    /// Bindings inside patterns, removed element by element.
    patterns: FxHashSet<SymbolId>,
    /// Bindings inside a declaration's pattern only written: they leave it for a declarator of
    /// their own, with no initializer (`void 0` in a `const`, its write still a TypeError).
    rebound: FxHashSet<SymbolId>,
    generated_import: bool,
}

impl Removals {
    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
            && self.initializers.is_empty()
            && self.written.is_empty()
            && self.bubbled.is_empty()
            && self.patterns.is_empty()
            && self.rebound.is_empty()
            && !self.generated_import
    }
}

pub(crate) fn remove_orphans<'a: 'n, 'n>(
    program: &mut Program<'a>,
    ast: &'n AstBuilder<'a>,
    scoping: &'n Scoping,
    facts: &'n DceFacts,
    generated: Generated<'n>,
    names: UniqueNames<'n>,
) {
    let mut state = State {
        scoping,
        facts,
        candidates: facts.orphans.iter().map(String::as_str).collect(),
        reached: facts.orphan_symbols.clone(),
        reads: facts.reads.clone(),
        writes: facts.writes.clone(),
        stripped: FxHashSet::default(),
        removed: FxHashSet::default(),
        accounted: FxHashSet::default(),
        unsure: FxHashSet::default(),
        generated,
        generated_unsure: false,
        names,
    };
    loop {
        let removals = state.removals();
        if removals.is_empty() {
            return;
        }
        let mut remover = Remover {
            state: &mut state,
            removals,
            rebound: None,
            ast,
            changed: false,
        };
        remover.visit_program(program);
        // A removal no supported position holds would be asked for again forever.
        if !remover.changed {
            return;
        }
    }
}

impl State<'_, '_> {
    /// Candidates with no read or write left whose declaration can go. A top-level exported name
    /// stays: exports are reads from outside.
    fn removals(&self) -> Removals {
        let scoping = self.scoping;
        let root = scoping.root_scope_id();
        let mut removals = Removals::default();
        for symbol in scoping.symbol_ids() {
            let name = scoping.symbol_name(symbol);
            if self.reads[symbol.index()] > 0
                || self.unsure.contains(&symbol)
                || !self.candidates.contains(name)
                || (scoping.symbol_scope_id(symbol) == root && self.facts.exported.contains(name))
            {
                continue;
            }
            // The declaration a fresh analysis would see: the first one still in the tree.
            let Some(mut node) = scoping
                .symbol_declarations(symbol)
                .find(|node| !self.removed.contains(node))
            else {
                continue;
            };
            // Past a type sharing the name (an interface or a type alias before it, one merged
            // symbol): the value's first declaration, which goes or stays as if the type were
            // not there (#219). The type is erased and holds no read or write: its references
            // are types', so the counts are the value's alone, and an annotation naming it is
            // erased with whatever it annotates. A value with nothing to remove (an enum, a
            // namespace) stays. Only for a symbol removal reached, never for another binding of
            // its name.
            if self.facts.types.contains(&node) {
                if !self.reached.contains(&symbol) {
                    continue;
                }
                let Some(value) = scoping
                    .symbol_declarations(symbol)
                    .find(|node| !self.removed.contains(node) && !self.facts.types.contains(node))
                else {
                    continue;
                };
                node = value;
            }
            // A surviving write needs the binding, not its value: a declarator goes without its
            // initializer, a pattern's binding gets a declarator of its own, and a bubbled
            // function or a class becomes `let f;`; anything else stays whole. A function or a
            // class a namespace (or an enum) merges into goes as unwritten: the namespace keeps
            // the binding, and a `let` could not merge with it.
            let merged = || {
                scoping.symbol_declarations(symbol).any(|node| {
                    !self.facts.types.contains(&node)
                        && !matches!(
                            self.facts.declarations.get(&node),
                            Some(Removal::Function | Removal::Class)
                        )
                })
            };
            if self.writes[symbol.index()] > 0 {
                // Every declarator and pattern of the symbol, not only the first (a `var`
                // declared twice): any of them may hold a value.
                for declaration in scoping.symbol_declarations(symbol) {
                    if self.removed.contains(&declaration) {
                        continue;
                    }
                    match self.facts.declarations.get(&declaration) {
                        Some(Removal::Declarator) if !self.stripped.contains(&declaration) => {
                            removals.initializers.insert(declaration);
                        }
                        Some(Removal::Pattern) => {
                            removals.rebound.insert(symbol);
                        }
                        _ => {}
                    }
                }
                match self.facts.declarations.get(&node) {
                    Some(Removal::Declarator | Removal::Pattern) => continue,
                    Some(Removal::Function | Removal::Class) if merged() => {}
                    Some(Removal::Function | Removal::Class) => {
                        removals.written.insert(symbol, node);
                        continue;
                    }
                    _ => continue,
                }
            }
            match self.facts.declarations.get(&node) {
                Some(Removal::Declarator | Removal::Import | Removal::Class) => {
                    removals.nodes.insert(node);
                }
                Some(Removal::Function) => {
                    removals.bubbled.insert(symbol, node);
                }
                Some(Removal::Pattern) => {
                    removals.patterns.insert(symbol);
                }
                Some(Removal::LoopBinding) | None => {}
            }
        }
        removals.generated_import = self.generated.reads == 0
            && !self.generated_unsure
            && self.candidates.contains(self.generated.name);
        removals
    }
}

/// Accounts for removed code: what it referenced becomes a candidate and is used once less, and
/// the declarations inside it are gone. Only for code already detached from the tree, by the
/// code that detached it.
struct Removed<'s, 'n, 'f> {
    state: &'s mut State<'n, 'f>,
}

impl<'a: 'n, 'n> Visit<'a> for Removed<'_, 'n, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let state = &mut *self.state;
        state.candidates.insert(it.name.as_str());
        match it.reference_id.get() {
            Some(reference_id) => {
                let reference = state.scoping.get_reference(reference_id);
                let Some(symbol) = reference.symbol_id() else {
                    return;
                };
                state.reached.insert(symbol);
                if state.facts.self_references.contains(&reference_id) {
                    return;
                }
                let count = if reference.is_read() {
                    &mut state.reads[symbol.index()]
                } else if reference.is_write() {
                    &mut state.writes[symbol.index()]
                } else {
                    return;
                };
                let first = state.accounted.insert(reference_id);
                debug_assert!(first, "`{}` accounted for twice", it.name);
                if !first {
                    return;
                }
                match count.checked_sub(1) {
                    Some(left) => *count = left,
                    None => {
                        debug_assert!(false, "`{}` used more than counted", it.name);
                        state.unsure.insert(symbol);
                    }
                }
            }
            None => {
                if it.name == state.generated.name {
                    match state.generated.reads.checked_sub(1) {
                        Some(left) => state.generated.reads = left,
                        None => {
                            debug_assert!(false, "`{}` used more than counted", it.name);
                            state.generated_unsure = true;
                        }
                    }
                }
            }
        }
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        self.state.removed.insert(it.node_id());
        walk::walk_variable_declarator(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.state.removed.insert(it.node_id());
        walk::walk_function(self, it, flags);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.state.removed.insert(it.node_id());
        walk::walk_class(self, it);
    }
}

struct Remover<'s, 'n, 'f, 'a> {
    state: &'s mut State<'n, 'f>,
    removals: Removals,
    /// While a declaration's pattern is pruned, the bindings that left it only written (never
    /// a loop's: each iteration binds it).
    rebound: Option<Vec<(Ident<'a>, SymbolId)>>,
    ast: &'f AstBuilder<'a>,
    /// Whether this round changed the tree.
    changed: bool,
}

impl<'a: 'n, 'n, 'f> Remover<'_, 'n, 'f, 'a> {
    fn account(&mut self) -> Removed<'_, 'n, 'f> {
        Removed { state: self.state }
    }

    fn removes_declarator(&mut self, declarator: &VariableDeclarator<'_>) -> bool {
        if declarator.node_id() != NodeId::DUMMY {
            return self.removals.nodes.contains(&declarator.node_id());
        }
        // A bubbled declaration's generated `const`, which binds the declaration's symbol.
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            return false;
        };
        let Some(&function) = id
            .symbol_id
            .get()
            .and_then(|symbol| self.removals.bubbled.get(&symbol))
        else {
            return false;
        };
        self.state.removed.insert(function);
        true
    }

    /// `void 0`: the value of a `const` only written.
    fn void_zero(&self) -> Expression<'a> {
        let zero = Expression::new_numeric_literal(SPAN, 0.0, None, self.ast);
        Expression::new_unary_expression(SPAN, UnaryOperator::Void, zero, self.ast)
    }

    /// The symbol a declaration binds and its declaring node, when it is only written.
    fn written(&self, id: Option<&BindingIdentifier<'_>>) -> Option<(SymbolId, NodeId)> {
        let symbol = id?.symbol_id.get()?;
        Some((symbol, *self.removals.written.get(&symbol)?))
    }

    /// Whether `declarator` loses its initializer: its binding is only written (a bubbled
    /// declaration's generated one included). It is not asked again.
    fn strips_initializer(&mut self, declarator: &VariableDeclarator<'_>) -> bool {
        let node = declarator.node_id();
        if node != NodeId::DUMMY {
            if !self.removals.initializers.contains(&node) {
                return false;
            }
            self.state.stripped.insert(node);
            return true;
        }
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            return false;
        };
        let Some(&function) = id
            .symbol_id
            .get()
            .and_then(|symbol| self.removals.written.get(&symbol))
        else {
            return false;
        };
        self.state.removed.insert(function);
        true
    }

    /// Prunes removed bindings out of a pattern. Returns whether this prune emptied it: it
    /// removed something from it and nothing left binds, for the parent to remove and account
    /// for (defaults and computed keys go with their element). A pattern the user wrote binding
    /// nothing is not emptied (#420): it stays, with its initializer or iteration. A pattern
    /// accounts only for the parts it detaches itself, and never for what it returns.
    fn prune_pattern(&mut self, pattern: &mut BindingPattern<'a>) -> bool {
        self.prune_pattern_parts(pattern) == Pruned::Emptied
    }

    fn prune_pattern_parts(&mut self, pattern: &mut BindingPattern<'a>) -> Pruned {
        match pattern {
            BindingPattern::BindingIdentifier(id) => {
                let Some(symbol) = id.symbol_id.get() else {
                    return Pruned::Kept;
                };
                if self.removals.patterns.contains(&symbol) {
                    return Pruned::Emptied;
                }
                match &mut self.rebound {
                    Some(rebound) if self.removals.rebound.contains(&symbol) => {
                        rebound.push((id.name, symbol));
                        Pruned::Emptied
                    }
                    _ => Pruned::Kept,
                }
            }
            // The default goes with the element, which its parent detaches and accounts for.
            BindingPattern::AssignmentPattern(assignment) => {
                self.prune_pattern_parts(&mut assignment.left)
            }
            BindingPattern::ObjectPattern(object) => {
                let mut changed = false;
                let mut emptied = Vec::new();
                for (index, property) in object.properties.iter_mut().enumerate() {
                    match self.prune_pattern_parts(&mut property.value) {
                        Pruned::Emptied => emptied.push(index),
                        part => changed |= part == Pruned::Changed,
                    }
                }
                if let Some(rest) = &mut object.rest {
                    match self.prune_pattern_parts(&mut rest.argument) {
                        // A removed object rest stays, bound to a fresh name (#422): the rest
                        // copies every remaining own enumerable property, so getters and Proxy
                        // traps (`ownKeys`, `getOwnPropertyDescriptor`, `get`) run, and an
                        // object rest's target must be an identifier. The minted binding has no
                        // symbol: it binds nothing for emptiness, so a pattern binding nothing
                        // else goes whole, as below, and later rounds keep it.
                        Pruned::Emptied => {
                            let name = self.state.names.fresh(base_name(&rest.argument), self.ast);
                            let fresh =
                                BindingPattern::new_binding_identifier(SPAN, name, self.ast);
                            let removed = std::mem::replace(&mut rest.argument, fresh);
                            self.account().visit_binding_pattern(&removed);
                            self.changed = true;
                            changed = true;
                        }
                        part => changed |= part == Pruned::Changed,
                    }
                }
                if object.rest.is_some() {
                    // Beside a rest, a removed property keeps its key, bound to a fresh name
                    // (#422): the rest copies every property the pattern does not name, so
                    // without the key it would copy that one too (a kept rest gains the key, a
                    // getter or a trap runs in another order). The key's code stays with it; its
                    // value's default and nested pattern go, as removed code.
                    for &index in &emptied {
                        let property = &mut object.properties[index];
                        let name = self.state.names.fresh(base_name(&property.value), self.ast);
                        let fresh = BindingPattern::new_binding_identifier(SPAN, name, self.ast);
                        let removed = std::mem::replace(&mut property.value, fresh);
                        property.shorthand = false;
                        self.account().visit_binding_pattern(&removed);
                    }
                } else {
                    for &index in emptied.iter().rev() {
                        let removed = object.properties.remove(index);
                        self.account().visit_binding_property(&removed);
                    }
                }
                if !emptied.is_empty() {
                    self.changed = true;
                    changed = true;
                }
                Pruned::after(changed, pattern)
            }
            BindingPattern::ArrayPattern(array) => {
                let mut changed = false;
                for element in array.elements.iter_mut() {
                    let Some(pattern) = element.as_binding_pattern_mut() else {
                        continue;
                    };
                    match self.prune_pattern_parts(pattern) {
                        Pruned::Emptied => {
                            let hole = ArrayPatternElement::new_elision(SPAN, self.ast);
                            let removed = std::mem::replace(element, hole).into_binding_pattern();
                            self.account().visit_binding_pattern(&removed);
                            self.changed = true;
                            changed = true;
                        }
                        part => changed |= part == Pruned::Changed,
                    }
                }
                if let Some(rest) = &mut array.rest {
                    match self.prune_pattern_parts(&mut rest.argument) {
                        // A removed rest element stays as `...[]` (#419): a rest drains the
                        // iterator and never calls `return()`, and without one destructuring
                        // stops after the last element and calls it. A pattern binding nothing
                        // else goes whole, `...[]` with it, as below.
                        Pruned::Emptied => {
                            let empty = BindingPattern::new_array_pattern(
                                SPAN,
                                ArenaVec::new_in(self.ast),
                                None,
                                self.ast,
                            );
                            let removed = std::mem::replace(&mut rest.argument, empty);
                            self.account().visit_binding_pattern(&removed);
                            self.changed = true;
                            changed = true;
                        }
                        part => changed |= part == Pruned::Changed,
                    }
                }
                // A removed element leaves a hole, trailing ones too (#414): a hole still takes
                // its item from the iterator, so a `...rest` after it keeps the same items and an
                // iterator is stepped as often as before. A pattern this prune left binding
                // nothing goes with its iteration, as the rest of the removed code does.
                Pruned::after(changed, pattern)
            }
        }
    }

    /// Prunes removed declarators out of a declaration, wherever it sits. Returns whether none
    /// is left.
    fn prune_declaration(&mut self, declaration: &mut VariableDeclaration<'a>) -> bool {
        let mut index = 0;
        let rebindable = matches!(
            declaration.kind,
            VariableDeclarationKind::Let | VariableDeclarationKind::Var
        );
        let mut rebound = Vec::new();
        while index < declaration.declarations.len() {
            let declarator = &mut declaration.declarations[index];
            if self.strips_initializer(declarator) {
                if let Some(init) = declarator.init.take() {
                    self.account().visit_expression(&init);
                    // A `const` (or `using`) needs a value: `void 0`, its write still a
                    // TypeError.
                    if !rebindable {
                        declarator.init = Some(self.void_zero());
                    }
                    self.changed = true;
                }
                index += 1;
                continue;
            }
            let remove = self.removes_declarator(declarator)
                || (!matches!(declarator.id, BindingPattern::BindingIdentifier(_)) && {
                    // A binding only written leaves the pattern for a declarator of its own.
                    self.rebound = Some(Vec::new());
                    let emptied = self.prune_pattern(&mut declarator.id);
                    rebound.extend(self.rebound.take().into_iter().flatten());
                    emptied
                });
            if remove {
                // The initializer goes with its declarator, so its references cascade.
                let removed = declaration.declarations.remove(index);
                self.account().visit_variable_declarator(&removed);
                self.changed = true;
            } else {
                index += 1;
            }
        }
        for (name, symbol) in rebound {
            let mut declarator = binding_declarator(name, symbol, self.ast);
            if !rebindable {
                declarator.init = Some(self.void_zero());
            }
            declaration.declarations.push(declarator);
            self.changed = true;
        }
        declaration.declarations.is_empty()
    }

    /// Whether `statement` was a declaration (possibly behind labels) that pruning emptied.
    fn statement_fully_removed(&mut self, statement: &mut Statement<'a>) -> bool {
        match statement {
            Statement::VariableDeclaration(declaration) => self.prune_declaration(declaration),
            // An emptied labeled declaration takes its labels with it.
            Statement::LabeledStatement(labeled) => self.statement_fully_removed(&mut labeled.body),
            _ => false,
        }
    }

    /// An emptied declaration as an `if` or loop body becomes `{}`.
    fn empty_removed_body(&mut self, body: &mut Statement<'a>) {
        if self.statement_fully_removed(body) {
            *body = Statement::new_block_statement(SPAN, ArenaVec::new_in(self.ast), self.ast);
            self.changed = true;
        }
    }

    /// Prunes an import's removed specifiers. Returns whether the declaration stays.
    fn prune_import(&mut self, import: &mut ImportDeclaration<'a>) -> bool {
        let Some(specifiers) = &mut import.specifiers else {
            return true;
        };
        let had = specifiers.len();
        let generated = self
            .removals
            .generated_import
            .then_some(self.state.generated.name);
        let removals = &self.removals;
        let removed = &mut self.state.removed;
        specifiers.retain(|specifier| {
            let (node, local) = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(it) => (it.node_id(), &it.local),
                ImportDeclarationSpecifier::ImportDefaultSpecifier(it) => (it.node_id(), &it.local),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(it) => {
                    (it.node_id(), &it.local)
                }
            };
            // The generated import has no id of its own; it is the one spelled so.
            let remove = if node == NodeId::DUMMY {
                generated == Some(local.name.as_str())
            } else {
                removals.nodes.contains(&node)
            };
            if remove {
                removed.insert(node);
            }
            !remove
        });
        let pruned = specifiers.len() != had;
        if pruned {
            self.changed = true;
        }
        // A pruned import left with type-only specifiers would still emit a bare module edge to
        // the server module: it goes with its last value specifier (solid-start #2273).
        let type_only = import.import_kind.is_type()
            || specifiers.iter().all(|specifier| {
                matches!(specifier, ImportDeclarationSpecifier::ImportSpecifier(it)
                    if it.import_kind.is_type())
            });
        !(had > 0 && (specifiers.is_empty() || (pruned && type_only)))
    }
}

impl<'a: 'n, 'n> VisitMut<'a> for Remover<'_, 'n, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstType) {
        solid_kernel::work::tick();
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        let mut index = 0;
        while index < statements.len() {
            let keep =
                match &mut statements[index] {
                    Statement::ClassDeclaration(class)
                        if self.removals.nodes.contains(&class.node_id()) =>
                    {
                        self.account().visit_class(class);
                        false
                    }
                    // Only written: the binding stays, without the class (an ambient class
                    // binds nothing to keep: its writes are a global's).
                    Statement::ClassDeclaration(class)
                        if !class.declare
                            && let Some((symbol, node)) = self.written(class.id.as_ref()) =>
                    {
                        self.account().visit_class(class);
                        self.state.removed.insert(node);
                        let name = class.id.as_ref().expect("checked above").name;
                        statements[index] = let_statement(name, symbol, self.ast);
                        self.changed = true;
                        true
                    }
                    statement @ (Statement::VariableDeclaration(_)
                    | Statement::LabeledStatement(_)) => !self.statement_fully_removed(statement),
                    Statement::ImportDeclaration(import) => self.prune_import(import),
                    // A bubbled declaration the pass left a declaration, by its symbol: the node
                    // the symbol was found by may be an overload signature bubbling dropped.
                    Statement::FunctionDeclaration(function)
                        if function.id.as_ref().is_some_and(|id| {
                            id.symbol_id
                                .get()
                                .is_some_and(|symbol| self.removals.bubbled.contains_key(&symbol))
                        }) =>
                    {
                        self.account()
                            .visit_function(function, ScopeFlags::Function);
                        false
                    }
                    // Only written: the binding stays, without the function.
                    Statement::FunctionDeclaration(function)
                        if let Some((symbol, node)) = self.written(function.id.as_ref()) =>
                    {
                        self.account()
                            .visit_function(function, ScopeFlags::Function);
                        self.state.removed.insert(node);
                        let name = function.id.as_ref().expect("checked above").name;
                        statements[index] = let_statement(name, symbol, self.ast);
                        self.changed = true;
                        true
                    }
                    _ => true,
                };
            if keep {
                index += 1;
            } else {
                statements.remove(index);
                self.changed = true;
            }
        }
        for statement in statements.iter_mut() {
            walk_mut::walk_statement(self, statement);
        }
    }

    /// An emptied `for` init drops (`for (;;)`).
    fn visit_for_statement(&mut self, it: &mut ForStatement<'a>) {
        if let Some(ForStatementInit::VariableDeclaration(declaration)) = &mut it.init
            && self.prune_declaration(declaration)
        {
            it.init = None;
            self.changed = true;
        }
        self.empty_removed_body(&mut it.body);
        walk_mut::walk_for_statement(self, it);
    }

    /// A loop's binding pattern prunes element by element, but stays (as `{}` or `[]`) for the
    /// iteration.
    fn visit_for_in_statement(&mut self, it: &mut ForInStatement<'a>) {
        self.prune_loop_left(&mut it.left);
        self.empty_removed_body(&mut it.body);
        walk_mut::walk_for_in_statement(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &mut ForOfStatement<'a>) {
        self.prune_loop_left(&mut it.left);
        self.empty_removed_body(&mut it.body);
        walk_mut::walk_for_of_statement(self, it);
    }

    /// An emptied `if` arm becomes `{}`; an emptied `else` drops.
    fn visit_if_statement(&mut self, it: &mut IfStatement<'a>) {
        self.empty_removed_body(&mut it.consequent);
        if let Some(alternate) = &mut it.alternate
            && self.statement_fully_removed(alternate)
        {
            it.alternate = None;
            self.changed = true;
        }
        walk_mut::walk_if_statement(self, it);
    }

    fn visit_while_statement(&mut self, it: &mut WhileStatement<'a>) {
        self.empty_removed_body(&mut it.body);
        walk_mut::walk_while_statement(self, it);
    }

    fn visit_do_while_statement(&mut self, it: &mut DoWhileStatement<'a>) {
        self.empty_removed_body(&mut it.body);
        walk_mut::walk_do_while_statement(self, it);
    }
}

impl<'a: 'n, 'n> Remover<'_, 'n, '_, 'a> {
    fn prune_loop_left(&mut self, left: &mut ForStatementLeft<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = left {
            for declarator in declaration.declarations.iter_mut() {
                if !matches!(declarator.id, BindingPattern::BindingIdentifier(_)) {
                    self.prune_pattern(&mut declarator.id);
                }
            }
        }
    }
}

/// What pruning did to a pattern.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pruned {
    /// Nothing removed from it.
    Kept,
    /// Something removed from it, and something left binds.
    Changed,
    /// Something removed from it, and nothing left binds.
    Emptied,
}

impl Pruned {
    fn after(changed: bool, pattern: &BindingPattern<'_>) -> Self {
        match (changed, binds_nothing(pattern)) {
            (false, _) => Self::Kept,
            (true, false) => Self::Changed,
            (true, true) => Self::Emptied,
        }
    }
}

/// Whether `pattern` binds no name (holes, `[]`, `{}` and patterns of them). A binding with no
/// symbol is one this pass minted for a removed object rest (#422), which nothing reads: it
/// counts as binding nothing.
fn binds_nothing(pattern: &BindingPattern<'_>) -> bool {
    match pattern {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get().is_none(),
        BindingPattern::AssignmentPattern(assignment) => binds_nothing(&assignment.left),
        BindingPattern::ObjectPattern(object) => {
            object
                .properties
                .iter()
                .all(|property| binds_nothing(&property.value))
                && object
                    .rest
                    .as_ref()
                    .is_none_or(|rest| binds_nothing(&rest.argument))
        }
        BindingPattern::ArrayPattern(array) => {
            array
                .elements
                .iter()
                .all(|element| element.as_binding_pattern().is_none_or(binds_nothing))
                && array
                    .rest
                    .as_ref()
                    .is_none_or(|rest| binds_nothing(&rest.argument))
        }
    }
}

/// The base of a name minted in `pattern`'s place: the name it binds, or `value`.
fn base_name<'p>(pattern: &'p BindingPattern<'_>) -> &'p str {
    match pattern {
        BindingPattern::BindingIdentifier(id) => id.name.as_str(),
        BindingPattern::AssignmentPattern(assignment) => base_name(&assignment.left),
        _ => "value",
    }
}

/// `name` (in a declaration, with no initializer), binding `symbol`.
fn binding_declarator<'a>(
    name: Ident<'a>,
    symbol: SymbolId,
    ast: &AstBuilder<'a>,
) -> VariableDeclarator<'a> {
    let id = BindingPattern::new_binding_identifier(SPAN, name, ast);
    if let BindingPattern::BindingIdentifier(binding) = &id {
        binding.symbol_id.set(Some(symbol));
    }
    VariableDeclarator::new(SPAN, id, None, None, false, ast)
}

/// `let name;`, binding `symbol`.
fn let_statement<'a>(name: Ident<'a>, symbol: SymbolId, ast: &AstBuilder<'a>) -> Statement<'a> {
    let declarator = binding_declarator(name, symbol, ast);
    Statement::VariableDeclaration(VariableDeclaration::boxed(
        SPAN,
        VariableDeclarationKind::Let,
        ArenaVec::from_value_in(declarator, ast),
        false,
        ast,
    ))
}
