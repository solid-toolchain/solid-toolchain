//! Where each JSX element of the module is mounted, as far as the module proves it
//! ([`CheckCx::mounted_marks`], review 4 B2): the elements around it up to a mount point, read
//! through the components the module owns, for the marks an ancestor may write on it
//! (`spellcheck`, and `aria-hidden`, `hidden`, `inert`, which hide a subtree:
//! [`solid_semantic::program::flags`]).
//!
//! An element's position is read up its syntax tree to the function whose result it is:
//!
//! - through the JSX elements around it (a native element: the marks it may write,
//!   [`own_marks`]; a control-flow component of Solid's, which inserts its children where it
//!   stands: `Show`, `For`, `Repeat`, `Switch`, `Match`, `Loading`, `Errored`, `Reveal`,
//!   `Hydration`, `NoHydration`, through its children or its `fallback`; a `Switch` places
//!   only the first `Match` whose `when` is proven truthy, every earlier one's proven falsy,
//!   and its `fallback` only where every `Match`'s is proven falsy: review 8 B4), and the
//!   expressions that hand the JSX on as they stand (`( )`, `?:`'s branches, a TypeScript
//!   wrapper, an arrow a JSX child or a `.map` call holds, a `return`; of `&&`, `||` and `??`
//!   only the operand the expression is proven to return: `a && b`'s `b` where `a` is proven
//!   truthy, `a || b`'s and `a ?? b`'s `a`, and their `b` where `a` is proven falsy or nullish;
//!   JSX, an array, an object or a function is always truthy and never nullish: review 8 B4);
//! - to the function: a component the module declares at its top (`function C`, `const C = …`),
//!   or the first argument of Solid's `render` or `hydrate` (`@solidjs/web`), whose second
//!   names a mount point a page holds (`document.getElementById("root")`,
//!   `document.querySelector("#root")`, `document.body`, a `const` bound to one; `document`
//!   for `hydrate`).
//!
//! A component's elements are mounted where every use of it is: it is not exported, is read
//! only as a JSX tag (never handed on as a value), and each of its uses is itself mounted.
//! Anything else (another component around the element, which renders its children where it
//! chooses; JSX kept in a variable, passed as a prop or an argument; an exported component,
//! whose callers another module holds; a cycle) is unknown, and a rule that needs the
//! ancestors is silent. A cross-module chain (an exported component another module renders) is
//! not followed here.

use std::cell::OnceCell;

use oxc_ast::AstKind;
use oxc_ast::ast::{
    Argument, Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement,
    JSXElementName, Program, Statement, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::program::{ProgramScan, attribute_mark, flags};
use solid_semantic::values::{Const, Value};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Mounts>;

/// Solid's control-flow components that insert their children where they stand.
const IN_PLACE: [&str; 10] = [
    "Show",
    "For",
    "Repeat",
    "Switch",
    "Match",
    "Loading",
    "Errored",
    "Reveal",
    "Hydration",
    "NoHydration",
];

/// The HTML elements that always render their children in place, never hiding them (review 7
/// B8): an element below any other (`<dialog>`, `<details>`, `<template>`, `<iframe>`,
/// `<select>`, `<noscript>`, `<video>`'s fallback, a custom element's shadow root without a
/// slot, an SVG or MathML element) is not proven exposed.
const ALWAYS_RENDERS: [&str; 68] = [
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "body",
    "button",
    "caption",
    "cite",
    "code",
    "data",
    "dd",
    "del",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "i",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "main",
    "mark",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "search",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
    "var",
];

/// The attribute names (any case, any `prop:`/`attr:` namespace) that replace an element's
/// children with text or markup: nothing written below it is placed.
const REPLACES_CHILDREN: [&str; 6] = [
    "innerhtml",
    "outerhtml",
    "textcontent",
    "innertext",
    "outertext",
    "children",
];

/// Whether a native element `element` renders its children where they stand, as far as the
/// module proves (review 7 B7, B8): an [`ALWAYS_RENDERS`] tag, every spread closed
/// ([`CheckCx::spreads_closed`]: a component's `{...props}` or a literal `innerHTML` key is
/// not), no attribute that replaces its children ([`REPLACES_CHILDREN`]).
fn renders_children(cx: &CheckCx<'_, '_>, element: &JSXElement<'_>) -> bool {
    let JSXElementName::Identifier(tag) = &element.opening_element.name else {
        return false;
    };
    ALWAYS_RENDERS.contains(&tag.name.as_str())
        && cx.spreads_closed(element, &[])
        && element
            .opening_element
            .attributes
            .iter()
            .all(|item| match item {
                JSXAttributeItem::Attribute(attribute) => {
                    let name = match &attribute.name {
                        JSXAttributeName::Identifier(name) => name.name.as_str(),
                        JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
                    };
                    !REPLACES_CHILDREN
                        .iter()
                        .any(|replaces| replaces.eq_ignore_ascii_case(name))
                }
                JSXAttributeItem::SpreadAttribute(_) => true,
            })
}

/// The function a JSX element is the result of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// A component the module declares at its top.
    Component(SymbolId),
    /// `render`/`hydrate`'s function, mounted at a point a page holds (`true`) or another.
    Mount(bool),
    /// Anything else.
    Unknown,
}

