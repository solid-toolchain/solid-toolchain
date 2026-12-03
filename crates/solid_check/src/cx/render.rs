//! The render facts (`solid_plan::effective`) over the module's plans: [`CheckCx::render`] and
//! the [`Render`] view. The confident core and what is unknown are the accessor's documentation
//! and `solid_plan::effective`'s ("The confident core").

use std::cell::OnceCell;

use solid_plan::Plans;

use crate::CheckCx;

/// The render facts over the plans, built on first use.
pub(crate) type Cells = OnceCell<solid_plan::effective::RenderFacts>;

/// The module's render facts ([`CheckCx::render`]): `solid_plan::effective::RenderFacts` over
/// its plans, without the host's output options (what depends on them is unknown).
#[derive(Clone, Copy)]
pub struct Render<'c> {
    plans: &'c Plans,
    facts: &'c solid_plan::effective::RenderFacts,
}

impl<'c> Render<'c> {
    /// What the native element at `node` (its `JSXElement`) writes in `mode`.
    pub fn effective(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<&'c solid_plan::effective::Effective> {
        self.facts.effective(self.plans, node, mode)
    }

    /// Whether `mode` emits the native element at `node`; `None` when not known.
    pub fn emitted(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.emitted(self.plans, node, mode)
    }

    /// Whether the native element at `node` is in its root's tree in `mode` (not whether the
    /// root is mounted: see `RenderFacts::in_root_tree`); `None` when not known.
    pub fn in_root_tree(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.in_root_tree(self.plans, node, mode)
    }

    /// The backend's verdicts on the native element at `node` in `mode`.
    pub fn verdicts(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> &'c [solid_plan::effective::Verdict] {
        self.facts.verdicts(self.plans, node, mode)
    }

    /// The plans the facts are read from.
    pub fn plans(self) -> &'c Plans {
        self.plans
    }
}

impl<'c> CheckCx<'c, '_> {
    /// The render facts (`solid_plan::effective`): per native element and output mode, each
    /// attribute's planned writes and, in the narrowed confident core the module documents
    /// (`solid_plan::effective`, "The confident core"), its final static value or omission,
    /// the content writer, membership in its root's tree (not reachability), emission, and the
    /// backend's verdicts. Everything outside that core is unknown; a spread element's
    /// ownership and content always are. Built once per module on
    /// first use, from the plans: `None` without them, so a rule reading it declares
    /// [`Needs::PLANS`](crate::Needs::PLANS). The host's output options are not known here:
    /// what depends on them (a runtime write's helper and timing, the DOM's style merging) is unknown, and the
    /// universal mode's facts are known only over plans built universal. No tree is answered
    /// of the server's markup (SSR, hydratable SSR, a hydrating client): it is parsed where
    /// it is written. There, every fate in the module is unknown when it has any `<script>`
    /// (it runs at parse), a custom element (upgraded at parse), other raw server HTML, a
    /// spread on a native element, or `Dynamic` or a component given `innerHTML`/`is`; a
    /// hydratable server's `_hk` and `$key`'s `_key` share their sink with every case spelling
    /// of their names; a document shell's (`html`, `head`, `body`) attributes are unknown (the
    /// parser merges them into the page's). An attribute the browser rewrites on insertion
    /// (`nonce`, a named `details`' `open`) is never final, in any mode, nor is a
    /// `<selectedcontent>`'s content (the platform fills it). Code in other modules (a
    /// component's body, a library) is outside the facts.
    pub fn render(&self) -> Option<Render<'c>> {
        let plans = self.plans?;
        let facts = self
            .shared
            .render
            .get_or_init(|| solid_plan::effective::RenderFacts::without_options(plans));
        Some(Render { plans, facts })
    }
}
