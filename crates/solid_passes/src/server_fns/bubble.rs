//! Bubbling: a named function declaration becomes `const f = function f() {}` at the top of its
//! statement list, so exports keep working and extraction only meets expressions. Each list
//! holds its hoisted declarations last to first (Babel unshifted them one by one).
//! `export function f` leaves `export { f }` in its place, `export default function f` leaves
//! `export default f`; in a namespace, where `export { f }` is not allowed, `export function f`
//! is hoisted as `export const f = function f() {}` and leaves nothing.
//!
//! Ambient `declare function f(): T;` stays where it is: it has no body to hoist. An
//! implementation's overload signatures go with it (the `const` has no types, and a signature
//! left in place would declare the name again).

use oxc_allocator::{TakeIn, Vec as ArenaVec};
use oxc_ast::{ast::*, builder::AstBuilder};
use oxc_ast_visit::{VisitMut, walk_mut};
use oxc_span::SPAN;
use oxc_syntax::{node::NodeId, scope::ScopeFlags};
use rustc_hash::FxHashMap;
use solid_semantic::server::{bubbled, dropped_signature, overload_signature};

use super::{export_name, function_to_const};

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

/// Bubbles every statement list of the program, function bodies included.
pub(super) fn bubble_declarations<'a>(program: &mut Program<'a>, ast: &AstBuilder<'a>) {
    Bubbler {
        ast,
        module_block: false,
    }
    .visit_program(program);
}

struct Bubbler<'b, 'a> {
    ast: &'b AstBuilder<'a>,
    /// The next statement list is a namespace body.
    module_block: bool,
}

impl<'a> VisitMut<'a> for Bubbler<'_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstType) {
        solid_kernel::work::tick();
    }

    fn visit_ts_module_block(&mut self, block: &mut TSModuleBlock<'a>) {
        self.module_block = true;
        walk_mut::walk_ts_module_block(self, block);
        self.module_block = false;
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        let module_block = std::mem::take(&mut self.module_block);
        if !statements
            .iter()
            .any(|statement| bubbled(statement).is_some())
        {
            for statement in statements.iter_mut() {
                self.visit_statement(statement);
            }
            return;
        }
        let ast = self.ast;
        let mut hoisted = Vec::new();
        let mut rest = Vec::with_capacity(statements.len());
        for mut statement in statements.take_in(ast) {
            if bubbled(&statement).is_some() {
                let exported = matches!(statement, Statement::ExportDeclaration(_));
                let (mut function, left) = hoist(statement, ast);
                walk_mut::walk_function(self, &mut function, ScopeFlags::Function);
                let declaration = function_to_const(function, ast);
                if module_block && exported {
                    hoisted.push(export_declaration(declaration, ast));
                } else {
                    hoisted.push(declaration);
                    rest.extend(left);
                }
            } else if !dropped_signature(&statement) {
                self.visit_statement(&mut statement);
                rest.push(statement);
            }
        }
        statements.reserve(hoisted.len() + rest.len());
        statements.extend(hoisted.into_iter().rev());
        statements.extend(rest);
    }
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
    /// The statement index of each hoisted function's `const`, by the function's id.
    pub hoisted: FxHashMap<NodeId, usize>,
    /// The generated default-export binding and its statement index.
    pub default_export: Option<(oxc_str::Ident<'a>, usize)>,
}

/// Bubbles the top-level declarations only, and gives an anonymous default export a binding
/// (`const defaultExport_1 = <value>; export default defaultExport_1;`) so it is registered
/// like every other export.
pub(super) fn bubble_top_level<'a>(
    program: &mut Program<'a>,
    ast: &AstBuilder<'a>,
    default_name: Option<oxc_str::Ident<'a>>,
) -> TopLevel<'a> {
    let mut hoisted = Vec::new();
    let mut rest = Vec::with_capacity(program.body.len());
    let mut default_export = None;
    for statement in program.body.take_in(ast) {
        // Signatures of a hoisted function or of the default export's generated binding.
        if overload_signature(&statement).is_some() {
            continue;
        }
        if bubbled(&statement).is_some() {
            let (function, left) = hoist(statement, ast);
            hoisted.push(function);
            rest.extend(left);
            continue;
        }
        match statement {
            Statement::ExportDefaultDeclaration(mut export)
                if solid_semantic::server::synthesizes_default(&export) =>
            {
                let name = default_name.expect("a synthesized default export has a name");
                let value = match export.declaration.take_in(ast) {
                    ExportDefaultDeclarationKind::FunctionDeclaration(mut function) => {
                        function.r#type = FunctionType::FunctionExpression;
                        function.declare = false;
                        function.type_parameters = None;
                        function.return_type = None;
                        Expression::FunctionExpression(function)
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
    for (index, function) in hoisted.into_iter().rev().enumerate() {
        positions.insert(function.node_id(), index);
        program.body.push(function_to_const(function, ast));
    }
    program.body.extend(rest);
    TopLevel {
        hoisted: positions,
        default_export: default_export.map(|(name, index)| (name, index + count)),
    }
}