/// Where an element stands: the marks the elements around it up to its owner may write, and
/// the owner.
#[derive(Clone, Copy, Debug)]
struct Position {
    marks: u8,
    owner: Owner,
}

/// The module's elements' positions and its components' uses.
#[derive(Default)]
pub(crate) struct Mounts {
    /// By element span start.
    positions: FxHashMap<u32, Position>,
    /// Each local component's uses as a JSX tag, by where each stands.
    uses: FxHashMap<SymbolId, Vec<Position>>,
    /// The local components declared at the module's top.
    components: FxHashSet<SymbolId>,
    /// The local components read otherwise than as a JSX tag, or exported.
    escapes: FxHashSet<SymbolId>,
}

impl Mounts {
    /// The marks every element around the component's uses up to a mount point may write,
    /// `None` where some use is unknown.
    fn component_marks(&self, symbol: SymbolId, visiting: &mut Vec<SymbolId>) -> Option<u8> {
        if !self.components.contains(&symbol)
            || self.escapes.contains(&symbol)
            || visiting.contains(&symbol)
        {
            return None;
        }
        let uses = self.uses.get(&symbol)?;
        if uses.is_empty() {
            return None;
        }
        visiting.push(symbol);
        let mut marks = 0;
        for position in uses {
            match self.marks(*position, visiting) {
                Some(found) => marks |= found,
                None => {
                    visiting.pop();
                    return None;
                }
            }
        }
        visiting.pop();
        Some(marks)
    }

    fn marks(&self, position: Position, visiting: &mut Vec<SymbolId>) -> Option<u8> {
        let above = match position.owner {
            Owner::Mount(true) => 0,
            Owner::Mount(false) | Owner::Unknown => return None,
            Owner::Component(symbol) => self.component_marks(symbol, visiting)?,
        };
        Some(position.marks | above)
    }
}

impl CheckCx<'_, '_> {
    /// The marks ([`flags::SPELLCHECK`], [`flags::HIDES`]) the elements around `element` up to
    /// the page may write on it, `None` where they are unknown: the module's elements around it
    /// up to a mount point ([`Mounts`]), and what the pages and the program's modules write
    /// (`ProgramScan::marks`). With no root read, unknown.
    pub(crate) fn mounted_marks(&self, element: &JSXElement<'_>) -> Option<u8> {
        self.mounted_marks_at(element.span)
    }

    /// [`CheckCx::mounted_marks`] of the element at `span` (its opening element's will do: the
    /// same start).
    fn mounted_marks_at(&self, span: oxc_span::Span) -> Option<u8> {
        let facts = self.program_facts()?;
        let mounts = self.shared.mounts.get_or_init(|| {
            let mut walk = Walk {
                cx: self,
                scan: facts.scan,
                scoping: &self.facts.scoping,
                stack: Vec::new(),
                mounts: Mounts::default(),
            };
            walk.declare(&self.module.program);
            walk.visit_program(&self.module.program);
            walk.mounts
        });
        let position = *mounts.positions.get(&span.start)?;
        let around = mounts.marks(position, &mut Vec::new())?;
        // JSX no build renders (`false && <div />`: review 7 B7) is placed nowhere.
        if self.dead(span, solid_semantic::host::Build::Client) {
            return None;
        }
        Some(around | facts.marks)
    }

    /// Whether `element` is proven placed in a page ([`CheckCx::mounted_marks`] known: every
    /// element around it up to a mount point renders it in place, its JSX not dead): what a
    /// report base (main) never made on it needs (review 7 B7), whatever marks it has.
    pub(crate) fn placed(&self, span: oxc_span::Span) -> bool {
        self.mounted_marks_at(span).is_some()
    }

