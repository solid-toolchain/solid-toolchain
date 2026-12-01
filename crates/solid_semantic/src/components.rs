//! Component-shaped functions: the functions eslint-plugin-solid treats as components, by their
//! shape. Computed from the tree alone, on demand (no `Needs` flag: the JSX transform does not
//! read it, so a compile never computes it).
//!
//! The lint rules (`solid_check`: which functions `components-return-once`, `no-destructure` and
//! `reactivity` look at) and the public facts API (`solid_compile::facts`,
//! `Analysis::component_shapes`: an editor's "component" hover) read the same set.
//!
//! **Not the refresh pass's components.** The refresh pass registers another set
//! ([`crate::refresh`], D4 `components`, D8 `component`): top-level only, a capitalized binding
//! name, at most one parameter, not async or a generator, JSX or not (it also registers
//! `createContext()` results and rendered call results). This set is the lint rules' definition
//! (eslint-plugin-solid's): any depth, JSX of its own required. Neither holds the other: an
//! anonymous `export default (props, ref) => <div />` or `HOC(() => <div />)` is shaped like a
//! component and not registered; `function Plain() { return 1; }` is registered and not shaped
//! like one. Each stays what its consumer needs; neither is derived from the other.
//!
//! **One walk.** [`Finder`] decides on the events of a walk (`enter_node`/`leave_node`), so a
//! consumer that walks the tree anyway drives it from its own walk instead of walking again:
//! the lint rules' shared walk, the facts API's table walk. [`ComponentShapes::find`] is the
//! same finder in a walk of its own.
//!
//! **Server-only code** is not excluded here: a component only a server function renders is
//! still shaped like one. [`crate::server::ServerOnly`] says which code runs only on the server,
//! and the rules report nothing there.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashSet;

/// The component-shaped functions of a module, eslint-plugin-solid's rule: a function (a
/// declaration, an expression or an arrow) that holds JSX of its own (not only in nested
/// functions), and that is not
///
/// - named with a lowercase initial (its declaration's or its declarator's name: `renderRow`),
/// - a render prop (directly in a JSX expression container: `{item => <li />}`),
/// - a callback (an argument of a call whose callee is not a PascalCase identifier:
///   `items.map(item => <li />)`, `createMemo(() => <div />)`; `HOC(() => <div />)` stays a
///   component), or the callee of a call (an IIFE, `{(() => { ... })()}`),
/// - a method, getter or setter of a class or an object literal, or a class field's value
///   (eslint-plugin-solid counts these; nothing renders them as components).
#[derive(Debug, Default)]
pub struct ComponentShapes {
    /// The `Function` and `ArrowFunctionExpression` nodes.
    functions: FxHashSet<NodeId>,
    /// Their spans, in the order the functions end (inner before outer).
    spans: Vec<Span>,
}

impl ComponentShapes {
    /// The component-shaped functions of `program` (its scopes built: the functions carry
    /// node ids), in a walk of their own ([`Finder`] decides in a caller's walk).
    pub fn find(program: &Program<'_>) -> Self {
        struct Walk {
            finder: Finder,
            found: ComponentShapes,
        }
        impl<'a> Visit<'a> for Walk {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                self.finder.enter(kind);
            }
            fn leave_node(&mut self, kind: AstKind<'a>) {
                if self.finder.leave(kind) {
                    self.found.functions.insert(kind.node_id());
                    self.found.spans.push(kind.span());
                }
            }
        }
        let mut walk = Walk {
            finder: Finder::default(),
            found: Self::default(),
        };
        walk.visit_program(program);
        walk.found
    }

    /// Whether the function `node` (a `Function` or an `ArrowFunctionExpression`) is
    /// component-shaped.
    pub fn contains(&self, node: NodeId) -> bool {
        self.functions.contains(&node)
    }

    /// The component-shaped functions' spans, inner functions before the functions holding
    /// them.
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
}

/// [`ComponentShapes`]' decision, driven by a caller's walk of the whole program: [`Finder::enter`]
/// from its `enter_node`, [`Finder::leave`] from its `leave_node` (a walk that skips a subtree
/// must skip it for both). `leave` answers for each function as it is left, after its body:
/// inner functions first. Only the nodes [`Finder::reads`] matter: a walk may hand it just
/// those (entering each before its children, leaving each function after its body).
#[derive(Default)]
pub struct Finder {
    /// The context of each function directly under a node entered and not entered itself yet,
    /// by the function's id: a node's children are entered after it, so this stays short and
    /// the function looked for is near the top.
    contexts: Vec<(NodeId, Parent)>,
    frames: Vec<Frame>,
}

