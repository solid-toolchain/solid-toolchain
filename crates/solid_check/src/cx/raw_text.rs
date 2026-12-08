//! Inserted into text: [`CheckCx::inserted_into_text`], whether a native element never becomes
//! an element of the document in an output mode because its template is inserted where the
//! HTML parser reads the markup as text.
//!
//! Question: is the native element at a span, built in its own template (the whole expression
//! of a JSX container), inserted below an element that a raw text element's content turns into
//! text? Answer: `true` only where the facts below prove it in that mode; `false` is "not
//! proven", never "placed".
//!
//! The shape: `<P>…<E>…{R}…</E>…</P>`, where `P` is an HTML raw text or escapable raw text
//! element (`script`, `style`, `xmp`, `iframe`, `noembed`, `noframes`, `plaintext`, `title`,
//! `textarea`; not `noscript`, whose parse depends on scripting) in the render facts' HTML
//! namespace in that mode (`Render::namespace`: not in foreign content, not in a `select`, and
//! in the server's markup only below a root whose own tag decides it), `E` a native element
//! written in `P`'s content through native elements of the same template (never `P` itself),
//! and `R` a native element written as the whole expression of a container among `E`'s
//! children (through parentheses and TypeScript's wrappers). The element asked about is `R` or
//! a native element written in it. `P` has no spread and no attribute that writes its content.
//!
//! - **The client** (`Mode::Dom`, and a hydrating client's fresh render): the template's markup
//!   is parsed into a `<template>`, where `P`'s content is one text node. The compiled walk to
//!   `E` (`firstChild`/`nextSibling` from the root) reaches that text node or `null`, or throws
//!   on the way; Solid 2.0.4's `insert` places a node only through its parent's
//!   `appendChild`/`insertBefore`/`replaceChild`, which throw on a text node or `null` (a
//!   hydrating `insert` returns before placing anything). So `R` is built, detached, and never
//!   placed by this insert. Nothing else may place it: `R` holds only native elements and text
//!   (no container, component or fragment, no nested template, no `children` attribute, which
//!   the compiler inserts as content), none of which may hand its
//!   nodes to code or run code while detached (`solid_semantic::modes::hands_out`: a `ref`, a
//!   spread, a `use:` directive, an event handler, a custom element or `is`, `innerHTML`).
//!   Premise (ruling U-dom): code outside the module does not mount the nodes it is handed: an
//!   element-claim handler (`registerElementClaim`) receives the new `<a href>`, as for every
//!   element Solid builds.
//! - **The server** (SSR, hydratable SSR, and the markup a hydrating client adopts): `R`'s
//!   markup is written inside `P`'s, which the page's parser reads as text up to the first `</`
//!   and `P`'s tag name. Sealed only where nothing written before the element in `P`'s content
//!   may hold one: before it, in document order from `P`'s start tag, only native elements of
//!   another tag (an element of `P`'s tag ends the text at its end tag) whose attributes are
//!   absent or string literals with no `<` or `&` (a server writes an expression's value
//!   unescaped for `<`), and text with no `&` (JSX text cannot hold a `<`, an entity can). A
//!   container, a component, a fragment or a spread child ends the seal (its markup is not
//!   known), each container after its own template is read.
//!
//! A hydrating client asks both: it renders fresh as the DOM does, and adopts the server's
//! markup.
//!
//! Cost: nothing until asked; on the first ask, one walk of the module, each JSX element
//! entered once and each template held in a raw text element's content scanned once more for
//! its static shape. A query is a hash lookup and one render-fact lookup.

use std::cell::OnceCell;

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement,
    JSXElementName,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_html::namespace::Namespace;
use solid_kernel::Span;
use solid_plan::effective::Mode;

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    /// By the element's span (start, end).
    inserted: OnceCell<FxHashMap<(u32, u32), Found>>,
}

/// A native element of a template inserted into text ([`CheckCx::inserted_into_text`]).
#[derive(Clone, Copy)]
struct Found {
    /// The raw text element (`P`).
    raw: NodeId,
    /// The client never places it: its template is static and hands out nothing.
    client: bool,
    /// The server's markup holds it as text: nothing before it may end `P`'s text.
    server: bool,
}

