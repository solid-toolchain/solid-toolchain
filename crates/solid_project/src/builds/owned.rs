//! Which exported components every invocation in the program runs as Solid renders them
//! (review 3 of lane B, B6: `solid_check`'s `Ask::Owned`, [`super::Builds::owned`]).
//!
//! Solid 2.0.4's `createComponent` runs a component under a fresh root
//! (`createRoot(() => untrack(() => Comp(props)), { transparent: true })`), so a write in its
//! setup meets the owned-scope guard (`setSignal`, `storeSetter`: `context` set, children
//! allowed), unless a cleanup (`disposalDepth`) or a ref callback runs. A plain call
//! (`Counter()`) runs it with whatever owner the caller has, maybe none. So a component is
//! **owned** when every reference to it in the program is one that hands it to
//! `createComponent`, evaluated where nothing of a cleanup or a ref callback can be running, and
//! at least one chain of such tags starts in a root:
//!
//! - **A render form**: a JSX tag (`<C />`, `<ns.C />` of a namespace import), the first argument
//!   of `createComponent` (`solid-js`, `@solidjs/web`), `<Dynamic component={C}>`'s value
//!   (`@solidjs/web`, which renders it through `createComponent`), and `lazy(() =>
//!   import("./c"))` (`solid-js`) bound to a `const`, which renders the module's default export
//!   (or its `export` option's name) wherever its own tag is.
//! - **Where it is evaluated**: walking up from the tag, only JSX children of a native element,
//!   a fragment or a Solid control flow (`Show`, `For`, `Repeat`, `Switch`, `Match`, `Errored`,
//!   `Loading` of `solid-js`, `Portal` of `@solidjs/web`: each reads its children in its own
//!   computations), functions written as such a child (`{() => <C />}`, `<For>{(x) => <C
//!   />}</For>`), and any expression or statement, up to: a top-level component of the module
//!   (a function declaration, or a `const` bound to a function, whose binding nothing assigns:
//!   the tag runs in that component's setup or its computations, so its chain continues from
//!   that component's own references), a root (the callback written in place as the first
//!   argument of `render` or `hydrate` of `@solidjs/web`, or `createRoot` of `solid-js`), or the
//!   module's own top level (evaluated at load: a render form, no root). Anything else stops it:
//!   another component's children or an attribute's value (a getter that component may read
//!   anywhere, a cleanup included), a handler or any other function passed or stored, a class.
//! - **Every reference**: of the component's binding in its own module and in every importer,
//!   through re-exports (`export { C } from`, `export *`, `export { C }` of an import), each a
//!   render form where it is evaluated; an export statement naming it is none. Type references
//!   are none. A test runner's module (`solid_semantic::host::test_module`) is no importer: it is
//!   no build of the app's.
//! - **Nothing unknown imports it**: no module of the project that does not parse, no load of a
//!   computed specifier (`import(x)`, `require(x)`, `import.meta.glob`), no specifier a host may
//!   resolve elsewhere (an alias not proven to name one file under every host, a bare specifier
//!   that resolves nowhere and names no asset). A module a namespace import uses otherwise, a
//!   literal `import()` outside `lazy`, a `require`, or `export * as` reaches has every export
//!   unowned, and so has every module it re-exports.
//!
//! Owned: reached from a root through tags, each step a component every reference of which is
//! such a form (none other may be running inside a cleanup when it renders the next).
//!
//! # The invariant: monotone over `main` (review 9 of lane B)
//!
//! `main` reports a write in every exported component's setup that its client build loads
//! (ruling RC), whatever renders it. This walk may change that answer only where it recognises
//! every shape it reads; anything else is unknown, and unknown is `main`'s answer:
//!
//! - **Yes** ([`super::Builds::owned`]): owned as above, every step from the allow-list (a
//!   render form, a root, a call reached at load, a registration that certainly runs later:
//!   `Promise.resolve(<literal>).then(f)`'s first argument, `queueMicrotask(f)`, a global
//!   timer whose handle goes nowhere (`setTimeout(f);`: nothing can clear it); an async
//!   function called in place runs its code before its first `await` where its call is, and
//!   after an `await` statement of its own body later, unowned), each step reached from
//!   positive evidence alone (review 10 of lane B, B1: [`Module::locate`], no unknown test,
//!   loop body, `catch`, `try` block, earlier `return`, unproven control flow slot crossed).
//!   Only a yes adds a report `main` lacks.
//! - **No**: every reference of the component is from the refutation allow-list
//!   ([`Module::refuting`]): written in place in an `onCleanup` callback or a native element's
//!   `ref` callback (Solid's guard stands down: `disposalDepth`, `inRefCallback`), reached
//!   from there only through roots, `runWithOwner` and functions called in place before their
//!   first `await`; a plain call evaluated at the module's top level (no owner); or where
//!   nothing evaluates it ([`Position::Never`]). Only a no withdraws a report `main` makes.
//! - **Unknown** otherwise: a `.then` on any other receiver or its second argument, a timer
//!   whose handle is kept, a listener (review 10 of lane B, B2: its event may never fire), an
//!   event handler attribute (`onClick`), a function passed or stored, an async function's code
//!   past a conditional `await`, a cleanup's or ref callback's code past its first `await`
//!   (review 10, B3: it resumes after the guard is back): `main`'s answer (the rule reports
//!   what `main` reports, and nothing it does not).

use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast::ast::{
    Argument, BindingPattern, Declaration, ExportDefaultDeclarationKind, Expression,
    ImportDeclarationSpecifier, JSXAttributeName, JSXElementName, JSXMemberExpressionObject,
    ModuleExportName, Statement, VariableDeclarationKind,
};
use oxc_semantic::{AstNodes, NodeId, Scoping, SemanticBuilder};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;

use super::{FileFacts, read};
use crate::graph::{FileId, ModuleGraph, Target as GraphTarget};
use crate::query::relative_specifier;
use crate::resolve::Resolver;
use crate::scan::ImportKind;

/// What a reference names: a component of the module, or an import's name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Target {
    Local(usize),
    Import { specifier: String, name: String },
}

/// Where a render form is evaluated (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Position {
    /// In the setup (or a computation) of the module's component by that index.
    Node(usize),
    /// In a root's callback.
    Root,
    /// In a root's callback whose call is in the setup of the module's function by that index
    /// (review 7 of lane B, FN-3): owned where that function is, and a root of its own where
    /// that function runs, reached from the module body and never inside a cleanup or a ref
    /// callback ([`Run`]).
    RootIn(usize),
    /// In the module's own top level.
    Module,
    /// Anywhere else, or not a render form.
    Unowned,
    /// Where nothing ever evaluates it: under a condition a constant proves false (`if
    /// (false)`, `false && …`, `import.meta.env.PROD` where Vite's flags are attested), in a
    /// control flow's slot a constant proves never rendered (`<Show when={false}>`'s children,
    /// `<For each={[]}>`'s, `<Match when={false}>`'s), in a root that throws before it runs
    /// its code (`render(code, null)`): no invocation at all (item 3 and R5-B4 of lane B).
    Never,
}

/// How one reference runs the module's function it names (review 7 of lane B, FN-3): whether
/// it may run it inside a cleanup or a ref callback (Solid's guard stands down there), and
/// whether it proves the function runs. A root call in a function so run starts a chain
/// ([`Position::RootIn`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Run {
    /// A call by name (`boot()`, `void boot()`, `boot().catch(…)`) or a registration
    /// (`addEventListener(type, boot)`, `setTimeout(boot)`, `queueMicrotask(boot)`,
    /// `requestAnimationFrame(boot)`) in the module's own top level, reached ([`Module::locate`]):
    /// it runs, from the module's evaluation or the event loop, never in a cleanup.
    Load,
    /// Never in a cleanup or a ref callback, and not proven to run (a tag at the top level, in
    /// a root's callback, under a constant false condition).
    Safe,
    /// A call or registration in the setup of the module's function by that index, reached
    /// there: runs where that one runs.
    Called(usize),
    /// Evaluated in the setup of the module's function by that index: in a cleanup only where
    /// that one may be, not proven to run.
    Within(usize),
    /// Anywhere else: passed, stored, in a handler, a cleanup or a ref callback.
    Unsafe,
}

/// What a control flow does with one of its slots ([`Module::flow_slot`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Renders,
    Never,
    Unowned,
}

/// A root's callback: the call that runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Root {
    /// `createRoot` of `solid-js`.
    Created,
    /// `render` of `@solidjs/web` with a mount element no constant proves missing, or `hydrate`
    /// where the page defines `_$HY` first (R6-F2).
    Render,
    /// `render` with a missing or constant-falsy element: Solid 2.0.4's development build
    /// throws before it runs the code (`The element passed to render(..., element) doesn't
    /// exist`), production's runs it with no guard.
    Throws,
}

/// An export of the module.
#[derive(Clone, Debug)]
pub(super) enum Export {
    Local(usize),
    From { specifier: String, name: String },
}

/// What one module says of its components and its references to them.
#[derive(Debug, Default)]
pub(super) struct Reading {
    pub exports: FxHashMap<String, Export>,
    /// `export * from` specifiers.
    pub stars: Vec<String>,
    /// The module's components: each one's function node span (as
    /// `solid_semantic::calls::FnInfo::span` spells it).
    pub nodes: Vec<Span>,
    /// The components that are `lazy` wrappers (no function of the module's).
    pub lazy: FxHashSet<usize>,
    /// Each `lazy` wrapper's module specifier (R5-F2: a rendered wrapper loads it).
    pub lazy_targets: FxHashMap<usize, String>,
    pub uses: Vec<(Target, Position)>,
    /// How each of [`Reading::uses`] runs its target, in the same order (review 7 of lane B,
    /// FN-3).
    pub runs: Vec<Run>,
    /// Whether each of [`Reading::uses`] is from the refutation allow-list
    /// ([`Module::refuting`], or [`Position::Never`]), in the same order (review 9 of lane B).
    pub refutes: Vec<bool>,
    /// Whether each of [`Reading::uses`] is reached where its position runs
    /// ([`Module::locate`]), in the same order (review 10 of lane B, B1): only such a use
    /// carries a chain.
    pub reached: Vec<bool>,
    /// Specifiers whose module is reached some other way than by its names.
    pub opaque: Vec<String>,
    /// The module may load a module no specifier names.
    pub opaque_all: bool,
}

/// The control flows read here: `solid-js`'s, and `@solidjs/web` 2.0.4's re-exports of them
/// (`web.js`: `export { Errored, For, …, Show, Switch } from "solid-js"`, the same functions:
/// review 6 of lane B, R6-F3), and `@solidjs/web`'s own `Portal`.
const CONTROL_FLOW: &[(&str, &str)] = &[
    ("solid-js", "Show"),
    ("solid-js", "For"),
    ("solid-js", "Repeat"),
    ("solid-js", "Switch"),
    ("solid-js", "Match"),
    ("solid-js", "Errored"),
    ("solid-js", "Loading"),
    ("@solidjs/web", "Show"),
    ("@solidjs/web", "For"),
    ("@solidjs/web", "Repeat"),
    ("@solidjs/web", "Switch"),
    ("@solidjs/web", "Match"),
    ("@solidjs/web", "Errored"),
    ("@solidjs/web", "Loading"),
    ("@solidjs/web", "Portal"),
];

struct Module<'s, 'a> {
    scoping: &'s Scoping,
    nodes: &'s AstNodes<'a>,
    /// Each value import's binding: its specifier and imported name (`default`, `*`).
    imports: FxHashMap<SymbolId, (String, String)>,
    /// Each component's binding: its index.
    locals: FxHashMap<SymbolId, usize>,
    /// Each component's function node: its index.
    functions: FxHashMap<NodeId, usize>,
    /// Each root's call (`render(…)`, `createRoot(…)`), by its node; whether the client build
    /// reaches it is [`Module::locate`]'s (review 10 of lane B, B1).
    root_calls: FxHashMap<NodeId, Root>,
    /// Each root callback's call node.
    callback_calls: FxHashMap<NodeId, NodeId>,
    /// Each statement list's first statement that may leave it: where it ends
    /// ([`Module::earlier_complete`]), found once so many calls stay linear.
    first_abrupt: std::cell::RefCell<FxHashMap<NodeId, u32>>,
    /// Vite replaces `import.meta.env`'s flags in the module (`RenderConfig::vite_env`): `DEV`
    /// true, `PROD` and `SSR` false in the client's development build, the one whose guard
    /// a report stands on.
    vite_env: bool,
    /// Every page loading the module loads it before its `DOMContentLoaded` and `load` events
    /// (review 10 of lane B, B2): an entry script's static import closure.
    eager: bool,
    /// Whether the module awaits at its top level (its later statements may run after those
    /// events), found once.
    top_level_await: std::cell::OnceCell<bool>,
    /// Each async function called in place: its own `await`s (review 9 of lane B, 1).
    awaits: std::cell::RefCell<FxHashMap<NodeId, Option<Awaits>>>,
}

/// The `await`s of an async function's own body (not of the functions it holds), found once.
#[derive(Clone, Debug)]
struct Awaits {
    /// The first one's start (`u32::MAX`: none).
    first: u32,
    /// The index among the body's statements of the first one that is a statement of its own
    /// (`await x;`, `const y = await x;`): every later statement runs after it, from a
    /// microtask.
    certain: Option<usize>,
}

/// Where in an async function called in place a node runs (review 9 of lane B, 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// Before any `await`, not in a loop: at the call, synchronously.
    Sync,
    /// After an `await` statement of the body: later, from a microtask, unowned.
    Later,
    /// Either.
    Unknown,
}

