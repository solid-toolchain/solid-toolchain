//! What dead-code removal may remove after the client build replaces server functions.
//!
//! The client build replaces each extracted function with a reference, so whatever only those
//! bodies used must go: that is the guarantee server code does not reach the browser. Removal
//! starts from the names the replaced bodies referenced ("orphans"), and spreads to the names
//! each removed declaration referenced. Bindings that were unreferenced before the transform
//! are not orphans and stay, and so does any binding a surviving reference reads. A binding
//! only written keeps its binding and loses its value: a `let` or `var` goes without its
//! initializer (a surviving assignment to a removed binding throws a ReferenceError, and the
//! initializer may hold server code, or the binding's own write in a lazy initializer).
//!
//! The counts here describe the tree as the server-function pass leaves it, not the original:
//! the replaced bodies are gone, and so are the type parameters and return types of bubbled
//! function declarations and the overload signatures bubbling drops, and a bubbled function
//! reads `f` inside its own body as itself (the function expression's name, once extracted),
//! a read that never keeps it. What bubbling does with each declaration is its list's [`crate::server::plan`]: a
//! declaration it leaves in place (in a `switch` case, or a name bound twice) is counted as
//! written.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::{node::NodeId, reference::ReferenceId, scope::ScopeFlags, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::server::{
    BodyPlans, Cases, Hoist, List, ServerFacts, anonymous_default, bubbled, case_plan, cases,
    default_signature, dropped_signature, hoist, overload_signature, plan,
};

pub struct DceFacts {
    /// Names the replaced functions referenced: the bindings removal starts from.
    pub orphans: FxHashSet<String>,
    /// The symbols they referenced, exactly: the only bindings whose declarations removal looks
    /// past a type for (another binding of the name, in a block or a `switch`, is never one).
    pub orphan_symbols: FxHashSet<SymbolId>,
    /// Read references to each symbol (by index) in the transformed tree (`x++` included).
    pub reads: Vec<u32>,
    /// Write-only references to each symbol (by index) in the transformed tree: they keep the
    /// binding, not its value.
    pub writes: Vec<u32>,
    /// How each removable declaration goes, keyed by the node `Scoping` records as declaring
    /// a symbol. A declaring node that is not here (a parameter, a catch binding) stays.
    pub declarations: FxHashMap<NodeId, Removal>,
    /// Interfaces and type aliases: declaring nodes with nothing to remove. The value of the
    /// same name (one merged symbol, whose first declaration a type may be) goes or stays as
    /// its own declaration says, as if the type were not there (#219).
    pub types: FxHashSet<NodeId>,
    /// Names the module exports; a top-level binding with one of them stays.
    pub exported: FxHashSet<String>,
    /// References inside a bubbled function to its own name: reads from inside the code that
    /// goes with it (or, extracted, of the function expression's name), never counted.
    pub self_references: FxHashSet<ReferenceId>,
    /// A direct `eval` outside the replaced functions can read any binding: nothing is removed.
    pub direct_eval: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// `const x = ...`: the declarator goes.
    Declarator,
    /// A name in a destructuring pattern, a loop's included: the pattern element goes.
    Pattern,
    /// `for (const x of xs)`: the loop needs its binding.
    LoopBinding,
    /// An import specifier goes, and its declaration with its last value specifier.
    Import,
    /// A function declaration, bubbled to the top of its list as itself (its statement goes),
    /// or into `const f = <reference>` once extracted (that declarator, which binds the same
    /// symbol, goes).
    Function,
    /// A class declaration statement goes.
    Class,
}

pub(crate) fn analyze(program: &Program<'_>, scoping: &Scoping, server: &ServerFacts) -> DceFacts {
    let mut walker = Walker {
        scoping,
        sites: server.sites.iter().map(|site| site.function).collect(),
        in_site: false,
        erased: false,
        own_names: Vec::new(),
        plans: BodyPlans::default(),
        cases: Cases::Kept {
            bind_discriminant: false,
        },
        facts: DceFacts {
            orphans: FxHashSet::default(),
            orphan_symbols: FxHashSet::default(),
            reads: vec![0; scoping.symbols_len()],
            writes: vec![0; scoping.symbols_len()],
            declarations: FxHashMap::default(),
            types: FxHashSet::default(),
            exported: exported_names(program),
            self_references: FxHashSet::default(),
            direct_eval: false,
        },
    };
    walker.visit_program(program);
    walker.facts
}

