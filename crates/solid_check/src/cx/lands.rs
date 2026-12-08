//! Lands (#230): [`CheckCx::lands`], whether a node runs whenever an entry runs, with no
//! condition a build leaves undecided on the way.

use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, Expression, JSXChild, JSXElement, JSXElementName,
    LogicalOperator, ReturnStatement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{Escape, FnId, FunctionKind, Role, SiteKind};
use solid_semantic::host::Build;
use solid_semantic::modes::{Mode, Run};

use crate::CheckCx;

/// Each function's answer, per build (client, server), kept once a walk decided it.
#[derive(Default)]
pub(crate) struct Cells {
    functions: [RefCell<FxHashMap<FnId, bool>>; 2],
    /// [`Inserted`], on first use.
    inserted: OnceCell<Inserted>,
}

/// How many functions one walk enters before it gives up (silent).
const MAX_FUNCTIONS: usize = 64;

impl CheckCx<'_, '_> {
    /// Whether the node at `span` lands in `build` (#230): it runs whenever an entry runs, with
    /// no condition the build leaves undecided on the way. `false` is "not proven", never
    /// "does not run". Each step: the mode facts prove the node runs whenever its function's
    /// body runs to it ([`CheckCx::reach`] is [`Run::Runs`]: no data or environment
    /// condition, no component element's props or children, which run only as that component
    /// reads them: a `<Show>`, a `<For>`, a wrapper that drops its children; not in the
    /// function's head, where a default runs only for a missing argument), and the dead-code
    /// fact does not prove it never runs ([`CheckCx::dead`], ruling M). Then its function's
    /// invocation:
    ///
    /// - not the module body: nothing at its top level is a function's result, which a renderer
    ///   inserts (the element must be in its function's result, `inserted`; each
    ///   site on the way too);
    /// - a function that escapes only by an export, neither `async` nor a generator nor in a
    ///   derived class's constructor (ruling M's premise, F1's for an exported component: an
    ///   importer renders or calls it);
    /// - a function that does not escape, from one of its sites that lands in turn: a tag
    ///   rendering it (Solid's `createComponent` calls it at once) or a direct call, neither in
    ///   a foreign component's props or children.
    ///
    /// Any other function is undecided: an array method's or `<For>`'s callback, an event
    /// handler, a function passed (`<Dynamic component={L}>`, a router's `component:`) or
    /// stored, any function of an opaque module (`eval`, `with`, a possible classic script).
    ///
    /// The built-ins are taken as intact, unlike F1's [`CheckCx::executes`], which cannot
    /// vouch for them in a module that spells a `javascript:` URL (F4 reads it as code): only
    /// for a rule whose own claim already rests on them (`jsx-no-script-url`'s printed text).
    ///
    /// Cost: a walk of the call graph's sites from the node's function, each function entered
    /// once; its answer kept per function (a walk that fails decides every function it
    /// entered), so a question is then the node's reach and two lookups.
    pub fn lands(&self, span: Span, build: Mode) -> bool {
        let built = match build {
            Mode::Client => Build::Client,
            Mode::Server => Build::Server,
        };
        if !self.runs_in_body(span, build, built) || !self.inserted(span.start) {
            return false;
        }
        let calls = self.calls();
        if calls.opaque() {
            return false;
        }
        let start = calls.enclosing(span.start);
        if start == FnId::MODULE {
            // Not reached: nothing at the module's top level is a function's result.
            return false;
        }
        let cell = &self.shared.lands.functions[match built {
            Build::Client => 0,
            Build::Server => 1,
        }];
        if let Some(&known) = cell.borrow().get(&start) {
            return known;
        }
        let mut entered: Vec<FnId> = Vec::new();
        let mut pending = vec![start];
        let mut found = false;
        'walk: while let Some(id) = pending.pop() {
            solid_kernel::work::tick();
            if entered.contains(&id) {
                continue;
            }
            if entered.len() >= MAX_FUNCTIONS {
                // Undecided past the bound: nothing is kept but the answer asked for.
                cell.borrow_mut().insert(start, false);
                return false;
            }
            entered.push(id);
            match cell.borrow().get(&id) {
                Some(true) => {
                    found = true;
                    break 'walk;
                }
                Some(false) => continue,
                None => {}
            }
            let info = calls.get(id);
            if info.kind != FunctionKind::Function || info.deferred || info.derived {
                continue;
            }
            match info.escape {
                Some(Escape::Exported) if calls.exported_only(id) => {
                    found = true;
                    break 'walk;
                }
                Some(_) => continue,
                None => {}
            }
            for site in calls.sites(id) {
                solid_kernel::work::tick();
                let invokes = !site.props
                    && match site.kind {
                        SiteKind::Callback(Role::Render) => true,
                        SiteKind::Call => site.direct,
                        SiteKind::Callback(_) => false,
                    };
                if !invokes
                    || !self.inserted(site.span.start)
                    || !self.runs_in_body(site.span, build, built)
                {
                    continue;
                }
                let from = calls.enclosing(site.span.start);
                if from == FnId::MODULE {
                    found = true;
                    break 'walk;
                }
                pending.push(from);
            }
        }
        let mut cell = cell.borrow_mut();
        if found {
            cell.insert(start, true);
        } else {
            // No function entered reaches an entry: each is decided.
            for id in entered {
                cell.insert(id, false);
            }
        }
        found
    }

    /// [`CheckCx::lands`] in a module opaque only through `eval` calls given inert strings
    /// ([`CheckCx::evals_inert`]: each a string written in place whose code declares no
    /// binding, assigns no name, runs no `eval` or `Function` and cannot certainly throw where
    /// the same code in place would be proven to, so it touches no binding of the module and
    /// stops no code that would run, whether the module runs as strict code or a bundle wraps it as sloppy code or lowers its
    /// `const`s to `var`), where the call graph withdraws every function and so does
    /// [`CheckCx::lands`]: whether the element at `span` lands in `build` on claims no such
    /// string breaks. Its innermost function is one the module exports itself, which no code
    /// of the module rebinds (a `const` or an anonymous default export), a plain function
    /// (neither `async` nor a generator: its result is no promise), whose code runs to the
    /// element from its start in `build`, in a module whose body completes
    /// ([`CheckCx::runs_in_export_in`], which also asks the dead-code fact as though `eval`
    /// left every binding as written: [`CheckCx::never_unless_rebound`]); and the element is
    /// written in the function's result itself (an argument of `return`, an arrow's body,
    /// through the shapes [`Inserted`] follows; not one a binding holds). The importer renders
    /// or calls the export, as in [`CheckCx::lands`] (ruling M's premise). `false` in a module
    /// that is not opaque ([`CheckCx::lands`] answers there) and wherever an `eval` is given
    /// anything else. Cost: the module walked once for its `eval`s, each string parsed twice
    /// (as script and as strict code) and checked once.
    pub fn lands_in_export(&self, span: Span, build: Mode) -> bool {
        let calls = self.calls();
        if !calls.opaque() {
            return false;
        }
        if !self.evals_inert() {
            return false;
        }
        let built = match build {
            Mode::Client => Build::Client,
            Mode::Server => Build::Server,
        };
        let info = calls.get(calls.enclosing(span.start));
        if info.kind != FunctionKind::Function || info.deferred || info.derived {
            return false;
        }
        self.inserted_starts().contains(&span.start) && self.runs_in_export_in(span, built)
    }

    /// The starts of the JSX elements, component tags and calls in a function's result
    /// ([`Inserted`]), found once.
    fn inserted_starts(&self) -> &FxHashSet<u32> {
        &self
            .shared
            .lands
            .inserted
            .get_or_init(|| {
                let mut inserted = Inserted {
                    overriding: self.finally_overriding(),
                    ..Inserted::default()
                };
                inserted.visit_program(&self.module.program);
                inserted
            })
            .starts
    }

    /// Whether the JSX element, the component tag or the call starting at `start` is in its
    /// function's result ([`Inserted`]): what the function returns holds it where the renderer
    /// inserts it, so an element built there lands with the result (#230 review: JSX built
    /// and dropped, `const x = <a …/>`, `void <a …/>`, `[<a …/>].length`, a stored element, a
    /// component rendered or a helper called for nothing, never lands).
    ///
    /// Or held by a binding of the same function (never redeclared) whose read is in that
    /// function's result and runs whenever its body does, in every build, and which holds the
    /// element there: its initializer, with no write of the binding anywhere (`const link =
    /// <a …/>; return <p>{link}</p>`), or its one write, a plain `=` in that function that runs
    /// whenever its body does and ends before the read (`let v; v = <a …/>; return <p>{v}</p>`).
    fn inserted(&self, start: u32) -> bool {
        if self.inserted_starts().contains(&start) {
            return true;
        }
        let Some(inserted) = self.shared.lands.inserted.get() else {
            return false;
        };
        let Some(&holder) = inserted.held.get(&start) else {
            return false;
        };
        let scoping = &self.facts.scoping;
        let (symbol, write) = match holder {
            Holder::Declared(symbol) => (symbol, None),
            Holder::Assigned(reference, span) => {
                let Some(symbol) = scoping.get_reference(reference).symbol_id() else {
                    return false;
                };
                (symbol, Some((reference, span)))
            }
        };
        let calls = self.calls();
        if !scoping.symbol_redeclarations(symbol).is_empty() {
            return false;
        }
        let declared = calls.enclosing(scoping.symbol_span(symbol).start);
        let runs = |span: Span| {
            calls.enclosing(span.start) == declared
                && self.reach(span) == solid_semantic::modes::Reach::RUNS
                && self
                    .modes()
                    .in_body(calls.get(declared).span.start, span.start)
        };
        let mut writes = scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .filter(|&&reference| scoping.get_reference(reference).is_write());
        let after = match (write, writes.next(), writes.next()) {
            // Its initializer, the binding never written.
            (None, None, _) => 0,
            // Its one write: this assignment, run whenever the body runs.
            (Some((reference, span)), Some(&written), None)
                if written == reference && runs(span) =>
            {
                span.end
            }
            _ => return false,
        };
        scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .any(|&reference| {
                solid_kernel::work::tick();
                inserted
                    .reads
                    .get(&reference)
                    .is_some_and(|&read| read.start >= after && runs(read))
            })
    }

    /// The node at `span` runs whenever its function's body runs to it, in `build`, and is not
    /// proven dead there ([`CheckCx::lands`]' first step).
    fn runs_in_body(&self, span: Span, mode: Mode, build: Build) -> bool {
        if self.reach(span).of(mode) != Run::Runs || self.dead(span, build) {
            return false;
        }
        let calls = self.calls();
        let id = calls.enclosing(span.start);
        id == FnId::MODULE || self.modes().in_body(calls.get(id).span.start, span.start)
    }
}