impl<'a> Module<'_, 'a> {
    fn import_of(&self, symbol: Option<SymbolId>) -> Option<(&str, &str)> {
        let (specifier, name) = self.imports.get(&symbol?)?;
        Some((specifier.as_str(), name.as_str()))
    }

    fn reference_symbol(
        &self,
        identifier: &oxc_ast::ast::IdentifierReference<'_>,
    ) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    /// Whether the call's callee is the import `name` of one of `modules`.
    fn calls(&self, call: &oxc_ast::ast::CallExpression<'_>, modules: &[&str], name: &str) -> bool {
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return false;
        };
        self.import_of(self.reference_symbol(callee))
            .is_some_and(|(specifier, imported)| imported == name && modules.contains(&specifier))
    }

    /// Where the node `start` (a JSX element, a call) is evaluated.
    fn position(&self, start: NodeId) -> Position {
        self.locate(start).0
    }

    /// Where the node `start` is evaluated ([`Module::position`]), and whether it is reached
    /// whenever what that position names runs (review 10 of lane B, B1): the module's
    /// evaluation for [`Position::Module`], the setup of the component or function for
    /// [`Position::Node`], the root's call for [`Position::Root`] and [`Position::RootIn`].
    /// Reached only from positive evidence, every step on an allow-list: each branch crossed
    /// taken by a constant (`if (true)`, `true && …`), a loop body only where its test is a
    /// constant `true` (never a `for…of`, a `for…in`, a loop's update or a `do…while`'s test),
    /// no `catch` clause, no `try` block with a handler (its code may throw into it), no
    /// `switch` case, no optional chain, no default value, no logical assignment, a control
    /// flow's slot only where a constant proves it rendered ([`Module::flow_reached`]), and in
    /// every statement list crossed no earlier statement that may leave it ([`may_leave`]: a
    /// `return`, a `break` or `continue` past it, an unconditional `throw`, a loop that never
    /// ends). Anything else is not reached: a yes stands on no such step.
    fn locate(&self, start: NodeId) -> (Position, bool) {
        let mut previous = start;
        let mut reached = true;
        for ancestor in self.nodes.ancestor_ids(start) {
            solid_kernel::work::tick();
            let at = self.span(previous);
            match self.nodes.kind(ancestor) {
                AstKind::JSXElement(element) => {
                    let native =
                        matches!(&element.opening_element.name, JSXElementName::Identifier(_));
                    let from_attribute =
                        matches!(self.nodes.kind(previous), AstKind::JSXOpeningElement(_));
                    if from_attribute || !native {
                        // From an attribute's value: a control flow's `fallback` or
                        // `children`, which it renders in its own computations (R5-F1);
                        // anything else is a getter the element may read anywhere.
                        let slot = if from_attribute {
                            match self.slot_attribute(start, previous) {
                                Some(name) => name,
                                None => return (Position::Unowned, false),
                            }
                        } else {
                            "children"
                        };
                        match self.flow_slot(ancestor, element, slot, from_attribute) {
                            Slot::Renders => {
                                reached &=
                                    self.flow_reached(ancestor, element, slot, from_attribute);
                            }
                            Slot::Never => return (Position::Never, false),
                            Slot::Unowned => return (Position::Unowned, false),
                        }
                    }
                }
                AstKind::JSXAttribute(_)
                | AstKind::JSXExpressionContainer(_)
                | AstKind::JSXOpeningElement(_) => {
                    // Passed through to the element above, which checks the attribute.
                    if matches!(self.nodes.kind(ancestor), AstKind::JSXOpeningElement(_))
                        && !matches!(self.nodes.kind(previous), AstKind::JSXAttribute(_))
                    {
                        return (Position::Unowned, false);
                    }
                }
                AstKind::JSXSpreadAttribute(_)
                | AstKind::Class(_)
                | AstKind::MethodDefinition(_)
                | AstKind::PropertyDefinition(_)
                | AstKind::StaticBlock(_) => return (Position::Unowned, false),
                AstKind::IfStatement(statement) => {
                    let taken = self.truthy(&statement.test);
                    if statement.consequent.span() == at {
                        if taken == Some(false) {
                            return (Position::Never, false);
                        }
                        reached &= taken == Some(true) || self.mount_guard(&statement.test, start);
                    } else if statement
                        .alternate
                        .as_ref()
                        .is_some_and(|alternate| alternate.span() == at)
                    {
                        if taken == Some(true) {
                            return (Position::Never, false);
                        }
                        reached &= taken == Some(false);
                    }
                }
                AstKind::ConditionalExpression(conditional) => {
                    let taken = self.truthy(&conditional.test);
                    if conditional.consequent.span() == at {
                        if taken == Some(false) {
                            return (Position::Never, false);
                        }
                        reached &= taken == Some(true);
                    } else if conditional.alternate.span() == at {
                        if taken == Some(true) {
                            return (Position::Never, false);
                        }
                        reached &= taken == Some(false);
                    }
                }
                AstKind::LogicalExpression(logical) => {
                    if logical.right.span() == at {
                        let (skipped, taken) = match logical.operator {
                            oxc_syntax::operator::LogicalOperator::And => {
                                let left = self.truthy(&logical.left);
                                (left == Some(false), left == Some(true))
                            }
                            oxc_syntax::operator::LogicalOperator::Or => {
                                let left = self.truthy(&logical.left);
                                (left == Some(true), left == Some(false))
                            }
                            oxc_syntax::operator::LogicalOperator::Coalesce => {
                                let left = self.nullish(&logical.left);
                                (left == Some(false), left == Some(true))
                            }
                        };
                        if skipped {
                            return (Position::Never, false);
                        }
                        reached &= taken;
                    }
                }
                AstKind::WhileStatement(statement) => {
                    if statement.body.span() == at {
                        let taken = self.truthy(&statement.test);
                        if taken == Some(false) {
                            return (Position::Never, false);
                        }
                        reached &= taken == Some(true);
                    }
                }
                AstKind::ForStatement(statement) => {
                    let taken = statement.test.as_ref().map(|test| self.truthy(test));
                    if statement.body.span() == at {
                        if taken == Some(Some(false)) {
                            return (Position::Never, false);
                        }
                        reached &= matches!(taken, None | Some(Some(true)));
                    } else if statement
                        .update
                        .as_ref()
                        .is_some_and(|update| update.span() == at)
                    {
                        reached = false;
                    }
                }
                AstKind::DoWhileStatement(statement) => {
                    if statement.test.span() == at {
                        reached = false;
                    }
                }
                AstKind::ForInStatement(statement) => {
                    if statement.body.span() == at {
                        reached = false;
                    }
                }
                AstKind::ForOfStatement(statement) => {
                    if statement.body.span() == at {
                        reached = false;
                    }
                }
                AstKind::SwitchCase(_)
                | AstKind::CatchClause(_)
                | AstKind::ChainExpression(_)
                | AstKind::AssignmentPattern(_)
                | AstKind::FormalParameter(_) => reached = false,
                AstKind::AssignmentExpression(assignment) => {
                    if assignment.operator.is_logical() && assignment.right.span() == at {
                        reached = false;
                    }
                }
                AstKind::Program(program) => {
                    reached &= self.earlier_complete(ancestor, &program.body, at);
                    return (Position::Module, reached);
                }
                AstKind::FunctionBody(body) => {
                    reached &= self.earlier_complete(ancestor, &body.statements, at);
                }
                AstKind::BlockStatement(block) => {
                    reached &= self.earlier_complete(ancestor, &block.body, at);
                }
                AstKind::ArrowFunctionExpression(_) | AstKind::Function(_) => {
                    if let Some(&index) = self.functions.get(&ancestor) {
                        return (Position::Node(index), reached);
                    }
                    if let Some(&call) = self.callback_calls.get(&ancestor) {
                        let (at, root_reached) = self.root_position(call);
                        return (at, reached && root_reached);
                    }
                    // A function expression called in place (an IIFE: `(() => …)()`,
                    // `(function () { … })()`): it runs where its call is, the call reached
                    // (review 8 of lane B, F3). An async one runs its first part there and
                    // the rest from a microtask: owned code only at the module's evaluation,
                    // where neither is owned. A generator's call runs nothing.
                    if let Some(call) = self.invoked(ancestor) {
                        let (generator, asynchronous) = match self.nodes.kind(ancestor) {
                            AstKind::Function(function) => (function.generator, function.r#async),
                            AstKind::ArrowFunctionExpression(arrow) => (false, arrow.r#async),
                            _ => (true, true),
                        };
                        if generator {
                            return (Position::Unowned, false);
                        }
                        // An async one runs its code before its first `await` at the call,
                        // synchronously (review 9 of lane B, 1: `boot()` before `await 0` in
                        // a cleanup runs in the cleanup); past an `await` statement of its
                        // body, from a microtask, unowned (reached as an async function called
                        // by name is: the ordinary program's awaited values settle); anything
                        // else may be either.
                        let part = if asynchronous {
                            self.async_part(ancestor, start)
                        } else {
                            Part::Sync
                        };
                        let (at, call_reached) = self.locate(call);
                        let call_reached = call_reached && self.arguments_ready(call);
                        return match at {
                            Position::Never => (Position::Never, false),
                            _ if !call_reached => (Position::Unowned, false),
                            _ if part == Part::Later => (Position::Module, reached),
                            _ if part == Part::Unknown => (Position::Unowned, false),
                            at => (at, reached),
                        };
                    }
                    // A listener, timer, microtask or animation frame, the registration
                    // reached: run later from the event loop, unowned, wherever it was
                    // registered (a component's setup, a function, a cleanup: review 7 of lane
                    // B, FN-3; review 8, a timer registered in a boot function, `main`'s report
                    // kept). A listener dispatched to from a cleanup is review 8's B6, shared
                    // with `main`.
                    // Review 9 of lane B, 2 and 3, review 10, B2: only a registration that
                    // certainly runs later ([`Module::registered`]) is the event loop's; one
                    // that may not run, or may run at once, is unknown.
                    if let Some((registration, certain)) = self.registered(ancestor) {
                        let (at, registration_reached) = self.locate(registration);
                        return match at {
                            Position::Never => (Position::Never, false),
                            _ if certain
                                && registration_reached
                                && self.arguments_ready(registration) =>
                            {
                                (Position::Module, reached)
                            }
                            _ => (Position::Unowned, false),
                        };
                    }
                    // A function written as a JSX child, or as a control flow's `fallback` or
                    // `children` value: the element above decides.
                    let container = self.nodes.parent_id(ancestor);
                    if !matches!(
                        self.nodes.kind(container),
                        AstKind::JSXExpressionContainer(_)
                    ) || !matches!(
                        self.nodes.parent_kind(container),
                        AstKind::JSXElement(_) | AstKind::JSXFragment(_) | AstKind::JSXAttribute(_)
                    ) {
                        return (Position::Unowned, false);
                    }
                }
                _ => {}
            }
            previous = ancestor;
        }
        (Position::Unowned, false)
    }

    /// Whether no statement of the list `body` (the node `list`) before the one at `at` may
    /// leave it ([`may_leave`]): found once per list (`first_abrupt`: where the first such one
    /// ends), so many reads stay linear.
    fn earlier_complete(&self, list: NodeId, body: &[Statement<'a>], at: oxc_span::Span) -> bool {
        let end = *self
            .first_abrupt
            .borrow_mut()
            .entry(list)
            .or_insert_with(|| {
                body.iter()
                    .find(|statement| self.may_leave(statement))
                    .map_or(u32::MAX, |statement| statement.span().end)
            });
        end > at.start
    }

    /// Whether `statement` may leave the statement list holding it, or never complete (review
    /// 10 of lane B, B1): a `return`, a `break` or a `continue` whose target is outside it,
    /// anywhere in it but in the functions and classes it holds; a `throw` that always runs
    /// ([`abrupt`], with branches a constant decides); a loop whose test is a constant `true`
    /// with no `break` of its own. A conditional `throw` (`if (!root) throw …`, the common
    /// guard before a `render`) is not: the owner's ruling of 2026-12-10 takes the program as
    /// ordinary, its guards holding. Nor is a `try` with a handler around the code: a call of
    /// the module's function that always throws is ([`Module::calls_thrower`]).
    fn may_leave(&self, statement: &Statement<'a>) -> bool {
        struct Leaves<'m, 's, 'a> {
            module: &'m Module<'s, 'a>,
            labels: Vec<&'a str>,
            loops: usize,
            switches: usize,
            found: bool,
        }
        impl<'a> oxc_ast_visit::Visit<'a> for Leaves<'_, '_, 'a> {
            fn visit_return_statement(&mut self, _: &oxc_ast::ast::ReturnStatement<'a>) {
                self.found = true;
            }
            fn visit_break_statement(&mut self, statement: &oxc_ast::ast::BreakStatement<'a>) {
                match &statement.label {
                    Some(label) => self.found |= !self.labels.contains(&label.name.as_str()),
                    None => self.found |= self.loops == 0 && self.switches == 0,
                }
            }
            fn visit_continue_statement(
                &mut self,
                statement: &oxc_ast::ast::ContinueStatement<'a>,
            ) {
                match &statement.label {
                    Some(label) => self.found |= !self.labels.contains(&label.name.as_str()),
                    None => self.found |= self.loops == 0,
                }
            }
            fn visit_labeled_statement(&mut self, statement: &oxc_ast::ast::LabeledStatement<'a>) {
                self.labels.push(statement.label.name.as_str());
                oxc_ast_visit::walk::walk_labeled_statement(self, statement);
                self.labels.pop();
            }
            fn visit_switch_statement(&mut self, statement: &oxc_ast::ast::SwitchStatement<'a>) {
                self.switches += 1;
                oxc_ast_visit::walk::walk_switch_statement(self, statement);
                self.switches -= 1;
            }
            fn visit_statement(&mut self, statement: &Statement<'a>) {
                solid_kernel::work::tick();
                let looped = matches!(
                    statement,
                    Statement::ForStatement(_)
                        | Statement::ForInStatement(_)
                        | Statement::ForOfStatement(_)
                        | Statement::WhileStatement(_)
                        | Statement::DoWhileStatement(_)
                );
                if self.module.endless(statement) {
                    self.found = true;
                }
                if looped {
                    self.loops += 1;
                }
                oxc_ast_visit::walk::walk_statement(self, statement);
                if looped {
                    self.loops -= 1;
                }
            }
            fn visit_function(
                &mut self,
                _: &oxc_ast::ast::Function<'a>,
                _: oxc_syntax::scope::ScopeFlags,
            ) {
            }
            fn visit_arrow_function_expression(
                &mut self,
                _: &oxc_ast::ast::ArrowFunctionExpression<'a>,
            ) {
            }
            fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {}
        }
        if abrupt(statement, &|test| self.truthy(test)) || self.calls_thrower(Ok(statement)) {
            return true;
        }
        let mut leaves = Leaves {
            module: self,
            labels: Vec::new(),
            loops: 0,
            switches: 0,
            found: false,
        };
        oxc_ast_visit::Visit::visit_statement(&mut leaves, statement);
        leaves.found
    }

    /// Whether `statement` is a loop that never ends normally: its test a constant `true` (or
    /// none, in a `for`), with no `break` or `return` of its own (review 10 of lane B, B1).
    fn endless(&self, statement: &Statement<'a>) -> bool {
        let (test, body) = match statement {
            Statement::WhileStatement(statement) => (Some(&statement.test), &statement.body),
            Statement::DoWhileStatement(statement) => (Some(&statement.test), &statement.body),
            Statement::ForStatement(statement) => (statement.test.as_ref(), &statement.body),
            _ => return false,
        };
        if test.is_some_and(|test| self.truthy(test) != Some(true)) {
            return false;
        }
        // Only a `break` or a `return` leaves it to what follows (a `throw` skips that too).
        struct Exits(bool);
        impl<'a> oxc_ast_visit::Visit<'a> for Exits {
            fn visit_break_statement(&mut self, _: &oxc_ast::ast::BreakStatement<'a>) {
                self.0 = true;
            }
            fn visit_return_statement(&mut self, _: &oxc_ast::ast::ReturnStatement<'a>) {
                self.0 = true;
            }
            fn visit_function(
                &mut self,
                _: &oxc_ast::ast::Function<'a>,
                _: oxc_syntax::scope::ScopeFlags,
            ) {
            }
            fn visit_arrow_function_expression(
                &mut self,
                _: &oxc_ast::ast::ArrowFunctionExpression<'a>,
            ) {
            }
        }
        let mut exits = Exits(false);
        oxc_ast_visit::Visit::visit_statement(&mut exits, body);
        !exits.0
    }

    /// Whether `test` is the mount element a root's call at `start` hands Solid (`if (root)
    /// render(() => <App />, root)`): the same `const` binding, never written (review 10 of
    /// lane B, B1). `render` with that element runs its code only where it exists, the premise
    /// [`Root::Render`] already stands on (an ordinary page holds its mount element).
    fn mount_guard(&self, test: &Expression<'_>, start: NodeId) -> bool {
        let Expression::Identifier(test) = test.without_parentheses() else {
            return false;
        };
        let Some(symbol) = self.reference_symbol(test) else {
            return false;
        };
        if self.constant(symbol).is_none() {
            return false;
        }
        let AstKind::CallExpression(call) = self.nodes.kind(start) else {
            return false;
        };
        if self.root_calls.get(&start) != Some(&Root::Render) {
            return false;
        }
        matches!(
            call.arguments.get(1).and_then(Argument::as_expression).map(Expression::without_parentheses),
            Some(Expression::Identifier(element)) if self.reference_symbol(element) == Some(symbol)
        )
    }

    fn span(&self, node: NodeId) -> oxc_span::Span {
        self.nodes.kind(node).span()
    }

    /// Whether no argument of the call `call` named by a binding is read in its temporal dead
    /// zone (a node that is no call: none).
    fn arguments_ready(&self, call: NodeId) -> bool {
        let AstKind::CallExpression(expression) = self.nodes.kind(call) else {
            return false;
        };
        let start = expression.span.start;
        if expression.arguments.iter().any(|argument| {
            argument
                .as_expression()
                .is_some_and(|argument| self.calls_thrower(Err(argument)))
        }) {
            return false;
        }
        expression.arguments.iter().all(|argument| {
            argument
                .as_expression()
                .is_none_or(|argument| match argument.get_inner_expression() {
                    Expression::Identifier(identifier) => self.declared_before(identifier, start),
                    _ => true,
                })
        })
    }

    /// Whether `node` (a statement or an expression) calls, where it is evaluated (not in the
    /// functions it holds), a function of the module that always throws ([`Module::thrower`]):
    /// the call never completes (review 10 of lane B, B1: `render(() => <App />, getMount())`
    /// where `getMount` throws, in a `try` or not).
    fn calls_thrower(&self, node: Result<&Statement<'a>, &Expression<'a>>) -> bool {
        struct Calls<'m, 's, 'a> {
            module: &'m Module<'s, 'a>,
            found: bool,
        }
        impl<'a> oxc_ast_visit::Visit<'a> for Calls<'_, '_, 'a> {
            fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
                solid_kernel::work::tick();
                if let Expression::Identifier(callee) = call.callee.without_parentheses()
                    && self.module.thrower(callee)
                {
                    self.found = true;
                    return;
                }
                oxc_ast_visit::walk::walk_call_expression(self, call);
            }
            fn visit_function(
                &mut self,
                _: &oxc_ast::ast::Function<'a>,
                _: oxc_syntax::scope::ScopeFlags,
            ) {
            }
            fn visit_arrow_function_expression(
                &mut self,
                _: &oxc_ast::ast::ArrowFunctionExpression<'a>,
            ) {
            }
            fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {}
        }
        let mut calls = Calls {
            module: self,
            found: false,
        };
        match node {
            Ok(statement) => oxc_ast_visit::Visit::visit_statement(&mut calls, statement),
            Err(expression) => oxc_ast_visit::Visit::visit_expression(&mut calls, expression),
        }
        calls.found
    }

    /// Whether `callee` names a function of the module (a declaration, or a `const` holding
    /// a function) whose body always throws: a statement of it leaves the body ([`abrupt`])
    /// with no `return` in it. An over-approximation (a `return` the branches hold is not
    /// told apart from a `throw`), which only withholds a proof.
    fn thrower(&self, callee: &oxc_ast::ast::IdentifierReference<'a>) -> bool {
        let Some(symbol) = self.reference_symbol(callee) else {
            return false;
        };
        let declaration = self.scoping.symbol_declaration(symbol);
        let body = match self.nodes.kind(declaration) {
            AstKind::Function(function) => function.body.as_deref(),
            AstKind::VariableDeclarator(declarator) => {
                match declarator
                    .init
                    .as_ref()
                    .map(Expression::without_parentheses)
                {
                    Some(Expression::FunctionExpression(function)) => function.body.as_deref(),
                    Some(Expression::ArrowFunctionExpression(arrow)) => match &arrow.body {
                        oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => Some(&**body),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(body) = body else {
            return false;
        };
        body.statements
            .iter()
            .any(|statement| abrupt(statement, &|test| self.truthy(test)) && !returns(statement))
    }

    /// Whether the binding `identifier` reads is declared before `before`, or is a function
    /// declaration (hoisted), or a global (no dead zone).
    fn declared_before(
        &self,
        identifier: &oxc_ast::ast::IdentifierReference<'a>,
        before: u32,
    ) -> bool {
        match self.reference_symbol(identifier) {
            None => true,
            Some(symbol) => {
                let declaration = self.scoping.symbol_declaration(symbol);
                self.span(declaration).end <= before
                    || matches!(self.nodes.kind(declaration), AstKind::Function(_))
            }
        }
    }

    /// Where the code a root's call (`render`, `createRoot`, `hydrate` where the page defines
    /// `_$HY`) runs is evaluated. A root runs its code as the call runs: owned only where that
    /// call itself is (at the module's evaluation, in another root, in a component's setup). In
    /// a cleanup Solid's guard stands down (`disposalDepth`), in a ref callback too
    /// (`inRefCallback`): twins `rendered in a cleanup`, `rendered in a ref callback`
    /// (`solid_equiv`'s `exported_components`). A call the client build is not proven to reach
    /// (R6-B5: after a `throw`, a `break` out of its block, a call that may not complete) starts
    /// no chain: its code is owned if it runs at all, so it is no unowned reference either.
    fn root_position(&self, call: NodeId) -> (Position, bool) {
        let Some(&root) = self.root_calls.get(&call) else {
            return (Position::Unowned, false);
        };
        if root == Root::Throws {
            return (Position::Never, false);
        }
        let (at, reached) = self.locate(call);
        let reached = reached && self.arguments_ready(call);
        match at {
            Position::Unowned | Position::Never => (at, false),
            Position::Module | Position::Root => (Position::Root, reached),
            Position::Node(index) | Position::RootIn(index) => (Position::RootIn(index), reached),
        }
    }

    /// The call that calls the function expression `function` in place (its callee, through
    /// parentheses): an IIFE.
    fn invoked(&self, function: NodeId) -> Option<NodeId> {
        let mut parent = self.nodes.parent_id(function);
        while matches!(self.nodes.kind(parent), AstKind::ParenthesizedExpression(_)) {
            parent = self.nodes.parent_id(parent);
        }
        let AstKind::CallExpression(call) = self.nodes.kind(parent) else {
            return None;
        };
        (call.callee.without_parentheses().span() == self.span(function)).then_some(parent)
    }

    /// The registration call whose listener is the node `function` (a function, or a reference
    /// to one), written in place as that argument, and whether it certainly runs it later,
    /// from the event loop (review 9 of lane B, 2 and 3; review 10, B2: a yes only from the
    /// allow-list, anything else may not run, or may run at once, and is unknown):
    /// - a global timer (`setTimeout(f)`, `setInterval(f)`, also as a member of the global
    ///   `window`, `globalThis` or `self`) whose handle goes nowhere: the call's value discarded
    ///   (`setTimeout(f);`, `void setTimeout(f);`), so nothing can cancel it (a handle stored,
    ///   passed or returned may be cleared by any module, under any name). Not
    ///   `requestAnimationFrame` (a hidden page never paints);
    /// - the global `queueMicrotask(f)`: certain;
    /// - `.then(f, g)` (a promise's reactions): `f` certain only on `Promise.resolve()` of
    ///   nothing or of a literal (fulfilled, no thenable to call it at once); `f` on any other
    ///   receiver (rejected, a thenable that calls it where `.then` is called), and `g`, may run;
    /// - a listener (`addEventListener(type, f)`, `x.addEventListener(type, f)`): unknown. A
    ///   property's name proves neither the API that runs nor that its event ever fires (a
    ///   custom event never dispatched, a `load` that fired before a module loaded late); the
    ///   rule then answers as `main`. One may also run synchronously from a `dispatchEvent`
    ///   inside a cleanup (review 8 of lane B, B6, a false positive `main` shares).
    fn registered(&self, function: NodeId) -> Option<(NodeId, bool)> {
        let parent = self.nodes.parent_id(function);
        let AstKind::CallExpression(call) = self.nodes.kind(parent) else {
            return None;
        };
        let global = |identifier: &oxc_ast::ast::IdentifierReference<'_>| {
            identifier.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
        };
        let global_object = |expression: &Expression<'_>, names: &[&str]| {
            matches!(expression.without_parentheses(),
                Expression::Identifier(object)
                    if global(object) && names.contains(&object.name.as_str()))
        };
        let mut receiver = None;
        // The events a listener's target certainly fires after an eagerly loaded module's
        // top level ran: the window's `DOMContentLoaded`, `load` and `pageshow`, the
        // document's `DOMContentLoaded`.
        let mut fired: &[&str] = &[];
        let name = match call.callee.without_parentheses() {
            Expression::Identifier(callee) if global(callee) => {
                fired = &["DOMContentLoaded", "load", "pageshow"];
                callee.name.as_str()
            }
            Expression::StaticMemberExpression(member)
                if member.property.name == "addEventListener" =>
            {
                if global_object(&member.object, &["window", "globalThis", "self"]) {
                    fired = &["DOMContentLoaded", "load", "pageshow"];
                } else if global_object(&member.object, &["document"]) {
                    fired = &["DOMContentLoaded"];
                }
                "addEventListener"
            }
            Expression::StaticMemberExpression(member) if member.property.name == "then" => {
                receiver = Some(&member.object);
                "then"
            }
            Expression::StaticMemberExpression(member)
                if global_object(&member.object, &["window", "globalThis", "self"]) =>
            {
                member.property.name.as_str()
            }
            _ => return None,
        };
        let (index, certain) = match name {
            "addEventListener" => (1, self.certainly_fired(call, fired)),
            "queueMicrotask" => (0, true),
            "setTimeout" | "setInterval" => (0, self.discarded(parent)),
            "requestAnimationFrame" => (0, false),
            "then" => {
                let argument = call
                    .arguments
                    .iter()
                    .position(|argument| {
                        argument.as_expression().is_some_and(|argument| {
                            argument.without_parentheses().span() == self.span(function)
                        })
                    })
                    .filter(|&index| index < 2)?;
                let fulfilled = receiver.is_some_and(|receiver| self.fulfilled(receiver));
                (argument, argument == 0 && fulfilled)
            }
            _ => return None,
        };
        let argument = call.arguments.get(index)?.as_expression()?;
        (argument.without_parentheses().span() == self.span(function)).then_some((parent, certain))
    }

    /// Whether the listener registration `call` (its target's events `fired`) certainly runs
    /// its listener later (review 10 of lane B, B2): an event its target fires after the
    /// module's top level ran, named by a literal, the module eagerly loaded and awaiting
    /// nothing at its top level, its options at most a literal `once` or `capture` (no
    /// `signal` that may remove it), its handle not passed anywhere a removal could name.
    fn certainly_fired(&self, call: &oxc_ast::ast::CallExpression<'a>, fired: &[&str]) -> bool {
        let event = match call
            .arguments
            .first()
            .and_then(|argument| argument.as_expression())
        {
            Some(Expression::StringLiteral(literal)) => literal.value.as_str(),
            Some(Expression::TemplateLiteral(template)) if template.expressions.is_empty() => {
                template
                    .quasis
                    .first()
                    .and_then(|quasi| quasi.value.cooked.as_ref())
                    .and_then(|cooked| cooked.as_str())
            }
            _ => None,
        };
        let Some(event) = event else {
            return false;
        };
        if !fired.contains(&event) || !self.eager || self.awaits_at_top_level() {
            return false;
        }
        // The listener a removal could name: an inline function alone.
        if !matches!(
            call.arguments
                .get(1)
                .and_then(|argument| argument.as_expression())
                .map(Expression::without_parentheses),
            Some(
                Expression::ArrowFunctionExpression(_)
                    | Expression::FunctionExpression(_)
                    | Expression::Identifier(_)
            )
        ) {
            return false;
        }
        match call.arguments.get(2) {
            None => call.arguments.len() == 2,
            Some(argument) => match argument.as_expression().map(Expression::without_parentheses) {
                Some(Expression::BooleanLiteral(_)) => call.arguments.len() == 3,
                Some(Expression::ObjectExpression(object)) => {
                    call.arguments.len() == 3
                        && object.properties.iter().all(|property| {
                            matches!(property, oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)
                                if matches!(&property.key, oxc_ast::ast::PropertyKey::StaticIdentifier(key)
                                        if matches!(key.name.as_str(), "once" | "capture" | "passive"))
                                    && matches!(property.value.without_parentheses(), Expression::BooleanLiteral(_)))
                        })
                }
                _ => false,
            },
        }
    }

    /// Whether the module awaits at its top level (an `await` or a `for await` outside every
    /// function).
    fn awaits_at_top_level(&self) -> bool {
        *self.top_level_await.get_or_init(|| {
            self.nodes.iter().any(|node| {
                let awaits = match node.kind() {
                    AstKind::AwaitExpression(_) => true,
                    AstKind::ForOfStatement(statement) => statement.r#await,
                    _ => false,
                };
                awaits
                    && !self.nodes.ancestor_kinds(node.id()).any(|kind| {
                        matches!(
                            kind,
                            AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)
                        )
                    })
            })
        })
    }

    /// Whether the value of the call `call` goes nowhere: the expression of a statement of its
    /// own, through parentheses and `void` (review 10 of lane B, B2: a timer's handle no module
    /// can clear).
    fn discarded(&self, call: NodeId) -> bool {
        let mut parent = self.nodes.parent_id(call);
        loop {
            match self.nodes.kind(parent) {
                AstKind::ParenthesizedExpression(_) => {}
                AstKind::UnaryExpression(unary)
                    if unary.operator == oxc_syntax::operator::UnaryOperator::Void => {}
                AstKind::ExpressionStatement(_) => return true,
                _ => return false,
            }
            parent = self.nodes.parent_id(parent);
        }
    }

    /// Whether `expression` is a promise certainly fulfilled with no thenable: the global
    /// `Promise.resolve()` of nothing or of a primitive literal (review 9 of lane B, 2).
    fn fulfilled(&self, expression: &Expression<'_>) -> bool {
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return false;
        };
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
            return false;
        };
        let promise = matches!(member.object.without_parentheses(),
        Expression::Identifier(object)
            if object.name == "Promise"
                && object.reference_id.get().is_some_and(|reference| {
                    self.scoping.get_reference(reference).symbol_id().is_none()
                }));
        if !promise || member.property.name != "resolve" || call.arguments.len() > 1 {
            return false;
        }
        call.arguments.first().is_none_or(|argument| {
            argument
                .as_expression()
                .is_some_and(|argument| match argument.without_parentheses() {
                    Expression::NumericLiteral(_)
                    | Expression::StringLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::BigIntLiteral(_) => true,
                    Expression::TemplateLiteral(template) => template.expressions.is_empty(),
                    Expression::Identifier(identifier) => {
                        identifier.name == "undefined"
                            && identifier.reference_id.get().is_some_and(|reference| {
                                self.scoping.get_reference(reference).symbol_id().is_none()
                            })
                    }
                    _ => false,
                })
        })
    }

    /// Where the node `start` runs in the async function `function` called in place
    /// ([`Part`]): before its first `await` and in no loop, at the call; after an `await`
    /// statement of the body's own (`await x;`, `const y = await x;`), from a microtask.
    fn async_part(&self, function: NodeId, start: NodeId) -> Part {
        let statements: &[Statement<'a>] = match self.nodes.kind(function) {
            AstKind::Function(function) => match function.body.as_deref() {
                Some(body) => &body.statements,
                None => return Part::Unknown,
            },
            AstKind::ArrowFunctionExpression(arrow) => match &arrow.body {
                oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => &body.statements,
                _ => &[],
            },
            _ => return Part::Unknown,
        };
        let awaits = self
            .awaits
            .borrow_mut()
            .entry(function)
            .or_insert_with(|| match self.nodes.kind(function) {
                AstKind::Function(function) => function.body.as_deref().and_then(|body| {
                    own_awaits(&body.statements, |find| {
                        oxc_ast_visit::Visit::visit_function_body(find, body)
                    })
                }),
                AstKind::ArrowFunctionExpression(arrow) => own_awaits(statements, |find| {
                    oxc_ast_visit::Visit::visit_arrow_function_body(find, &arrow.body)
                }),
                _ => None,
            })
            .clone();
        let Some(awaits) = awaits else {
            return Part::Unknown;
        };
        let at = self.span(start);
        // The body's statement holding `start`, and whether a loop of the body holds it.
        let mut statement = None;
        let mut looped = false;
        let mut previous = start;
        for ancestor in self.nodes.ancestor_ids(start) {
            if ancestor == function {
                break;
            }
            match self.nodes.kind(ancestor) {
                AstKind::ForStatement(_)
                | AstKind::ForInStatement(_)
                | AstKind::ForOfStatement(_)
                | AstKind::WhileStatement(_)
                | AstKind::DoWhileStatement(_) => looped = true,
                AstKind::FunctionBody(_) => {
                    statement = statements
                        .iter()
                        .position(|item| item.span() == self.span(previous));
                }
                _ => {}
            }
            previous = ancestor;
        }
        if at.end <= awaits.first && !looped {
            return Part::Sync;
        }
        match (statement, awaits.certain) {
            (Some(statement), Some(certain)) if statement > certain => Part::Later,
            _ => Part::Unknown,
        }
    }

    /// How the reference at `node` of a module function runs it ([`Run`]), where it is no
    /// render form: called by name, or registered. Proven to run ([`Run::Load`],
    /// [`Run::Called`]) only where the call or the registration is reached ([`Module::locate`],
    /// review 10 of lane B, B1 and B2).
    fn call_run(&self, node: NodeId) -> Run {
        let parent = self.nodes.parent_id(node);
        let AstKind::CallExpression(call) = self.nodes.kind(parent) else {
            return Run::Unsafe;
        };
        let call_node = if call.callee.without_parentheses().span() == self.span(node) {
            // The callee read in its dead zone throws.
            let AstKind::IdentifierReference(callee) = self.nodes.kind(node) else {
                return Run::Unsafe;
            };
            if !self.declared_before(callee, call.span.start) {
                return Run::Safe;
            }
            parent
        } else {
            // Registered: run later from the event loop, unowned, wherever the registration
            // runs (as in [`Self::locate`]): where it certainly runs, a run where the
            // registration is reached.
            // Review 9 of lane B, 2 and 3: a timer that may be cleared runs from the event
            // loop or not at all (never in a cleanup); a `.then` reaction that may not be
            // the event loop's may run where `.then` is called.
            return match self.registered(node) {
                Some((registration, certain)) => {
                    let (at, reached) = self.locate(registration);
                    let reached = reached && self.arguments_ready(registration);
                    match at {
                        Position::Never => Run::Safe,
                        Position::Module | Position::Root if certain && reached => Run::Load,
                        Position::Node(index) | Position::RootIn(index) if certain && reached => {
                            Run::Called(index)
                        }
                        _ if certain || !self.then_call(registration) => Run::Safe,
                        _ => Run::Unsafe,
                    }
                }
                None => Run::Unsafe,
            };
        };
        let (at, reached) = self.locate(call_node);
        let reached = reached && self.arguments_ready(call_node);
        match at {
            Position::Module if reached => Run::Load,
            Position::Module | Position::Root | Position::Never => Run::Safe,
            Position::Node(index) if reached => Run::Called(index),
            Position::Node(index) | Position::RootIn(index) => Run::Within(index),
            Position::Unowned => Run::Unsafe,
        }
    }

    /// Whether the call `call` is a `.then(…)`.
    fn then_call(&self, call: NodeId) -> bool {
        matches!(self.nodes.kind(call), AstKind::CallExpression(call)
            if matches!(call.callee.without_parentheses(),
                Expression::StaticMemberExpression(member) if member.property.name == "then"))
    }

    /// The refutation allow-list (see the module documentation, "The invariant"): whether the
    /// node `start` (a render form, a root's call, or a plain call when `plain`) certainly runs
    /// where Solid's owned-scope guard stands down, or with no owner:
    ///
    /// - written in place in an `onCleanup` callback (`solid-js`: `disposalDepth`), or a native
    ///   element's `ref` callback (`inRefCallback`; a root there never runs its code), reached
    ///   from there only through roots' callbacks (`render`, `createRoot`, `hydrate`),
    ///   `runWithOwner`'s callback and functions called in place (an async one before its
    ///   first `await`): each runs synchronously, where the cleanup or the ref callback is
    ///   still running (twins `rendered in a cleanup`, `rendered in a ref callback`, `called
    ///   in a ref callback` of `solid_equiv`'s `exported_components`);
    /// - a plain call evaluated at the module's own top level, crossing no function, root or
    ///   JSX: no owner (twin `ownerless call`).
    ///
    /// Anything else (a JSX element or attribute crossed, a class, any other function) is no
    /// refutation.
    fn refuting(&self, start: NodeId, plain: bool) -> bool {
        let mut owner = false;
        for ancestor in self.nodes.ancestor_ids(start) {
            solid_kernel::work::tick();
            match self.nodes.kind(ancestor) {
                AstKind::JSXElement(_)
                | AstKind::JSXFragment(_)
                | AstKind::JSXExpressionContainer(_)
                | AstKind::JSXAttribute(_)
                | AstKind::JSXOpeningElement(_)
                | AstKind::JSXSpreadAttribute(_)
                | AstKind::Class(_)
                | AstKind::MethodDefinition(_)
                | AstKind::PropertyDefinition(_)
                | AstKind::StaticBlock(_) => return false,
                AstKind::ArrowFunctionExpression(_) | AstKind::Function(_) => {
                    // Review 10 of lane B, B3: each function crossed runs `start` only in its
                    // synchronous part (no generator, an async one before its first `await`);
                    // past an `await` its code resumes from a microtask, after the cleanup or
                    // the ref callback returned and the guard is back.
                    let (generator, asynchronous) = match self.nodes.kind(ancestor) {
                        AstKind::Function(function) => (function.generator, function.r#async),
                        AstKind::ArrowFunctionExpression(arrow) => (false, arrow.r#async),
                        _ => (true, true),
                    };
                    let synchronous = !generator
                        && (!asynchronous || self.async_part(ancestor, start) == Part::Sync);
                    if !synchronous {
                        return false;
                    }
                    if self.cleanup_callback(ancestor) || self.ref_callback(ancestor) {
                        return true;
                    }
                    if self.callback_calls.contains_key(&ancestor)
                        || self.owner_callback(ancestor)
                        || self.invoked(ancestor).is_some()
                    {
                        if self.callback_calls.contains_key(&ancestor)
                            || self.owner_callback(ancestor)
                        {
                            owner = true;
                        }
                        continue;
                    }
                    return false;
                }
                AstKind::Program(_) => return plain && !owner,
                _ => {}
            }
        }
        false
    }

    /// Whether the function `function` is written in place as the callback of `onCleanup`
    /// (`solid-js`).
    fn cleanup_callback(&self, function: NodeId) -> bool {
        self.argument_of(function, "onCleanup", 0)
    }

    /// Whether the function `function` is written in place as `runWithOwner`'s callback
    /// (`solid-js`): it runs at once.
    fn owner_callback(&self, function: NodeId) -> bool {
        self.argument_of(function, "runWithOwner", 1)
    }

    /// Whether the function `function` is written in place as argument `index` of a call of
    /// `solid-js`'s `name`.
    fn argument_of(&self, function: NodeId, name: &str, index: usize) -> bool {
        let parent = self.nodes.parent_id(function);
        let AstKind::CallExpression(call) = self.nodes.kind(parent) else {
            return false;
        };
        self.calls(call, &["solid-js"], name)
            && call
                .arguments
                .get(index)
                .and_then(Argument::as_expression)
                .is_some_and(|argument| argument.span() == self.span(function))
    }

    /// Whether the function `function` is written in place as a native element's `ref`
    /// attribute (`<div ref={(node) => …} />`): Solid calls it in `runRefCallback`.
    fn ref_callback(&self, function: NodeId) -> bool {
        let container = self.nodes.parent_id(function);
        let AstKind::JSXExpressionContainer(_) = self.nodes.kind(container) else {
            return false;
        };
        let attribute = self.nodes.parent_id(container);
        let AstKind::JSXAttribute(attribute_node) = self.nodes.kind(attribute) else {
            return false;
        };
        let JSXAttributeName::Identifier(name) = &attribute_node.name else {
            return false;
        };
        let AstKind::JSXOpeningElement(opening) = self.nodes.parent_kind(attribute) else {
            return false;
        };
        name.name == "ref" && matches!(opening.name, JSXElementName::Identifier(_))
    }

    /// The root call whose code the reference at `node` is (review 6 of lane B, R6-F1:
    /// `render(App, root)`, `createRoot(App)`: the binding of a component, a function
    /// declaration or a `const` nothing writes, or an import, is the function written in
    /// place).
    fn root_argument(&self, node: NodeId) -> Option<NodeId> {
        let parent = self.nodes.parent_id(node);
        let AstKind::CallExpression(call) = self.nodes.kind(parent) else {
            return None;
        };
        let first = call.arguments.first()?.as_expression()?;
        (first.span() == self.span(node) && self.root_calls.contains_key(&parent)).then_some(parent)
    }

    /// The name of the attribute `opening`'s child on the way up from `start` holds, where it
    /// is `fallback` or `children` (a control flow's rendered slots).
    fn slot_attribute(&self, start: NodeId, opening: NodeId) -> Option<&'static str> {
        let attribute = std::iter::once(start)
            .chain(self.nodes.ancestor_ids(start))
            .find(|node| self.nodes.parent_id(*node) == opening)?;
        let AstKind::JSXAttribute(attribute) = self.nodes.kind(attribute) else {
            return None;
        };
        let JSXAttributeName::Identifier(name) = &attribute.name else {
            return None;
        };
        match name.name.as_str() {
            "fallback" => Some("fallback"),
            "children" => Some("children"),
            _ => None,
        }
    }

    /// What the control flow `element` (the node `node`) does with its slot `slot`
    /// (`children`, written as children or as the attribute, or `fallback`), Solid 2.0.4's
    /// `Show`, `For`, `Repeat`, `Switch`, `Match`, `Errored`, `Loading`, `Portal` read: each
    /// reads it in its own computations, unless a constant proves it never does (item 3 and
    /// R5-B4 of lane B):
    ///
    /// - `Show`: `children` when `when` is truthy, `fallback` when it is falsy (no `when`:
    ///   `undefined`).
    /// - `Match`: only as a child of a `Switch` (alone it returns its props, which nothing
    ///   renders): `children` when `when` is truthy and no earlier `Match` of its `Switch` has
    ///   a constant truthy one; `Switch`'s `fallback` when none has.
    /// - `For`: `children` a function, called per item (none for an empty array literal),
    ///   `fallback` when the list is empty (never for a non-empty array literal); `Repeat`
    ///   likewise by `count`.
    /// - `Errored`, `Loading`: `fallback` on an error or a pending read, maybe.
    /// - The `children` attribute where the element has children of its own (they replace it),
    ///   a `fallback` of `Match` or `Portal` (never read): unowned.
    fn flow_slot(
        &self,
        node: NodeId,
        element: &oxc_ast::ast::JSXElement<'a>,
        slot: &str,
        from_attribute: bool,
    ) -> Slot {
        let Some(flow) = self.flow(element) else {
            return Slot::Unowned;
        };
        let own_children = element.children.iter().any(|child| {
            !matches!(child, oxc_ast::ast::JSXChild::Text(text) if text.value.trim().is_empty())
        });
        if (from_attribute && slot == "children" && own_children)
            || matches!((flow, slot), ("Match" | "Portal", "fallback"))
        {
            return Slot::Unowned;
        }
        if flow == "Match" && self.switch_of(node).is_none() {
            return Slot::Unowned;
        }
        let constant = |flow: &str, slot: &str| -> Option<Slot> {
            let never = |yes: bool| if yes { Slot::Never } else { Slot::Renders };
            match flow {
                "Show" => {
                    let when = self.when(element)?;
                    Some(never(if slot == "children" { !when } else { when }))
                }
                "Match" => {
                    if self.earlier_match_taken(node) {
                        return Some(Slot::Never);
                    }
                    Some(never(!self.when(element)?))
                }
                "Switch" => Some(never(slot == "fallback" && self.any_match_taken(element))),
                "For" => {
                    let each = Self::array_length(element, "each")?;
                    Some(never(if slot == "children" {
                        each == 0
                            && if from_attribute {
                                matches!(
                                    attribute_expression(
                                        Self::attribute(element, "children").ok().flatten()
                                    )
                                    .map(Expression::without_parentheses),
                                    Some(
                                        Expression::ArrowFunctionExpression(_)
                                            | Expression::FunctionExpression(_)
                                    )
                                )
                            } else {
                                self.function_children(element)
                            }
                    } else {
                        each > 0
                    }))
                }
                // Review 6 of lane B, R6-B5: around children that are static native markup
                // (no component, no expression, no custom element: nothing that may throw or
                // read a pending value), neither ever renders its fallback.
                "Errored" | "Loading" if slot == "fallback" => (static_markup(&element.children)
                    && matches!(Self::attribute(element, "children"), Err(true)))
                .then_some(Slot::Never),
                "Repeat" => {
                    let count = self.number(element, "count")?;
                    Some(never(if slot == "children" {
                        count <= 0.0
                    } else {
                        count > 0.0
                    }))
                }
                _ => None,
            }
        };
        if matches!(flow, "Show" | "Match") && self.when_in_dead_zone(node, element) {
            return Slot::Never;
        }
        constant(flow, slot).unwrap_or(Slot::Renders)
    }

    /// Whether the control flow `element` certainly renders its slot `slot` ([`Slot::Renders`]
    /// is only "may"), from positive evidence alone (review 10 of lane B, B1): `Show`'s
    /// `children` where a constant makes `when` truthy, its `fallback` where one makes it falsy;
    /// `For`'s function `children` over a non-empty array literal, its `fallback` over an empty
    /// one; `Repeat` by a constant `count` likewise; the `children` of `Errored`, `Loading`,
    /// `Portal` and `Switch` (each renders them; `Switch`'s are its `Match`es, each of which
    /// decides its own). Never a `Match`'s children (an earlier one may be taken), a `Switch`'s
    /// or an `Errored`'s or `Loading`'s `fallback`.
    fn flow_reached(
        &self,
        node: NodeId,
        element: &oxc_ast::ast::JSXElement<'a>,
        slot: &str,
        from_attribute: bool,
    ) -> bool {
        let Some(flow) = self.flow(element) else {
            return false;
        };
        let children = slot == "children";
        match flow {
            "Show" => self.when(element) == Some(children),
            "For" => {
                let Some(each) = Self::array_length(element, "each") else {
                    return false;
                };
                if !children {
                    return each == 0;
                }
                each > 0
                    && if from_attribute {
                        matches!(
                            attribute_expression(
                                Self::attribute(element, "children").ok().flatten()
                            )
                            .map(Expression::without_parentheses),
                            Some(
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            )
                        )
                    } else {
                        self.function_children(element)
                    }
            }
            "Repeat" => self
                .number(element, "count")
                .is_some_and(|count| if children { count > 0.0 } else { count <= 0.0 }),
            "Errored" | "Loading" | "Portal" => children,
            // Every `Match` false: the fallback.
            "Switch" => {
                children
                    || self
                        .plain_matches(&element.children)
                        .is_some_and(|matches| {
                            matches.iter().all(|each| self.when(each) == Some(false))
                        })
            }
            // Taken: its `when` truthy and every `Match` before it falsy, by constants.
            "Match" => {
                children
                    && self.switch_of(node).is_some_and(|switch| {
                        self.plain_matches(&switch.children).is_some_and(|matches| {
                            let span = element.span;
                            let Some(at) = matches.iter().position(|each| each.span == span) else {
                                return false;
                            };
                            matches[..at]
                                .iter()
                                .all(|each| self.when(each) == Some(false))
                                && self.when(element) == Some(true)
                        })
                    })
            }
            _ => false,
        }
    }

    /// The `Match` elements of a `Switch`'s `children` when they are all its children resolve
    /// to (review 10 of lane B, B1): each child blank text, a `Match` element, or a fragment or
    /// container of JSX holding only such children; anything else (an expression that may
    /// resolve to another `Match`) proves nothing.
    fn plain_matches<'b>(
        &self,
        children: &'b [oxc_ast::ast::JSXChild<'a>],
    ) -> Option<Vec<&'b oxc_ast::ast::JSXElement<'a>>> {
        fn walk<'b, 'a>(
            children: &'b [oxc_ast::ast::JSXChild<'a>],
            found: &mut Vec<&'b oxc_ast::ast::JSXElement<'a>>,
        ) -> bool {
            children.iter().all(|child| match child {
                oxc_ast::ast::JSXChild::Text(text) => text.value.trim().is_empty(),
                oxc_ast::ast::JSXChild::Element(element) => {
                    found.push(element);
                    true
                }
                oxc_ast::ast::JSXChild::Fragment(fragment) => walk(&fragment.children, found),
                oxc_ast::ast::JSXChild::ExpressionContainer(container) => {
                    match container
                        .expression
                        .as_expression()
                        .map(Expression::without_parentheses)
                    {
                        Some(Expression::JSXElement(element)) => {
                            found.push(element);
                            true
                        }
                        Some(Expression::JSXFragment(fragment)) => walk(&fragment.children, found),
                        _ => false,
                    }
                }
                oxc_ast::ast::JSXChild::Spread(_) => false,
            })
        }
        let mut found = Vec::new();
        (walk(children, &mut found)
            && found
                .iter()
                .all(|element| self.flow(element) == Some("Match")))
        .then_some(found)
    }

    /// Whether `element`'s `when` reads a module-level `let`, `const` or `class` binding before
    /// its declaration ran (review 6 of lane B, R6-B5): the element is evaluated eagerly in a
    /// root's callback written in place (through native elements and fragments alone: no
    /// component's children, which may be read later), that root's call is a statement of the
    /// module's top level, and the binding's declaration starts after it. The read throws a
    /// `ReferenceError` inside the control flow, which then renders neither slot.
    fn when_in_dead_zone(&self, node: NodeId, element: &oxc_ast::ast::JSXElement<'a>) -> bool {
        let Ok(Some(value)) = Self::attribute(element, "when") else {
            return false;
        };
        let Some(Expression::Identifier(identifier)) =
            attribute_expression(Some(value)).map(Expression::without_parentheses)
        else {
            return false;
        };
        let Some(symbol) = self.reference_symbol(identifier) else {
            return false;
        };
        // The root callback the element is evaluated in, eagerly.
        let mut at = node;
        let callback = loop {
            let parent = self.nodes.parent_id(at);
            match self.nodes.kind(parent) {
                AstKind::JSXElement(parent_element) => {
                    if !matches!(
                        &parent_element.opening_element.name,
                        JSXElementName::Identifier(_)
                    ) || matches!(self.nodes.kind(at), AstKind::JSXOpeningElement(_))
                    {
                        return false;
                    }
                }
                AstKind::JSXFragment(_)
                | AstKind::JSXExpressionContainer(_)
                | AstKind::ParenthesizedExpression(_)
                | AstKind::ReturnStatement(_)
                | AstKind::FunctionBody(_)
                | AstKind::ExpressionStatement(_) => {}
                AstKind::ArrowFunctionExpression(_) | AstKind::Function(_) => break parent,
                _ => return false,
            }
            at = parent;
        };
        let Some(&call) = self.callback_calls.get(&callback) else {
            return false;
        };
        // The call's own statement is one of the module's.
        let statement = self.nodes.parent_id(call);
        if !matches!(self.nodes.kind(statement), AstKind::ExpressionStatement(_))
            || !matches!(self.nodes.parent_kind(statement), AstKind::Program(_))
        {
            return false;
        }
        // The binding: a `let`, `const` or `class` declared at the top level, after the call.
        let declaration = self.scoping.symbol_declaration(symbol);
        let declared_at_top = match self.nodes.kind(declaration) {
            AstKind::VariableDeclarator(_) => {
                let variables = self.nodes.parent_id(declaration);
                matches!(self.nodes.kind(variables), AstKind::VariableDeclaration(variables)
                    if variables.kind != VariableDeclarationKind::Var)
                    && matches!(
                        self.nodes.parent_kind(variables),
                        AstKind::Program(_) | AstKind::ExportNamedDeclaration(_)
                    )
            }
            AstKind::Class(_) => matches!(
                self.nodes.parent_kind(declaration),
                AstKind::Program(_) | AstKind::ExportNamedDeclaration(_)
            ),
            _ => false,
        };
        declared_at_top && self.span(declaration).start > self.span(call).end
    }

    /// The control flow `element` is ([`CONTROL_FLOW`]), by its name.
    fn flow(&self, element: &oxc_ast::ast::JSXElement<'_>) -> Option<&'static str> {
        let JSXElementName::IdentifierReference(name) = &element.opening_element.name else {
            return None;
        };
        let import = self.import_of(self.reference_symbol(name))?;
        CONTROL_FLOW
            .iter()
            .find(|flow| (flow.0, flow.1) == import)
            .map(|flow| flow.1)
    }

    /// The `Switch` element among whose resolved children the `Match` element `node` is: its
    /// direct child, or one in a fragment or an expression container holding JSX in it
    /// (`Switch` resolves its children through `children()`, which flattens both: review 6 of
    /// lane B, R6-B5).
    fn switch_of(&self, node: NodeId) -> Option<&'a oxc_ast::ast::JSXElement<'a>> {
        let mut at = node;
        loop {
            let parent = self.nodes.parent_id(at);
            match self.nodes.kind(parent) {
                AstKind::JSXElement(element) => {
                    return (self.flow(element) == Some("Switch")).then_some(element);
                }
                AstKind::JSXFragment(_) => {}
                AstKind::JSXExpressionContainer(container) => {
                    // Only a container whose expression is this JSX itself.
                    let span = self.span(at);
                    if container
                        .expression
                        .as_expression()
                        .is_none_or(|expression| expression.without_parentheses().span() != span)
                    {
                        return None;
                    }
                }
                AstKind::ParenthesizedExpression(_) => {}
                _ => return None,
            }
            at = parent;
        }
    }

    /// The `Match` elements among `switch`'s resolved children, in order: direct children, and
    /// those in fragments and in containers holding JSX, through any depth of them.
    fn matches_of<'b>(
        &self,
        switch: &'b oxc_ast::ast::JSXElement<'a>,
    ) -> Vec<&'b oxc_ast::ast::JSXElement<'a>> {
        fn walk<'b, 'a>(
            module: &Module<'_, 'a>,
            children: &'b [oxc_ast::ast::JSXChild<'a>],
            found: &mut Vec<&'b oxc_ast::ast::JSXElement<'a>>,
        ) {
            for child in children {
                match child {
                    oxc_ast::ast::JSXChild::Element(element) => {
                        if module.flow(element) == Some("Match") {
                            found.push(element);
                        }
                    }
                    oxc_ast::ast::JSXChild::Fragment(fragment) => {
                        walk(module, &fragment.children, found);
                    }
                    oxc_ast::ast::JSXChild::ExpressionContainer(container) => {
                        match container
                            .expression
                            .as_expression()
                            .map(Expression::without_parentheses)
                        {
                            Some(Expression::JSXElement(element)) => {
                                if module.flow(element) == Some("Match") {
                                    found.push(element);
                                }
                            }
                            Some(Expression::JSXFragment(fragment)) => {
                                walk(module, &fragment.children, found);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut found = Vec::new();
        walk(self, &switch.children, &mut found);
        found
    }

    /// Whether a `Match` before the `Match` element `node` among its `Switch`'s resolved
    /// children has a constant truthy `when` (the `Switch` selects that one, or one before it).
    fn earlier_match_taken(&self, node: NodeId) -> bool {
        let Some(switch) = self.switch_of(node) else {
            return false;
        };
        let span = self.span(node);
        self.matches_of(switch)
            .into_iter()
            .take_while(|element| element.span != span)
            .any(|element| self.when(element) == Some(true))
    }

    /// Whether a `Match` of `switch` has a constant truthy `when`.
    fn any_match_taken(&self, switch: &oxc_ast::ast::JSXElement<'a>) -> bool {
        self.matches_of(switch)
            .into_iter()
            .any(|element| self.when(element) == Some(true))
    }

    /// The value of `element`'s last attribute `name` (the one Solid reads): `Err` when absent
    /// or after a spread (which may hold it), `Ok(None)` for a bare attribute.
    fn attribute<'b>(
        element: &'b oxc_ast::ast::JSXElement<'a>,
        name: &str,
    ) -> Result<Option<&'b oxc_ast::ast::JSXAttributeValue<'a>>, bool> {
        for attribute in element.opening_element.attributes.iter().rev() {
            match attribute {
                oxc_ast::ast::JSXAttributeItem::SpreadAttribute(_) => return Err(false),
                oxc_ast::ast::JSXAttributeItem::Attribute(attribute) if matches!(&attribute.name, JSXAttributeName::Identifier(id) if id.name == name) =>
                {
                    return Ok(attribute.value.as_ref());
                }
                oxc_ast::ast::JSXAttributeItem::Attribute(_) => {}
            }
        }
        // Absent: `Err(true)` (no spread could hold it).
        Err(true)
    }

    /// The truthiness of `element`'s `when` a constant proves (absent: `undefined`).
    fn when(&self, element: &oxc_ast::ast::JSXElement<'a>) -> Option<bool> {
        match Self::attribute(element, "when") {
            Err(true) => Some(false),
            Err(false) => None,
            Ok(None) => Some(true),
            Ok(Some(oxc_ast::ast::JSXAttributeValue::StringLiteral(text))) => {
                Some(!text.value.is_empty())
            }
            Ok(value) => attribute_expression(value).and_then(|value| self.truthy(value)),
        }
    }

    /// The length of the array literal `element`'s attribute `name` holds (no spread, holes
    /// counted).
    fn array_length(element: &oxc_ast::ast::JSXElement<'a>, name: &str) -> Option<usize> {
        // Only a literal in place: an array a binding holds may be pushed to.
        let value = attribute_expression(Self::attribute(element, name).ok()?)?;
        let Expression::ArrayExpression(array) = value.without_parentheses() else {
            return None;
        };
        if array.elements.iter().any(|element| {
            matches!(
                element,
                oxc_ast::ast::ArrayExpressionElement::SpreadElement(_)
            )
        }) {
            return None;
        }
        Some(array.elements.len())
    }

    /// The number literal `element`'s attribute `name` holds.
    fn number(&self, element: &oxc_ast::ast::JSXElement<'a>, name: &str) -> Option<f64> {
        let value = attribute_expression(Self::attribute(element, name).ok()?)?;
        let Expression::NumericLiteral(number) = value.without_parentheses() else {
            return None;
        };
        Some(number.value)
    }

    /// Whether `element`'s children are one function written in place (`{(x) => …}`).
    fn function_children(&self, element: &oxc_ast::ast::JSXElement<'a>) -> bool {
        let mut children = element.children.iter().filter(|child| {
            !matches!(child, oxc_ast::ast::JSXChild::Text(text) if text.value.trim().is_empty())
        });
        let (Some(oxc_ast::ast::JSXChild::ExpressionContainer(container)), None) =
            (children.next(), children.next())
        else {
            return false;
        };
        matches!(
            container
                .expression
                .as_expression()
                .map(Expression::without_parentheses),
            Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))
        )
    }

    /// The truthiness a constant proves `expression` has: a literal, `undefined`, `void`, `!`
    /// of one, an object, array, function or class literal (truthy), a `const` binding nothing
    /// writes bound to one, `import.meta.env`'s `DEV`, `PROD` and `SSR` where Vite's flags are
    /// attested ([`Module::vite_env`]).
    fn truthy(&self, expression: &Expression<'_>) -> Option<bool> {
        self.truthy_at(expression, 0)
    }

    fn truthy_at(&self, expression: &Expression<'_>, depth: usize) -> Option<bool> {
        if depth > 8 {
            return None;
        }
        match expression.without_parentheses() {
            Expression::BooleanLiteral(literal) => Some(literal.value),
            Expression::NullLiteral(_) => Some(false),
            Expression::NumericLiteral(literal) => {
                Some(literal.value != 0.0 && !literal.value.is_nan())
            }
            Expression::BigIntLiteral(literal) => {
                Some(!literal.value.as_str().trim_start_matches('0').is_empty())
            }
            Expression::StringLiteral(literal) => Some(!literal.value.is_empty()),
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                Some(template.quasis.iter().any(|quasi| {
                    quasi
                        .value
                        .cooked
                        .as_ref()
                        .is_none_or(|text| !text.is_empty())
                }))
            }
            Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ClassExpression(_) => Some(true),
            Expression::UnaryExpression(unary) => match unary.operator {
                oxc_syntax::operator::UnaryOperator::Void => Some(false),
                // A number's sign leaves its truthiness (`-0`, `+0` falsy: R6-B5); only of a
                // literal (`-"0"` is `-0`, falsy, where `"0"` is truthy).
                oxc_syntax::operator::UnaryOperator::UnaryNegation
                | oxc_syntax::operator::UnaryOperator::UnaryPlus
                    if matches!(
                        unary.argument.without_parentheses(),
                        Expression::NumericLiteral(_)
                    ) =>
                {
                    self.truthy_at(&unary.argument, depth + 1)
                }
                oxc_syntax::operator::UnaryOperator::LogicalNot => self
                    .truthy_at(&unary.argument, depth + 1)
                    .map(|value| !value),
                _ => None,
            },
            Expression::Identifier(identifier) => {
                let Some(symbol) = self.reference_symbol(identifier) else {
                    // The globals `undefined`, `NaN` (falsy) and `Infinity` (truthy), each
                    // non-writable and non-configurable on the global object (no binding of the
                    // module's shadows it).
                    return match identifier.name.as_str() {
                        "undefined" | "NaN" => Some(false),
                        "Infinity" => Some(true),
                        _ => None,
                    };
                };
                self.constant(symbol)
                    .and_then(|init| self.truthy_at(init, depth + 1))
            }
            Expression::StaticMemberExpression(member) if self.vite_env => {
                let Expression::StaticMemberExpression(env) = member.object.without_parentheses()
                else {
                    return None;
                };
                if env.property.name != "env"
                    || !matches!(env.object.without_parentheses(), Expression::ImportMeta(_))
                {
                    return None;
                }
                match member.property.name.as_str() {
                    "DEV" => Some(true),
                    "PROD" | "SSR" => Some(false),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether a constant proves `expression` nullish (`??`'s left side).
    fn nullish(&self, expression: &Expression<'_>) -> Option<bool> {
        match expression.without_parentheses() {
            Expression::NullLiteral(_) => Some(true),
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::Void =>
            {
                Some(true)
            }
            Expression::Identifier(identifier)
                if identifier.name == "undefined"
                    && self.reference_symbol(identifier).is_none() =>
            {
                Some(true)
            }
            Expression::BooleanLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ClassExpression(_) => Some(false),
            _ => None,
        }
    }

    /// The initializer of `symbol` where it is a `const` binding nothing writes (its value
    /// wherever it is read after its declaration; before it, the read throws, so never runs).
    fn constant(&self, symbol: SymbolId) -> Option<&'a Expression<'a>> {
        if self.scoping.symbol_is_mutated(symbol) {
            return None;
        }
        let declaration = self.scoping.symbol_declaration(symbol);
        let AstKind::VariableDeclarator(declarator) = self.nodes.kind(declaration) else {
            return None;
        };
        let AstKind::VariableDeclaration(declaration) = self.nodes.parent_kind(declaration) else {
            return None;
        };
        if declaration.kind != VariableDeclarationKind::Const
            || !matches!(declarator.id, BindingPattern::BindingIdentifier(_))
        {
            return None;
        }
        declarator.init.as_ref()
    }

    /// What the reference at `node` (an identifier reference of a component or an import)
    /// does: the node where it is a render form evaluated, or `None`.
    fn render_form(&self, node: NodeId) -> Option<NodeId> {
        let parent = self.nodes.parent_id(node);
        match self.nodes.kind(parent) {
            AstKind::JSXOpeningElement(_) => Some(self.nodes.parent_id(parent)),
            AstKind::JSXExpressionContainer(_) => {
                // `<Dynamic component={C}>`.
                let attribute = self.nodes.parent_id(parent);
                let AstKind::JSXAttribute(attribute) = self.nodes.kind(attribute) else {
                    return None;
                };
                let JSXAttributeName::Identifier(name) = &attribute.name else {
                    return None;
                };
                let opening = self.nodes.parent_id(self.nodes.parent_id(parent));
                let AstKind::JSXOpeningElement(opening_element) = self.nodes.kind(opening) else {
                    return None;
                };
                let JSXElementName::IdentifierReference(element) = &opening_element.name else {
                    return None;
                };
                (name.name == "component"
                    && self.import_of(self.reference_symbol(element))
                        == Some(("@solidjs/web", "Dynamic")))
                .then(|| self.nodes.parent_id(opening))
            }
            AstKind::CallExpression(call) => {
                let first = call.arguments.first()?.as_expression()?;
                let span = self.nodes.kind(node).span();
                (first.without_parentheses().span() == span
                    && self.calls(call, &["solid-js", "@solidjs/web"], "createComponent"))
                .then_some(parent)
            }
            _ => None,
        }
    }
}

use oxc_span::GetSpan;

/// Finds the `await`s of a function's own code ([`own_awaits`]).
struct Find {
    first: u32,
    deferred: bool,
}

impl<'a> oxc_ast_visit::Visit<'a> for Find {
    fn visit_await_expression(&mut self, expression: &oxc_ast::ast::AwaitExpression<'a>) {
        self.first = self.first.min(expression.span.start);
        oxc_ast_visit::walk::walk_await_expression(self, expression);
    }
    fn visit_for_of_statement(&mut self, statement: &oxc_ast::ast::ForOfStatement<'a>) {
        if statement.r#await {
            self.first = self.first.min(statement.span.start);
        }
        oxc_ast_visit::walk::walk_for_of_statement(self, statement);
    }
    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::AwaitUsing {
            self.deferred = true;
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, declaration);
    }
    fn visit_function(&mut self, _: &oxc_ast::ast::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {
    }
    fn visit_arrow_function_expression(&mut self, _: &oxc_ast::ast::ArrowFunctionExpression<'a>) {}
}

/// The `await`s of a function body's own code ([`Awaits`]: `visit` walks the body, its
/// `statements` the list), the functions it holds not entered; `None` where an `await using`
/// defers one to the end of its block.
fn own_awaits<'a>(statements: &[Statement<'a>], visit: impl FnOnce(&mut Find)) -> Option<Awaits> {
    let mut find = Find {
        first: u32::MAX,
        deferred: false,
    };
    visit(&mut find);
    if find.deferred {
        return None;
    }
    let certain = statements.iter().position(|statement| {
        let awaited = |expression: &Expression<'_>| {
            matches!(
                expression.without_parentheses(),
                Expression::AwaitExpression(_)
            )
        };
        match statement {
            Statement::ExpressionStatement(statement) => awaited(&statement.expression),
            Statement::VariableDeclaration(declaration) => declaration
                .declarations
                .iter()
                .any(|declarator| declarator.init.as_ref().is_some_and(awaited)),
            _ => false,
        }
    });
    Some(Awaits {
        first: find.first,
        certain,
    })
}

/// The expression an attribute's value holds (`{…}`), if any.
fn attribute_expression<'b, 'a>(
    value: Option<&'b oxc_ast::ast::JSXAttributeValue<'a>>,
) -> Option<&'b Expression<'a>> {
    match value? {
        oxc_ast::ast::JSXAttributeValue::ExpressionContainer(container) => {
            container.expression.as_expression()
        }
        _ => None,
    }
}

/// Whether `children` are static native markup (review 6 of lane B, R6-B5): text, and native
/// elements (a lowercase name with no `-`: no custom element, whose constructor may throw) and
/// fragments whose attributes are absent, bare or string literals (no `is`, no spread, no
/// expression), recursively. Solid clones such markup from a template: no user code runs, no
/// value is read, so nothing in it throws or is pending.
fn static_markup(children: &[oxc_ast::ast::JSXChild<'_>]) -> bool {
    children.iter().all(|child| match child {
        oxc_ast::ast::JSXChild::Text(_) => true,
        oxc_ast::ast::JSXChild::Fragment(fragment) => static_markup(&fragment.children),
        oxc_ast::ast::JSXChild::Element(element) => {
            let JSXElementName::Identifier(name) = &element.opening_element.name else {
                return false;
            };
            name.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                && element.opening_element.attributes.iter().all(|attribute| {
                    matches!(attribute, oxc_ast::ast::JSXAttributeItem::Attribute(attribute)
                        if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "is")
                            && matches!(
                                attribute.value,
                                None | Some(oxc_ast::ast::JSXAttributeValue::StringLiteral(_))
                            ))
                })
                && static_markup(&element.children)
        }
        _ => false,
    })
}

/// The function node `expression` holds (a function or an arrow), if it is one.
fn function_node<'a>(nodes: &AstNodes<'a>, expression: &Expression<'a>) -> Option<NodeId> {
    let span = expression.without_parentheses().span();
    match expression.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id.get()),
        Expression::FunctionExpression(function) => Some(function.node_id.get()),
        _ => {
            let _ = (nodes, span);
            None
        }
    }
}