/// Exported names as the bubbled module spells them: `export function f` became `export { f }`
/// and `export default function f` became `export default f`.
fn exported_names(program: &Program<'_>) -> FxHashSet<String> {
    let mut names = FxHashSet::default();
    for statement in &program.body {
        match statement {
            Statement::ExportNamedDeclaration(export) => {
                for specifier in &export.specifiers {
                    if let Some(local) = specifier.local.identifier_name() {
                        names.insert(local.to_string());
                    }
                }
            }
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(declaration) => {
                    for declarator in &declaration.declarations {
                        for id in declarator.id.get_binding_identifiers() {
                            names.insert(id.name.to_string());
                        }
                    }
                }
                Declaration::FunctionDeclaration(function) => {
                    names.extend(function.id.as_ref().map(|id| id.name.to_string()));
                }
                Declaration::ClassDeclaration(class) => {
                    names.extend(class.id.as_ref().map(|id| id.name.to_string()));
                }
                _ => {}
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::Identifier(identifier) => {
                    names.insert(identifier.name.to_string());
                }
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    names.extend(function.id.as_ref().map(|id| id.name.to_string()));
                }
                _ => {}
            },
            _ => {}
        }
    }
    names
}

struct Walker<'s> {
    scoping: &'s Scoping,
    sites: FxHashSet<NodeId>,
    /// Inside a replaced function: gone from the transformed tree.
    in_site: bool,
    /// Inside the type parameters or return type of a bubbled declaration: gone too.
    erased: bool,
    /// The symbols of the bubbled declarations being walked.
    own_names: Vec<SymbolId>,
    plans: BodyPlans,
    /// How bubbling treats the cases of the `switch` being walked.
    cases: Cases,
    facts: DceFacts,
}

impl Walker<'_> {
    /// Whether the pass extracts a function declaration: a site's.
    fn is_site(&self) -> impl Fn(&Function<'_>) -> bool + '_ {
        |function| self.sites.contains(&function.node_id())
    }

    fn enter_function(&mut self, function: &Function<'_>) {
        let mut plans = std::mem::take(&mut self.plans);
        plans.enter_function(function, self.is_site());
        self.plans = plans;
    }

    /// A statement list as the pass leaves it, under its plan.
    fn list<'a>(&mut self, statements: &[Statement<'a>], plan: Option<&[Hoist]>) {
        self.list_dropping(statements, plan, false);
    }

    /// [`Walker::list`]; `default_signatures`: the anonymous default export's overload
    /// signatures go with its extracted implementation (the program's list only).
    fn list_dropping<'a>(
        &mut self,
        statements: &[Statement<'a>],
        plan: Option<&[Hoist]>,
        default_signatures: bool,
    ) {
        for (index, statement) in statements.iter().enumerate() {
            if default_signatures && default_signature(statement) {
                continue;
            }
            match (hoist(plan, index, statement), bubbled(statement)) {
                // A `const`, `var` or `let` that binds the declaration's symbol (a `let`
                // above the `switch` for a case's).
                (Hoist::Const | Hoist::Var | Hoist::AboveSwitch, Some(function)) => {
                    self.visit_bubbled(function);
                }
                // Extracted, bound to nothing: the declaration's binding is another's.
                (Hoist::Unbound, Some(function)) => {
                    self.visit_function(function, ScopeFlags::Function);
                }
                // Dropped with its implementation's bubbling: it reads nothing, and the
                // implementation's `const` goes in its name (the symbol's first declaration).
                _ if dropped_signature(statement) => {
                    let signature = overload_signature(statement).expect("a signature");
                    self.declare(signature.node_id(), Removal::Function);
                }
                _ => self.visit_statement(statement),
            }
        }
    }

    fn declare(&mut self, node: NodeId, removal: Removal) {
        if !self.in_site {
            self.facts.declarations.insert(node, removal);
        }
    }

    /// Walks a bubbled function: what bubbling clears is erased, and its own name refers to
    /// the function expression inside it.
    fn visit_bubbled(&mut self, function: &Function<'_>) {
        let site = self.sites.contains(&function.node_id());
        // The `const` stays even when its function is extracted (the reference is its value).
        self.declare(function.node_id(), Removal::Function);
        let was_in_site = self.in_site;
        self.in_site |= site;
        let own = function.id.as_ref().and_then(|id| id.symbol_id.get());
        self.own_names.extend(own);
        if let Some(id) = &function.id {
            self.visit_binding_identifier(id);
        }
        let was_erased = std::mem::replace(&mut self.erased, true);
        if let Some(parameters) = &function.type_parameters {
            self.visit_ts_type_parameter_declaration(parameters);
        }
        if let Some(return_type) = &function.return_type {
            self.visit_ts_type_annotation(return_type);
        }
        self.erased = was_erased;
        if let Some(this) = &function.this_param {
            self.visit_ts_this_parameter(this);
        }
        self.visit_formal_parameters(&function.params);
        self.enter_function(function);
        if let Some(body) = &function.body {
            self.visit_function_body(body);
        }
        if own.is_some() {
            self.own_names.pop();
        }
        self.in_site = was_in_site;
    }

    fn walk_site(&mut self, walk: impl FnOnce(&mut Self)) {
        let was_in_site = std::mem::replace(&mut self.in_site, true);
        walk(self);
        self.in_site = was_in_site;
    }
}

