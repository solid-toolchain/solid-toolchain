//! Inserted into text: [`CheckCx::inserted_into_text`], whether a native element never becomes
//! an element of the document in an output mode because its template is inserted where the
//! HTML parser reads the markup as text, or is written after a `<plaintext>` start tag; and
//! [`CheckCx::rendered_into_text`], the same for the template a component's render site
//! inserts there.
//!
//! Question: is the native element at a span, built in its own template, inserted below an
//! element that a raw text element's content turns into text? Answer: `true` only where the
//! facts below prove it in that mode; `false` is "not proven", never "placed".
//!
//! The shape: `<P>…<E>…{R}…</E>…</P>`, where `P` is an HTML raw text or escapable raw text
//! element (`script`, `style`, `xmp`, `iframe`, `noembed`, `noframes`, `plaintext`, `title`,
//! `textarea`; not `noscript`, whose parse depends on scripting) in the render facts' HTML
//! namespace in that mode (`Render::namespace`: not in foreign content, not in a `select`, and
//! in the server's markup only below a root whose own tag decides it), `E` a native element
//! written in `P`'s content through native elements of the same template (never `P` itself),
//! and `R` a native element written in the container where its value reaches only the insert
//! (#367): the whole expression, through parentheses and TypeScript's wrappers, an array
//! literal's elements (not a spread's), a logical expression's operands and a conditional's
//! branches (its test is code that inserts nothing). The element asked about is `R` or a
//! native element written in it. `P` has no spread and no attribute that writes its content.
//!
//! - **The client** (`Mode::Dom`, and a hydrating client's fresh render): the template's markup
//!   is parsed into a `<template>`, where `P`'s content is one text node. The compiled walk to
//!   `E` (`firstChild`/`nextSibling` from the root) reaches that text node or `null`, or throws
//!   on the way; Solid 2.0.4's `insert` places a node only through its parent's
//!   `appendChild`/`insertBefore`/`replaceChild` (an array's through `reconcileArrays`'
//!   `insertBefore`; a marker's placeholder through `insertBefore` first), which throw on a
//!   text node or `null` (a hydrating `insert` returns before placing anything). So `R` is
//!   built, detached, and never placed by this insert; its value reaches nothing else.
//!   Nothing else may place it: `R` holds only native elements and text (no container,
//!   component or fragment, no nested template, no `children` attribute, which the compiler
//!   inserts as content), none of which may hand its nodes to code or run code while detached
//!   (`solid_semantic::modes::hands_out`: a `ref`, a spread, a `use:` directive, an event
//!   handler, a custom element or `is`, `innerHTML`). Premise (ruling U-dom): code outside the
//!   module does not mount the nodes it is handed: an element-claim handler
//!   (`registerElementClaim`) receives the new `<a href>`, as for every element Solid builds.
//! - **The server** (SSR, hydratable SSR, and the markup a hydrating client adopts): `R`'s
//!   markup is written inside `P`'s, which the page's parser reads as text up to the first `</`
//!   and `P`'s tag name (`<plaintext>`'s to the end: nothing ends it). Sealed only where
//!   nothing written before the element in `P`'s content may hold one: before it, in document
//!   order from `P`'s start tag, only native elements of another tag (an element of `P`'s tag
//!   ends the text at its end tag) whose attributes are absent, string literals with no `<` or
//!   `&`, or a literal both compilers write escaped (#367: a string, a number or a template
//!   with no substitution, through parentheses and TypeScript's wrappers, under a plain name
//!   written as an attribute: folded escaped, `title="&lt;/title>"`, or `escape(v, true)`,
//!   `ssrClassName`, `ssrStyle` at run time; not a concatenation or a template with
//!   substitutions, whose literal parts are written as they are, nor a content attribute, an
//!   event handler's name or a `textarea`'s `value`), text with no `&` (JSX text cannot hold a
//!   `<`, an entity can), and a container whose whole value is such a literal (written escaped,
//!   except directly in a `<script>` or a `<style>`, wherever that element is: raw text, as it
//!   is, `<title><b><script></title></script>`). Any other container, a component, a fragment
//!   or a spread child ends the seal (its markup is not known), each container after its own
//!   templates are read (a literal among its values written escaped as a whole container's).
//!
//! Also (#367):
//!
//! - **The walk throws** (in `P` itself): a container directly in `P`'s content after two native
//!   elements and before one. The compiler walks to the insert's marker (a node after the
//!   container, at a position of at least two) by `firstChild` then `nextSibling`, which in
//!   `P`'s single text node reads `nextSibling` of `null` and throws before the insert's value
//!   is evaluated: nothing in the container runs, whatever it is. With one element before, the
//!   marker is `null` and the insert appends a real element; with none after, there is no
//!   marker: both reported.
//! - **After a `<plaintext>`**: an HTML `<plaintext>` (no spread, no content attribute, of the
//!   HTML namespace in that mode) turns the rest of its own template's markup into text, in
//!   the client's parse of the template and in the server's markup. A native element written
//!   after its start tag in the same template (through native elements: not in a component's
//!   children, a fragment's sibling or a container's template) is no element in any build,
//!   whatever its attributes (its walk reads `null`); a template inserted below one is treated
//!   as below `E` above. A container in an element before it (an ancestor) inserts into a real
//!   element: not claimed. Unobservable in the server modes today: the render facts read a
//!   module with a `<plaintext>` as raw server HTML.
//! - **A component's result** ([`CheckCx::rendered_into_text`]): a component element written
//!   where a template's container would be claimed above (below `E`, or where the walk throws)
//!   is recorded with the seal before it. Its function's result is placed nowhere else when
//!   the function returns that element's template as all it does
//!   ([`CheckCx::returned_alone`]) and the template is static as `R` above; the result then
//!   reaches only the insert, which throws (or never runs). Its markup on the server is the
//!   template's, from its root's start tag.
//!
//! A hydrating client asks both: it renders fresh as the DOM does, and adopts the server's
//! markup.
//!
//! Not claimed (#367, documented miss): a component or insert whose markup ends `P`'s text
//! before a root the server's markup does not decide (proving a component's markup holds
//! `</P` needs a fact on its output); it would add reports, another PR's tier.
//!
//! Cost: nothing until asked; on the first ask, one walk of the module, each JSX element
//! entered once, each template held in a raw text element's content scanned once more for its
//! static shape, and each child list of a raw text element scanned once more for its last
//! element. A query is a hash lookup and one render-fact lookup.