/// What the module at `path` (`text`) says (see the module documentation); `None` when it
/// does not parse.
pub(super) fn read_module(
    path: &str,
    text: &str,
    vite_env: bool,
    hydrated: bool,
    eager: bool,
) -> Option<Reading> {
    solid_kernel::work::add(text.len());
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path).ok()?;
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    let program = &module.program;
    if !solid_semantic::depth::within(program, solid_check::depth::MAX_PLANNED_DEPTH) {
        return None;
    }
    let semantic = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(program)
        .semantic;
    let scoping = semantic.scoping();
    let nodes = semantic.nodes();
    let mut reading = Reading::default();
    let mut imports: FxHashMap<SymbolId, (String, String)> = FxHashMap::default();
    let mut locals: FxHashMap<SymbolId, usize> = FxHashMap::default();
    let mut functions: FxHashMap<NodeId, usize> = FxHashMap::default();
    // Each `lazy` component's binding: the specifier and name it renders.
    let mut lazies: Vec<(SymbolId, Option<(String, String)>)> = Vec::new();
    let mut lazy_imports: FxHashSet<NodeId> = FxHashSet::default();
    let mut add_node =
        |span: Span, function: Option<NodeId>, symbol: Option<SymbolId>, reading: &mut Reading| {
            let index = reading.nodes.len();
            reading.nodes.push(span);
            if let Some(function) = function {
                functions.insert(function, index);
            }
            if let Some(symbol) = symbol {
                locals.insert(symbol, index);
            }
            index
        };
    // Imports first: `lazy` is recognized by its import.
    for statement in &program.body {
        if let Statement::ImportDeclaration(import) = statement
            && !import.import_kind.is_type()
        {
            let Some(specifier) = import.source.value.as_str() else {
                reading.opaque_all = true;
                continue;
            };
            for item in import.specifiers.iter().flatten() {
                let (local, imported) = match item {
                    ImportDeclarationSpecifier::ImportSpecifier(named) => {
                        if named.import_kind.is_type() {
                            continue;
                        }
                        (&named.local, named.imported.name().to_string())
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                        (&default.local, "default".to_owned())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                        (&namespace.local, "*".to_owned())
                    }
                };
                if let Some(symbol) = local.symbol_id.get() {
                    imports.insert(symbol, (specifier.to_owned(), imported));
                }
            }
        }
    }
    let is_import = |expression: &Expression<'_>, module: &[&str], name: &str| {
        let Expression::Identifier(identifier) = expression.without_parentheses() else {
            return false;
        };
        identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .and_then(|symbol| imports.get(&symbol))
            .is_some_and(|(specifier, imported)| {
                imported == name && module.contains(&specifier.as_str())
            })
    };
    // The module's components: top-level function declarations and `const` bindings of a
    // function (or of `lazy(() => import(…))`) nothing assigns.
    for statement in &program.body {
        solid_kernel::work::tick();
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            Statement::ExportDefaultDeclaration(export) => {
                match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        let symbol = function.id.as_ref().and_then(|id| id.symbol_id.get());
                        let index = add_node(
                            function.span,
                            Some(function.node_id.get()),
                            symbol,
                            &mut reading,
                        );
                        reading
                            .exports
                            .insert("default".to_owned(), Export::Local(index));
                    }
                    ExportDefaultDeclarationKind::ArrowFunctionExpression(arrow) => {
                        let index =
                            add_node(arrow.span, Some(arrow.node_id.get()), None, &mut reading);
                        reading
                            .exports
                            .insert("default".to_owned(), Export::Local(index));
                    }
                    _ => {}
                }
                None
            }
            _ => statement.as_declaration(),
        };
        match declaration {
            Some(Declaration::FunctionDeclaration(function)) => {
                if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
                    && !scoping.symbol_is_mutated(symbol)
                {
                    add_node(
                        function.span,
                        Some(function.node_id.get()),
                        Some(symbol),
                        &mut reading,
                    );
                }
            }
            Some(Declaration::VariableDeclaration(variables))
                if variables.kind == VariableDeclarationKind::Const =>
            {
                for declarator in &variables.declarations {
                    let (BindingPattern::BindingIdentifier(id), Some(init)) =
                        (&declarator.id, declarator.init.as_ref())
                    else {
                        continue;
                    };
                    let Some(symbol) = id.symbol_id.get() else {
                        continue;
                    };
                    if let Some(function) = function_node(nodes, init) {
                        let span = init.without_parentheses().span();
                        add_node(span, Some(function), Some(symbol), &mut reading);
                    } else if let Expression::CallExpression(call) = init.without_parentheses()
                        && is_import(&call.callee, &["solid-js"], "lazy")
                    {
                        // `lazy(() => import("./c"))`, its name the `export` option's or `default`.
                        let target = lazy_target(call, &mut lazy_imports);
                        let index = add_node(call.span, None, Some(symbol), &mut reading);
                        reading.lazy.insert(index);
                        lazies.push((symbol, target));
                    }
                }
            }
            _ => {}
        }
    }
    // The exports.
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ExportDeclaration(export) => {
                let declaration = &export.declaration;
                let ids: Vec<(String, Option<SymbolId>)> = match declaration {
                    Declaration::FunctionDeclaration(function) => function
                        .id
                        .iter()
                        .map(|id| (id.name.to_string(), id.symbol_id.get()))
                        .collect(),
                    Declaration::VariableDeclaration(variables) => variables
                        .declarations
                        .iter()
                        .filter_map(|declarator| match &declarator.id {
                            BindingPattern::BindingIdentifier(id) => {
                                Some((id.name.to_string(), id.symbol_id.get()))
                            }
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                for (name, symbol) in ids {
                    if let Some(&index) = symbol.and_then(|symbol| locals.get(&symbol)) {
                        reading.exports.insert(name, Export::Local(index));
                    }
                }
            }
            Statement::ExportFromDeclaration(export) => {
                if export.export_kind.is_type() {
                    continue;
                }
                let Some(from) = export.source.value.as_str() else {
                    reading.opaque_all = true;
                    continue;
                };
                for specifier in &export.specifiers {
                    reading.exports.insert(
                        specifier.exported.name().to_string(),
                        Export::From {
                            specifier: from.to_owned(),
                            name: specifier.local.name().to_string(),
                        },
                    );
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                if export.export_kind.is_type() {
                    continue;
                }
                for specifier in &export.specifiers {
                    let exported = specifier.exported.name().to_string();
                    let ModuleExportName::IdentifierReference(local) = &specifier.local else {
                        continue;
                    };
                    let symbol = local
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id());
                    if let Some(&index) = symbol.and_then(|symbol| locals.get(&symbol)) {
                        reading.exports.insert(exported, Export::Local(index));
                    } else if let Some((specifier, name)) =
                        symbol.and_then(|symbol| imports.get(&symbol))
                    {
                        if name == "*" {
                            reading.opaque.push(specifier.clone());
                        } else {
                            reading.exports.insert(
                                exported,
                                Export::From {
                                    specifier: specifier.clone(),
                                    name: name.clone(),
                                },
                            );
                        }
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let Some(Expression::Identifier(local)) = export
                    .declaration
                    .as_expression()
                    .map(Expression::without_parentheses)
                {
                    let symbol = local
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id());
                    if let Some(&index) = symbol.and_then(|symbol| locals.get(&symbol)) {
                        reading
                            .exports
                            .insert("default".to_owned(), Export::Local(index));
                    } else if let Some((specifier, name)) =
                        symbol.and_then(|symbol| imports.get(&symbol))
                    {
                        reading.exports.insert(
                            "default".to_owned(),
                            Export::From {
                                specifier: specifier.clone(),
                                name: name.clone(),
                            },
                        );
                    }
                }
            }
            Statement::ExportAllDeclaration(export) => {
                let Some(from) = export.source.value.as_str() else {
                    reading.opaque_all = true;
                    continue;
                };
                if export.exported.is_some() {
                    reading.opaque.push(from.to_owned());
                } else {
                    reading.stars.push(from.to_owned());
                }
            }
            _ => {}
        }
    }
    // The roots' calls, each with its callback written in place (if any).
    let mut roots: Vec<(NodeId, Root, Option<NodeId>)> = Vec::new();
    for node in nodes.iter() {
        solid_kernel::work::tick();
        match node.kind() {
            AstKind::CallExpression(call) => {
                // `hydrate` reads `globalThis._$HY` before it runs the code (R5-B5: in a page
                // with none it throws, `C` never runs): a root only where every page loading
                // the module defines it first with Solid's hydration script (R6-F2,
                // `solid_html::page::RunningScript::hydration`). A server render's HTML that
                // writes that script is not read here (the server's response is not a file of
                // the project): there `hydrate` stays no root, a known limit.
                let root = if call.arguments.iter().any(Argument::is_spread) {
                    // `render(...args)`: no callback in place, no element known.
                    None
                } else if is_import(&call.callee, &["@solidjs/web"], "render")
                    || (hydrated && is_import(&call.callee, &["@solidjs/web"], "hydrate"))
                {
                    Some(Root::Render)
                } else if is_import(&call.callee, &["solid-js"], "createRoot") {
                    Some(Root::Created)
                } else {
                    None
                };
                if let Some(root) = root {
                    let callback = match call.arguments.first() {
                        Some(Argument::ArrowFunctionExpression(arrow)) => Some(arrow.node_id.get()),
                        Some(Argument::FunctionExpression(function)) => {
                            Some(function.node_id.get())
                        }
                        _ => None,
                    };
                    roots.push((node.id(), root, callback));
                }
                // `require(…)`: a literal names its module whole; anything else may be any.
                if let Expression::Identifier(callee) = call.callee.without_parentheses()
                    && callee.name == "require"
                    && callee.reference_id.get().is_some_and(|reference| {
                        scoping.get_reference(reference).symbol_id().is_none()
                    })
                {
                    match call.arguments.first().and_then(Argument::as_expression) {
                        Some(Expression::StringLiteral(literal)) if call.arguments.len() == 1 => {
                            match literal.value.as_str() {
                                Some(specifier) => reading.opaque.push(specifier.to_owned()),
                                None => reading.opaque_all = true,
                            }
                        }
                        _ => reading.opaque_all = true,
                    }
                }
            }
            AstKind::ImportExpression(import) => {
                if lazy_imports.contains(&node.id()) {
                    continue;
                }
                match &import.source {
                    Expression::StringLiteral(literal) => match literal.value.as_str() {
                        Some(specifier) => reading.opaque.push(specifier.to_owned()),
                        None => reading.opaque_all = true,
                    },
                    _ => reading.opaque_all = true,
                }
            }
            // `import.meta.glob(…)` and the like: any module.
            AstKind::ImportMeta(_) => {
                if let AstKind::StaticMemberExpression(member) = nodes.parent_kind(node.id())
                    && member.property.name.starts_with("glob")
                {
                    reading.opaque_all = true;
                }
            }
            _ => {}
        }
    }
    let mut module = Module {
        scoping,
        nodes,
        imports,
        locals,
        functions,
        root_calls: FxHashMap::default(),
        callback_calls: FxHashMap::default(),
        first_abrupt: std::cell::RefCell::default(),
        vite_env,
        eager,
        top_level_await: std::cell::OnceCell::new(),
        awaits: std::cell::RefCell::default(),
    };
    // Each root's call: whether the client build reaches it is [`Module::locate`]'s (review
    // 10 of lane B, B1: positive evidence alone, as the root's position is read).
    for (call, root, callback) in roots {
        // `render`'s and `hydrate`'s element: missing or a constant falsy one throws before
        // the code runs.
        let AstKind::CallExpression(expression) = module.nodes.kind(call) else {
            continue;
        };
        let throws = root == Root::Render
            && expression.arguments.get(1).is_none_or(|element| {
                element
                    .as_expression()
                    .is_some_and(|element| module.truthy(element) == Some(false))
            });
        let root = if throws { Root::Throws } else { root };
        module.root_calls.insert(call, root);
        if let Some(callback) = callback {
            module.callback_calls.insert(callback, call);
        }
    }
    // Each `lazy` component renders its target where its own tag is evaluated.
    for (symbol, target) in &lazies {
        let index = module.locals[symbol];
        match target {
            Some((specifier, name)) => {
                reading.lazy_targets.insert(index, specifier.clone());
                reading.uses.push((
                    Target::Import {
                        specifier: specifier.clone(),
                        name: name.clone(),
                    },
                    Position::Node(index),
                ));
                reading.runs.push(Run::Within(index));
                reading.refutes.push(false);
                reading.reached.push(true);
            }
            None => reading.opaque_all = true,
        }
    }
    // Every value reference of a component or an import.
    for (&symbol, &index) in &module.locals {
        uses_of(&module, symbol, &Target::Local(index), &mut reading);
    }
    for (&symbol, (specifier, name)) in &module.imports {
        if name == "*" {
            namespace_uses(&module, symbol, specifier, &mut reading);
        } else {
            let target = Target::Import {
                specifier: specifier.clone(),
                name: name.clone(),
            };
            uses_of(&module, symbol, &target, &mut reading);
        }
    }
    Some(reading)
}

/// `lazy(() => import("…"))`'s module and name (its `export` option's, or `default`), the
/// `import()` recorded among `lazy_imports`; `None` for any other form.
fn lazy_target(
    call: &oxc_ast::ast::CallExpression<'_>,
    lazy_imports: &mut FxHashSet<NodeId>,
) -> Option<(String, String)> {
    let Some(Argument::ArrowFunctionExpression(arrow)) = call.arguments.first() else {
        return None;
    };
    let Expression::ImportExpression(import) = arrow.get_expression()?.without_parentheses() else {
        return None;
    };
    let Expression::StringLiteral(literal) = &import.source else {
        return None;
    };
    lazy_imports.insert(import.node_id.get());
    let name = match call.arguments.get(1).and_then(Argument::as_expression) {
        None => "default".to_owned(),
        Some(Expression::ObjectExpression(options)) => {
            let [oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)] =
                options.properties.as_slice()
            else {
                return None;
            };
            if property
                .key
                .static_name()
                .is_none_or(|name| name.as_str() != Some("export"))
            {
                return None;
            }
            let Expression::StringLiteral(name) = &property.value else {
                return None;
            };
            name.value.as_str()?.to_owned()
        }
        Some(_) => return None,
    };
    if call.arguments.len() > 2 {
        return None;
    }
    Some((literal.value.as_str()?.to_owned(), name))
}

