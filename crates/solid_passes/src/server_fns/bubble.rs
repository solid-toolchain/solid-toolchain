//! Bubbling: a named function declaration goes to the top of its statement list, so exports
//! keep working and extraction only meets expressions. Each list holds its hoisted declarations
//! last to first (Babel unshifted them one by one).
//!
//! A server function becomes `const f = function f() {}` there (a `let` where the module
//! writes its name: a write to a function's binding works), and the reference takes the
//! function's place. `export function f` leaves `export { f }` in its place, `export default
//! function f` leaves `export default f`; in a namespace, where `export { f }` is not allowed,
//! `export function f` is hoisted as `export const f = function f() {}` and leaves nothing.
//!
//! Any other declaration is hoisted as itself, its `export` included, its types erased as the
//! `const` erased them (the reference transform turns it into a `const` too, #193): a function
//! declaration is instantiated when its scope is entered, before any code of the scope runs,
//! so the move is unobservable in strict code, while a `const` would leave it uninitialized
//! until its statement runs (a module of an import cycle calling it when it loads, a default
//! export read early) and reject a write to it.
//!
//! Where a `const` would not behave as the declaration did, the list's plan
//! ([`solid_semantic::server::plan`]) says otherwise: a declaration in a `switch` case, or one
//! whose name another declaration of its var scope binds, stays where it is; a server function
//! there is hoisted above the `switch` (`{ let f = function f() {}; switch (…) {…} }`: a `let`,
//! writable as the declaration's binding was), or as `var f = function f() {}` (an expression
//! bound to nothing when a later declaration of its name overrides it). A `switch` whose cases
//! the plan does not prove can be kept ([`Cases::Bubbled`]: an `eval` that could observe the
//! hoisting, a server function's name declared twice) is bubbled as the reference transform
//! does, each case's declarations as `const`s at the top of the case.
//!
//! The pass does not run this on a module where pass hygiene answers for one of its moves (a
//! direct `eval`, a `with`, a sloppy function declared in a block, a server function's name
//! declared twice): the server facts report it as an error first
//! ([`solid_semantic::server::hygiene`]). That covers the `var`, the unbound expression and the
//! bubbled `switch` above, which stay only so the walks that read the plans agree.
//!
//! Ambient `declare function f(): T;` stays where it is: it has no body to hoist. An
//! implementation's overload signatures go with it (the `const` has no types, and a signature
//! left in place would declare the name again).

use oxc_allocator::{TakeIn, Vec as ArenaVec};
use oxc_ast::{ast::*, builder::AstBuilder};
use oxc_ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc_span::SPAN;
use oxc_syntax::{node::NodeId, scope::ScopeFlags};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::server::{
    Cases, Hoist, List, bubbled, case_plan, cases, dropped_signature, hoist as planned,
    overload_signature, plan, top_level_plan,
};

use super::{UniqueNames, export_name, function_expression, function_to_declaration};

/// A hoisted declaration, and what (if anything) it leaves where it was.
fn hoist<'a>(statement: Statement<'a>, ast: &AstBuilder<'a>) -> (Box<'a>, Option<Statement<'a>>) {
    match statement {
        Statement::FunctionDeclaration(function) => (function, None),
        Statement::ExportDeclaration(export) => {
            let Declaration::FunctionDeclaration(function) = export.unbox().declaration else {
                unreachable!("only function declarations are hoisted");
            };
            let name = function
                .id
                .as_ref()
                .expect("hoisted functions are named")
                .name;
            (function, Some(export_name(name, ast)))
        }
        Statement::ExportDefaultDeclaration(mut export) => {
            let ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                export.declaration.take_in(ast)
            else {
                unreachable!("only function declarations are hoisted");
            };
            let name = function
                .id
                .as_ref()
                .expect("hoisted functions are named")
                .name;
            export.declaration = ExportDefaultDeclarationKind::new_identifier(SPAN, name, ast);
            (function, Some(Statement::ExportDefaultDeclaration(export)))
        }
        _ => unreachable!("only function declarations are hoisted"),
    }
}