    /// Every JSX element of the module [`CheckCx::placed`] proves placed, kept for the module's
    /// host rule ([`crate::Shared::placed`]); only where code outside the elements is known
    /// (`CheckCx::outside_writers`), which every such report needs too.
    pub(crate) fn prime_placed(&self) {
        self.shared.placed.get_or_init(|| {
            let mut placed = FxHashSet::default();
            if self.outside_writers().any() || !self.source().contains('<') {
                return placed;
            }
            struct Elements<'s, 'x, 'y> {
                cx: &'s CheckCx<'x, 'y>,
                placed: &'s mut FxHashSet<u32>,
            }
            impl<'a> Visit<'a> for Elements<'_, '_, '_> {
                fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
                    solid_kernel::work::tick();
                    if self.cx.placed(element.span) {
                        self.placed.insert(element.span.start);
                    }
                    walk::walk_jsx_element(self, element);
                }
            }
            Elements {
                cx: self,
                placed: &mut placed,
            }
            .visit_program(&self.module.program);
            placed
        });
    }

    /// The marks `element` itself may write but its attributes named in `except`: an attribute
    /// that writes one ([`own_marks`]), a spread that may, a `ref` that may run code.
    pub(crate) fn element_marks(&self, element: &JSXElement<'_>, except: &[&str]) -> u8 {
        own_marks(self, element, except)
    }
}

/// Whether an attribute's value leaves a mark unwritten: `false`, `null`, `undefined` (Solid
/// removes the attribute), or for `aria-hidden` the keyword `"false"`.
fn unwritten(cx: &CheckCx<'_, '_>, name: &str, value: Option<&JSXAttributeValue<'_>>) -> bool {
    let Some(value) = value else {
        return false;
    };
    match cx.attribute_value(value) {
        Value::Known(Const::Bool(false) | Const::Null | Const::Undefined) => true,
        Value::Known(Const::String(text)) => {
            name.eq_ignore_ascii_case("aria-hidden") && text.as_ref() == "false"
        }
        _ => false,
    }
}

/// Whether a `style` value may hide its element's subtree: a CSS text or an object the
/// constants know, naming no `display`, `visibility` or `content-visibility` (in any spelling),
/// does not; anything else may (`style={{ display: "none" }}`: no state is exposed below it,
/// and no field there is shown; review 5 B5).
fn style_may_hide(cx: &CheckCx<'_, '_>, value: Option<&JSXAttributeValue<'_>>) -> bool {
    let hides = |text: &str| {
        let text = text.to_ascii_lowercase();
        ["display", "visibility"]
            .iter()
            .any(|property| text.contains(property))
            || text.contains('\\')
    };
    let Some(value) = value else {
        return false;
    };
    if let JSXAttributeValue::ExpressionContainer(container) = value
        && let Some(Expression::ObjectExpression(object)) = container
            .expression
            .as_expression()
            .map(|expression| expression.without_parentheses().get_inner_expression())
    {
        return object.properties.iter().any(|property| match property {
            oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property) => property
                .key
                .static_name()
                .is_none_or(|key| match key.as_js_str().as_str() {
                    Some(key) => hides(key),
                    None => true,
                }),
            _ => true,
        });
    }
    match cx.attribute_value(value) {
        Value::Known(Const::String(text)) => hides(&text),
        Value::Known(Const::Null | Const::Undefined | Const::Bool(false)) => false,
        _ => true,
    }
}

/// The marks a native element may write on its subtree: an attribute that writes one
/// ([`attribute_mark`], `attr:`/`prop:`/`bool:` spellings too) whose value does not leave it
/// unwritten, a spread that may hold one (not closed: `CheckCx::spreads_closed`), a `ref` no
/// fact proves writes nothing (`CheckCx::outside_writers`: code handed the element may write
/// any). A `style` that may hide it ([`style_may_hide`]) hides; a `<fieldset>` that may be
/// `disabled` disables the fields below it, whose spelling is then shown neither way (marked
/// as a `spellcheck` writer; a field in its first `<legend>` is not disabled, and is silent
/// too; review 5 B5).
fn own_marks(cx: &CheckCx<'_, '_>, element: &JSXElement<'_>, except: &[&str]) -> u8 {
    let both = flags::SPELLCHECK | flags::HIDES;
    let mut marks = 0;
    if !cx.spreads_closed(
        element,
        &[
            "spellcheck",
            "aria-hidden",
            "hidden",
            "inert",
            "style",
            "disabled",
        ],
    ) {
        marks |= both;
    }
    let fieldset = matches!(&element.opening_element.name,
        JSXElementName::Identifier(tag) if tag.name.eq_ignore_ascii_case("fieldset"));
    for item in &element.opening_element.attributes {
        let JSXAttributeItem::Attribute(attribute) = item else {
            continue;
        };
        let name = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.as_str(),
            JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
        // A `ref`'s code is the program's: the marks it writes by name are the scan's
        // (`ProgramScan::marks`); by other means, unknown (`CheckCx::outside_writers`).
        if name == "ref" {
            if cx.outside_writers().any() {
                marks |= both;
            }
            continue;
        }
        if except
            .iter()
            .any(|except| except.eq_ignore_ascii_case(name))
        {
            continue;
        }
        let mark = attribute_mark(name);
        if mark != 0 && !unwritten(cx, name, attribute.value.as_ref()) {
            marks |= mark;
        }
        if name.eq_ignore_ascii_case("style")
            && (matches!(&attribute.name, JSXAttributeName::NamespacedName(_))
                || style_may_hide(cx, attribute.value.as_ref()))
        {
            marks |= flags::HIDES;
        }
        if fieldset
            && name.eq_ignore_ascii_case("disabled")
            && !unwritten(cx, name, attribute.value.as_ref())
        {
            marks |= flags::SPELLCHECK;
        }
    }
    marks
}

