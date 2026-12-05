//! Pass hygiene: a pass that introduces a binding or moves a declaration does so only where no
//! code can tell, or it bails. [`Hygiene::observable`] is the one question each such change asks
//! first; where it answers, the server-function pass keeps the module as written and reports
//! [`super::ServerError::Unobservable`], as it does for every shape it cannot compile. It never
//! models what a direct `eval`, a `with` or a classic script would do with the change.
//!
//! The answers:
//! - **A classic script** ([`Reason::Script`]): a file with no `import` and no `export` is read
//!   as a script (sloppy, unless it says `"use strict"`), as is a CommonJS one (`.cjs`, `.cts`),
//!   and every rewrite of a function-level
//!   server function adds its runtime imports, which make the output a module: strict, with a
//!   scope of its own, where top-level `this` is `undefined`, and where a function declared as
//!   an `if` body or under a label (which the pass does not extract) is a syntax error. That
//!   subsumes every other answer of such a file. Under Vite the file is a module already (it
//!   is served and bundled as one), so the bail costs nothing there: `export {}` makes the
//!   source say so. All sloppy code is in such a file, so this also answers for Annex B (a
//!   sloppy function declared in a block is also bound in its enclosing function, B.3.3).
//!   The answer is the program's source type, read before any walk.
//! - **A direct `eval` or a `with` in the scope chain** ([`Reason::Eval`], [`Reason::With`]). A
//!   direct `eval` names bindings by strings no identifier spells: it can read a generated
//!   binding, assign a function declaration turned into a `const`, or (in sloppy code) declare a
//!   `var` that a `let` now conflicts with. Inside `with (object)` a name may resolve to the
//!   object's property. Every rewrite of the server-function pass adds bindings at the top of
//!   the module (its runtime imports), so the scope chain of each of its changes holds the
//!   module scope, and with it every direct `eval` and `with` of the module.
//! - **A name declared more than once in its scope** ([`Reason::Redeclared`]): by a parameter, a
//!   `var` or another function declaration of its var scope, or by another declaration of the
//!   same `switch`'s cases. Which declaration the name ends up bound to is then an ordering
//!   question a moved declaration answers differently.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;

/// Why a change would be observable ([`Hygiene::observable`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The file is a classic script (or CommonJS), and the pass's output an ES module.
    Script,
    /// A direct `eval` call in the module. (Also a `switch` whose cases bubbling leaves to the
    /// reference transform because it refers to `eval`: [`super::Unproven::Eval`].)
    Eval,
    /// A `with` statement in the module.
    With,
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
    /// `let` above a `switch`, a generated discriminant). `at`: the function it serves, the first
    /// the pass extracts (or would: a declaration it cannot), where the answer points.
    Binding { at: Span },
    /// Move the function declaration `function` out of its place. `redeclared`: another
    /// declaration of its scope binds its name too.
    Move {
        function: &'s Function<'a>,
        redeclared: bool,
    },
}

/// What [`Hygiene::observable`] reads of one module, found once.
pub struct Hygiene {
    /// The first direct `eval` call or `with` statement.
    eval_or_with: Option<Unobservable>,
    /// The program is not an ES module: a classic script (no `import`, no `export`), or
    /// CommonJS.
    script: bool,
}

impl Hygiene {
    /// With `scoping`, the parser's marks answer whether the module calls `eval` directly or
    /// has a `with` (a direct call marks its scope and every ancestor: the module scope; a
    /// `with` body is a scope of its own), and the tree is walked only for the location of one
    /// that is there. Without, one walk of the tree answers, and none where the source spells
    /// neither `eval` nor `with`.
    pub fn new(program: &Program<'_>, scoping: Option<&Scoping>) -> Self {
        let present = match scoping {
            Some(scoping) => scoping.root_scope_flags().contains_direct_eval() || has_with(scoping),
            None => {
                let source = program.source_text;
                source.contains("eval") || source.contains("with")
            }
        };
        let eval_or_with = present.then(|| first_eval_or_with(program)).flatten();
        Self {
            eval_or_with,
            script: !program.source_type.is_module(),
        }
    }

    /// Whether `change` would be observable, why and where: the one predicate every binding the
    /// server-function pass introduces and every declaration it moves is asked before the pass
    /// makes it. `None`: none of the answers applies. That is not a proof that no code can
    /// tell, and the pass keeps the rest unobservable by what it emits: a function declaration
    /// it does not extract stays a declaration (hoisted, and writable), and a server function's
    /// binding is a `let` where the module writes its name. What it cannot keep is a server
    /// function's own hoisting: its binding holds the reference the runtime creates when the
    /// module runs, so a module of an import cycle that reads it before then meets it
    /// uninitialized (as the reference transform's `const` does).
    pub fn observable(&self, change: &Change<'_, '_>) -> Option<Unobservable> {
        if let Some(found) = &self.eval_or_with {
            return Some(found.clone());
        }
        if self.script {
            let span = match change {
                Change::Binding { at } => *at,
                Change::Move { function, .. } => function.span,
            };
            let reason = Reason::Script;
            return Some(Unobservable { reason, span });
        }
        let Change::Move {
            function,
            redeclared: true,
        } = change
        else {
            return None;
        };
        let id = function.id.as_ref();
        let name = id.map_or("", |id| id.name.as_str()).to_owned();
        let span = id.map_or(function.span, |id| id.span);
        let reason = Reason::Redeclared { name };
        Some(Unobservable { reason, span })
    }
}

/// Whether any scope of the module is a `with` statement's body: one read of the scope table.
fn has_with(scoping: &Scoping) -> bool {
    scoping.scope_descendants_from_root().any(|scope| {
        solid_kernel::work::tick();
        scoping.scope_flags(scope).is_with()
    })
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
