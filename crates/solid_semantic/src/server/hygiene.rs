//! Pass hygiene: a pass that introduces a binding or moves a declaration does so only where no
//! code can tell, or it bails. [`Hygiene::observable`] is the one question each such change asks
//! first; where it answers, the server-function pass keeps the module as written and reports
//! [`super::ServerError::Unobservable`], as it does for every shape it cannot compile. It never
//! models what a direct `eval`, a `with` or Annex B would do with the change.
//!
//! The three answers:
//! - **A direct `eval` or a `with` in the scope chain** ([`Reason::Eval`], [`Reason::With`]). A
//!   direct `eval` names bindings by strings no identifier spells: it can read a generated
//!   binding, assign a function declaration turned into a `const`, or (in sloppy code) declare a
//!   `var` that a `let` now conflicts with. Inside `with (object)` a name may resolve to the
//!   object's property. Every rewrite of the server-function pass adds bindings at the top of
//!   the module (its runtime imports), so the scope chain of each of its changes holds the
//!   module scope, and with it every direct `eval` and `with` of the module.
//! - **Sloppy code declaring a function in a block** ([`Reason::AnnexB`]), a `switch` case
//!   included. Outside strict mode such a declaration may also be bound in its enclosing
//!   function (Annex B.3.3), a binding a `const` or `let` in the block does not make.
//! - **A name declared more than once in its scope** ([`Reason::Redeclared`]): by a parameter, a
//!   `var` or another function declaration of its var scope, or by another declaration of the
//!   same `switch`'s cases. Which declaration the name ends up bound to is then an ordering
//!   question a moved declaration answers differently.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;

use super::bubbled;

/// Why a change would be observable ([`Hygiene::observable`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A direct `eval` call in the module. (Also a `switch` whose cases bubbling leaves to the
    /// reference transform because it refers to `eval`: [`super::Unproven::Eval`].)
    Eval,
    /// A `with` statement in the module.
    With,
    /// `name` is a function declared in a block (or a `switch` case) of sloppy code.
    AnnexB { name: String },
    /// `name` is declared more than once in the scope that binds it.
    Redeclared { name: String },
}

/// An observable change, and where: the `eval` call, the `with` statement, or the declaration's
/// name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unobservable {
    pub reason: Reason,
    pub span: Span,
}

/// What a pass is about to do.
pub enum Change<'s, 'a> {
    /// Introduce a binding (a runtime import or a `serverFunction_1` at the top of the module, a
    /// `let` above a `switch`, a generated discriminant).
    Binding,
    /// Move the function declaration `function` out of its place. `in_block`: it is declared in
    /// a block's list or a `switch` case's, not a var scope's. `redeclared`: another
    /// declaration of its scope binds its name too.
    Move {
        function: &'s Function<'a>,
        in_block: bool,
        redeclared: bool,
    },
}

/// What [`Hygiene::observable`] reads of one module, found once.
pub struct Hygiene<'s> {
    /// `None` where the module's scopes are not built (a module-level directive file, which
    /// moves no declaration out of a block).
    scoping: Option<&'s Scoping>,
    /// The first direct `eval` call or `with` statement.
    eval_or_with: Option<Unobservable>,
}

impl<'s> Hygiene<'s> {
    /// With `scoping`, the parser's marks answer whether the module calls `eval` directly or
    /// has a `with` (a direct call marks its scope and every ancestor: the module scope; a
    /// `with` body is a scope of its own), and the tree is walked only for the location of one
    /// that is there. Without, one walk of the tree answers, and none where the source spells
    /// neither `eval` nor `with`.
    pub fn new(program: &Program<'_>, scoping: Option<&'s Scoping>) -> Self {
        let present = match scoping {
            Some(scoping) => scoping.root_scope_flags().contains_direct_eval() || has_with(scoping),
            None => {
                let source = program.source_text;
                source.contains("eval") || source.contains("with")
            }
        };
        let eval_or_with = present.then(|| first_eval_or_with(program)).flatten();
        Self {
            scoping,
            eval_or_with,
        }
    }

