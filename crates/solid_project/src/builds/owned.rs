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
    /// `render` of `@solidjs/web` with a mount element no constant proves missing.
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
    /// Specifiers whose module is reached some other way than by its names.
    pub opaque: Vec<String>,
    /// The module may load a module no specifier names.
    pub opaque_all: bool,
}

const CONTROL_FLOW: &[(&str, &str)] = &[
    ("solid-js", "Show"),
    ("solid-js", "For"),
    ("solid-js", "Repeat"),
    ("solid-js", "Switch"),
    ("solid-js", "Match"),
    ("solid-js", "Errored"),
    ("solid-js", "Loading"),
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
    /// The roots' callbacks.
    roots: FxHashMap<NodeId, Root>,
    /// Vite replaces `import.meta.env`'s flags in the module (`RenderConfig::vite_env`): `DEV`
    /// true, `PROD` and `SSR` false in the client's development build, the one whose guard
    /// a report stands on.
    vite_env: bool,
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
        let mut previous = start;
        for ancestor in self.nodes.ancestor_ids(start) {
            solid_kernel::work::tick();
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
                                None => return Position::Unowned,
                            }
                        } else {
                            "children"
                        };
                        match self.flow_slot(ancestor, element, slot, from_attribute) {
                            Slot::Renders => {}
                            Slot::Never => return Position::Never,
                            Slot::Unowned => return Position::Unowned,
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
                        return Position::Unowned;
                    }
                }
                AstKind::JSXSpreadAttribute(_)
                | AstKind::Class(_)
                | AstKind::MethodDefinition(_)
                | AstKind::PropertyDefinition(_)
                | AstKind::StaticBlock(_) => return Position::Unowned,
                AstKind::IfStatement(statement) => {
                    let taken = self.truthy(&statement.test);
                    if (taken == Some(false) && statement.consequent.span() == self.span(previous))
                        || (taken == Some(true)
                            && statement
                                .alternate
                                .as_ref()
                                .is_some_and(|alternate| alternate.span() == self.span(previous)))
                    {
                        return Position::Never;
                    }
                }
                AstKind::ConditionalExpression(conditional) => {
                    let taken = self.truthy(&conditional.test);
                    if (taken == Some(false)
                        && conditional.consequent.span() == self.span(previous))
                        || (taken == Some(true)
                            && conditional.alternate.span() == self.span(previous))
                    {
                        return Position::Never;
                    }
                }
                AstKind::LogicalExpression(logical) => {
                    if logical.right.span() == self.span(previous) {
                        let skipped = match logical.operator {
                            oxc_syntax::operator::LogicalOperator::And => {
                                self.truthy(&logical.left) == Some(false)
                            }
                            oxc_syntax::operator::LogicalOperator::Or => {
                                self.truthy(&logical.left) == Some(true)
                            }
                            oxc_syntax::operator::LogicalOperator::Coalesce => {
                                self.nullish(&logical.left) == Some(false)
                            }
                        };
                        if skipped {
                            return Position::Never;
                        }
                    }
                }
                AstKind::WhileStatement(statement) => {
                    if statement.body.span() == self.span(previous)
                        && self.truthy(&statement.test) == Some(false)
                    {
                        return Position::Never;
                    }
                }
                AstKind::ForStatement(statement) => {
                    if statement.body.span() == self.span(previous)
                        && statement
                            .test
                            .as_ref()
                            .is_some_and(|test| self.truthy(test) == Some(false))
                    {
                        return Position::Never;
                    }
                }
                AstKind::ArrowFunctionExpression(_) | AstKind::Function(_) => {
                    if let Some(&index) = self.functions.get(&ancestor) {
                        return Position::Node(index);
                    }
                    if let Some(&root) = self.roots.get(&ancestor) {
                        // A root runs its callback as the `render`/`createRoot` call runs:
                        // owned only where that call itself is (at the module's evaluation, in
                        // another root, in a component's setup). In a cleanup Solid's guard
                        // stands down (`disposalDepth`), in a ref callback too
                        // (`inRefCallback`): twins `rendered in a cleanup`, `rendered in a
                        // ref callback` (`solid_equiv`'s `exported_components`).
                        if root == Root::Throws {
                            return Position::Never;
                        }
                        return match self.position(self.nodes.parent_id(ancestor)) {
                            Position::Module | Position::Root => Position::Root,
                            other => other,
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
                        return Position::Unowned;
                    }
                }
                AstKind::Program(_) => return Position::Module,
                _ => {}
            }
            previous = ancestor;
        }
        Position::Unowned
    }

    fn span(&self, node: NodeId) -> oxc_span::Span {
        self.nodes.kind(node).span()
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
        let JSXElementName::IdentifierReference(name) = &element.opening_element.name else {
            return Slot::Unowned;
        };
        let Some(import) = self.import_of(self.reference_symbol(name)) else {
            return Slot::Unowned;
        };
        if !CONTROL_FLOW.contains(&import) {
            return Slot::Unowned;
        }
        let flow = import.1;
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
        constant(flow, slot).unwrap_or(Slot::Renders)
    }

    /// The `Switch` element whose direct child the `Match` element `node` is.
    fn switch_of(&self, node: NodeId) -> Option<&'a oxc_ast::ast::JSXElement<'a>> {
        let AstKind::JSXElement(parent) = self.nodes.parent_kind(node) else {
            return None;
        };
        let JSXElementName::IdentifierReference(name) = &parent.opening_element.name else {
            return None;
        };
        (self.import_of(self.reference_symbol(name)) == Some(("solid-js", "Switch")))
            .then_some(parent)
    }

    /// The `Match` elements directly in `switch`, in order.
    fn matches_of<'b>(
        &self,
        switch: &'b oxc_ast::ast::JSXElement<'a>,
    ) -> impl Iterator<Item = &'b oxc_ast::ast::JSXElement<'a>> + use<'b, 'a, '_> {
        switch.children.iter().filter_map(move |child| match child {
            oxc_ast::ast::JSXChild::Element(element) => {
                let JSXElementName::IdentifierReference(name) = &element.opening_element.name
                else {
                    return None;
                };
                (self.import_of(self.reference_symbol(name)) == Some(("solid-js", "Match")))
                    .then_some(&**element)
            }
            _ => None,
        })
    }

    /// Whether a `Match` before the `Match` element `node` in its `Switch` has a constant
    /// truthy `when` (the `Switch` selects that one, or one before it).
    fn earlier_match_taken(&self, node: NodeId) -> bool {
        let Some(switch) = self.switch_of(node) else {
            return false;
        };
        let span = self.span(node);
        self.matches_of(switch)
            .take_while(|element| element.span != span)
            .any(|element| self.when(element) == Some(true))
    }

    /// Whether a `Match` of `switch` has a constant truthy `when`.
    fn any_match_taken(&self, switch: &oxc_ast::ast::JSXElement<'a>) -> bool {
        self.matches_of(switch)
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
                oxc_syntax::operator::UnaryOperator::LogicalNot => self
                    .truthy_at(&unary.argument, depth + 1)
                    .map(|value| !value),
                _ => None,
            },
            Expression::Identifier(identifier) => {
                let Some(symbol) = self.reference_symbol(identifier) else {
                    // The global `undefined` (no binding of the module's shadows it).
                    return (identifier.name == "undefined").then_some(false);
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
pub(super) fn read_module(path: &str, text: &str, vite_env: bool) -> Option<Reading> {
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
    // The roots' callbacks.
    let mut roots: FxHashMap<NodeId, (Root, Option<NodeId>)> = FxHashMap::default();
    for node in nodes.iter() {
        solid_kernel::work::tick();
        match node.kind() {
            AstKind::CallExpression(call) => {
                // `hydrate` is none: it reads `globalThis._$HY` before it runs the code, which
                // only a server render's hydration script defines (R5-B5: in a page with
                // none it throws, `C` never runs), and no fact here proves that script and
                // the markup it hydrates.
                let root = if call.arguments.iter().any(Argument::is_spread) {
                    // `render(...args)`: no callback in place, no element known.
                    None
                } else if is_import(&call.callee, &["@solidjs/web"], "render") {
                    Some((Root::Render, Some(node.id())))
                } else if is_import(&call.callee, &["solid-js"], "createRoot") {
                    Some((Root::Created, None))
                } else {
                    None
                };
                if let Some(root) = root
                    && let Some(Argument::ArrowFunctionExpression(arrow)) = call.arguments.first()
                {
                    roots.insert(arrow.node_id.get(), root);
                } else if let Some(root) = root
                    && let Some(Argument::FunctionExpression(function)) = call.arguments.first()
                {
                    roots.insert(function.node_id.get(), root);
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
        roots: FxHashMap::default(),
        vite_env,
    };
    // `render`'s element: missing or a constant falsy one throws before the code runs.
    module.roots = roots
        .into_iter()
        .map(|(callback, (root, call))| {
            let throws = call.is_some_and(|call| {
                let AstKind::CallExpression(call) = module.nodes.kind(call) else {
                    return false;
                };
                call.arguments.get(1).is_none_or(|element| {
                    element
                        .as_expression()
                        .is_some_and(|element| module.truthy(element) == Some(false))
                })
            });
            (callback, if throws { Root::Throws } else { root })
        })
        .collect();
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
        let position = module
            .render_form(node)
            .map_or(Position::Unowned, |form| module.position(form));
        reading.uses.push((target.clone(), position));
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
                        reading.uses.push((target, module.position(element)));
                    }
                    _ => reading.uses.push((target, Position::Unowned)),
                }
            }
            AstKind::StaticMemberExpression(member) => reading.uses.push((
                Target::Import {
                    specifier: specifier.to_owned(),
                    name: member.property.name.to_string(),
                },
                Position::Unowned,
            )),
            AstKind::ExportSpecifier(_) => reading.opaque.push(specifier.to_owned()),
            _ => reading.opaque.push(specifier.to_owned()),
        }
    }
}

