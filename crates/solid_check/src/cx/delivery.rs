//! Fact M2, events never delivered: [`CheckCx::never_delivered`].
//!
//! Question: can the user agent never deliver the event of this handler attribute (on a native
//! element) to it? Answer: `true` only where a basis of `solid_semantic::delivery` holds in
//! every client build the host makes; `false` is "not proven", never "delivered". Read by
//! `solid/reactivity`'s writes ([`CheckCx::in_undelivered_handler`], #259 S4).
//!
//! Cost: nothing until asked; on the first ask, one walk of the module
//! (`solid_semantic::delivery::Delivery::find`), F4 and the render facts (planned on first use);
//! a query is two binary searches and, per basis (at most four), a few render-fact lookups per
//! client mode.

use std::cell::OnceCell;

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXOpeningElement,
};
use oxc_ast_visit::{Visit, walk};

use solid_html::namespace::Namespace;
use solid_kernel::Span;
use solid_plan::effective::{Fate, Mode, WritePath, WriteValue};
use solid_semantic::delivery::{Candidate, Delivery};
use solid_semantic::intrinsics::Builtin;

use super::Render;
use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    delivery: OnceCell<Delivery>,
    /// [`Handlers`], on first use.
    handlers: OnceCell<Handlers>,
}

/// Each function literal written as the whole value of a handler attribute of a native
/// element (`onClick={() => …}`, through parentheses): (the function's span, the attribute's),
/// sorted by the function's start.
#[derive(Default)]
struct Handlers(Vec<(Span, Span)>);

impl<'a> Visit<'a> for Handlers {
    fn visit_jsx_opening_element(&mut self, it: &JSXOpeningElement<'a>) {
        solid_kernel::work::tick();
        if !solid_semantic::jsx::is_component_tag(&it.name) {
            for item in &it.attributes {
                let JSXAttributeItem::Attribute(attribute) = item else {
                    continue;
                };
                let handler = match &attribute.name {
                    JSXAttributeName::Identifier(name) => name
                        .name
                        .get(..2)
                        .is_some_and(|start| start.eq_ignore_ascii_case("on")),
                    JSXAttributeName::NamespacedName(name) => name.namespace.name == "on",
                };
                let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                else {
                    continue;
                };
                let function = match container
                    .expression
                    .as_expression()
                    .map(|expression| expression.without_parentheses())
                {
                    Some(Expression::ArrowFunctionExpression(arrow)) => arrow.span,
                    Some(Expression::FunctionExpression(function)) => function.span,
                    _ => continue,
                };
                if handler {
                    self.0.push((function, attribute.span));
                }
            }
        }
        walk::walk_jsx_opening_element(self, it);
    }
}

impl CheckCx<'_, '_> {
    /// Whether the user agent can never deliver the event of the handler attribute at
    /// `attribute` (a `JSXAttribute`'s span: `onClick`, `onclick`, delegated or not) on a native
    /// element, in every client build the host makes. The bases (`solid_semantic::delivery`'s
    /// module documentation): a `click` on a disabled `button`, `input`, `select` or
    /// `textarea` (its own `disabled`, or a `fieldset`'s around it in place, outside its
    /// `legend`), a user-interaction event on an element under an `inert` (its own or an
    /// ancestor's in place; its subtree known, with no `area`, `dialog` or `popover`, and for
    /// `click` nothing a label, implicit submission or an access key clicks), or on one in JSX
    /// nothing mounts; each only where the element's JSX root is placed (returned, a child in
    /// place, or a binding read only so: never handed to code that may append to it, mount a
    /// portal into it or fullscreen a descendant).
    ///
    /// Premises, each checked here or there:
    ///
    /// - **The builds**: the host names its output ([`CheckCx::host_modes`]); a universal
    ///   renderer's, or none with a client build, answers nothing. Each client mode must agree:
    ///   the hydrating client's adopted markup is not answered by the render facts, so a basis
    ///   that rests on the tree (an ancestor's attribute, a discarded root) holds on the fresh
    ///   DOM client alone.
    /// - **The attribute is in the element as written**: the render facts say the `disabled`
    ///   or `inert` is final in the template markup in that mode (no spread, no `ref`, no other
    ///   spelling of it, a value known at compile time other than `null` or `undefined`: its
    ///   presence is what HTML reads, `disabled="false"` too), on an element the parser creates
    ///   in the HTML namespace, the handler's too; an ancestor's and a discarded root's
    ///   elements are in the root's tree as written ([`Render::in_root_tree`]). That tree is the
    ///   render facts' premise that the compile validates its templates (`validate`, on by
    ///   default: a template the parser repairs, `<p inert><div>`, is `solid/invalid-markup`,
    ///   and nothing runs); where the host lends its layout, a template it finds refused
    ///   ([`CheckCx::invalid_templates`]) withholds those bases, `validate: false` emitting it.
    /// - **No code reaches the element**: none of the module's ([`Delivery::reached`]: a
    ///   `ref`, a spread on a native element, `document`, `target`, `click`, `dispatchEvent`,
    ///   an event handed on, ...; F4 intact for listeners and the DOM: no global object, no
    ///   code from a string, no custom element, no DOM or listener built-in replaced), and
    ///   other modules' none (ruling U-dom: other modules' code does not touch this module's
    ///   elements; a test's `dispatchEvent`, a library resolving its `children` to nodes, a
    ///   `requestFullscreen` on a descendant, are outside the answer).
    ///
    /// Not a basis (the owner's conservative default): `hidden` (page CSS may show it), a
    /// dynamic `disabled={x()}`, anything on a spread element, `option`/`optgroup`, events
    /// other than `click` on a disabled control, `input`/`change` on an inert one.
    pub fn never_delivered(&self, attribute: Span) -> bool {
        let candidates = self.delivery().at(attribute.start);
        if candidates.is_empty() {
            return false;
        }
        let Ok(modes) = self.host_modes() else {
            return false;
        };
        if modes.contains(&Mode::Universal) || !modes.iter().any(|mode| !mode.server()) {
            return false;
        }
        let intrinsics = self.intrinsics();
        if !intrinsics.intact(Builtin::Listener) || !intrinsics.intact(Builtin::Dom) {
            return false;
        }
        let Some(render) = self.render() else {
            return false;
        };
        // A template the host's layout finds the parser repairs: its tree is not as written
        // (under `validate: false`, which emits it).
        let repaired = candidates.iter().any(|candidate| candidate.tree)
            && self.invalid_templates(Mode::Dom).is_ok_and(|templates| {
                templates.iter().any(|template| {
                    template.span.start <= attribute.start && attribute.start < template.span.end
                })
            });
        candidates.iter().any(|candidate| {
            !(candidate.tree && repaired)
                && modes
                    .iter()
                    .filter(|mode| !mode.server())
                    .all(|&mode| holds(render, candidate, mode))
        })
    }