/// Each value reference of `symbol`: a render form where it is evaluated, or unowned (an export
/// statement naming it is none).
/// How a render form at `position` runs its component ([`Run`]): never proven to run.
fn run_of(position: Position) -> Run {
    match position {
        Position::Node(index) | Position::RootIn(index) => Run::Within(index),
        Position::Root | Position::Module | Position::Never => Run::Safe,
        Position::Unowned => Run::Unsafe,
    }
}

fn uses_of(module: &Module<'_, '_>, symbol: SymbolId, target: &Target, reading: &mut Reading) {
    for &reference in module.scoping.get_resolved_reference_ids(symbol) {
        solid_kernel::work::tick();
        let reference = module.scoping.get_reference(reference);
        if !reference.is_value() {
            continue;
        }
        let node = reference.node_id();
        match module.nodes.parent_kind(node) {
            AstKind::ExportSpecifier(_) | AstKind::ExportDefaultDeclaration(_) => continue,
            // The closing tag names the same element.
            AstKind::JSXClosingElement(_) => continue,
            _ => {}
        }
        let (position, reached, run, refutes) = match module.root_argument(node) {
            Some(call) => {
                let (position, reached) = module.root_position(call);
                (
                    position,
                    reached,
                    run_of(position),
                    module.refuting(call, false),
                )
            }
            None => match module.render_form(node) {
                Some(form) => {
                    let (position, reached) = module.locate(form);
                    (
                        position,
                        reached,
                        run_of(position),
                        module.refuting(form, false),
                    )
                }
                // A plain call runs a component with its caller's owner, maybe none: unowned
                // as a component; how it runs the function is [`Run`]'s.
                None => {
                    let parent = module.nodes.parent_id(node);
                    let callee = matches!(module.nodes.kind(parent),
                        AstKind::CallExpression(call)
                            if call.callee.without_parentheses().span() == module.span(node));
                    let refutes = callee
                        && (module.position(parent) == Position::Never
                            || module.refuting(parent, true));
                    (Position::Unowned, false, module.call_run(node), refutes)
                }
            },
        };
        reading.uses.push((target.clone(), position));
        reading.runs.push(run);
        reading.refutes.push(refutes || position == Position::Never);
        reading.reached.push(reached);
    }
}