/// Whether a tag names a native element: a lowercase name with no `.`.
fn native(name: &JSXElementName<'_>) -> bool {
    matches!(name, JSXElementName::Identifier(tag)
        if tag.name.starts_with(|c: char| c.is_ascii_lowercase()))
}

struct Walk<'w, 'c, 'm, 'a> {
    cx: &'w CheckCx<'c, 'm>,
    scan: &'w ProgramScan,
    scoping: &'w Scoping,
    /// The nodes around the current one.
    stack: Vec<AstKind<'a>>,
    mounts: Mounts,
}

impl Walk<'_, '_, '_, '_> {
    /// The module's top-level components and what it exports.
    fn declare(&mut self, program: &Program<'_>) {
        use oxc_ast::ast::{BindingPattern, Declaration, ExportDefaultDeclarationKind};
        let function = |init: &Expression<'_>| {
            matches!(
                init.without_parentheses(),
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
            )
        };
        let declared = |declaration: &Declaration<'_>, exported: bool, mounts: &mut Mounts| {
            let symbols: Vec<SymbolId> = match declaration {
                Declaration::FunctionDeclaration(function) => function
                    .id
                    .as_ref()
                    .and_then(|id| id.symbol_id.get())
                    .into_iter()
                    .collect(),
                Declaration::VariableDeclaration(variables)
                    if variables.kind == VariableDeclarationKind::Const =>
                {
                    variables
                        .declarations
                        .iter()
                        .filter_map(|declarator| match (&declarator.id, &declarator.init) {
                            (BindingPattern::BindingIdentifier(id), Some(init))
                                if function(init) =>
                            {
                                id.symbol_id.get()
                            }
                            _ => None,
                        })
                        .collect()
                }
                _ => Vec::new(),
            };
            for symbol in symbols {
                mounts.components.insert(symbol);
                if exported {
                    mounts.escapes.insert(symbol);
                }
            }
        };
        for statement in &program.body {
            match statement {
                Statement::ExportDeclaration(export) => {
                    declared(&export.declaration, true, &mut self.mounts);
                }
                Statement::ExportDefaultDeclaration(export) => {
                    if let ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                        &export.declaration
                        && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
                    {
                        self.mounts.components.insert(symbol);
                        self.mounts.escapes.insert(symbol);
                    }
                }
                statement => {
                    if let Some(declaration) = statement.as_declaration() {
                        declared(declaration, false, &mut self.mounts);
                    }
                }
            }
        }
    }

    /// Whether `expression` names a mount point a page holds: `document.body`,
    /// `document.getElementById("id")` or `document.querySelector("#id")` for an id a page's
    /// element carries, a `const` bound to one; with `whole` (`hydrate`), `document` too.
    fn mount_point(&self, expression: &Expression<'_>, whole: bool, depth: usize) -> bool {
        let expression = expression.without_parentheses().get_inner_expression();
        let document = |expression: &Expression<'_>| {
            matches!(expression.without_parentheses(), Expression::Identifier(identifier)
                if identifier.name == "document" && self.unbound(identifier))
        };
        match expression {
            Expression::Identifier(_) if whole && document(expression) => true,
            Expression::StaticMemberExpression(member) => {
                member.property.name == "body" && document(&member.object)
            }
            Expression::CallExpression(call) => {
                let Some(member) = call.callee.as_member_expression() else {
                    return false;
                };
                let Some(method) = member.static_property_name() else {
                    return false;
                };
                let id = match call.arguments.as_slice() {
                    [Argument::StringLiteral(literal)] => literal.value.display().to_string(),
                    _ => return false,
                };
                document(member.object())
                    && match method.as_str() {
                        Some("getElementById") => self.scan.page_id(&id),
                        Some("querySelector") => id.strip_prefix('#').is_some_and(|id| {
                            !id.is_empty()
                                && id.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
                                })
                                && self.scan.page_id(id)
                        }),
                        _ => false,
                    }
            }
            Expression::Identifier(identifier) if depth == 0 => {
                // A `const` bound to one, never written.
                let Some(symbol) = identifier
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                else {
                    return false;
                };
                self.scoping
                    .get_resolved_references(symbol)
                    .all(|reference| !reference.is_write())
                    && self.const_init(symbol, |init| self.mount_point(init, whole, depth + 1))
            }
            _ => false,
        }
    }

    /// Whether the initializer of the top-level `const` binding `symbol` answers `test`.
    fn const_init(&self, symbol: SymbolId, test: impl Fn(&Expression<'_>) -> bool) -> bool {
        use oxc_ast::ast::BindingPattern;
        self.cx.module.program.body.iter().any(|statement| {
            let Statement::VariableDeclaration(variables) = statement else {
                return false;
            };
            variables.kind == VariableDeclarationKind::Const
                && variables.declarations.iter().any(|declarator| {
                    match (&declarator.id, &declarator.init) {
                        (BindingPattern::BindingIdentifier(id), Some(init))
                            if id.symbol_id.get() == Some(symbol) =>
                        {
                            test(init)
                        }
                        _ => false,
                    }
                })
        })
    }

    /// Whether `expression` is proven an array: an array literal, `Array.from`/`Array.of`,
    /// `Object.keys`/`values`/`entries` (the globals unbound), a top-level `const` bound to one.
    fn array(&self, expression: &Expression<'_>, depth: usize) -> bool {
        match expression.without_parentheses().get_inner_expression() {
            Expression::ArrayExpression(_) => true,
            Expression::CallExpression(call) => {
                let Some(member) = call.callee.as_member_expression() else {
                    return false;
                };
                let Expression::Identifier(object) = member.object().without_parentheses() else {
                    return false;
                };
                let method = member.static_property_name();
                let method = method.as_ref().and_then(|name| name.as_str());
                self.unbound(object)
                    && match object.name.as_str() {
                        "Array" => matches!(method, Some("from" | "of")),
                        "Object" => matches!(method, Some("keys" | "values" | "entries")),
                        _ => false,
                    }
            }
            Expression::Identifier(identifier) if depth == 0 => self
                .symbol(identifier)
                .is_some_and(|symbol| self.const_init(symbol, |init| self.array(init, depth + 1))),
            _ => false,
        }
    }

    fn unbound(&self, identifier: &oxc_ast::ast::IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .is_none_or(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
    }

    fn symbol(&self, identifier: &oxc_ast::ast::IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// Whether `expression` is proven truthy (`Some(true)`) or falsy (`Some(false)`): an
    /// object it creates (JSX, an array, an object, a function, a class, `new`) is truthy;
    /// else the constants' value ([`CheckCx::value`]), every candidate agreeing.
    fn truthy(&self, expression: &Expression<'_>) -> Option<bool> {
        if creates_object(expression) {
            return Some(true);
        }
        self.cx
            .value(expression.without_parentheses().get_inner_expression())
            .truthy()
    }

    /// Whether `expression` is proven nullish (`Some(true)`) or not (`Some(false)`), as
    /// [`Walk::truthy`] reads it.
    fn nullish(&self, expression: &Expression<'_>) -> Option<bool> {
        if creates_object(expression) {
            return Some(false);
        }
        let value = self
            .cx
            .value(expression.without_parentheses().get_inner_expression());
        let candidates = value.candidates()?;
        let first = candidates.first()?.nullish();
        candidates
            .iter()
            .all(|value| value.nullish() == first)
            .then_some(first)
    }

    /// Whether a `Match`'s `when` is proven truthy or falsy (no `when`: `undefined`).
    fn when(&self, element: &JSXElement<'_>) -> Option<bool> {
        let when = element
            .opening_element
            .attributes
            .iter()
            .find_map(|item| match item {
                JSXAttributeItem::Attribute(attribute)
                    if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "when") =>
                {
                    Some(attribute)
                }
                _ => None,
            });
        // A spread may hold `when` too.
        if element
            .opening_element
            .attributes
            .iter()
            .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)))
        {
            return None;
        }
        let Some(when) = when else {
            return Some(false);
        };
        match &when.value {
            None => Some(true),
            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                self.truthy(container.expression.as_expression()?)
            }
            Some(value) => self.cx.attribute_value(value).truthy(),
        }
    }

    /// Which of a `Switch`'s children it renders, as far as proven: `Some(Some(span))` the
    /// first `Match` whose `when` is proven truthy, every earlier one's proven falsy;
    /// `Some(None)` none (every `Match`'s proven falsy: the `fallback`); `None` not proven
    /// (another child than a `Match`, a `when` not proven).
    fn switch_choice(&self, switch: &JSXElement<'_>) -> Option<Option<oxc_span::Span>> {
        for child in &switch.children {
            match child {
                oxc_ast::ast::JSXChild::Text(text) if text.value.trim().is_empty() => {}
                oxc_ast::ast::JSXChild::Element(element)
                    if self.solid_tag(&element.opening_element.name, "Match") =>
                {
                    if self.when(element)? {
                        return Some(Some(element.span));
                    }
                }
                _ => return None,
            }
        }
        Some(None)
    }

    /// Whether a JSX tag names Solid's component `known`.
    fn solid_tag(&self, name: &JSXElementName<'_>, known: &str) -> bool {
        let JSXElementName::IdentifierReference(identifier) = name else {
            return false;
        };
        self.symbol(identifier)
            .is_some_and(|symbol| self.cx.imports().is_solid(symbol, known))
    }

    /// Whether `element` is one of Solid's control-flow components that insert their children
    /// in place ([`IN_PLACE`]), with no spread (which may set its `when`, `each`, `children`
    /// or `fallback`: review 8 lead).
    fn in_place_closed(&self, element: &JSXElement<'_>) -> bool {
        self.in_place(&element.opening_element.name)
            && !element
                .opening_element
                .attributes
                .iter()
                .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)))
    }

    /// Whether `expression` is proven an empty array (`[]`, `Array.of()`, `Array.from([])`, a
    /// top-level `const` bound to one): its `.map` callback never runs.
    fn empty_array(&self, expression: &Expression<'_>, depth: usize) -> bool {
        match expression.without_parentheses().get_inner_expression() {
            Expression::ArrayExpression(array) => array.elements.is_empty(),
            Expression::CallExpression(call) => {
                let Some(member) = call.callee.as_member_expression() else {
                    return false;
                };
                let Expression::Identifier(object) = member.object().without_parentheses() else {
                    return false;
                };
                let method = member.static_property_name();
                let method = method.as_ref().and_then(|name| name.as_str());
                self.unbound(object)
                    && object.name == "Array"
                    && match method {
                        Some("of") => call.arguments.is_empty(),
                        Some("from") => {
                            call.arguments.len() == 1
                                && call.arguments[0]
                                    .as_expression()
                                    .is_some_and(|first| self.empty_array(first, depth))
                        }
                        _ => false,
                    }
            }
            Expression::Identifier(identifier) if depth == 0 => {
                self.symbol(identifier).is_some_and(|symbol| {
                    self.const_init(symbol, |init| self.empty_array(init, depth + 1))
                })
            }
            _ => false,
        }
    }

    /// Whether a JSX tag names one of Solid's control-flow components that insert their
    /// children in place ([`IN_PLACE`]).
    fn in_place(&self, name: &JSXElementName<'_>) -> bool {
        let JSXElementName::IdentifierReference(identifier) = name else {
            return false;
        };
        self.symbol(identifier).is_some_and(|symbol| {
            IN_PLACE
                .iter()
                .any(|known| self.cx.imports().is_solid(symbol, known))
        })
    }

    /// The position of a JSX element (or fragment) at `span`, read up the stack (its own node
    /// not on it).
    fn position(&self, span: oxc_span::Span) -> Position {
        let unknown = Position {
            marks: 0,
            owner: Owner::Unknown,
        };
        let mut marks = 0;
        let mut child = span;
        for (index, kind) in self.stack.iter().enumerate().rev() {
            match kind {
                AstKind::JSXElement(parent) => {
                    // A `Match` renders its children only as the `Switch` around it chooses it
                    // (its own position, below), never on its own.
                    let child_is_match = parent.children.iter().any(|item| {
                        matches!(item, oxc_ast::ast::JSXChild::Element(element)
                            if element.span == child
                                && self.solid_tag(&element.opening_element.name, "Match"))
                    });
                    if native(&parent.opening_element.name) {
                        if !renders_children(self.cx, parent) || child_is_match {
                            return unknown;
                        }
                        marks |= own_marks(self.cx, parent, &[]);
                    } else if self.solid_tag(&parent.opening_element.name, "Switch")
                        && self.in_place_closed(parent)
                    {
                        // Only the `Match` it is proven to choose.
                        if !child_is_match || self.switch_choice(parent) != Some(Some(child)) {
                            return unknown;
                        }
                    } else if !self.in_place_closed(parent) || child_is_match {
                        return unknown;
                    }
                    // The parent's own position, already found (pre-order).
                    let Some(above) = self.mounts.positions.get(&parent.span.start) else {
                        return unknown;
                    };
                    return Position {
                        marks: marks | above.marks,
                        owner: above.owner,
                    };
                }
                AstKind::JSXAttribute(attribute) => {
                    // A control-flow component's `fallback` renders in its place.
                    let fallback = matches!(&attribute.name,
                        JSXAttributeName::Identifier(name) if name.name == "fallback");
                    let owner = self.stack[..index]
                        .iter()
                        .rev()
                        .find_map(|kind| match kind {
                            AstKind::JSXElement(element) => Some(*element),
                            _ => None,
                        });
                    if !(fallback && owner.is_some_and(|owner| self.in_place_closed(owner))) {
                        return unknown;
                    }
                    // A `Switch`'s `fallback`: only where it is proven to match nothing.
                    if let Some(owner) = owner
                        && self.solid_tag(&owner.opening_element.name, "Switch")
                        && self.switch_choice(owner) != Some(None)
                    {
                        return unknown;
                    }
                }
                AstKind::JSXOpeningElement(_)
                | AstKind::JSXFragment(_)
                | AstKind::JSXExpressionContainer(_)
                | AstKind::ParenthesizedExpression(_)
                | AstKind::TSAsExpression(_)
                | AstKind::TSSatisfiesExpression(_)
                | AstKind::TSNonNullExpression(_)
                | AstKind::ReturnStatement(_)
                | AstKind::BlockStatement(_)
                | AstKind::FunctionBody(_) => {}
                AstKind::IfStatement(statement) => {
                    if statement.test.span().contains_inclusive(child) {
                        return unknown;
                    }
                }
                AstKind::ConditionalExpression(conditional) => {
                    if conditional.test.span().contains_inclusive(child) {
                        return unknown;
                    }
                }
                AstKind::LogicalExpression(logical) => {
                    use oxc_syntax::operator::LogicalOperator;
                    let left = logical.left.span().contains_inclusive(child);
                    let returned = match logical.operator {
                        LogicalOperator::And => !left && self.truthy(&logical.left) == Some(true),
                        LogicalOperator::Or => left || self.truthy(&logical.left) == Some(false),
                        LogicalOperator::Coalesce => {
                            left || self.nullish(&logical.left) == Some(true)
                        }
                    };
                    if !returned {
                        return unknown;
                    }
                }
                AstKind::CallExpression(call) => {
                    // `items.map((item) => <li />)` as a child: the callback's result is
                    // inserted where the call stands.
                    // Only an array's: another object's `map` may drop what its callback
                    // returns (review 7 B8).
                    let mapped = call.callee.as_member_expression().is_some_and(|member| {
                        member
                            .static_property_name()
                            .is_some_and(|name| matches!(name.as_str(), Some("map" | "flatMap")))
                            && self.array(member.object(), 0)
                            && !self.empty_array(member.object(), 0)
                    }) && call
                        .arguments
                        .first()
                        .is_some_and(|first| first.span().contains_inclusive(child));
                    if !mapped {
                        return unknown;
                    }
                }
                AstKind::ArrowFunctionExpression(_) | AstKind::Function(_) => {
                    let function_span = kind.span();
                    match self.stack.get(index.wrapping_sub(1)) {
                        // A JSX child or a `.map` callback: read on up.
                        Some(AstKind::JSXExpressionContainer(_) | AstKind::CallExpression(_)) => {
                            if let Some(AstKind::CallExpression(call)) = self.stack.get(index - 1)
                                && let Some(owner) = self.mount_owner(call, function_span)
                            {
                                return Position { marks, owner };
                            }
                        }
                        Some(AstKind::Program(_)) => {
                            // `function C() {}` at the top.
                            if let AstKind::Function(function) = kind
                                && let Some(symbol) =
                                    function.id.as_ref().and_then(|id| id.symbol_id.get())
                            {
                                return Position {
                                    marks,
                                    owner: Owner::Component(symbol),
                                };
                            }
                            return unknown;
                        }
                        Some(
                            AstKind::ExportDeclaration(_) | AstKind::ExportDefaultDeclaration(_),
                        ) => {
                            if let AstKind::Function(function) = kind
                                && let Some(symbol) =
                                    function.id.as_ref().and_then(|id| id.symbol_id.get())
                            {
                                return Position {
                                    marks,
                                    owner: Owner::Component(symbol),
                                };
                            }
                            return unknown;
                        }
                        Some(AstKind::VariableDeclarator(declarator)) => {
                            let top = matches!(
                                self.stack.get(index.wrapping_sub(2)),
                                Some(AstKind::VariableDeclaration(variables))
                                    if variables.kind == VariableDeclarationKind::Const
                            ) && matches!(
                                self.stack.get(index.wrapping_sub(3)),
                                Some(AstKind::Program(_) | AstKind::ExportDeclaration(_))
                            );
                            let symbol = match &declarator.id {
                                oxc_ast::ast::BindingPattern::BindingIdentifier(id) => {
                                    id.symbol_id.get()
                                }
                                _ => None,
                            };
                            return match (top, symbol) {
                                (true, Some(symbol)) => Position {
                                    marks,
                                    owner: Owner::Component(symbol),
                                },
                                _ => unknown,
                            };
                        }
                        _ => return unknown,
                    }
                }
                _ => return unknown,
            }
            child = kind.span();
        }
        unknown
    }

    /// `render(() => …, mount)`/`hydrate(() => …, mount)` of `@solidjs/web`, with the
    /// function at `function`: its owner.
    fn mount_owner(
        &self,
        call: &oxc_ast::ast::CallExpression<'_>,
        function: oxc_span::Span,
    ) -> Option<Owner> {
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return None;
        };
        let symbol = self.symbol(callee)?;
        let imports = self.cx.imports();
        let whole = if imports.is_solid(symbol, "render") {
            false
        } else if imports.is_solid(symbol, "hydrate") {
            true
        } else {
            return None;
        };
        if call.arguments.first().map(|first| first.span()) != Some(function) {
            return Some(Owner::Unknown);
        }
        let mount = call.arguments.get(1).and_then(Argument::as_expression);
        Some(Owner::Mount(
            mount.is_some_and(|mount| self.mount_point(mount, whole, 0)),
        ))
    }
}