    /// The walk [`CheckCx::never_delivered`] reads, on first use; nothing above the depth gate.
    /// Whether code of the module may reach an element (`Delivery::reached`: a `ref`, a spread
    /// on a native element, `document`, `target`, `dispatchEvent`, an event handed on, ...),
    /// or F4 does not leave the listeners and the DOM intact: where it does not, nothing of
    /// the module's own can stop, remove or redirect a native element's event (#246).
    pub fn may_reach_elements(&self) -> bool {
        let intrinsics = self.intrinsics();
        self.delivery().reached()
            || !intrinsics.intact(Builtin::Listener)
            || !intrinsics.intact(Builtin::Dom)
    }

    /// Whether the code at `span` lies in a function literal written as the whole value of a
    /// handler attribute of a native element whose event is never delivered
    /// ([`CheckCx::never_delivered`]): only the runtime's listener holds that function (an
    /// inline literal no code names), and it calls it only for that event, so nothing in it
    /// runs in a client build; a server build attaches no handler.
    pub fn in_undelivered_handler(&self, span: Span) -> bool {
        let handlers = self.shared.delivery.handlers.get_or_init(|| {
            if self.depth().is_err() {
                return Handlers::default();
            }
            let mut handlers = Handlers::default();
            handlers.visit_program(&self.module.program);
            handlers
                .0
                .sort_unstable_by_key(|(function, _)| function.start);
            handlers
        });
        if handlers.0.is_empty() {
            return false;
        }
        // Each function holding `span`, innermost first (the call graph's parents: as many as
        // the nesting, which the depth gate bounds), looked up among the literals.
        let calls = self.calls();
        let mut current = Some(calls.enclosing(span.start));
        while let Some(id) = current {
            solid_kernel::work::tick();
            let info = calls.get(id);
            let function = info.span;
            let at = handlers
                .0
                .partition_point(|(literal, _)| literal.start < function.start);
            if let Some(&(literal, attribute)) = handlers.0.get(at)
                && literal == function
                && function.end >= span.end
                && self.never_delivered(attribute)
            {
                return true;
            }
            current = info.parent;
        }
        false
    }

    fn delivery(&self) -> &Delivery {
        self.shared.delivery.delivery.get_or_init(|| {
            if self.depth().is_err() {
                return Delivery::unknown();
            }
            Delivery::find(&self.module.program, &self.facts.scoping)
        })
    }
}

/// Whether `candidate` holds in `mode` by the render facts.
fn holds(render: Render<'_>, candidate: &Candidate, mode: Mode) -> bool {
    let html = |node| render.namespace(node, mode) == Some(Namespace::Html);
    if !html(candidate.element)
        || (candidate.tree && render.in_root_tree(candidate.element, mode) != Some(true))
    {
        return false;
    }
    let Some((node, span)) = candidate.source else {
        return true;
    };
    html(node)
        && render.effective(node, mode).is_some_and(|effective| {
            !effective.spread
                && !effective.adopted
                && effective.attributes.iter().any(|attribute| {
                    attribute.span == span
                        && attribute.fate == Fate::Final
                        && !attribute.writes.is_empty()
                        && attribute.writes.iter().all(|write| {
                            write.path == WritePath::Template
                                && !matches!(write.value, WriteValue::Nullish)
                                && write.target.eq_ignore_ascii_case(&attribute.name)
                        })
                })
        })
}
