//! Fact M2, events never delivered: [`CheckCx::never_delivered`].
//!
//! Question: can the user agent never deliver the event of this handler attribute (on a native
//! element) to it? Answer: `true` only where a basis of `solid_semantic::delivery` holds in
//! every client build the host makes; `false` is "not proven", never "delivered". No rule reads
//! it yet (fact M1 will).
//!
//! Cost: nothing until asked; on the first ask, one walk of the module
//! (`solid_semantic::delivery::Delivery::find`), F4 and the render facts (planned on first use);
//! a query is two binary searches and, per basis (at most four), a few render-fact lookups per
//! client mode.

use std::cell::OnceCell;

use solid_html::namespace::Namespace;
use solid_kernel::Span;
use solid_plan::effective::{Fate, Mode, WritePath, WriteValue};
use solid_semantic::delivery::{Candidate, Delivery};
use solid_semantic::intrinsics::Builtin;

use super::Render;
use crate::CheckCx;

pub(crate) type Cells = OnceCell<Delivery>;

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

    fn delivery(&self) -> &Delivery {
        self.shared.delivery.get_or_init(|| {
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