use std::cell::OnceCell;

use oxc_ast::ast::{
    ArrayExpressionElement, Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue,
    JSXChild, JSXElement, JSXElementName,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_html::namespace::Namespace;
use solid_kernel::Span;
use solid_plan::effective::Mode;

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    walked: OnceCell<Walked>,
}

/// The module's answers, from one walk.
#[derive(Default)]
struct Walked {
    /// Native elements, by span (start, end).
    found: FxHashMap<(u32, u32), Found>,
    /// Component elements whose result is inserted into text, by span: `client` says the
    /// insert of the result throws (or never runs) on the client.
    sites: FxHashMap<(u32, u32), Found>,
    /// The roots of templates outside raw text that hold only native elements and text, none
    /// of which may hand out its nodes ([`static_template`]'s shape), by span.
    fixed: FxHashSet<(u32, u32)>,
}

/// A native element of a template inserted into text ([`CheckCx::inserted_into_text`]).
#[derive(Clone, Copy)]
struct Found {
    /// The raw text element (`P`), or the `<plaintext>` the element is written after.
    raw: NodeId,
    /// The client never places it: its template is static and hands out nothing, or its
    /// insert never runs.
    client: bool,
    /// The server's markup holds it as text: nothing before it may end `P`'s text.
    server: bool,
}

impl CheckCx<'_, '_> {
    fn raw_text_walked(&self) -> &Walked {
        self.shared.raw_text.walked.get_or_init(|| {
            let mut walk = Walk::default();
            walk.visit_program(&self.module.program);
            walk.walked
        })
    }