/// Each reference of the namespace import `symbol` of `specifier`: `<ns.C />` a render form of
/// `C`, `ns.C` read otherwise an unowned use of `C`, anything else the whole module opaque.
fn namespace_uses(
    module: &Module<'_, '_>,
    symbol: SymbolId,
    specifier: &str,
    reading: &mut Reading,
) {
    for &reference in module.scoping.get_resolved_reference_ids(symbol) {
        solid_kernel::work::tick();
        let reference = module.scoping.get_reference(reference);
        if !reference.is_value() {
            continue;
        }
        let node = reference.node_id();
        let parent = module.nodes.parent_id(node);
        match module.nodes.kind(parent) {
            AstKind::JSXMemberExpression(member)
                if matches!(
                    member.object,
                    JSXMemberExpressionObject::IdentifierReference(_)
                ) =>
            {
                let target = Target::Import {
                    specifier: specifier.to_owned(),
                    name: member.property.name.to_string(),
                };
                match module.nodes.parent_kind(parent) {
                    AstKind::JSXClosingElement(_) => {}
                    AstKind::JSXOpeningElement(_) => {
                        let element = module.nodes.parent_id(module.nodes.parent_id(parent));
                        let (position, reached) = module.locate(element);
                        reading.uses.push((target, position));
                        reading.runs.push(run_of(position));
                        reading
                            .refutes
                            .push(position == Position::Never || module.refuting(element, false));
                        reading.reached.push(reached);
                    }
                    _ => {
                        reading.uses.push((target, Position::Unowned));
                        reading.runs.push(Run::Unsafe);
                        reading.refutes.push(false);
                        reading.reached.push(false);
                    }
                }
            }
            AstKind::StaticMemberExpression(member) => {
                reading.uses.push((
                    Target::Import {
                        specifier: specifier.to_owned(),
                        name: member.property.name.to_string(),
                    },
                    Position::Unowned,
                ));
                reading.runs.push(Run::Unsafe);
                reading.refutes.push(false);
                reading.reached.push(false);
            }
            AstKind::ExportSpecifier(_) => reading.opaque.push(specifier.to_owned()),
            _ => reading.opaque.push(specifier.to_owned()),
        }
    }
}

