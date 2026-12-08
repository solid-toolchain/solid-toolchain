//! Props a module-local component reads at most once per instance (#385 R2):
//! [`CheckCx::read_once_by_receiver`].
//!
//! Question: is a value passed as `key={x}` to a component of this module read by that
//! component at most once per instance, so that passing it as a getter instead (`key={read}`,
//! which the compiler would track) could show nothing new after an update? Answer: yes only when
//! the tag names, through its binding ([`solid_semantic::Calls::bound`]), a function of this
//! module that only this module's tags and direct calls run and whose every render site the
//! per-prop constancy walk sees (`CheckCx::renders_alone`, `CheckCx::prop_values` `Ok`: not
//! exported, not passed on, not stored); that is neither `async` nor a generator; whose first
//! parameter is a plain name `p` that every reference reads as `p.k` (a static member read,
//! written in place on the name: no alias, no pattern, no spread, no argument, no computed key,
//! no write, no `delete`), and, for a `function`, whose code never reads its `arguments`; and
//! where every read of `p.key` (the attribute's key) runs once per instance:
//!
//! - **in setup**: the component's own code, in no function written inside it. Solid 2.0.4 runs
//!   a component's body once per instance (`createComponent` calls it untracked);
//! - **in `onSettled`'s callback**: the own code (in no function written inside it) of a
//!   function literal, neither `async` nor a generator, written in place as the one argument of
//!   an identified `onSettled` call ([`solid_semantic::calls::PrimitiveCall::identified`], no
//!   spread) that is a statement of the component's body itself (not in a branch, a loop or a
//!   block: a call there may run any number of times). Solid 2.0.4's `onSettled` runs the
//!   callback once, untracked (`trackedEffect(() => untrack(callback))` under an owner, one
//!   queued `fire` without one; the server build never runs it), as `solid/reactivity` already
//!   treats it ("code that runs once").
//!
//! The moment of that one read is not asked: the report says the use never sees a change, and
//! a value read once by its only reader sees none whichever way it is passed. (A component
//! created after an update, under a `<Show>` say, reads the current value at its creation from
//! a getter and the value the parent read from a snapshot; that is a different claim, which the
//! rule does not make.)
//!
//! **Code that never runs.** A reference of `p` anywhere inside a function literal written in
//! place as an argument of a call of `onMount` imported from `solid-js` (the import binding
//! itself, or a namespace import's member written directly: `Solid.onMount(…)`, `onMount?.(…)`)
//! is not asked about at all: Solid 2.0.4's `solid-js` exports no `onMount` (every entry, every
//! condition: 1.x's `onMount` became `onSettled`), so under a host that resolves `solid-js` to
//! it ([`solid_semantic::calls::Host::resolves`]) the callee is `undefined`, the call throws a
//! `TypeError` (an optional call returns `undefined`), and the callback is never called (a
//! named import does not even link under ES modules). Not in a module that is opaque (`eval`,
//! `with`) or that writes a member of the namespace.
//!
//! A method called on `p` (`p.f()`, `(p.f)()`, `p.f?.()`, ``p.f`…` ``) hands `p` on as the
//! callee's `this`: allowed only where it never runs (above) or where every render site passes
//! an inert value at that key (`PropConstancy::inert_method`, #207).
//!
//! The attribute is a component tag's (`<B key={x} />`: a capitalized name resolving to a
//! binding), named by a plain identifier other than `ref` and `children`, whose value is the
//! identifier `x` itself.
//!
//! One walk of the module on first use (by `solid/reactivity`, about to report a use in JSX,
//! last), linear in its nodes; then a lookup per use and per render site's walk already built.

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolId};
use oxc_str::CompactStr;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::{Calls, SolidPrimitive};
use solid_semantic::imports::Imports;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<OnceReads>;

/// What the walk found ([`CheckCx::read_once_by_receiver`]).
#[derive(Debug, Default)]
pub(crate) struct OnceReads {
    /// Each identifier written as the whole value of a component tag's attribute, by its
    /// start: the tag's binding and the attribute's key.
    attributes: FxHashMap<u32, (SymbolId, CompactStr)>,
    /// Each function with a plain first parameter, by node: how it reads that parameter.
    parameters: FxHashMap<NodeId, Reads>,
    /// The key-independent part of each answer, by function: asked once per function, so a
    /// use costs a lookup however many methods the function calls.
    held: std::cell::RefCell<FxHashMap<NodeId, bool>>,
}

