//! The after-`await` kind of `solid/reactivity`: a reactive source read after an `await` in an
//! async computation. Solid 2.0.4 tracks what a computation reads while its function's call
//! runs; an `async` function returns at its first `await`, and the rest of its body runs later,
//! from a microtask, where nothing is tracking. A read there subscribes nothing: the
//! computation does not run again when that source changes (the development build warns
//! `UNTRACKED_READ_AFTER_AWAIT` at run time).
//!
//! Reported, narrowly, from the facts:
//!
//! - **The computation**: the first argument, written in place, of a proven `createMemo`, or of
//!   a proven `createEffect`/`createRenderEffect` given its effect function too (the compute
//!   function): an `async` arrow or function expression, not a generator
//!   ([`Calls::primitive`](solid_semantic::Calls::primitive), `PrimitiveCall::proven`).
//! - **After an `await`**: the read is in a top-level statement of the function's body that
//!   follows a top-level statement that awaits whenever it completes (`await x;`, or one
//!   declarator `const v = await x;`). A later statement runs only after that one completed, so
//!   after the `await` resumed.
//! - **The read**: in that statement's own code (not in a function, class or JSX written there:
//!   a callback runs when its callee decides, and the compiler wraps JSX expressions in their
//!   own computations), not assigned, updated or deleted:
//!   - a call of a signal's accessor whose setter is used, or of a memo that changes
//!     ([`Calls::changes`](solid_semantic::Calls::changes), `Timing::changes`);
//!   - a member of a store at a path the module writes (`Stores::read_changes`);
//!   - a member of a rendered component's props parameter (the props premise), not called,
//!     unless its key is a prop constant at every render site
//!     ([`CheckCx::parameter_member_constant`]: every render site a tag of this module, each
//!     passing a constant or a value the compiler writes plain, or a direct call or a row
//!     callback over constant data; the parameter the component's only props object, never
//!     written nor handed on; asked last, of a read about to be reported).
//! - **Not read before**: Solid tracks the source, not the name, so the code before the
//!   `await` (the statements before it and the awaited statement, at most [`PREFIX`] nodes; a
//!   larger one is not looked at: silent) must not possibly read it, under any name:
//!   - it names no binding the read is rooted at, nor one of its plain aliases (`const q =
//!     props`, `const get = s`, `let q = st` never written:
//!     [`Calls::canonical`](solid_semantic::Calls::canonical), both ways);
//!   - it runs no code of the module's (silent for the whole computation, whatever the source):
//!     - no call, `new` or tagged template whose callee is rooted at a binding the module
//!       declares, but a signal's accessor (which reads only itself, named above). A derived
//!       function (`const url = () => props.p`), a helper, a memo (which runs again on its own
//!       sources) or a method of a local object may read the source;
//!     - no member read of a binding the module declares that is not a source (`o.v`): a
//!       getter (`{ get v() { return s(); } }`, a `merge`/`omit` props object's) may read any
//!       signal, memo, store or prop.
//!
//!     An import's or a global's callee or object does not count here;
//!   - when it runs code the module does not see (a call of a global's or an import's, or of a
//!     callee that is no name, or a member read of one), the source did not escape the module
//!     ([`CheckCx::escaped`], `Calls::escaped_sources`: neither it nor a function whose code
//!     reads it is passed, stored, returned, exported or handed to a component's props). Code
//!     the module does not see reaches a source of it only through such an escape, or by being
//!     handed it in the prefix, which names it. `await fetch(url)` with nothing escaped is
//!     still reported.
//!
//!   The prefix is walked once (a set of symbols and two flags); the escaped sources are one
//!   linear pass per module, asked only for a computation whose prefix runs foreign code.
//!
//! The message states only what is always true: this read, after an `await`, does not make
//! the computation run again. No fix: moving a read before the `await` changes when it, and
//! its getter, runs, which is not provably the same program but for the freshness.

use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, AssignmentTarget, CallExpression, Class,
    Expression, Function, IdentifierReference, JSXElement, JSXFragment, MemberExpression,
    NewExpression, SimpleAssignmentTarget, Statement, TaggedTemplateExpression, UnaryExpression,
    UnaryOperator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{SymbolFlags, SymbolId};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::calls::{Changes, SolidPrimitive, Tracked};

use crate::CheckCx;

/// The most nodes the code before the `await` is walked for (nested functions included);
/// past it the computation is not looked at. Bounds the walk of a prefix that holds other
/// computations' functions, which their own checks walk again.
const PREFIX: usize = 256;