type Box<'a> = oxc_allocator::Box<'a, Function<'a>>;

/// Bubbles every statement list of the program, function bodies included. `extracted` holds
/// the functions the pass extracts; `names` gives the `switch` discriminant a binding when it
/// reads a name hoisted above it.
pub(super) fn bubble_declarations<'a>(
    program: &mut Program<'a>,
    ast: &AstBuilder<'a>,
    extracted: &FxHashSet<NodeId>,
    names: &mut UniqueNames<'_>,
) {
    // Only a server function's binding is a variable the pass declares.
    let written = if extracted.is_empty() {
        FxHashSet::default()
    } else {
        written_names(program)
    };
    Bubbler {
        ast,
        extracted,
        written,
        names,
        plans: FxHashMap::default(),
        cases: Cases::Kept {
            bind_discriminant: false,
        },
    }
    .visit_program(program);
}

struct Bubbler<'b, 'n, 'f, 'a> {
    ast: &'b AstBuilder<'a>,
    extracted: &'b FxHashSet<NodeId>,
    /// The names the module writes ([`written_names`]).
    written: FxHashSet<String>,
    names: &'n mut UniqueNames<'f>,
    /// The plans of the function bodies being entered, by the body's id (only those that are
    /// not the default).
    plans: FxHashMap<NodeId, Vec<Hoist>>,
    /// How bubbling treats the cases of the `switch` being walked.
    cases: Cases,
}