/// The starts of the JSX elements (and a component element's tag, which is its render site),
/// and of the calls, in a function's result: the argument of a `return`, an arrow's expression
/// body, and from there, through parentheses and TypeScript's wrappers, a `?:`'s branches, the
/// right of `&&` (and either side of `||` and `??`), an array literal's elements, a sequence's
/// last expression, and a native element's or a fragment's children (never an attribute's
/// value, nor a component element's props or children, which the component reads as it
/// decides). Nothing at the module's top level: no renderer inserts it. Nothing returned in
/// the block or the handler of a `try` (in the function's own code) whose finalizer may end
/// other than normally (`Modes::finally_overrides`): its ending replaces the `return`'s, so
/// the element is built and dropped (`try { return <a …/> } finally { return null }`).
#[derive(Default)]
pub(crate) struct Inserted {
    starts: FxHashSet<u32>,
    /// The identifiers read in a function's result: their spans, by reference.
    reads: FxHashMap<oxc_syntax::reference::ReferenceId, Span>,
    /// A JSX element (its start) a declarator's initializer or a plain assignment holds,
    /// through the same shapes as a result.
    held: FxHashMap<u32, Holder>,
    /// The initializer or assignment being walked.
    holder: Option<Holder>,
    /// The starts of the `try` statements whose finalizer may end other than normally
    /// ([`CheckCx::finally_overriding`]), sorted.
    overriding: Vec<u32>,
    /// In the block or the handler of such a `try`, in the own code of the function it is
    /// in: a `return` there may not give the function's result.
    overridden: bool,
}