    /// Whether the native element at `span` never becomes an element of the document in
    /// `mode` because its template is inserted below an element a raw text element's content
    /// turns into text, or is written after a `<plaintext>` start tag (see the module
    /// documentation). `false` where not proven.
    pub fn inserted_into_text(&self, span: Span, mode: Mode) -> bool {
        // TSRX lowers `@if`/`@for` to elements of an empty span: never one of these.
        if span.is_empty() {
            return false;
        }
        self.raw_text_walked()
            .found
            .get(&(span.start, span.end))
            .is_some_and(|found| self.text_in(found, mode))
    }

    /// Whether the native element at `element` never becomes an element of the document in
    /// `mode` where the component element at `site` renders the function starting at
    /// `function`: the function returns that element's template as all it does
    /// ([`CheckCx::returned_alone`]), a template of native elements and text that hands out no
    /// node, and the site's result is inserted where [`CheckCx::inserted_into_text`] says a
    /// template's would be (see the module documentation). `false` where not proven.
    pub fn rendered_into_text(&self, site: Span, function: u32, element: Span, mode: Mode) -> bool {
        if site.is_empty() || element.is_empty() {
            return false;
        }
        let walked = self.raw_text_walked();
        walked.fixed.contains(&(element.start, element.end))
            && self.returned_alone(function) == Some(element)
            && walked
                .sites
                .get(&(site.start, site.end))
                .is_some_and(|found| self.text_in(found, mode))
    }

    fn text_in(&self, found: &Found, mode: Mode) -> bool {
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

/// The names a server writes as content, not as an attribute's escaped value.
const CONTENT: &[&str] = &[
    "innerHTML",
    "outerHTML",
    "textContent",
    "innerText",
    "children",
];

/// The raw text element being walked: its node, its tag, and whether nothing written so far
/// in its content may end its text in the server's markup.
struct Inside {
    raw: NodeId,
    tag: &'static str,
    sealed: bool,
}

impl Inside {
    /// Something written here may end the text: nothing ends `<plaintext>`'s.
    fn unseal(&mut self) {
        if self.tag != "plaintext" {
            self.sealed = false;
        }
    }
}

/// Where a native element of a raw text element's content is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum In {
    /// In the raw text element's own template, below it: no element in any build (the render
    /// facts' namespace says so already).
    Own,
    /// In `<plaintext>`'s own template after its start tag, outside it: text in every build.
    After,
    /// In a template inserted there; `client`: the client never places it.
    Inserted { client: bool },
}

impl In {
    /// The raw text element's own template (where an insert's parent is its text node).
    fn own(self) -> bool {
        matches!(self, In::Own | In::After)
    }
}

#[derive(Default)]
struct Walk {
    walked: Walked,
    inside: Option<Inside>,
    /// In the template being walked outside raw text, the HTML-candidate `<plaintext>` whose
    /// start tag is behind.
    plaintext: Option<NodeId>,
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
                !CONTENT
                    .iter()
                    .any(|content| name.eq_ignore_ascii_case(content))
            }
        })
}

/// Whether a server writes the expression's value with every `<` escaped wherever the
/// compiler puts it as an attribute's value, or as content below an element of a raw text
/// element's content: a string, a number or a template with no substitution, through
/// parentheses and TypeScript's wrappers. Both compilers fold such a value into the template
/// escaped (`title="&lt;/title>"`), or escape it at run time (`escape(v, true)`, `escape(v)`,
/// `ssrClassName`, `ssrStyle`). Not a concatenation or a template with substitutions: the
/// compilers escape only their run-time parts, and write the rest as it is.
fn escaped_literal(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::StringLiteral(_) | Expression::NumericLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
}