impl<'a> Bubbler<'_, '_, '_, 'a> {
    fn is_site(&self) -> impl Fn(&Function<'a>) -> bool + '_ {
        |function| self.extracted.contains(&function.node_id())
    }

    fn enter(&mut self, body: Option<&FunctionBody<'a>>, params: &FormalParameters<'a>) {
        let Some(body) = body else {
            return;
        };
        if let Some(plan) = plan(&body.statements, List::Scope, Some(params), self.is_site()) {
            self.plans.insert(body.node_id(), plan);
        }
    }

    /// Bubbles one statement list under its plan. `module_block`: a namespace body.
    fn list(
        &mut self,
        statements: &mut ArenaVec<'a, Statement<'a>>,
        plan: Option<Vec<Hoist>>,
        module_block: bool,
    ) {
        let plan = plan.as_deref();
        if !statements
            .iter()
            .enumerate()
            .any(|(index, statement)| planned(plan, index, statement).moves())
        {
            for statement in statements.iter_mut() {
                self.visit_statement(statement);
            }
            return;
        }
        let ast = self.ast;
        let mut hoisted = Vec::new();
        let mut rest = Vec::with_capacity(statements.len());
        for (index, mut statement) in statements.take_in(ast).into_iter().enumerate() {
            let how = planned(plan, index, &statement);
            if !how.moves() {
                if !dropped_signature(&statement) {
                    self.visit_statement(&mut statement);
                    rest.push(statement);
                }
                continue;
            }
            let site = bubbled(&statement)
                .is_some_and(|function| self.extracted.contains(&function.node_id()));
            if how == Hoist::Const && !site {
                self.visit_statement(&mut statement);
                erase_types(&mut statement);
                hoisted.push(statement);
                continue;
            }
            let exported = matches!(statement, Statement::ExportDeclaration(_));
            let (mut function, left) = hoist(statement, ast);
            self.visit_function(&mut function, ScopeFlags::Function);
            let declaration = match how {
                Hoist::Var => function_to_declaration(function, VariableDeclarationKind::Var, ast),
                Hoist::Unbound => {
                    Statement::new_expression_statement(SPAN, function_expression(function), ast)
                }
                _ => {
                    let kind = binding_kind(&function, &self.written);
                    function_to_declaration(function, kind, ast)
                }
            };
            if module_block && exported && how != Hoist::Unbound {
                hoisted.push(export_declaration(declaration, ast));
            } else {
                hoisted.push(declaration);
                rest.extend(left);
            }
        }
        statements.reserve(hoisted.len() + rest.len());
        statements.extend(hoisted.into_iter().rev());
        statements.extend(rest);
    }

    /// The server functions declared in `switch`'s cases, taken out of them in source order.
    fn take_case_sites(&mut self, switch: &mut SwitchStatement<'a>) -> Vec<Box<'a>> {
        let ast = self.ast;
        let mut moved = Vec::new();
        for case in &mut switch.cases {
            let Some(plan) = plan(&case.consequent, List::Case, None, self.is_site()) else {
                continue;
            };
            if !plan.contains(&Hoist::AboveSwitch) {
                continue;
            }
            let consequent = case.consequent.take_in(ast);
            for (statement, how) in consequent.into_iter().zip(plan) {
                match statement {
                    Statement::FunctionDeclaration(function) if how == Hoist::AboveSwitch => {
                        moved.push(function);
                    }
                    statement => case.consequent.push(statement),
                }
            }
        }
        moved
    }

    /// `{ let f = function f() {}; switch (…) {…} }` for each server function declared in a
    /// case: any case may call it (or assign it: a case's function binding is writable), and
    /// its reference reads module bindings only. `bind_discriminant`: the discriminant names
    /// one of them, and is evaluated first, outside the block (no `eval` in the `switch` can
    /// read the generated binding: [`cases`] proves there is none).
    fn above_switch(
        &mut self,
        statement: &mut Statement<'a>,
        moved: Vec<Box<'a>>,
        bind_discriminant: bool,
    ) {
        let ast = self.ast;
        let Statement::SwitchStatement(switch) = statement else {
            unreachable!("only a switch has cases");
        };
        let discriminant = bind_discriminant.then(|| {
            let name = self.names.fresh("discriminant", ast);
            let value = std::mem::replace(
                &mut switch.discriminant,
                Expression::new_identifier(SPAN, name, ast),
            );
            super::const_statement(ast, name, value)
        });
        let mut block = ArenaVec::with_capacity_in(moved.len() + 1, ast);
        for mut function in moved {
            self.visit_function(&mut function, ScopeFlags::Function);
            block.push(function_to_declaration(
                function,
                VariableDeclarationKind::Let,
                ast,
            ));
        }
        block.push(std::mem::replace(
            statement,
            Statement::new_empty_statement(SPAN, ast),
        ));
        let mut block = Statement::new_block_statement(SPAN, block, ast);
        if let Some(discriminant) = discriminant {
            let mut outer = ArenaVec::with_capacity_in(2, ast);
            outer.push(discriminant);
            outer.push(block);
            block = Statement::new_block_statement(SPAN, outer, ast);
        }
        *statement = block;
    }
}

impl<'a> VisitMut<'a> for Bubbler<'_, '_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstType) {
        solid_kernel::work::tick();
    }

    fn visit_program(&mut self, program: &mut Program<'a>) {
        let plan = plan(&program.body, List::Scope, None, self.is_site());
        self.list(&mut program.body, plan, false);
    }

    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        self.enter(function.body.as_deref(), &function.params);
        walk_mut::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        self.enter(arrow.get_function_body(), &arrow.params);
        walk_mut::walk_arrow_function_expression(self, arrow);
    }

    fn visit_function_body(&mut self, body: &mut FunctionBody<'a>) {
        let plan = if self.plans.is_empty() {
            None
        } else {
            self.plans.remove(&body.node_id())
        };
        self.list(&mut body.statements, plan, false);
    }

    fn visit_static_block(&mut self, block: &mut StaticBlock<'a>) {
        let plan = plan(&block.body, List::Scope, None, self.is_site());
        self.list(&mut block.body, plan, false);
    }

    fn visit_ts_module_block(&mut self, block: &mut TSModuleBlock<'a>) {
        let plan = plan(&block.body, List::Scope, None, self.is_site());
        self.list(&mut block.body, plan, true);
    }

    /// A block's list (the other lists are their owners').
    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        self.list(statements, None, false);
    }

    /// A case's declarations stay, its server functions taken out by the `switch`; or, where
    /// the `switch`'s cases are bubbled, they are `const`s at the top of the case.
    fn visit_switch_case(&mut self, case: &mut SwitchCase<'a>) {
        if let Some(test) = &mut case.test {
            self.visit_expression(test);
        }
        let plan = case_plan(&case.consequent, self.cases, self.is_site());
        self.list(&mut case.consequent, plan, false);
    }

    fn visit_statement(&mut self, statement: &mut Statement<'a>) {
        let Statement::SwitchStatement(switch) = statement else {
            walk_mut::walk_statement(self, statement);
            return;
        };
        let cases = cases(switch, self.is_site());
        let moved = match cases {
            Cases::Kept { .. } => self.take_case_sites(switch),
            Cases::Bubbled(_) => Vec::new(),
        };
        let outer = std::mem::replace(&mut self.cases, cases);
        walk_mut::walk_statement(self, statement);
        self.cases = outer;
        if let Cases::Kept { bind_discriminant } = cases
            && !moved.is_empty()
        {
            self.above_switch(statement, moved, bind_discriminant);
        }
    }
}