impl CheckCx<'_, '_> {
    /// Whether the native element at `span` never becomes an element of the document in
    /// `mode` because its template is inserted below an element a raw text element's content
    /// turns into text (see the module documentation). `false` where not proven.
    pub fn inserted_into_text(&self, span: Span, mode: Mode) -> bool {
        let found = self.shared.raw_text.inserted.get_or_init(|| {
            let mut walk = Walk::default();
            walk.visit_program(&self.module.program);
            walk.found
        });
        // TSRX lowers `@if`/`@for` to elements of an empty span: never one of these.
        if span.is_empty() {
            return false;
        }
        let Some(found) = found.get(&(span.start, span.end)) else {
            return false;
        };
        let (client, server) = match mode {
            Mode::Dom => (true, false),
            Mode::DomHydratable => (true, true),
            Mode::Ssr | Mode::SsrHydratable => (false, true),
            Mode::Universal => return false,
        };
        if (client && !found.client) || (server && !found.server) {
            return false;
        }
        self.render()
            .is_some_and(|render| render.namespace(found.raw, mode) == Some(Namespace::Html))
    }
}

/// The tags whose content the HTML parser reads as raw or escapable raw text in the HTML
/// namespace, whatever the scripting flag (`noscript` is left out: with scripting off it holds
/// elements).
const RAW_TEXT: &[&str] = &[
    "script",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "title",
    "textarea",
];

/// The raw text element being walked: its node, its tag, and whether nothing written so far
/// in its content may end its text in the server's markup.
struct Inside {
    raw: NodeId,
    tag: &'static str,
    sealed: bool,
}

#[derive(Default)]
struct Walk {
    found: FxHashMap<(u32, u32), Found>,
    inside: Option<Inside>,
}

/// A native element's tag: a lowercase identifier with no dash (not a component, not a
/// namespaced or custom element).
fn native<'e>(element: &'e JSXElement<'_>) -> Option<&'e str> {
    match &element.opening_element.name {
        JSXElementName::Identifier(name)
            if name.name.starts_with(|c: char| c.is_ascii_lowercase())
                && !name.name.contains('-') =>
        {
            Some(name.name.as_str())
        }
        _ => None,
    }
}

/// The attribute's name without its namespace.
fn local_name<'n>(name: &'n JSXAttributeName<'_>) -> &'n str {
    match name {
        JSXAttributeName::Identifier(name) => name.name.as_str(),
        JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
    }
}

/// Whether the element's attributes leave its content as its JSX children: no spread, no
/// attribute that writes the content.
fn children_are_content(element: &JSXElement<'_>) -> bool {
    element
        .opening_element
        .attributes
        .iter()
        .all(|attribute| match attribute {
            JSXAttributeItem::SpreadAttribute(_) => false,
            JSXAttributeItem::Attribute(attribute) => {
                let name = local_name(&attribute.name);
                ![
                    "innerHTML",
                    "outerHTML",
                    "textContent",
                    "innerText",
                    "children",
                ]
                .iter()
                .any(|content| name.eq_ignore_ascii_case(content))
            }
        })
}

/// Whether the element's start tag, as a server writes it, holds no `<` and no entity: every
/// attribute absent-valued or a string literal without `<` or `&`.
fn plain_start_tag(element: &JSXElement<'_>) -> bool {
    element
        .opening_element
        .attributes
        .iter()
        .all(|attribute| match attribute {
            JSXAttributeItem::SpreadAttribute(_) => false,
            JSXAttributeItem::Attribute(attribute) => match &attribute.value {
                None => true,
                Some(JSXAttributeValue::StringLiteral(literal)) => {
                    let plain = |text: &str| !text.contains(['<', '&']);
                    literal.value.as_str().is_some_and(plain)
                        && literal.raw.is_none_or(|raw| plain(raw.as_str()))
                }
                Some(_) => false,
            },
        })
}