    /// Whether `change` would be observable, why and where: the one predicate every binding the
    /// server-function pass introduces and every declaration it moves is asked before the pass
    /// makes it. `None`: none of the three answers applies. (That is not a proof that no code
    /// can tell: a plain assignment to a function declaration turned into a `const` is outside
    /// them.)
    pub fn observable(&self, change: &Change<'_, '_>) -> Option<Unobservable> {
        if let Some(found) = &self.eval_or_with {
            return Some(found.clone());
        }
        let Change::Move {
            function,
            in_block,
            redeclared,
        } = change
        else {
            return None;
        };
        let id = function.id.as_ref();
        let name = || id.map_or("", |id| id.name.as_str()).to_owned();
        let span = id.map_or(function.span, |id| id.span);
        if *redeclared {
            let reason = Reason::Redeclared { name: name() };
            return Some(Unobservable { reason, span });
        }
        if *in_block && !self.strict(function) {
            let reason = Reason::AnnexB { name: name() };
            return Some(Unobservable { reason, span });
        }
        None
    }

    /// Whether `function` is declared in strict code; not without the module's scopes.
    fn strict(&self, function: &Function<'_>) -> bool {
        let Some(scoping) = self.scoping else {
            return false;
        };
        let holding = function
            .scope_id
            .get()
            .and_then(|scope| scoping.scope_parent_id(scope));
        holding.is_some_and(|scope| scoping.scope_flags(scope).is_strict_mode())
    }

    /// The first function declaration of a block's or a `switch` case's list (a site's body
    /// included) that [`Hygiene::observable`] answers for as moved: in sloppy code every one
    /// is (Annex B), so the tree is walked only where the module's top level is sloppy.
    pub fn first_in_block(&self, program: &Program<'_>) -> Option<Unobservable> {
        let scoping = self.scoping?;
        if scoping.root_scope_flags().is_strict_mode() {
            return None;
        }
        let mut walk = InBlock {
            hygiene: self,
            found: None,
        };
        walk.visit_program(program);
        walk.found
    }
}

/// Whether any scope of the module is a `with` statement's body: one read of the scope table.
fn has_with(scoping: &Scoping) -> bool {
    scoping.scope_descendants_from_root().any(|scope| {
        solid_kernel::work::tick();
        scoping.scope_flags(scope).is_with()
    })
}

struct InBlock<'h, 's> {
    hygiene: &'h Hygiene<'s>,
    found: Option<Unobservable>,
}

impl InBlock<'_, '_> {
    fn list(&mut self, statements: &[Statement<'_>]) {
        if self.found.is_some() {
            return;
        }
        for function in statements.iter().filter_map(bubbled) {
            solid_kernel::work::tick();
            let change = Change::Move {
                function,
                in_block: true,
                redeclared: false,
            };
            if let Some(found) = self.hygiene.observable(&change) {
                self.found = Some(found);
                return;
            }
        }
    }
}

impl<'a> Visit<'a> for InBlock<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_block_statement(&mut self, block: &BlockStatement<'a>) {
        self.list(&block.body);
        walk::walk_block_statement(self, block);
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        self.list(&case.consequent);
        walk::walk_switch_case(self, case);
    }
}

/// The first direct `eval` call or `with` statement of the module, in source order: a call
/// the parser reads as a direct `eval` (`eval(…)`, not optional; the call it marks scopes for).
fn first_eval_or_with(program: &Program<'_>) -> Option<Unobservable> {
    #[derive(Default)]
    struct First(Option<Unobservable>);
    impl<'a> Visit<'a> for First {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            if self.0.is_none() && !call.optional && call.callee.is_specific_id("eval") {
                let reason = Reason::Eval;
                self.0 = Some(Unobservable {
                    reason,
                    span: call.span,
                });
            }
            walk::walk_call_expression(self, call);
        }

        fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
            if self.0.is_none() {
                let reason = Reason::With;
                self.0 = Some(Unobservable {
                    reason,
                    span: statement.span,
                });
            }
            walk::walk_with_statement(self, statement);
        }
    }
    let mut first = First::default();
    first.visit_program(program);
    first.0
}