/// `const` for a server function's binding, `let` where the module writes its name (any
/// binding of the name: a `let` nothing writes behaves as the `const`).
fn binding_kind(function: &Function<'_>, written: &FxHashSet<String>) -> VariableDeclarationKind {
    let name = function.id.as_ref().map_or("", |id| id.name.as_str());
    if written.contains(name) {
        VariableDeclarationKind::Let
    } else {
        VariableDeclarationKind::Const
    }
}

/// Erases a hoisted declaration's type parameters and return type, as its `const` did (the
/// dead-code facts count it so).
fn erase_types(statement: &mut Statement<'_>) {
    let function = match statement {
        Statement::FunctionDeclaration(function) => function,
        Statement::ExportDeclaration(export) => match &mut export.declaration {
            Declaration::FunctionDeclaration(function) => function,
            _ => return,
        },
        Statement::ExportDefaultDeclaration(export) => match &mut export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => function,
            _ => return,
        },
        _ => return,
    };
    function.type_parameters = None;
    function.return_type = None;
}

/// Every name the module writes: an assignment's, an update's or a `for`-`in`/`of` head's
/// target, plain, in a destructuring pattern or behind a TypeScript wrapper, in any scope. One
/// walk.
fn written_names(program: &Program<'_>) -> FxHashSet<String> {
    struct Written(FxHashSet<String>);
    impl<'a> Visit<'a> for Written {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
            let mut inner = match target {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                    self.0.insert(id.name.to_string());
                    None
                }
                SimpleAssignmentTarget::TSAsExpression(it) => Some(&it.expression),
                SimpleAssignmentTarget::TSSatisfiesExpression(it) => Some(&it.expression),
                SimpleAssignmentTarget::TSNonNullExpression(it) => Some(&it.expression),
                SimpleAssignmentTarget::TSTypeAssertion(it) => Some(&it.expression),
                _ => None,
            };
            while let Some(expression) = inner {
                solid_kernel::work::tick();
                inner = match expression {
                    Expression::Identifier(id) => {
                        self.0.insert(id.name.to_string());
                        None
                    }
                    Expression::TSAsExpression(it) => Some(&it.expression),
                    Expression::TSSatisfiesExpression(it) => Some(&it.expression),
                    Expression::TSNonNullExpression(it) => Some(&it.expression),
                    Expression::TSTypeAssertion(it) => Some(&it.expression),
                    Expression::ParenthesizedExpression(it) => Some(&it.expression),
                    _ => None,
                };
            }
            walk::walk_simple_assignment_target(self, target);
        }

        fn visit_assignment_target_property_identifier(
            &mut self,
            it: &AssignmentTargetPropertyIdentifier<'a>,
        ) {
            self.0.insert(it.binding.name.to_string());
            walk::walk_assignment_target_property_identifier(self, it);
        }
    }
    let mut written = Written(FxHashSet::default());
    written.visit_program(program);
    written.0
}