/// Whether the element's start tag, as a server writes it, holds no `<` and no entity that a
/// parser reads as one: every attribute absent-valued, a string literal without `<` or `&`, or
/// a literal the server escapes ([`escaped_literal`]) under a plain name it writes as an
/// attribute (no namespace, no content name, no event handler, not a `textarea`'s `value`).
fn plain_start_tag(element: &JSXElement<'_>) -> bool {
    let textarea = native(element).is_some_and(|tag| tag.eq_ignore_ascii_case("textarea"));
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
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        return false;
                    };
                    let name = name.name.as_str();
                    !CONTENT
                        .iter()
                        .any(|content| name.eq_ignore_ascii_case(content))
                        && !name
                            .get(..2)
                            .is_some_and(|on| on.eq_ignore_ascii_case("on"))
                        && !(textarea && name.eq_ignore_ascii_case("value"))
                        && container
                            .expression
                            .as_expression()
                            .is_some_and(escaped_literal)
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
            || children_attribute(element)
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

/// Whether the element has a plain `children` attribute: content the compiler inserts like a
/// JSX child.
fn children_attribute(element: &JSXElement<'_>) -> bool {
    element.opening_element.attributes.iter().any(|attribute| {
        matches!(attribute, JSXAttributeItem::Attribute(attribute)
            if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "children"))
    })
}

/// A part of a container's expression ([`Walk::inserted`]).
enum Part<'e, 'a> {
    /// A value the container may insert, as it is.
    Value(&'e Expression<'a>),
    /// Code whose value is not inserted (a conditional's test).
    Test(&'e Expression<'a>),
    /// Code whose values are inserted, not written here (a spread's argument).
    Spread(&'e Expression<'a>),
}