/// Whether the template `root` holds only native elements and text, none of which may hand its
/// nodes to code or run code while detached. A `children` attribute is content the compiler
/// inserts like a JSX child (a `ref` there receives an element whose parent is the template's).
fn static_template(root: &JSXElement<'_>) -> bool {
    let mut pending = vec![root];
    while let Some(element) = pending.pop() {
        solid_kernel::work::tick();
        if native(element).is_none()
            || solid_semantic::modes::hands_out(element)
            || element.opening_element.attributes.iter().any(|attribute| {
                matches!(attribute, JSXAttributeItem::Attribute(attribute)
                    if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "children"))
            })
        {
            return false;
        }
        for child in &element.children {
            match child {
                JSXChild::Element(child) => pending.push(child),
                JSXChild::Text(_) => {}
                _ => return false,
            }
        }
    }
    true
}

impl Walk {
    /// An element outside any raw text element's content.
    fn outside<'a>(&mut self, element: &JSXElement<'a>) {
        let Some(tag) = native(element) else {
            walk::walk_jsx_element(self, element);
            return;
        };
        self.visit_jsx_opening_element(&element.opening_element);
        if let Some(&raw_tag) = RAW_TEXT.iter().find(|&&raw| raw == tag)
            && children_are_content(element)
        {
            self.inside = Some(Inside {
                raw: element.node_id(),
                tag: raw_tag,
                sealed: true,
            });
            self.children(element, None, false);
            self.inside = None;
            return;
        }
        for child in &element.children {
            solid_kernel::work::tick();
            match child {
                JSXChild::Element(child) => self.outside(child),
                child => self.visit_jsx_child(child),
            }
        }
    }

    /// A native element written in the raw text element's content: in a template inserted
    /// there (`template`, whether the client never places it), or in the raw text element's
    /// own template.
    fn inside<'a>(&mut self, element: &JSXElement<'a>, tag: &str, template: Option<bool>) {
        let inside = self.inside.as_mut().expect("in a raw text element");
        if let Some(client) = template
            && !element.span.is_empty()
        {
            self.found.insert(
                (element.span.start, element.span.end),
                Found {
                    raw: inside.raw,
                    client,
                    server: inside.sealed,
                },
            );
        }
        if !plain_start_tag(element) {
            inside.sealed = false;
        }
        let closes = tag.eq_ignore_ascii_case(inside.tag);
        self.generic(|walk| walk.visit_jsx_opening_element(&element.opening_element));
        self.children(element, template, true);
        if closes && let Some(inside) = self.inside.as_mut() {
            inside.sealed = false;
        }
    }

    /// The children of an element in the raw text element's content (`strict`: below it, not
    /// the raw text element itself).
    fn children<'a>(&mut self, element: &JSXElement<'a>, template: Option<bool>, strict: bool) {
        for child in &element.children {
            solid_kernel::work::tick();
            match child {
                JSXChild::Text(text) => {
                    if text.value.contains('&') || text.raw.is_some_and(|raw| raw.contains('&')) {
                        self.unseal();
                    }
                }
                JSXChild::Element(child) => match native(child) {
                    Some(tag) => self.inside(child, tag, template),
                    None => {
                        self.unseal();
                        self.generic(|walk| walk.visit_jsx_element(child));
                    }
                },
                JSXChild::ExpressionContainer(container) => {
                    let inserted = container
                        .expression
                        .as_expression()
                        .map(Expression::get_inner_expression);
                    match inserted {
                        // A template inserted below the raw text element, in its own template.
                        Some(Expression::JSXElement(root))
                            if strict && template.is_none() && native(root).is_some() =>
                        {
                            let client = static_template(root);
                            let tag = native(root).expect("native");
                            self.inside(root, tag, Some(client));
                        }
                        _ => {
                            self.unseal();
                            self.generic(|walk| walk.visit_jsx_child(child));
                        }
                    }
                    self.unseal();
                }
                child => {
                    self.unseal();
                    self.generic(|walk| walk.visit_jsx_child(child));
                }
            }
        }
    }

    fn unseal(&mut self) {
        if let Some(inside) = self.inside.as_mut() {
            inside.sealed = false;
        }
    }

    /// Walks code outside the raw text element's content (an attribute's value, a container's
    /// expression, a component): any JSX there starts outside.
    fn generic(&mut self, visit: impl FnOnce(&mut Self)) {
        let inside = self.inside.take();
        visit(self);
        self.inside = inside;
    }
}

impl<'a> Visit<'a> for Walk {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        // Reached from code: outside any raw text element's content.
        let inside = self.inside.take();
        self.outside(element);
        self.inside = inside;
    }
}