/// How one function reads its first parameter `p`.
#[derive(Debug, Default)]
struct Reads {
    /// Some reference of `p` that runs is not a static member read of it (or is written).
    refused: bool,
    /// The `async` or generator function: its body does not all run at the call.
    deferred: bool,
    /// A non-arrow `function`'s scope: its `arguments` is the props object too.
    function_scope: Option<oxc_syntax::scope::ScopeId>,
    /// The keys of the methods called on `p` where the call may run.
    receivers: Vec<CompactStr>,
    /// The keys read where the read may run more than once per instance.
    again: FxHashSet<CompactStr>,
}

/// Where a function literal runs relative to the function whose code holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// Anywhere: a function's own code (a component's setup, for its own parameter).
    Plain,
    /// `onSettled`'s callback in the parent's top-level statement: once, after its parent.
    Once,
    /// `onMount`'s callback under Solid 2.0.4: never.
    Dead,
}

struct Walk<'c> {
    scoping: &'c Scoping,
    calls: &'c Calls,
    imports: &'c Imports,
    /// `solid-js` is Solid 2.0.4's, and the module is not opaque.
    solid_js: bool,
    /// The namespace imports of `solid-js` whose members the module writes.
    written_namespaces: FxHashSet<SymbolId>,
    found: OnceReads,
    /// The functions (and class bodies) entered, innermost last: their frame, and how many
    /// `Frame::Dead` frames the stack holds up to and including it (a constant-time test of
    /// the frames between a parameter's function and a reference).
    stack: Vec<(Frame, u32)>,
    /// Each tracked parameter: its function's node and its depth on `stack`.
    tracked: FxHashMap<SymbolId, (NodeId, usize)>,
    /// The function literals about to be entered, with their frame.
    pending: FxHashMap<Span, Frame>,
    /// The calls written as a statement of the innermost function's body.
    statements: FxHashSet<Span>,
    /// The member expressions whose object is a method's receiver.
    receivers: FxHashSet<Span>,
    /// Inside an assignment, update or `delete` target.
    target: u32,
    /// Inside JSX in the innermost function's own code: the compiler wraps what is written
    /// there in getters and effects, which may run again.
    jsx: u32,
}