impl<'a> Visit<'a> for Walker<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    /// A block's list (the other lists are their owners').
    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        self.list(statements, None);
    }

    fn visit_program(&mut self, program: &Program<'a>) {
        let plan = plan(&program.body, List::Scope, None, self.is_site());
        let default_signatures = program
            .body
            .iter()
            .filter_map(anonymous_default)
            .any(|function| self.sites.contains(&function.node_id()));
        self.list_dropping(&program.body, plan.as_deref(), default_signatures);
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        let plan = self.plans.take(body);
        self.list(&body.statements, plan.as_deref());
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let mut plans = std::mem::take(&mut self.plans);
        plans.enter_arrow(arrow, self.is_site());
        self.plans = plans;
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        let plan = plan(&block.body, List::Scope, None, self.is_site());
        self.list(&block.body, plan.as_deref());
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        let plan = plan(&block.body, List::Scope, None, self.is_site());
        self.list(&block.body, plan.as_deref());
    }

    fn visit_switch_statement(&mut self, switch: &SwitchStatement<'a>) {
        let cases = cases(switch, self.is_site());
        let outer = std::mem::replace(&mut self.cases, cases);
        walk::walk_switch_statement(self, switch);
        self.cases = outer;
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        if let Some(test) = &case.test {
            self.visit_expression(test);
        }
        let plan = case_plan(&case.consequent, self.cases, self.is_site());
        self.list(&case.consequent, plan.as_deref());
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if self.in_site && !self.erased {
            self.facts.orphans.insert(it.name.to_string());
        }
        let Some(reference_id) = it.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference_id);
        let Some(symbol) = reference.symbol_id() else {
            return;
        };
        if self.in_site && !self.erased {
            self.facts.orphan_symbols.insert(symbol);
        }
        if self.own_names.contains(&symbol) {
            self.facts.self_references.insert(reference_id);
            return;
        }
        if !self.in_site && !self.erased {
            if reference.is_read() {
                self.facts.reads[symbol.index()] += 1;
            } else if reference.is_write() {
                self.facts.writes[symbol.index()] += 1;
            }
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        let function = match expression {
            Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
            Expression::FunctionExpression(function) => Some(function.node_id()),
            _ => None,
        };
        if function.is_some_and(|id| self.sites.contains(&id)) {
            self.walk_site(|walker| walk::walk_expression(walker, expression));
        } else {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.in_site
            && let Expression::Identifier(callee) = &call.callee
            && callee.name == "eval"
            && !callee.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_some()
            })
        {
            self.facts.direct_eval = true;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let removal = match declarator.id {
            BindingPattern::BindingIdentifier(_) => Removal::Declarator,
            _ => Removal::Pattern,
        };
        self.declare(declarator.node_id(), removal);
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        walk::walk_for_in_statement(self, it);
        mark_loop_binding(self, &it.left);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        walk::walk_for_of_statement(self, it);
        mark_loop_binding(self, &it.left);
    }

    fn visit_import_specifier(&mut self, it: &ImportSpecifier<'a>) {
        self.declare(it.node_id(), Removal::Import);
    }

    fn visit_import_default_specifier(&mut self, it: &ImportDefaultSpecifier<'a>) {
        self.declare(it.node_id(), Removal::Import);
    }

    fn visit_import_namespace_specifier(&mut self, it: &ImportNamespaceSpecifier<'a>) {
        self.declare(it.node_id(), Removal::Import);
    }

    fn visit_ts_interface_declaration(&mut self, it: &TSInterfaceDeclaration<'a>) {
        self.facts.types.insert(it.node_id());
        walk::walk_ts_interface_declaration(self, it);
    }

    fn visit_ts_type_alias_declaration(&mut self, it: &TSTypeAliasDeclaration<'a>) {
        self.facts.types.insert(it.node_id());
        walk::walk_ts_type_alias_declaration(self, it);
    }

    /// `import x = a.b` (`a`, `export import`) compiles to `var x = a.b`, a read of `a`, but the
    /// scoping binds `a` there only to a namespace, an enum or an import: against any other
    /// binding (a `const`, tsc-rejected) the reference stays unresolved and the count misses it
    /// (#226). The binding of that name a fresh resolution would find is read once more; this
    /// declaration is never removed, so the read is never subtracted, and the binding stays.
    fn visit_ts_import_equals_declaration(&mut self, declaration: &TSImportEqualsDeclaration<'a>) {
        if declaration.import_kind.is_value()
            && !self.in_site
            && !self.erased
            && let Some(identifier) = import_equals_root(&declaration.module_reference)
            && let Some(reference) = identifier.reference_id.get()
            && let reference = self.scoping.get_reference(reference)
            && reference.symbol_id().is_none()
            && let Some(symbol) = self
                .scoping
                .find_binding(reference.scope_id(), identifier.name)
        {
            self.facts.reads[symbol.index()] += 1;
        }
        walk::walk_ts_import_equals_declaration(self, declaration);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if class.is_declaration() {
            self.declare(class.node_id(), Removal::Class);
        }
        walk::walk_class(self, class);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.enter_function(function);
        if self.sites.contains(&function.node_id()) {
            self.walk_site(|walker| walk::walk_function(walker, function, flags));
        } else {
            walk::walk_function(self, function, flags);
        }
    }
}

/// The leftmost name of an import-equals entity (`a` in `a.b.c`); none for `require(...)`.
fn import_equals_root<'r, 'a>(
    reference: &'r TSModuleReference<'a>,
) -> Option<&'r IdentifierReference<'a>> {
    let mut name = match reference {
        TSModuleReference::IdentifierReference(identifier) => return Some(identifier),
        TSModuleReference::QualifiedName(name) => &name.left,
        TSModuleReference::ExternalModuleReference(_) => return None,
    };
    loop {
        match name {
            TSTypeName::IdentifierReference(identifier) => return Some(identifier),
            TSTypeName::QualifiedName(qualified) => name = &qualified.left,
            TSTypeName::ThisExpression(_) => return None,
        }
    }
}

/// A loop's single binding cannot go: the iteration needs it.
fn mark_loop_binding(walker: &mut Walker<'_>, left: &ForStatementLeft<'_>) {
    if let ForStatementLeft::VariableDeclaration(declaration) = left {
        for declarator in &declaration.declarations {
            if matches!(declarator.id, BindingPattern::BindingIdentifier(_)) {
                walker.declare(declarator.node_id(), Removal::LoopBinding);
            }
        }
    }
}