impl Walk {
    /// An element outside any raw text element's content; whether its subtree holds only
    /// native elements and text, none of which may hand out its nodes ([`static_template`]'s
    /// shape; `false` for one holding a raw text element or after a `<plaintext>`).
    fn outside<'a>(&mut self, element: &JSXElement<'a>) -> bool {
        let Some(tag) = native(element) else {
            walk::walk_jsx_element(self, element);
            return false;
        };
        // After a `<plaintext>` start tag in this template: text in every build.
        if let Some(plaintext) = self.plaintext {
            self.inside = Some(Inside {
                raw: plaintext,
                tag: "plaintext",
                sealed: true,
            });
            self.inside(element, tag, In::After);
            self.inside = None;
            return false;
        }
        self.visit_jsx_opening_element(&element.opening_element);
        if let Some(&raw_tag) = RAW_TEXT.iter().find(|&&raw| raw.eq_ignore_ascii_case(tag))
            && children_are_content(element)
        {
            self.inside = Some(Inside {
                raw: element.node_id(),
                tag: raw_tag,
                sealed: true,
            });
            self.children(element, In::Own, false);
            self.inside = None;
            if raw_tag == "plaintext" {
                self.plaintext = Some(element.node_id());
            }
            return false;
        }
        let mut fixed = !solid_semantic::modes::hands_out(element) && !children_attribute(element);
        for child in &element.children {
            solid_kernel::work::tick();
            match child {
                JSXChild::Element(child) => fixed &= self.outside(child),
                JSXChild::Text(_) => self.visit_jsx_child(child),
                // Inserted into this element (an ancestor of a `<plaintext>` among them): the
                // client appends a real element.
                child => {
                    fixed = false;
                    self.visit_jsx_child(child);
                }
            }
        }
        fixed
    }

    /// A native element written in the raw text element's content (or after a
    /// `<plaintext>`), where `template` says.
    fn inside<'a>(&mut self, element: &JSXElement<'a>, tag: &str, template: In) {
        let inside = self.inside.as_mut().expect("in a raw text element");
        let client = match template {
            In::Own => None,
            In::After => Some(true),
            In::Inserted { client } => Some(client),
        };
        if let Some(client) = client
            && !element.span.is_empty()
        {
            self.walked.found.insert(
                (element.span.start, element.span.end),
                Found {
                    raw: inside.raw,
                    client,
                    server: inside.sealed,
                },
            );
        }
        if !plain_start_tag(element) {
            inside.unseal();
        }
        let closes = tag.eq_ignore_ascii_case(inside.tag);
        self.generic(|walk| walk.visit_jsx_opening_element(&element.opening_element));
        self.children(element, template, true);
        if closes {
            self.unseal();
        }
    }

    /// The children of an element in the raw text element's content (`strict`: below it, not
    /// the raw text element itself).
    fn children<'a>(&mut self, element: &JSXElement<'a>, template: In, strict: bool) {
        // The raw text element's last native element child: an insert before it has a marker
        // the compiled walk reads by `nextSibling` from its first child.
        let last = if strict {
            None
        } else {
            element.children.iter().rposition(|child| {
                solid_kernel::work::tick();
                matches!(child, JSXChild::Element(child) if native(child).is_some())
            })
        };
        // Its native element children so far.
        let mut natives = 0usize;
        for (index, child) in element.children.iter().enumerate() {
            solid_kernel::work::tick();
            // In the raw text element itself, after two native elements and before one: the
            // walk to the insert's marker reads `nextSibling` of `null` (its content is one
            // text node) and throws before the insert's value is built.
            let throws = !strict && natives >= 2 && last.is_some_and(|last| last > index);
            let inserted = template.own() && (strict || throws);
            match child {
                JSXChild::Text(text) => {
                    if text.value.contains('&') || text.raw.is_some_and(|raw| raw.contains('&')) {
                        self.unseal();
                    }
                }
                JSXChild::Element(child) => match native(child) {
                    Some(tag) => {
                        natives += 1;
                        self.inside(child, tag, template);
                    }
                    None => {
                        // A component's result inserted there: its markup follows the seal.
                        if inserted
                            && !child.span.is_empty()
                            && let Some(inside) = &self.inside
                        {
                            self.walked.sites.insert(
                                (child.span.start, child.span.end),
                                Found {
                                    raw: inside.raw,
                                    client: true,
                                    server: inside.sealed,
                                },
                            );
                        }
                        self.unseal();
                        self.generic(|walk| walk.visit_jsx_element(child));
                    }
                },
                JSXChild::ExpressionContainer(container) => {
                    // A literal a server writes escaped, except directly in a `<script>` or
                    // a `<style>`, wherever that element is (raw text: both compilers write it
                    // as it is, `<title><b><script></title></script>`). Spelled in lower case
                    // only: both write a literal in a `sCRIPT` or `sTYLE` escaped, as in any
                    // other element (`a_literal_in_a_script_in_another_case_is_escaped`).
                    let escaped = !matches!(native(element), Some("script" | "style"));
                    match container.expression.as_expression() {
                        Some(expression) if escaped && escaped_literal(expression) => {}
                        Some(expression) if inserted => {
                            self.inserted(expression, throws, escaped);
                        }
                        _ => {
                            self.unseal();
                            self.generic(|walk| walk.visit_jsx_child(child));
                        }
                    }
                }
                child => {
                    self.unseal();
                    self.generic(|walk| walk.visit_jsx_child(child));
                }
            }
        }
    }

    /// The values of a container inserted below the raw text element in its own template (or
    /// where the walk to its marker throws: `throws`): each native template written where its
    /// value reaches only the insert (through parentheses and TypeScript's wrappers, an array
    /// literal's elements, a logical expression's operands, a conditional's branches; not a
    /// spread, which iterates), with whether the client never places it: its insert throws on
    /// the text node or `null` and nothing of it may hand out its nodes ([`static_template`]),
    /// or the insert never runs (`throws`). A literal there is escaped where `escaped` says (as
    /// a whole container's, [`escaped_literal`]: folded escaped, or in `escape`'s argument).
    /// Anything else the container writes, and the container's own end, end the seal.
    fn inserted<'a>(&mut self, expression: &Expression<'a>, throws: bool, escaped: bool) {
        let mut pending = vec![Part::Value(expression)];
        while let Some(part) = pending.pop() {
            solid_kernel::work::tick();
            let expression = match part {
                Part::Value(expression) => expression.get_inner_expression(),
                Part::Test(expression) => {
                    self.generic(|walk| walk.visit_expression(expression));
                    continue;
                }
                Part::Spread(expression) => {
                    self.unseal();
                    self.generic(|walk| walk.visit_expression(expression));
                    continue;
                }
            };
            match expression {
                Expression::JSXElement(root) if let Some(tag) = native(root) => {
                    let client = throws || static_template(root);
                    self.inside(root, tag, In::Inserted { client });
                }
                Expression::ArrayExpression(array) => {
                    for element in array.elements.iter().rev() {
                        solid_kernel::work::tick();
                        match element {
                            ArrayExpressionElement::SpreadElement(spread) => {
                                pending.push(Part::Spread(&spread.argument));
                            }
                            ArrayExpressionElement::Elision(_) => {}
                            element => pending.push(Part::Value(element.to_expression())),
                        }
                    }
                }
                Expression::LogicalExpression(logical) => {
                    pending.push(Part::Value(&logical.right));
                    pending.push(Part::Value(&logical.left));
                }
                Expression::ConditionalExpression(conditional) => {
                    pending.push(Part::Value(&conditional.alternate));
                    pending.push(Part::Value(&conditional.consequent));
                    pending.push(Part::Test(&conditional.test));
                }
                expression if escaped && escaped_literal(expression) => {}
                expression => {
                    self.unseal();
                    self.generic(|walk| walk.visit_expression(expression));
                }
            }
        }
        self.unseal();
    }

    fn unseal(&mut self) {
        if let Some(inside) = self.inside.as_mut() {
            inside.unseal();
        }
    }

    /// Walks code outside the raw text element's content (an attribute's value, a container's
    /// expression, a component): any JSX there starts outside, in a template of its own.
    fn generic(&mut self, visit: impl FnOnce(&mut Self)) {
        let inside = self.inside.take();
        let plaintext = self.plaintext.take();
        visit(self);
        self.inside = inside;
        self.plaintext = plaintext;
    }
}