/// `expression` through parentheses and TypeScript's wrappers.
fn unwrapped<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSInstantiationExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// A function literal written in place (through parentheses): its span, and whether it is
/// neither `async` nor a generator.
fn literal(expression: &Expression<'_>) -> Option<(Span, bool)> {
    let mut expression = expression;
    while let Expression::ParenthesizedExpression(inner) = expression {
        expression = &inner.expression;
    }
    match expression {
        Expression::ArrowFunctionExpression(arrow) => Some((arrow.span, !arrow.r#async)),
        Expression::FunctionExpression(function) => {
            Some((function.span, !function.r#async && !function.generator))
        }
        _ => None,
    }
}

impl Walk<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    /// Where a reference of the parameter tracked at `depth` runs: `None` never (inside a
    /// dead callback), else `Some(once)`.
    fn position(&self, depth: usize) -> Option<bool> {
        let (top, dead) = self.stack.last().copied()?;
        if dead > self.stack[depth].1 {
            return None;
        }
        let inner = self.stack.len() - depth - 1;
        Some(self.jsx == 0 && (inner == 0 || (inner == 1 && top == Frame::Once)))
    }

    /// The tracked parameter `identifier` names: its function's reads and its position.
    fn reads(
        &mut self,
        identifier: &IdentifierReference<'_>,
    ) -> Option<(&mut Reads, Option<bool>)> {
        let symbol = self.symbol(identifier)?;
        let &(node, depth) = self.tracked.get(&symbol)?;
        let position = self.position(depth);
        Some((self.found.parameters.get_mut(&node)?, position))
    }

    /// Whether the callee of `call` is `onMount` of Solid 2.0.4's `solid-js`, which exports
    /// none: the call throws, or (optional) does nothing.
    fn dead_callee(&self, callee: &Expression<'_>) -> bool {
        if !self.solid_js {
            return false;
        }
        let solid = |symbol: SymbolId, imported: &str| {
            self.imports
                .get(symbol)
                .is_some_and(|import| &*import.source == "solid-js" && import.imported == imported)
        };
        match unwrapped(callee) {
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .is_some_and(|symbol| solid(symbol, "onMount")),
            Expression::StaticMemberExpression(member) => {
                member.property.name == "onMount"
                    && match &member.object {
                        Expression::Identifier(identifier) => {
                            self.symbol(identifier).is_some_and(|symbol| {
                                solid(symbol, "*") && !self.written_namespaces.contains(&symbol)
                            })
                        }
                        _ => false,
                    }
            }
            _ => false,
        }
    }

    /// `onSettled(callback)`, identified, one argument, no spread.
    fn once_callee(&self, call: &CallExpression<'_>) -> bool {
        self.calls
            .primitive(call.node_id())
            .is_some_and(|primitive| {
                primitive.primitive == SolidPrimitive::OnSettled
                    && primitive.identified()
                    && primitive.arity == Some(1)
                    && !primitive.spread
            })
    }

    /// A callee whose member hands its object on as `this`: the member's span.
    fn receiver(&mut self, callee: &Expression<'_>) {
        let span = match unwrapped(callee) {
            Expression::StaticMemberExpression(member) => member.span,
            Expression::ComputedMemberExpression(member) => member.span,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => member.span,
                ChainElement::ComputedMemberExpression(member) => member.span,
                _ => return,
            },
            _ => return,
        };
        self.receivers.insert(span);
    }

    fn enter(&mut self, span: Span, node: NodeId, params: &FormalParameters<'_>, reads: Reads) {
        let frame = self.pending.remove(&span).unwrap_or(Frame::Plain);
        let parameter = params
            .items
            .first()
            .and_then(|parameter| match &parameter.pattern {
                BindingPattern::BindingIdentifier(binding) => binding.symbol_id.get(),
                _ => None,
            });
        if let Some(parameter) = parameter {
            self.tracked.insert(parameter, (node, self.stack.len()));
            self.found.parameters.insert(node, reads);
        }
        self.push(frame);
    }

    fn push(&mut self, frame: Frame) {
        let dead = self.stack.last().map_or(0, |&(_, dead)| dead) + u32::from(frame == Frame::Dead);
        self.stack.push((frame, dead));
    }

    /// The calls written as statements of a function body: `onSettled` there runs once.
    fn statements(&mut self, statements: &[Statement<'_>]) -> FxHashSet<Span> {
        let mut found = FxHashSet::default();
        for statement in statements {
            solid_kernel::work::tick();
            if let Statement::ExpressionStatement(statement) = statement
                && let Expression::CallExpression(call) = &statement.expression
            {
                found.insert(call.span);
            }
        }
        std::mem::replace(&mut self.statements, found)
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let reads = Reads {
            deferred: function.r#async || function.generator,
            function_scope: function.scope_id.get(),
            ..Reads::default()
        };
        self.enter(function.span, function.node_id(), &function.params, reads);
        let outer = match &function.body {
            Some(body) => self.statements(&body.statements),
            None => std::mem::take(&mut self.statements),
        };
        let jsx = std::mem::take(&mut self.jsx);
        walk::walk_function(self, function, flags);
        self.jsx = jsx;
        self.statements = outer;
        self.stack.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let reads = Reads {
            deferred: arrow.r#async,
            ..Reads::default()
        };
        self.enter(arrow.span, arrow.node_id(), &arrow.params, reads);
        let outer = match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => self.statements(&body.statements),
            _ => std::mem::take(&mut self.statements),
        };
        let jsx = std::mem::take(&mut self.jsx);
        walk::walk_arrow_function_expression(self, arrow);
        self.jsx = jsx;
        self.statements = outer;
        self.stack.pop();
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        // Field initializers run at each `new`, a static block when the class is evaluated:
        // a frame of their own, like a function's.
        self.push(Frame::Plain);
        let statements = std::mem::take(&mut self.statements);
        let jsx = std::mem::take(&mut self.jsx);
        walk::walk_class(self, class);
        self.jsx = jsx;
        self.statements = statements;
        self.stack.pop();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if self.dead_callee(&call.callee) {
            for argument in &call.arguments {
                if let Some((span, _)) = argument.as_expression().and_then(literal) {
                    self.pending.insert(span, Frame::Dead);
                }
            }
        } else if self.statements.contains(&call.span)
            && self.once_callee(call)
            && let [argument] = call.arguments.as_slice()
            && let Some((span, true)) = argument.as_expression().and_then(literal)
        {
            self.pending.insert(span, Frame::Once);
        }
        self.receiver(&call.callee);
        walk::walk_call_expression(self, call);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.receiver(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(identifier) = &member.object {
            let key = &member.property.name;
            let (receiver, target) = (self.receivers.contains(&member.span), self.target > 0);
            if let Some((reads, position)) = self.reads(identifier) {
                // A reference that never runs is not asked about.
                if let Some(once) = position {
                    if target {
                        reads.refused = true;
                    }
                    if receiver {
                        reads.receivers.push(key.as_str().into());
                    }
                    if !once {
                        reads.again.insert(key.as_str().into());
                    }
                }
                return;
            }
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        // The key is read whatever the member is.
        let target = std::mem::take(&mut self.target);
        self.visit_expression(&member.expression);
        self.target = target;
        self.visit_expression(&member.object);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some((reads, Some(_))) = self.reads(identifier) {
            reads.refused = true;
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_simple_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        let delete = unary.operator == UnaryOperator::Delete;
        self.target += u32::from(delete);
        walk::walk_unary_expression(self, unary);
        self.target -= u32::from(delete);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.jsx += 1;
        walk::walk_jsx_element(self, element);
        self.jsx -= 1;
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.jsx += 1;
        walk::walk_jsx_fragment(self, fragment);
        self.jsx -= 1;
    }

    fn visit_jsx_opening_element(&mut self, opening: &JSXOpeningElement<'a>) {
        if solid_semantic::jsx::is_component_tag(&opening.name)
            && let JSXElementName::IdentifierReference(tag) = &opening.name
            && let Some(tag) = self.symbol(tag)
        {
            for attribute in &opening.attributes {
                solid_kernel::work::tick();
                if let JSXAttributeItem::Attribute(attribute) = attribute
                    && let JSXAttributeName::Identifier(name) = &attribute.name
                    && !matches!(name.name.as_str(), "ref" | "children")
                    && let Some(JSXAttributeValue::ExpressionContainer(container)) =
                        &attribute.value
                    && let JSXExpression::Identifier(value) = &container.expression
                {
                    self.found
                        .attributes
                        .insert(value.span.start, (tag, name.name.as_str().into()));
                }
            }
        }
        walk::walk_jsx_opening_element(self, opening);
    }
}

impl CheckCx<'_, '_> {
    /// Whether the identifier at `span`, the whole value of a component tag's attribute, is
    /// read at most once per instance by the component it is passed to (see the module
    /// documentation). Asked last, of a use about to be reported.
    pub fn read_once_by_receiver(&self, span: oxc_span::Span) -> bool {
        let found = self.once_reads();
        let Some((tag, key)) = found.attributes.get(&span.start) else {
            return false;
        };
        let calls = self.calls();
        let Some(id) = calls.bound(*tag) else {
            return false;
        };
        let Some(node) = calls.get(id).node else {
            return false;
        };
        let Some(reads) = found.parameters.get(&node) else {
            return false;
        };
        if reads.again.contains(key) {
            return false;
        }
        let cached = found.held.borrow().get(&node).copied();
        let held = cached.unwrap_or_else(|| {
            let held = !reads.refused
                && !reads.deferred
                && !reads
                    .function_scope
                    .is_some_and(|scope| self.reads_arguments().contains(&scope))
                && self.renders_alone(id)
                && reads.receivers.iter().all(|method| {
                    solid_kernel::work::tick();
                    self.prop_constancy().inert_method(id, method)
                });
            found.held.borrow_mut().insert(node, held);
            held
        });
        held && self.prop_values(id, key).is_ok()
    }

    fn once_reads(&self) -> &OnceReads {
        self.shared.once_reads.get_or_init(|| {
            let calls = self.calls();
            let imports = self.imports();
            let solid_js = !calls.opaque() && self.solid_host().resolves("solid-js");
            let written_namespaces = imports
                .iter()
                .filter(|(_, import)| import.is_namespace() && &*import.source == "solid-js")
                .filter(|(symbol, _)| {
                    calls.uses(*symbol).iter().any(|(_, used)| {
                        solid_kernel::work::tick();
                        matches!(
                            used.kind,
                            solid_semantic::calls::UseKind::Member { write: true }
                                | solid_semantic::calls::UseKind::Write
                        )
                    })
                })
                .map(|(symbol, _)| symbol)
                .collect();
            let mut walk = Walk {
                scoping: &self.facts.scoping,
                calls,
                imports,
                solid_js,
                written_namespaces,
                found: OnceReads::default(),
                stack: Vec::new(),
                tracked: FxHashMap::default(),
                pending: FxHashMap::default(),
                statements: FxHashSet::default(),
                receivers: FxHashSet::default(),
                target: 0,
                jsx: 0,
            };
            walk.visit_program(&self.module.program);
            walk.found
        })
    }
}