/// What holds an element ([`Inserted::held`]).
#[derive(Clone, Copy)]
enum Holder {
    /// A declarator's initializer: its binding.
    Declared(oxc_syntax::symbol::SymbolId),
    /// A plain assignment to a name: the target's reference, the assignment's span.
    Assigned(oxc_syntax::reference::ReferenceId, Span),
}

impl Inserted {
    fn mark(&mut self, start: u32) {
        match self.holder {
            Some(holder) => {
                self.held.insert(start, holder);
            }
            None if self.overridden => {}
            None => {
                self.starts.insert(start);
            }
        }
    }

    /// `walk` with [`Inserted::overridden`] set to `overridden`, restored after.
    fn with_overridden(&mut self, overridden: bool, walk: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.overridden, overridden);
        walk(self);
        self.overridden = outer;
    }

    fn result(&mut self, expression: &Expression<'_>) {
        solid_kernel::work::tick();
        match crate::rules::unwrap_ts(expression) {
            Expression::JSXElement(element) => {
                self.mark(element.span.start);
                match &element.opening_element.name {
                    JSXElementName::Identifier(tag)
                        if tag
                            .name
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_lowercase()) =>
                    {
                        self.children(&element.children);
                        self.rendered_children(element);
                    }
                    name => {
                        // A component's render site (its tag) or an element whose kind the
                        // tag does not show: its children are not walked.
                        self.mark(oxc_span::GetSpan::span(name).start);
                    }
                }
            }
            Expression::JSXFragment(fragment) => self.children(&fragment.children),
            Expression::ConditionalExpression(conditional) => {
                self.result(&conditional.consequent);
                self.result(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                if logical.operator != LogicalOperator::And {
                    self.result(&logical.left);
                }
                self.result(&logical.right);
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    if let Some(element) = element.as_expression() {
                        self.result(element);
                    }
                }
            }
            Expression::SequenceExpression(sequence) => {
                if let Some(last) = sequence.expressions.last() {
                    self.result(last);
                }
            }
            Expression::CallExpression(call) => {
                self.mark(call.span.start);
            }
            Expression::Identifier(identifier) if self.holder.is_none() && !self.overridden => {
                if let Some(reference) = identifier.reference_id.get() {
                    self.reads.insert(reference, identifier.span);
                }
            }
            _ => {}
        }
    }

    /// The `children` attribute a native element renders as its child in every build
    /// (`solid_semantic::jsx::rendered_children_attribute`, #355): its value as a child.
    fn rendered_children(&mut self, element: &JSXElement<'_>) {
        if let Some(value) = solid_semantic::jsx::rendered_children_attribute(element) {
            self.result(value);
        }
    }

    fn children(&mut self, children: &[JSXChild<'_>]) {
        for child in children {
            match child {
                JSXChild::Element(element) => {
                    // As an expression: the same walk.
                    self.mark(element.span.start);
                    match &element.opening_element.name {
                        JSXElementName::Identifier(tag)
                            if tag
                                .name
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_ascii_lowercase()) =>
                        {
                            self.children(&element.children);
                            self.rendered_children(element);
                        }
                        name => {
                            self.mark(oxc_span::GetSpan::span(name).start);
                        }
                    }
                }
                JSXChild::Fragment(fragment) => self.children(&fragment.children),
                JSXChild::ExpressionContainer(container) => {
                    if let Some(expression) = container.expression.as_expression() {
                        self.result(expression);
                    }
                }
                _ => {}
            }
        }
    }
}