/// The after-`await` kind (see the module documentation) for the call `call`.
pub(super) fn after_await(cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
    // Cheap first: an async function written in place, whose body awaits in a top-level
    // statement that has a statement after it.
    let Some(argument) = call
        .arguments
        .first()
        .and_then(|argument| argument.as_expression())
    else {
        return;
    };
    let statements = match argument.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) if arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => &body.statements,
            _ => return,
        },
        Expression::FunctionExpression(function) if function.r#async && !function.generator => {
            let Some(body) = &function.body else {
                return;
            };
            &body.statements
        }
        _ => return,
    };
    let Some(at) = statements.iter().position(suspends) else {
        return;
    };
    if at + 1 == statements.len() {
        return;
    }
    let what = {
        let Some(primitive) = cx.calls().primitive(call.node_id()) else {
            return;
        };
        if !primitive.proven {
            return;
        }
        match primitive.primitive {
            SolidPrimitive::CreateMemo => "memo",
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect
                if !primitive.spread && primitive.arity >= Some(2) =>
            {
                "effect"
            }
            _ => return,
        }
    };
    // The walks below recurse on the tree: only under the depth gate.
    if cx.depth().is_err() {
        return;
    }
    // What the code before the `await` names.
    let mut prefix = Prefix {
        cx,
        named: FxHashSet::default(),
        runs: false,
        foreign: false,
        nodes: 0,
    };
    for statement in &statements[..=at] {
        prefix.visit_statement(statement);
    }
    if prefix.nodes > PREFIX || prefix.runs {
        return;
    }
    let Prefix { named, foreign, .. } = prefix;
    // The reads after it.
    let mut reads = Reads {
        cx,
        found: Vec::new(),
    };
    for statement in &statements[at + 1..] {
        reads.visit_statement(statement);
    }
    let found = reads.found;
    let mut reports = Vec::new();
    for read in found {
        if named.contains(&read.root)
            || named.contains(&cx.calls().canonical(read.root))
            || (foreign && cx.escaped(read.root))
            || !changes(cx, &read)
        {
            continue;
        }
        let text = &cx.module.program.source_text[read.span.start as usize..read.span.end as usize];
        let quoted = if text.len() <= 80 {
            text.to_owned()
        } else {
            let mut end = 79;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        };
        reports.push((
            read.span,
            format!(
                "`{quoted}` is read after an `await`: Solid tracks an async {what}'s reads only until its first `await`, so this read does not make the {what} run again when it changes. Read it before the first `await` (or wrap it in `untrack()` if a one-time value is meant)"
            ),
        ));
    }
    for (span, message) in reports {
        cx.report(span, message, Vec::new());
    }
}

/// Whether a top-level statement of an async function's body awaits whenever it completes:
/// `await x;`, or a declaration of one declarator `… = await x`.
fn suspends(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::ExpressionStatement(statement) => matches!(
            statement.expression.without_parentheses(),
            Expression::AwaitExpression(_)
        ),
        Statement::VariableDeclaration(declaration) => {
            matches!(declaration.declarations.as_slice(), [declarator]
            if matches!(
                declarator.init.as_ref().map(Expression::without_parentheses),
                Some(Expression::AwaitExpression(_))
            ))
        }
        _ => false,
    }
}

/// A source's read after the `await`, and what proves it changes.
struct Read {
    span: Span,
    /// The binding the read is rooted at: the accessor, the store, the props parameter.
    root: SymbolId,
    tracked: Tracked,
    /// A props member's key, when static (`props.a`, `props["a"]`).
    key: Option<oxc_str::CompactStr>,
}

/// Whether the module shows the read's source can change (see the module documentation).
fn changes(cx: &CheckCx<'_, '_>, read: &Read) -> bool {
    match read.tracked {
        // Not a prop constant at every render site (`CheckCx::parameter_member_constant`:
        // every render site a tag of this module passing a constant or a value the compiler
        // writes plain, the props never written nor handed on), asked last.
        Tracked::Props => !read
            .key
            .as_deref()
            .is_some_and(|key| cx.parameter_member_constant(read.root, key)),
        Tracked::Store => cx.stores().read_changes(read.span.start),
        // The read is of the source itself: a write not shown silences it, as a proof it never
        // changes does (neither grants anything else).
        Tracked::Accessor => matches!(cx.calls().changes(read.root), Changes::Shown(_)),
        Tracked::Memo => {
            matches!(cx.calls().changes(read.root), Changes::Shown(_))
                || cx
                    .timing()
                    .is_some_and(|timing| timing.changes(cx.settled(), read.root))
        }
    }
}

/// What the code before the `await` may read a source through, nested functions included, up
/// to [`PREFIX`] nodes (see the module documentation).
struct Prefix<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    /// The bindings it names, and the binding each one aliases
    /// ([`Calls::canonical`](solid_semantic::Calls::canonical)).
    named: FxHashSet<SymbolId>,
    /// It may run code of the module's: a call of it, or a member read that may be a getter.
    runs: bool,
    /// It may run code the module does not see: a call of a global's or an import's (or of a
    /// callee that is no name), or a member read of one (a getter).
    foreign: bool,
    nodes: usize,
}