use oxc_span::GetSpan;

/// Whether `expression` creates an object (always truthy, never nullish): JSX, an array or
/// object literal, a function, a class, `new`.
fn creates_object(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses().get_inner_expression(),
        Expression::JSXElement(_)
            | Expression::JSXFragment(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::ClassExpression(_)
            | Expression::NewExpression(_)
    )
}

impl crate::Shared {
    /// [`CheckCx::placed`] for a host's rule that has no facts of the module (`solid_project`'s
    /// no-accessor-as-prop): the primed answer ([`CheckCx::prime_placed`]), else `false`.
    pub fn placed(&self, start: u32) -> bool {
        self.placed
            .get()
            .is_some_and(|placed| placed.contains(&start))
    }
}

impl<'a> Visit<'a> for Walk<'_, '_, '_, 'a> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.stack.push(kind);
    }

    fn leave_node(&mut self, _: AstKind<'a>) {
        self.stack.pop();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let position = self.position(element.span);
        self.mounts.positions.insert(element.span.start, position);
        // A local component used as a tag: one use, where the element stands.
        if let JSXElementName::IdentifierReference(identifier) = &element.opening_element.name
            && let Some(symbol) = self.symbol(identifier)
            && self.mounts.components.contains(&symbol)
        {
            self.mounts.uses.entry(symbol).or_default().push(position);
        }
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_fragment(&mut self, fragment: &oxc_ast::ast::JSXFragment<'a>) {
        // A fragment stands where its parent places it: recorded as an element would be.
        let position = self.position(fragment.span);
        self.mounts.positions.insert(fragment.span.start, position);
        walk::walk_jsx_fragment(self, fragment);
    }

    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        // A component read as a value (handed on, called, exported by name): its uses are
        // unknown. A JSX tag is a `JSXElementName`, never this reference's parent kind here.
        if let Some(symbol) = self.symbol(identifier)
            && self.mounts.components.contains(&symbol)
            && !matches!(
                self.stack.last(),
                Some(AstKind::JSXOpeningElement(_) | AstKind::JSXClosingElement(_))
            )
        {
            self.mounts.escapes.insert(symbol);
        }
    }

    fn visit_export_specifier(&mut self, specifier: &oxc_ast::ast::ExportSpecifier<'a>) {
        if let oxc_ast::ast::ModuleExportName::IdentifierReference(identifier) = &specifier.local
            && let Some(symbol) = self.symbol(identifier)
        {
            self.mounts.escapes.insert(symbol);
        }
        walk::walk_export_specifier(self, specifier);
    }

    fn visit_export_default_declaration(
        &mut self,
        declaration: &oxc_ast::ast::ExportDefaultDeclaration<'a>,
    ) {
        if let Some(Expression::Identifier(identifier)) = declaration.declaration.as_expression()
            && let Some(symbol) = self.symbol(identifier)
        {
            self.mounts.escapes.insert(symbol);
        }
        walk::walk_export_default_declaration(self, declaration);
    }
}