/// What [`read_module`] read of a module (by file, path, text and whether Vite's
/// `import.meta.env` flags are attested for it), kept across computations.
pub(super) type ReadingOf<'r> =
    dyn FnMut(FileId, &str, &str, bool) -> Option<std::sync::Arc<Reading>> + 'r;

/// The project's owned components (see the module documentation): by module and the function
/// node's span; and the modules a `lazy` wrapper among them loads as it renders (review 5 of
/// lane B, R5-F2: the client build loads them).
pub(super) fn compute<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    reading_of: &mut ReadingOf<'_>,
    names: &mut dyn FnMut(&str, &str, FileId) -> bool,
    client: &FxHashSet<FileId>,
    vite_env: &FxHashSet<FileId>,
) -> (FxHashSet<(FileId, Span)>, Vec<FileId>) {
    let mut readings: FxHashMap<FileId, std::sync::Arc<Reading>> = FxHashMap::default();
    // Each module's specifiers: the project file each names, `None` for a package's.
    let mut edges: FxHashMap<FileId, FxHashMap<String, Option<FileId>>> = FxHashMap::default();
    for file in graph.files() {
        solid_kernel::work::tick();
        let Some(path) = graph.path(file) else {
            continue;
        };
        if path.split('/').any(|segment| segment == "node_modules")
            || solid_semantic::host::test_module(path)
        {
            continue;
        }
        let Some(reading) = read(graph, facts, path)
            .and_then(|text| reading_of(file, path, &text, vite_env.contains(&file)))
        else {
            return Default::default();
        };
        if reading.opaque_all {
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
            let next = match target {
                GraphTarget::External => None,
                GraphTarget::Unresolved => {
                    if deferred.contains(record.specifier.as_str())
                        || relative_specifier(&record.specifier)
                        || asset(&record.specifier)
                    {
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
                        None
                    } else if names(path, &record.specifier, next) {
                        Some(next)
                    } else {
                        return Default::default();
                    }
                }
            };
            match named.get(&record.specifier) {
                Some(found) if *found != next => return Default::default(),
                _ => {
                    named.insert(record.specifier.clone(), next);
                }
            }
        }
        edges.insert(file, named);
        readings.insert(file, reading);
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
    let mut seen: FxHashSet<FileId> = FxHashSet::default();
    while let Some(file) = opaque.pop() {
        if !seen.insert(file) {
            continue;
        }
        let Some(reading) = readings.get(&file) else {
            continue;
        };
        unowned.extend((0..reading.nodes.len()).map(|index| (file, index)));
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
    for (&file, reading) in &readings {
        for (target, position) in &reading.uses {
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
                            }
                            continue;
                        }
                    }
                }
            };
            match position {
                Position::Unowned => {
                    unowned.insert(component);
                }
                Position::Node(index) => renders.entry((file, *index)).or_default().push(component),
                // A root in a module the client build does not load renders nothing.
                Position::Root if client.contains(&file) => roots.push(component),
                Position::Root => {}
                Position::Module | Position::Never => {}
            }
        }
    }
    // Reached from a root, each step owned.
    let mut owned: FxHashSet<(FileId, usize)> = FxHashSet::default();
    let mut stack: Vec<(FileId, usize)> = roots;
    while let Some(component) = stack.pop() {
        solid_kernel::work::tick();
        if unowned.contains(&component) || !owned.insert(component) {
            continue;
        }
        if let Some(next) = renders.get(&component) {
            stack.extend(next.iter().copied());
        }
    }
    let loaded: Vec<FileId> = owned
        .iter()
        .filter_map(|(file, index)| {
            let specifier = readings.get(file)?.lazy_targets.get(index)?;
            target_file(*file, specifier).ok().flatten()
        })
        .collect();
    let owned = owned
        .into_iter()
        .filter_map(|(file, index)| {
            let reading = readings.get(&file)?;
            (!reading.lazy.contains(&index)).then_some((file, *reading.nodes.get(index)?))
        })
        .collect();
    (owned, loaded)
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