impl Prefix<'_, '_, '_> {
    /// The binding `expression` names, through member chains (`a.b.c` → `a`).
    fn root(&self, mut expression: &Expression<'_>) -> Option<SymbolId> {
        loop {
            expression = expression.without_parentheses();
            match expression {
                Expression::Identifier(identifier) => {
                    return self
                        .cx
                        .facts
                        .scoping
                        .get_reference(identifier.reference_id.get()?)
                        .symbol_id();
                }
                _ => expression = expression.as_member_expression()?.object(),
            }
        }
    }

    /// The binding `expression` is rooted at, when the module declares it (not an import; an
    /// unresolved root is a global).
    fn declared(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        self.root(expression).filter(|&symbol| {
            !self
                .cx
                .facts
                .scoping
                .symbol_flags(symbol)
                .contains(SymbolFlags::Import)
        })
    }

    /// A call, `new` or tagged template of `callee`: code of the module's unless its root is
    /// unresolved (a global), an import, or a signal's accessor called by name.
    fn called(&mut self, callee: &Expression<'_>) {
        if self.runs {
            return;
        }
        let Some(symbol) = self.declared(callee) else {
            // A global's or an import's, or not a name (`(a || b)()`, `f()()`): code this
            // module does not see may run, and read what the module handed out.
            self.foreign = true;
            return;
        };
        let accessor = matches!(callee.without_parentheses(), Expression::Identifier(_))
            && self.cx.calls().tracked(symbol) == Some(Tracked::Accessor);
        if !accessor {
            self.runs = true;
        }
    }
}

impl<'a> Visit<'a> for Prefix<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        self.nodes += 1;
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.nodes <= PREFIX {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.nodes <= PREFIX {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
        {
            self.named.insert(symbol);
            self.named.insert(self.cx.calls().canonical(symbol));
        }
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        // The innermost member of a chain: its object is the root's own value.
        if !self.runs
            && let Expression::Identifier(_) = member.object().without_parentheses()
        {
            match self.declared(member.object()) {
                Some(symbol) => {
                    if self.cx.calls().tracked(symbol).is_none() {
                        self.runs = true;
                    }
                }
                // A global's or an import's member: its getter is code this module does not
                // see.
                None => self.foreign = true,
            }
        }
        walk::walk_member_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.called(&call.callee);
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.called(&new.callee);
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.called(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }
}

/// The source reads in the own code of the statements after the `await`.
struct Reads<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    found: Vec<Read>,
}

impl Reads<'_, '_, '_> {
    /// What `expression` (an identifier) is, when it is a tracked source.
    fn tracked(&self, expression: &Expression<'_>) -> Option<(SymbolId, Tracked)> {
        let Expression::Identifier(identifier) = expression else {
            return None;
        };
        let symbol = self
            .cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        Some((symbol, self.cx.calls().tracked(symbol)?))
    }
}

impl<'a> Visit<'a> for Reads<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    // Not the function's own code: they run when something else decides.
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    // The compiler reads JSX expressions in their own computations.
    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {}

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {}

    // Written, not read.
    fn visit_assignment_target(&mut self, _: &AssignmentTarget<'a>) {}

    fn visit_simple_assignment_target(&mut self, _: &SimpleAssignmentTarget<'a>) {}

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator != UnaryOperator::Delete {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let callee = call.callee.without_parentheses();
        if let Some((root, tracked @ (Tracked::Accessor | Tracked::Memo))) = self.tracked(callee) {
            self.found.push(Read {
                span: call.span,
                root,
                tracked,
                key: None,
            });
        }
        // A member called (`props.onPick()`) is a handler's call, not a value read: its
        // object's reads below it still count.
        if let Some(member) = callee.as_member_expression() {
            self.visit_expression(member.object());
            if let MemberExpression::ComputedMemberExpression(computed) = member {
                self.visit_expression(&computed.expression);
            }
        } else {
            self.visit_expression(&call.callee);
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        if let Some((root, tracked @ (Tracked::Store | Tracked::Props))) =
            self.tracked(member.object())
            && !matches!(member, MemberExpression::PrivateFieldExpression(_))
        {
            let key = match member {
                MemberExpression::StaticMemberExpression(member) => {
                    Some(member.property.name.as_str().into())
                }
                MemberExpression::ComputedMemberExpression(member) => {
                    match member.expression.without_parentheses() {
                        Expression::StringLiteral(key) => key.value.as_str().map(Into::into),
                        _ => None,
                    }
                }
                MemberExpression::PrivateFieldExpression(_) => None,
            };
            self.found.push(Read {
                span: member.span(),
                root,
                tracked,
                key: (tracked == Tracked::Props).then_some(key).flatten(),
            });
        }
        walk::walk_member_expression(self, member);
    }
}