/// The context a function is found in, from its parent node.
#[derive(Clone, Copy)]
enum Parent {
    /// A declarator binding a name with a lowercase initial.
    LowercaseDeclarator,
    JsxContainer,
    /// A class member or an object method, getter or setter.
    Member,
    /// An argument of a call: whether the callee is a PascalCase identifier.
    Argument {
        pascal: bool,
    },
    /// The callee of a call (an IIFE).
    Callee,
}

struct Frame {
    candidate: bool,
    has_jsx: bool,
}

fn lowercase(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
}

fn pascal(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase())
}

/// The node id of `expression` when it is a function.
fn function_node(expression: &Expression<'_>) -> Option<NodeId> {
    match expression {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl Finder {
    /// Whether the finder reads `kind`: functions and arrows, JSX elements and fragments,
    /// declarators, calls, JSX expression containers, methods, class fields and object
    /// properties. [`Finder::enter`] and [`Finder::leave`] ignore every other node.
    pub fn reads(kind: AstKind<'_>) -> bool {
        matches!(
            kind,
            AstKind::Function(_)
                | AstKind::ArrowFunctionExpression(_)
                | AstKind::JSXElement(_)
                | AstKind::JSXFragment(_)
                | AstKind::VariableDeclarator(_)
                | AstKind::CallExpression(_)
                | AstKind::JSXExpressionContainer(_)
                | AstKind::MethodDefinition(_)
                | AstKind::PropertyDefinition(_)
                | AstKind::ObjectProperty(_)
        )
    }

    /// A node entered, before its children.
    #[inline]
    pub fn enter(&mut self, kind: AstKind<'_>) {
        match kind {
            AstKind::Function(function) => self.enter_function(
                function.node_id(),
                function.id.as_ref().map(|id| id.name.as_str()),
            ),
            AstKind::ArrowFunctionExpression(arrow) => self.enter_function(arrow.node_id(), None),
            AstKind::JSXElement(_) | AstKind::JSXFragment(_) => {
                if let Some(frame) = self.frames.last_mut() {
                    frame.has_jsx = true;
                }
            }
            AstKind::VariableDeclarator(declarator) => {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                    && lowercase(&id.name)
                {
                    self.context(init, Parent::LowercaseDeclarator);
                }
            }
            AstKind::CallExpression(call) => {
                self.context(&call.callee, Parent::Callee);
                let pascal = matches!(&call.callee, Expression::Identifier(id) if pascal(&id.name));
                for argument in &call.arguments {
                    if let Some(argument) = argument.as_expression() {
                        self.context(argument, Parent::Argument { pascal });
                    }
                }
            }
            AstKind::JSXExpressionContainer(container) => {
                if let Some(expression) = container.expression.as_expression() {
                    self.context(expression, Parent::JsxContainer);
                }
            }
            AstKind::MethodDefinition(method) => {
                self.contexts.push((method.value.node_id(), Parent::Member));
            }
            AstKind::PropertyDefinition(property) => {
                if let Some(value) = &property.value {
                    self.context(value, Parent::Member);
                }
            }
            AstKind::ObjectProperty(property)
                if property.method || property.kind != PropertyKind::Init =>
            {
                self.context(&property.value, Parent::Member);
            }
            _ => {}
        }
    }

    /// A node left, after its children: whether it is a component-shaped function.
    #[inline]
    pub fn leave(&mut self, kind: AstKind<'_>) -> bool {
        if !matches!(
            kind,
            AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)
        ) {
            return false;
        }
        let frame = self.frames.pop().expect("entered");
        frame.candidate && frame.has_jsx
    }

    fn context(&mut self, expression: &Expression<'_>, parent: Parent) {
        if let Some(node) = function_node(expression) {
            self.contexts.push((node, parent));
        }
    }

    fn enter_function(&mut self, node: NodeId, own_name: Option<&str>) {
        let context = self
            .contexts
            .iter()
            .rposition(|(function, _)| *function == node)
            .map(|index| self.contexts.remove(index).1);
        let candidate = match context {
            Some(Parent::JsxContainer | Parent::Member | Parent::Callee) => false,
            // An argument of a PascalCase call (a HOC); never the callee (an IIFE runs where it
            // is written, in whatever evaluates it).
            Some(Parent::Argument { pascal }) => pascal,
            Some(Parent::LowercaseDeclarator) => own_name.is_some_and(|name| !lowercase(name)),
            None => true,
        } && !own_name.is_some_and(lowercase);
        self.frames.push(Frame {
            candidate,
            has_jsx: false,
        });
    }
}