/// What [`read_module`] read of a module (by file, path, text and whether Vite's
/// `import.meta.env` flags are attested for it), kept across computations.
pub(super) type ReadingOf<'r> =
    dyn FnMut(FileId, &str, &str, bool, bool, bool) -> Option<std::sync::Arc<Reading>> + 'r;

/// The project's owned components (see the module documentation): by module and the function
/// node's span; and the modules a `lazy` wrapper among them loads as it renders (review 5 of
/// lane B, R5-F2: the client build loads them).
#[allow(clippy::too_many_arguments)]
pub(super) fn compute<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    reading_of: &mut ReadingOf<'_>,
    names: &mut dyn FnMut(&str, &str, FileId) -> bool,
    client: &FxHashSet<FileId>,
    vite_env: &FxHashSet<FileId>,
    hydrated: &FxHashSet<FileId>,
    eager: &FxHashSet<FileId>,
    refutable: &FxHashSet<FileId>,
) -> Computed {
    let mut readings: FxHashMap<FileId, std::sync::Arc<Reading>> = FxHashMap::default();
    // The project files a test runner's module imports (review 9 of lane B): a test's program
    // may render their components owned, so none of them is refuted.
    let mut tested: FxHashSet<FileId> = FxHashSet::default();
    // Review 10 of lane B, B4: a test runner's module, read for its references alone (through
    // a barrel's re-exports too): none of the components it names is refuted.
    let mut test_readings: Vec<(FileId, std::sync::Arc<Reading>)> = Vec::new();
    // Review 10 of lane B, B4: some module the walk cannot read whole may name a component (a
    // test module that does not parse, an import of a relative path that resolves to no file
    // of the project, a `.mjs` the walk did not hold): nothing is refuted.
    let mut refute_blocked = false;
    // Each module's specifiers: the project file each names, `None` for a package's.
    let mut edges: FxHashMap<FileId, FxHashMap<String, Option<FileId>>> = FxHashMap::default();
    for file in graph.files() {
        solid_kernel::work::tick();
        let Some(path) = graph.path(file) else {
            continue;
        };
        if path.split('/').any(|segment| segment == "node_modules") {
            continue;
        }
        let test = solid_semantic::host::test_module(path);
        if test {
            for (_, target) in graph.imports(file) {
                if let GraphTarget::File(next) = target {
                    tested.insert(next);
                }
            }
        }
        let Some(reading) = read(graph, facts, path).and_then(|text| {
            reading_of(
                file,
                path,
                &text,
                vite_env.contains(&file),
                hydrated.contains(&file),
                eager.contains(&file),
            )
        }) else {
            if test {
                refute_blocked = true;
                continue;
            }
            return Default::default();
        };
        if reading.opaque_all {
            if test {
                refute_blocked = true;
                continue;
            }
            return Default::default();
        }
        let mut named: FxHashMap<String, Option<FileId>> = FxHashMap::default();
        // An import the resolver deferred names a package under `node_modules`
        // (`Resolution::Deferred`), and one worked out to a package's file the host has not
        // loaded is unresolved too: no project file, as one resolved there.
        let deferred: FxHashSet<&str> = graph
            .deferred(file)
            .map(|record| record.specifier.as_str())
            .chain(graph.unloaded(file).filter_map(|(record, path)| {
                path.split('/')
                    .any(|segment| segment == "node_modules")
                    .then_some(record.specifier.as_str())
            }))
            .collect();
        for (record, target) in graph.imports(file) {
            solid_kernel::work::tick();
            if record.kind == ImportKind::TypeOnly {
                continue;
            }
            // Review 11 of lane B, B5: a package the client build loads is code the walk does
            // not read, which may load and render any of the project's components (an
            // `import("/panel.jsx")`): no refutation, but for Solid's own runtime.
            let package = |specifier: &str| {
                client.contains(&file)
                    && !asset(specifier)
                    && !solid_semantic::instrumentation::solid_module(specifier)
                    && !solid_semantic::instrumentation::subpath(specifier)
            };
            let next = match target {
                GraphTarget::External => {
                    if package(&record.specifier) {
                        refute_blocked = true;
                    }
                    None
                }
                GraphTarget::Unresolved => {
                    if deferred.contains(record.specifier.as_str()) || asset(&record.specifier) {
                        if package(&record.specifier) {
                            refute_blocked = true;
                        }
                        None
                    } else if relative_specifier(&record.specifier) {
                        // Review 10 of lane B, B4: a module the walk does not hold (a `.mjs`,
                        // a file gitignored or generated) may name any component.
                        refute_blocked = true;
                        None
                    } else if test {
                        refute_blocked = true;
                        None
                    } else {
                        return Default::default();
                    }
                }
                GraphTarget::File(next) => {
                    let Some(next_path) = graph.path(next) else {
                        return Default::default();
                    };
                    if next_path
                        .split('/')
                        .any(|segment| segment == "node_modules")
                    {
                        if package(&record.specifier) {
                            refute_blocked = true;
                        }
                        None
                    } else if names(path, &record.specifier, next) {
                        Some(next)
                    } else if test {
                        refute_blocked = true;
                        None
                    } else {
                        return Default::default();
                    }
                }
            };
            match named.get(&record.specifier) {
                Some(found) if *found != next => {
                    if test {
                        refute_blocked = true;
                        continue;
                    }
                    return Default::default();
                }
                _ => {
                    named.insert(record.specifier.clone(), next);
                }
            }
        }
        edges.insert(file, named);
        if test {
            test_readings.push((file, reading));
        } else {
            readings.insert(file, reading);
        }
    }
    // The module a specifier of `file` names.
    let target_file = |file: FileId, specifier: &str| -> Result<Option<FileId>, ()> {
        match edges.get(&file).and_then(|named| named.get(specifier)) {
            Some(next) => Ok(*next),
            None => Err(()),
        }
    };
    // `name` of `file`, through its re-exports: the component, `Ok(None)` for no component of
    // the project, `Err` for unknown.
    let resolve = |file: FileId, name: &str| -> Result<Option<(FileId, usize)>, ()> {
        let mut at = (file, name.to_owned());
        for _ in 0..32 {
            solid_kernel::work::tick();
            let Some(reading) = readings.get(&at.0) else {
                // A test runner's module, or one the walk does not read.
                return Err(());
            };
            match reading.exports.get(&at.1) {
                Some(Export::Local(index)) => return Ok(Some((at.0, *index))),
                Some(Export::From { specifier, name }) => match target_file(at.0, specifier)? {
                    Some(next) => at = (next, name.clone()),
                    None => return Ok(None),
                },
                None => {
                    if reading.stars.is_empty() {
                        return Ok(None);
                    }
                    // Through `export *`: one star naming it, or unknown.
                    let mut found = None;
                    for star in &reading.stars {
                        if let Some(next) = target_file(at.0, star)? {
                            if found.is_some() {
                                return Err(());
                            }
                            found = Some(next);
                        }
                    }
                    match found {
                        Some(next) => at.0 = next,
                        None => return Ok(None),
                    }
                }
            }
        }
        Err(())
    };
    // Unowned: every component an opaque module (or one it re-exports) holds.
    let mut unowned: FxHashSet<(FileId, usize)> = FxHashSet::default();
    let mut opaque: Vec<FileId> = Vec::new();
    for (&file, reading) in &readings {
        for specifier in &reading.opaque {
            match target_file(file, specifier) {
                Ok(Some(next)) => opaque.push(next),
                Ok(None) => {}
                Err(()) => return Default::default(),
            }
        }
    }
    // The components some module reaches other than by a reference the walk reads: neither
    // owned nor refuted.
    let mut unread: FxHashSet<(FileId, usize)> = FxHashSet::default();
    let mut seen: FxHashSet<FileId> = FxHashSet::default();
    while let Some(file) = opaque.pop() {
        if !seen.insert(file) {
            continue;
        }
        let Some(reading) = readings.get(&file) else {
            continue;
        };
        unowned.extend((0..reading.nodes.len()).map(|index| (file, index)));
        unread.extend((0..reading.nodes.len()).map(|index| (file, index)));
        for export in reading.exports.values() {
            if let Export::From { specifier, .. } = export
                && let Ok(Some(next)) = target_file(file, specifier)
            {
                opaque.push(next);
            }
        }
        for star in &reading.stars {
            if let Ok(Some(next)) = target_file(file, star) {
                opaque.push(next);
            }
        }
    }
    // The tags: by component, the components its setup renders; the roots' components.
    let mut renders: FxHashMap<(FileId, usize), Vec<(FileId, usize)>> = FxHashMap::default();
    let mut roots: Vec<(FileId, usize)> = Vec::new();
    // Review 7 of lane B, FN-3: how each function is run (every reference of it), and the roots
    // in a function's setup, each a chain of its own where that function runs from the module
    // body and never in a cleanup or a ref callback.
    let mut unsafe_runs: FxHashSet<(FileId, usize)> = unowned.clone();
    let mut loaded_runs: Vec<(FileId, usize)> = Vec::new();
    // By function: the functions whose every run it decides (`Run::Called`, `Run::Within`),
    // and those it runs (`Run::Called`).
    let mut within: FxHashMap<(FileId, usize), Vec<(FileId, usize)>> = FxHashMap::default();
    let mut called: FxHashMap<(FileId, usize), Vec<(FileId, usize)>> = FxHashMap::default();
    let mut nested_roots: Vec<((FileId, usize), (FileId, usize))> = Vec::new();
    // Review 9 of lane B: by component, whether every reference read is from the refutation
    // allow-list ([`Module::refuting`]).
    let mut refutes: FxHashMap<(FileId, usize), bool> = FxHashMap::default();
    for (&file, reading) in &readings {
        for ((((target, position), run), &refuting), &reached) in reading
            .uses
            .iter()
            .zip(&reading.runs)
            .zip(&reading.refutes)
            .zip(&reading.reached)
        {
            solid_kernel::work::tick();
            let component = match target {
                Target::Local(index) => (file, *index),
                Target::Import { specifier, name } => {
                    let Ok(next) = target_file(file, specifier) else {
                        return Default::default();
                    };
                    let Some(next) = next else {
                        continue;
                    };
                    match resolve(next, name) {
                        Ok(Some(component)) => component,
                        Ok(None) => continue,
                        Err(()) => {
                            // Which component it names is not known: every one of the module.
                            if let Some(reading) = readings.get(&next) {
                                unowned.extend((0..reading.nodes.len()).map(|index| (next, index)));
                                unread.extend((0..reading.nodes.len()).map(|index| (next, index)));
                                unsafe_runs
                                    .extend((0..reading.nodes.len()).map(|index| (next, index)));
                            }
                            continue;
                        }
                    }
                }
            };
            *refutes.entry(component).or_insert(true) &= refuting;
            match *run {
                // Review 11 of lane B, B5: a call in a module the client build does not load
                // (an unreferenced `unused.js`) runs nothing.
                Run::Load if client.contains(&file) => loaded_runs.push(component),
                Run::Load => {}
                Run::Safe => {}
                Run::Called(index) => {
                    within.entry((file, index)).or_default().push(component);
                    called.entry((file, index)).or_default().push(component);
                }
                Run::Within(index) => within.entry((file, index)).or_default().push(component),
                Run::Unsafe => {
                    unsafe_runs.insert(component);
                }
            }
            match position {
                Position::Unowned => {
                    unowned.insert(component);
                }
                // Review 10 of lane B, B1: a tag not proven reached where its position runs is
                // a render form (no unowned use) that carries no chain.
                Position::Node(_) | Position::RootIn(_) | Position::Root if !reached => {}
                Position::Node(index) => renders.entry((file, *index)).or_default().push(component),
                Position::RootIn(index) => {
                    renders.entry((file, *index)).or_default().push(component);
                    if client.contains(&file) {
                        nested_roots.push(((file, *index), component));
                    }
                }
                // A root in a module the client build does not load renders nothing.
                Position::Root if client.contains(&file) => roots.push(component),
                Position::Root => {}
                Position::Module | Position::Never => {}
            }
        }
    }
    // Review 10 of lane B, B4: every component a test module names, through re-exports too, is
    // no refutation's (a page may load a test's module, and a test's program renders it as it
    // likes); one it names unknown blocks every refutation of that module.
    let mut test_named: FxHashSet<(FileId, usize)> = FxHashSet::default();
    for (file, reading) in &test_readings {
        for (target, _) in &reading.uses {
            solid_kernel::work::tick();
            match target {
                Target::Local(index) => {
                    test_named.insert((*file, *index));
                }
                Target::Import { specifier, name } => match target_file(*file, specifier) {
                    Ok(Some(next)) => match resolve(next, name) {
                        Ok(Some(component)) => {
                            test_named.insert(component);
                        }
                        Ok(None) => {}
                        Err(()) => {
                            if let Some(reading) = readings.get(&next) {
                                unread.extend((0..reading.nodes.len()).map(|index| (next, index)));
                            }
                        }
                    },
                    Ok(None) => {}
                    Err(()) => refute_blocked = true,
                },
            }
        }
        for specifier in &reading.opaque {
            match target_file(*file, specifier) {
                Ok(Some(next)) => {
                    if let Some(reading) = readings.get(&next) {
                        unread.extend((0..reading.nodes.len()).map(|index| (next, index)));
                    }
                }
                Ok(None) => {}
                Err(()) => refute_blocked = true,
            }
        }
    }
    // A function that may run in a cleanup or a ref callback makes every one it runs so.
    let mut stack: Vec<(FileId, usize)> = unsafe_runs.iter().copied().collect();
    while let Some(function) = stack.pop() {
        solid_kernel::work::tick();
        for &next in within.get(&function).into_iter().flatten() {
            if unsafe_runs.insert(next) {
                stack.push(next);
            }
        }
    }
    // A function a reached call of the module body runs, and those it calls in turn.
    // Review 10 of lane B, B1: a component proven rendered (owned) runs its setup too, so
    // what it calls runs: to a fixpoint (each round only adds).
    let mut owned: FxHashSet<(FileId, usize)> = FxHashSet::default();
    loop {
        let mut runs: FxHashSet<(FileId, usize)> = FxHashSet::default();
        let mut stack: Vec<(FileId, usize)> = loaded_runs.clone();
        stack.extend(owned.iter().copied());
        while let Some(function) = stack.pop() {
            solid_kernel::work::tick();
            if runs.insert(function) {
                stack.extend(called.get(&function).into_iter().flatten().copied());
            }
        }
        let mut stack: Vec<(FileId, usize)> = roots.clone();
        stack.extend(
            nested_roots
                .iter()
                .filter(|(function, _)| runs.contains(function) && !unsafe_runs.contains(function))
                .map(|(_, component)| *component),
        );
        // Reached from a root, each step owned.
        let mut next: FxHashSet<(FileId, usize)> = FxHashSet::default();
        while let Some(component) = stack.pop() {
            solid_kernel::work::tick();
            if unowned.contains(&component) || !next.insert(component) {
                continue;
            }
            if let Some(rendered) = renders.get(&component) {
                stack.extend(rendered.iter().copied());
            }
        }
        if next.len() == owned.len() {
            break;
        }
        owned = next;
    }
    let loaded: Vec<FileId> = owned
        .iter()
        .filter_map(|(file, index)| {
            let specifier = readings.get(file)?.lazy_targets.get(index)?;
            target_file(*file, specifier).ok().flatten()
        })
        .collect();
    let span_of = |(file, index): (FileId, usize)| {
        let reading = readings.get(&file)?;
        (!reading.lazy.contains(&index)).then_some((file, *reading.nodes.get(index)?))
    };
    // Refuted: every reference read is from the allow-list, none unread, owned by no chain,
    // no test's program imports the module, and no consumer outside the project may (a
    // private app's module: `refutable`).
    let refuted = refutes
        .into_iter()
        .filter(|&(component, all)| {
            all && !refute_blocked
                && !unread.contains(&component)
                && !owned.contains(&component)
                && !tested.contains(&component.0)
                && !test_named.contains(&component)
                && refutable.contains(&component.0)
        })
        .filter_map(|(component, _)| span_of(component))
        .collect();
    let owned = owned.into_iter().filter_map(span_of).collect();
    Computed {
        owned,
        refuted,
        loaded,
    }
}