impl<'a> Visit<'a> for Inserted {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        for declarator in &declaration.declarations {
            if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &declarator.id
                && let Some(init) = &declarator.init
                && let Some(symbol) = id.symbol_id.get()
            {
                let outer = self.holder.replace(Holder::Declared(symbol));
                self.result(init);
                self.holder = outer;
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_assignment_expression(&mut self, assignment: &oxc_ast::ast::AssignmentExpression<'a>) {
        if assignment.operator == oxc_syntax::operator::AssignmentOperator::Assign
            && let oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target) =
                &assignment.left
            && let Some(reference) = target.reference_id.get()
        {
            let outer = self
                .holder
                .replace(Holder::Assigned(reference, assignment.span));
            self.result(&assignment.right);
            self.holder = outer;
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(argument) = &statement.argument {
            self.result(argument);
        }
        walk::walk_return_statement(self, statement);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        // A function's own `return`s: no `try` around it overrides them.
        self.with_overridden(false, |inserted| {
            if !matches!(arrow.body, ArrowFunctionBody::FunctionBody(_))
                && let Some(body) = arrow.body.as_expression()
            {
                inserted.result(body);
            }
            walk::walk_arrow_function_expression(inserted, arrow);
        });
    }

    fn visit_function(&mut self, function: &oxc_ast::ast::Function<'a>, flags: ScopeFlags) {
        self.with_overridden(false, |inserted| {
            walk::walk_function(inserted, function, flags);
        });
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
        self.with_overridden(false, |inserted| walk::walk_class(inserted, class));
    }

    /// The block and the handler of a `try` whose finalizer may end other than normally
    /// ([`Modes::finally_overrides`]): its completion overrides theirs, so a `return` there
    /// may not give the function's result (`try { return <a /> } finally { return null }`).
    /// The finalizer itself keeps the state around the statement.
    fn visit_try_statement(&mut self, statement: &oxc_ast::ast::TryStatement<'a>) {
        let overrides =
            self.overridden || self.overriding.binary_search(&statement.span.start).is_ok();
        self.with_overridden(overrides, |inserted| {
            inserted.visit_block_statement(&statement.block);
            if let Some(handler) = &statement.handler {
                inserted.visit_catch_clause(handler);
            }
        });
        if let Some(finalizer) = &statement.finalizer {
            self.visit_block_statement(finalizer);
        }
    }
}