impl<'a> Visit<'a> for Walk {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        // Reached from code: outside any raw text element's content, in a template of its own.
        self.generic(|walk| {
            if walk.outside(element) && !element.span.is_empty() {
                walk.walked
                    .fixed
                    .insert((element.span.start, element.span.end));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the walk seals the server's markup before the `<a>` (the one native element
    /// written as `<a `) of `source`.
    fn sealed_before_a(source: &str) -> bool {
        let allocator = oxc_allocator::Allocator::default();
        let module =
            solid_syntax::parse_source(&allocator, source, solid_kernel::SourceType::jsx())
                .expect("parses");
        let mut walk = Walk::default();
        walk.visit_program(&module.program);
        let start = source.find("<a ").expect("an `<a>`") as u32;
        walk.walked
            .found
            .iter()
            .find(|((at, _), _)| *at == start)
            .expect("the `<a>` is found")
            .1
            .server
    }

    /// Both compilers write a literal container directly in a `<script>` or a `<style>`
    /// unescaped wherever that element is (`<title><b><script></title></script>…`), which ends
    /// `P`'s text; below any other element, escaped.
    #[test]
    fn a_literal_in_a_nested_script_or_style_ends_the_seal() {
        for (source, sealed) in [
            (
                r#"const A = () => <div><title><b><script>{"</title>"}</script>{<a href="javascript:x" />}</b></title></div>;"#,
                false,
            ),
            (
                r#"const A = () => <div><title><b><style>{`</title>`}</style>{<a href="javascript:x" />}</b></title></div>;"#,
                false,
            ),
            (
                r#"const A = () => <div><title><b><i>{"</title>"}</i>{<a href="javascript:x" />}</b></title></div>;"#,
                true,
            ),
            (
                r#"const A = () => <div><title>{"</title>"}<b>{<a href="javascript:x" />}</b></title></div>;"#,
                true,
            ),
        ] {
            assert_eq!(sealed_before_a(source), sealed, "{source}");
        }
    }
}