/// What [`compute`] proves of the project's components (see the module documentation, "The
/// invariant").
#[derive(Default)]
pub(super) struct Computed {
    /// Owned: by module and function node span.
    pub owned: FxHashSet<(FileId, Span)>,
    /// Refuted: every invocation where Solid's guard stands down, or with no owner.
    pub refuted: FxHashSet<(FileId, Span)>,
    /// The modules a `lazy` wrapper among the owned loads as it renders.
    pub loaded: Vec<FileId>,
}

/// A specifier that names an asset or a virtual module, never a module of the project's
/// components: a stylesheet, an image, a font, `virtual:`, an icon set's.
fn asset(specifier: &str) -> bool {
    let path = specifier.split(['?', '#']).next().unwrap_or(specifier);
    specifier.starts_with("virtual:")
        || specifier.starts_with('\0')
        || specifier.starts_with("~icons/")
        || [
            ".css", ".scss", ".sass", ".less", ".styl", ".pcss", ".svg", ".png", ".jpg", ".jpeg",
            ".gif", ".webp", ".avif", ".ico", ".woff", ".woff2", ".ttf", ".otf", ".json", ".md",
            ".txt", ".wasm",
        ]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// Whether `statement` holds a `return` (not in the functions and classes it holds).
fn returns(statement: &Statement<'_>) -> bool {
    struct Returns(bool);
    impl<'a> oxc_ast_visit::Visit<'a> for Returns {
        fn visit_return_statement(&mut self, _: &oxc_ast::ast::ReturnStatement<'a>) {
            self.0 = true;
        }
        fn visit_function(
            &mut self,
            _: &oxc_ast::ast::Function<'a>,
            _: oxc_syntax::scope::ScopeFlags,
        ) {
        }
        fn visit_arrow_function_expression(
            &mut self,
            _: &oxc_ast::ast::ArrowFunctionExpression<'a>,
        ) {
        }
        fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {}
    }
    let mut found = Returns(false);
    oxc_ast_visit::Visit::visit_statement(&mut found, statement);
    found.0
}

/// Whether `statement` always leaves the statement list holding it (R6-B5): a `throw`, a
/// `return`, a `break` or `continue` whose target is outside it, a block holding one, an `if`
/// whose both branches do (or whose branch a constant takes does: `truthy`, review 10 of lane
/// B, B1), a labeled statement whose body leaves past its label, a `try` whose block does with
/// no `catch` that completes (or whose `finally` does). A conditional abrupt completion (`if
/// (!root) throw …`, the common guard before a `render`) and a loop or `switch` do not: the
/// program is ordinary, its guards hold ([`Module::may_leave`] adds the conditional `return`,
/// `break` and `continue`).
fn abrupt(statement: &Statement<'_>, truthy: &dyn Fn(&Expression<'_>) -> Option<bool>) -> bool {
    fn leaves<'a>(
        statement: &Statement<'a>,
        labels: &mut Vec<&'a str>,
        truthy: &dyn Fn(&Expression<'_>) -> Option<bool>,
    ) -> bool {
        match statement {
            Statement::ThrowStatement(_) | Statement::ReturnStatement(_) => true,
            Statement::BreakStatement(statement) => statement
                .label
                .as_ref()
                .is_none_or(|label| !labels.contains(&label.name.as_str())),
            Statement::ContinueStatement(statement) => statement
                .label
                .as_ref()
                .is_none_or(|label| !labels.contains(&label.name.as_str())),
            Statement::BlockStatement(block) => block
                .body
                .iter()
                .any(|statement| leaves(statement, labels, truthy)),
            Statement::IfStatement(branch) => match truthy(&branch.test) {
                Some(true) => leaves(&branch.consequent, labels, truthy),
                Some(false) => branch
                    .alternate
                    .as_ref()
                    .is_some_and(|alternate| leaves(alternate, labels, truthy)),
                None => {
                    branch
                        .alternate
                        .as_ref()
                        .is_some_and(|alternate| leaves(alternate, labels, truthy))
                        && leaves(&branch.consequent, labels, truthy)
                }
            },
            Statement::LabeledStatement(labeled) => {
                labels.push(labeled.label.name.as_str());
                let leaves = leaves(&labeled.body, labels, truthy);
                labels.pop();
                leaves
            }
            Statement::TryStatement(attempt) => {
                attempt.finalizer.as_ref().is_some_and(|finalizer| {
                    finalizer
                        .body
                        .iter()
                        .any(|statement| leaves(statement, labels, truthy))
                }) || (attempt
                    .block
                    .body
                    .iter()
                    .any(|statement| leaves(statement, labels, truthy))
                    && attempt.handler.as_ref().is_none_or(|handler| {
                        handler
                            .body
                            .body
                            .iter()
                            .any(|statement| leaves(statement, labels, truthy))
                    }))
            }
            _ => false,
        }
    }
    leaves(statement, &mut Vec::new(), truthy)
}
