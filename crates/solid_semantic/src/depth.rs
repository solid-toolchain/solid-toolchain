//! How deep a module's tree is, measured without overflowing the stack whatever the module.
//!
//! oxc's [`Visit`] recurses on the tree: a walk of a module tens of thousands of levels deep
//! (a member chain, nested elements) overflows a small thread's stack, where the parser and
//! the semantic analysis, with smaller frames, did not. A walk that only needs to know whether
//! a module is at most so deep stops descending past that depth: [`within`] recurses at most
//! about `limit` levels, so a caller bounds its own stack by its limit, whatever the input.
//!
//! The stop is checked on expressions and on `pruned!`'s nodes: one of them lies on every cycle
//! of oxc's tree, every way it can nest without bound (expressions, statements, patterns,
//! assignment targets, JSX elements and member names, TypeScript types, qualified names and
//! namespaces; checked against oxc 0.160's `Visit`: removing them leaves its call graph
//! acyclic). Between two of them the walk descends a few levels at most.

use oxc_ast::{AstKind, ast::Program};
use oxc_ast_visit::{Visit, walk};

/// Overrides of `Visit`'s methods for the nodes on which a walk can nest without bound (see
/// the module documentation), but `visit_expression`, which every walk overrides itself: each
/// returns without walking its node when `$stop(self)` holds. The visitor counts its depth
/// itself (in `enter_node` and `leave_node`) and checks the stop in its `visit_expression`.
macro_rules! pruned {
    ($stop:ident) => {
        $crate::depth::pruned!(@each $stop
            visit_statement, walk_statement, Statement;
            visit_binding_pattern, walk_binding_pattern, BindingPattern;
            visit_assignment_target, walk_assignment_target, AssignmentTarget;
            visit_jsx_element, walk_jsx_element, JSXElement;
            visit_jsx_fragment, walk_jsx_fragment, JSXFragment;
            visit_jsx_member_expression, walk_jsx_member_expression, JSXMemberExpression;
            visit_ts_type, walk_ts_type, TSType;
            visit_ts_type_name, walk_ts_type_name, TSTypeName;
            visit_ts_import_type_qualifier, walk_ts_import_type_qualifier, TSImportTypeQualifier;
            visit_ts_namespace_declaration, walk_ts_namespace_declaration, TSNamespaceDeclaration;
        );
    };
    (@each $stop:ident $($visit:ident, $walk:ident, $ty:ident;)*) => {
        $(
            fn $visit(&mut self, it: &oxc_ast::ast::$ty<'a>) {
                if $stop(self) {
                    return;
                }
                oxc_ast_visit::walk::$walk(self, it);
            }
        )*
    };
}
pub(crate) use pruned;

/// Whether `program`'s tree is at most `limit` levels deep (its oxc AST nodes, nested), measured
/// in one walk that descends at most a few levels past `limit`.
pub fn within(program: &Program<'_>, limit: usize) -> bool {
    struct Depth {
        depth: usize,
        limit: usize,
        deeper: bool,
    }
    fn stop(depth: &mut Depth) -> bool {
        depth.deeper
    }
    impl<'a> Visit<'a> for Depth {
        fn enter_node(&mut self, _: AstKind<'a>) {
            // The scaling gate's work counter (`solid_kernel::work`).
            solid_kernel::work::tick();
            self.depth += 1;
            if self.depth > self.limit {
                self.deeper = true;
            }
        }
        fn leave_node(&mut self, _: AstKind<'a>) {
            self.depth -= 1;
        }
        fn visit_expression(&mut self, it: &oxc_ast::ast::Expression<'a>) {
            if !self.deeper {
                walk::walk_expression(self, it);
            }
        }
        pruned!(stop);
    }
    let mut depth = Depth {
        depth: 0,
        limit,
        deeper: false,
    };
    walk::walk_program(&mut depth, program);
    !depth.deeper
}