/// `export const f = function f() {}`, from the `const`.
fn export_declaration<'a>(declaration: Statement<'a>, ast: &AstBuilder<'a>) -> Statement<'a> {
    let Statement::VariableDeclaration(declaration) = declaration else {
        unreachable!("a hoisted function is a `const`");
    };
    Statement::ExportDeclaration(ExportDeclaration::boxed(
        SPAN,
        Declaration::VariableDeclaration(declaration),
        ast,
    ))
}

/// Where module-level bubbling put the bindings it made.
pub(super) struct TopLevel<'a> {
    /// The statement index of each hoisted server function's `const`, by the function's id.
    pub hoisted: FxHashMap<NodeId, usize>,
    /// The generated default-export binding and its statement index.
    pub default_export: Option<(oxc_str::Ident<'a>, usize)>,
}

/// Bubbles the top-level declarations only, and gives an anonymous default export a binding
/// (`const defaultExport_1 = <value>; export default defaultExport_1;`) so it is registered
/// like every other export. A declaration whose name another top-level declaration binds
/// stays ([`top_level_plan`]). `exported`: the functions the exports trace to (by their
/// `Function`), the server functions: each becomes a `const` (a `let` where the module writes
/// its name) whose value the pass registers; any other declaration is hoisted as itself.
pub(super) fn bubble_top_level<'a>(
    program: &mut Program<'a>,
    ast: &AstBuilder<'a>,
    default_name: Option<oxc_str::Ident<'a>>,
    exported: &FxHashSet<NodeId>,
) -> TopLevel<'a> {
    let plan = top_level_plan(program);
    let written = if exported.is_empty() {
        FxHashSet::default()
    } else {
        written_names(program)
    };
    let mut hoisted = Vec::new();
    let mut rest = Vec::with_capacity(program.body.len());
    let mut default_export = None;
    for (index, mut statement) in program.body.take_in(ast).into_iter().enumerate() {
        // Signatures of a hoisted function or of the default export's generated binding.
        if overload_signature(&statement).is_some() {
            continue;
        }
        if planned(plan.as_deref(), index, &statement) == Hoist::Const {
            let site =
                bubbled(&statement).is_some_and(|function| exported.contains(&function.node_id()));
            if !site {
                erase_types(&mut statement);
                hoisted.push((None, statement));
                continue;
            }
            let (function, left) = hoist(statement, ast);
            let id = function.node_id();
            let kind = binding_kind(&function, &written);
            hoisted.push((Some(id), function_to_declaration(function, kind, ast)));
            rest.extend(left);
            continue;
        }
        match statement {
            Statement::ExportDefaultDeclaration(mut export)
                if solid_semantic::server::synthesizes_default(&export) =>
            {
                let name = default_name.expect("a synthesized default export has a name");
                let value = match export.declaration.take_in(ast) {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        function_expression(function)
                    }
                    value => value.into_expression(),
                };
                default_export = Some((name, rest.len()));
                rest.push(super::const_statement(ast, name, value));
                export.declaration = ExportDefaultDeclarationKind::new_identifier(SPAN, name, ast);
                rest.push(Statement::ExportDefaultDeclaration(export));
            }
            statement => rest.push(statement),
        }
    }
    let count = hoisted.len();
    let mut positions = FxHashMap::with_capacity_and_hasher(count, Default::default());
    program.body.reserve(count + rest.len());
    for (index, (function, statement)) in hoisted.into_iter().rev().enumerate() {
        if let Some(function) = function {
            positions.insert(function, index);
        }
        program.body.push(statement);
    }
    program.body.extend(rest);
    TopLevel {
        hoisted: positions,
        default_export: default_export.map(|(name, index)| (name, index + count)),
    }
}
