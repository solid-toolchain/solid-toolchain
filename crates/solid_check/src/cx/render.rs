//! The render facts (`solid_plan::effective`) over the module's plans: [`CheckCx::render`] and
//! the [`Render`] view. The confident core and what is unknown are the accessor's documentation
//! and `solid_plan::effective`'s ("The confident core").

use std::cell::OnceCell;

use solid_plan::Plans;
use solid_plan::effective::Mode;
use solid_semantic::Needs;
use solid_semantic::host::{Known, OutputMode};

use crate::{CheckCx, NEEDS, TooDeep};

/// What the planning reads: the facts the compile's JSX analysis computes before it plans
/// (`solid_compile::Session::analyze_jsx`).
const PLANNING: Needs = NEEDS.union(Needs::STATIC_VALUES).union(Needs::SHOW);

/// The render facts over the plans, built on first use.
#[derive(Default)]
pub(crate) struct Cells {
    facts: OnceCell<solid_plan::effective::RenderFacts>,
    /// The plans [`CheckCx::render`] built on first use, when the host passed none (`None`:
    /// the planning refused the module).
    plans: OnceCell<Option<Plans>>,
}

/// Why [`CheckCx::render`] answers nothing for the module ([`CheckCx::try_render`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unrendered {
    /// The module nests deeper than the planner's walks are bounded to ([`CheckCx::depth`]).
    TooDeep(TooDeep),
    /// The planning refused the module (`solid_plan::build`'s error: a module the compile
    /// refuses too).
    Refused,
}

/// Why [`CheckCx::host_modes`] names no output mode of the render facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unbuilt {
    /// The host does not say what the project compiles to (`RenderConfig::generate` unknown).
    Generate,
    /// Dynamic output, but the module was not planned for it: the analysis options do not hold
    /// the host's DOM element list (`AnalysisOptions::dom_elements`), so which renderer lays
    /// out each element is not in the plans (a project host plans for the DOM).
    DynamicUnplanned,
}

/// The modes [`CheckCx::host_modes`] answers with.
const DOM: [Mode; 1] = [Mode::Dom];
const DOM_HYDRATABLE: [Mode; 1] = [Mode::DomHydratable];
const DOM_EITHER: [Mode; 2] = [Mode::Dom, Mode::DomHydratable];
const SSR: [Mode; 1] = [Mode::Ssr];
const SSR_HYDRATABLE: [Mode; 1] = [Mode::SsrHydratable];
const SSR_EITHER: [Mode; 2] = [Mode::Ssr, Mode::SsrHydratable];
const WEB: [Mode; 2] = [Mode::Dom, Mode::Ssr];
const WEB_HYDRATABLE: [Mode; 2] = [Mode::DomHydratable, Mode::SsrHydratable];
const WEB_EITHER: [Mode; 4] = [
    Mode::Dom,
    Mode::DomHydratable,
    Mode::Ssr,
    Mode::SsrHydratable,
];
const UNIVERSAL: [Mode; 1] = [Mode::Universal];

/// The module's render facts ([`CheckCx::render`]): `solid_plan::effective::RenderFacts` over
/// its plans, without the host's output options but its effect wrapper (what depends on the
/// others is unknown).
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

    /// Whether the native element at `node` is in its root's tree in `mode` as the mode builds
    /// it, before user code runs at mount (`RenderFacts::built_as_written`: `in_root_tree`
    /// without its premise on a `ref`, spread or custom element elsewhere in the module);
    /// `None` when not known.
    pub fn built_as_written(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.built_as_written(self.plans, node, mode)
    }

    /// [`Render::built_as_written`] within the element's own template, wherever the template
    /// is placed (`RenderFacts::built_where_placed`: a component's JSX child or prop, a nested
    /// root, read from its own root down); `None` when not known.
    pub fn built_where_placed(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.built_where_placed(self.plans, node, mode)
    }

    /// [`Render::built_where_placed`] where no ancestor's `ref` writes the tree
    /// (`RenderFacts::placed_unless_refs`): a caller proves each such `ref` writes nothing
    /// (where no code may replace a subtree: `CheckCx::outside_writers`).
    pub fn placed_unless_refs(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.placed_unless_refs(self.plans, node, mode)
    }

    /// The backend's verdicts on the native element at `node` in `mode`.
    pub fn verdicts(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> &'c [solid_plan::effective::Verdict] {
        self.facts.verdicts(self.plans, node, mode)
    }

    /// The compile's message for `verdict`, a removed attribute on the native element at
    /// `node` in `mode` (`RenderFacts::removed_message`).
    pub fn removed_message(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
        verdict: &solid_plan::effective::Verdict,
    ) -> Option<String> {
        self.facts.removed_message(self.plans, node, mode, verdict)
    }

    /// The plans the facts are read from.
    pub fn plans(self) -> &'c Plans {
        self.plans
    }
}

impl<'c> CheckCx<'c, '_> {
    /// The output modes of the render facts ([`Mode`]) the host's build compiles the module in,
    /// from its render configuration (`generate`, `hydratable`): one mode, or both of a web
    /// output's when whether it hydrates is unknown (the build is one of them: a rule that
    /// needs the build's answer reads it in each). `dom` and `ssr` are their modes, `web` both
    /// (the client build's and the server's: `OutputMode::Web`); `universal`
    /// is [`Mode::Universal`] (whose facts hold only over plans built universal); `dynamic` is
    /// the DOM's modes over plans built for that same element list, where the planning marked
    /// every other element universal (`Element::universal`: no DOM fact or verdict of it), and
    /// [`Unbuilt::DynamicUnplanned`] over plans built otherwise. Read from the options, no
    /// computation.
    /// Whether the compiler writes the value at `value` (a property's value in a `style` or
    /// `class` object on the native element at `element`, a static marker before it:
    /// `solid_semantic::snapshots::Placement::part`) once and never again, in every client
    /// build the host makes (#323): in each such mode the render facts say the attribute's
    /// value is evaluated, and one of the writes the output performs is that value, marked
    /// (`WriteValue::Dynamic`'s `marked`: written once, outside any effect, whatever
    /// `effectWrapper` is). The compiler
    /// reads the marker only on an object it splits (Babel's: static keys, no spread, the DOM's
    /// renderer); a universal renderer's `setProp`, and the DOM's `style()` on an object it does
    /// not split, take the whole object in an effect. A `style` object splits only under
    /// `inlineStyles` (its default), which no host attests: the facts leave whether it is
    /// evaluated unknown, and so it is not answered (a `class` object splits under every
    /// option). `false` where
    /// the host's builds are not known, or none is a client's.
    pub fn written_once_marked(
        &self,
        element: oxc_syntax::node::NodeId,
        value: oxc_syntax::node::NodeId,
    ) -> bool {
        use solid_plan::effective::{WritePath, WriteValue};
        let Ok(modes) = self.host_modes() else {
            return false;
        };
        if modes.contains(&Mode::Universal) || !modes.iter().any(|mode| !mode.server()) {
            return false;
        }
        let Some(render) = self.render() else {
            return false;
        };
        modes.iter().filter(|mode| !mode.server()).all(|&mode| {
            render.effective(element, mode).is_some_and(|effective| {
                !effective.spread
                    && effective.attributes.iter().any(|attribute| {
                        // The writes the output performs (its value evaluated), whichever
                        // writer of the class is last: not where the options decide them.
                        attribute.evaluated() == Some(true)
                            && attribute.writes.iter().any(|write| {
                                solid_kernel::work::tick();
                                matches!(
                                    &write.value,
                                    WriteValue::Dynamic {
                                        source: Some(source),
                                        marked: true,
                                        ..
                                    } if source.0 == value
                                ) && matches!(
                                    write.path,
                                    WritePath::Dom { effect: false, .. }
                                        | WritePath::Unknown {
                                            effect: Some(false) | None
                                        }
                                )
                            })
                    })
            })
        })
    }

    pub fn host_modes(&self) -> Result<&'static [Mode], Unbuilt> {
        let config = self.render_config();
        let hydratable = config.hydratable.known().copied();
        let dom = match hydratable {
            Some(false) => &DOM[..],
            Some(true) => &DOM_HYDRATABLE[..],
            None => &DOM_EITHER[..],
        };
        match &config.generate {
            Known::Unknown => Err(Unbuilt::Generate),
            Known::Known(OutputMode::Dom) => Ok(dom),
            Known::Known(OutputMode::Ssr) => Ok(match hydratable {
                Some(false) => &SSR[..],
                Some(true) => &SSR_HYDRATABLE[..],
                None => &SSR_EITHER[..],
            }),
            // The client build's and the server's: a rule needing the build's answer reads it
            // in each, as for an unknown `hydratable`.
            Known::Known(OutputMode::Web) => Ok(match hydratable {
                Some(false) => &WEB[..],
                Some(true) => &WEB_HYDRATABLE[..],
                None => &WEB_EITHER[..],
            }),
            Known::Known(OutputMode::Universal) => Ok(&UNIVERSAL[..]),
            Known::Known(OutputMode::Dynamic(elements)) => {
                if self.options.universal && self.options.dom_elements == Some(elements.as_slice())
                {
                    Ok(dom)
                } else {
                    Err(Unbuilt::DynamicUnplanned)
                }
            }
        }
    }

    /// The render facts (`solid_plan::effective`): per native element and output mode, each
    /// attribute's planned writes and, in the narrowed confident core the module documents
    /// (`solid_plan::effective`, "The confident core"), its final static value or omission,
    /// the content writer, membership in its root's tree (not reachability), emission, and the
    /// backend's verdicts. Everything outside that core is unknown; a spread element's
    /// ownership and content always are. Built once per module on first use, over the host's
    /// plans or, when the host passed none (no rule of the run declares
    /// [`Needs::PLANS`](crate::Needs::PLANS)), over plans built here then, as the compile builds
    /// them (the analysis the planning reads, then the planning): a rule that reads it only for
    /// a few elements, after a syntactic trigger, need not declare `PLANS`, and a module it asks
    /// nothing of is never planned. `None` when the planning refuses the module, and when the
    /// module's tree is deeper than [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH) (the
    /// planner recurses on it; [`CheckCx::depth`]): measured once per module, on first use, on
    /// both paths, so every rule reading the render facts is protected from overflowing the
    /// stack, and a check-only run and a compile with checks agree on such a module (silent).
    /// [`CheckCx::try_render`] gives the reason. The host's output options are not known here:
    /// what depends on them (a runtime write's helper and timing, the DOM's style merging) is
    /// unknown, except whether a runtime write is bound in an effect, which is known when the
    /// host knows its effect wrapper (`RenderConfig::effect_wrapper`: a compile's own option, a
    /// project's `render.effectWrapper`, the compiler's default there; `WritePath::Unknown`'s
    /// `effect`), and the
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
        self.try_render().ok()
    }

    /// [`CheckCx::render`], with the reason it answers nothing.
    pub fn try_render(&self) -> Result<Render<'c>, Unrendered> {
        // Fail closed above the depth, whoever planned: the facts and the rules reading them
        // recurse on the tree too, and both hosts answer the same.
        self.depth().map_err(Unrendered::TooDeep)?;
        let plans = match self.plans {
            Some(plans) => plans,
            // Planned here, once, for the first rule that asks: a host plans every module only
            // for a rule that declares `Needs::PLANS`, so a rule that reads the render facts of
            // a few elements (after a syntactic trigger) leaves the others unplanned.
            None => self
                .shared
                .render
                .plans
                .get_or_init(|| {
                    let facts = solid_semantic::analyze(self.module, PLANNING, self.options);
                    solid_plan::build(self.module, &facts, self.options).ok()
                })
                .as_ref()
                .ok_or(Unrendered::Refused)?,
        };
        let facts = self.shared.render.facts.get_or_init(|| {
            solid_plan::effective::RenderFacts::without_options(
                plans,
                self.options.host.render.effect_wrapper.known().copied(),
            )
        });
        Ok(Render { plans, facts })
    }
}

// The writers (FACTS2 W), kept apart from the accessors above.
impl<'c> Render<'c> {
    /// The writers of each sink of the native element at `node` in `mode`
    /// (`solid_plan::effective::Writers`): every attribute that writes it, the one the plan
    /// leaves last, and the reasons it is not known to be what remains (an earlier or later
    /// spread, a ref, another spelling, ...). Narrower than [`Render::effective`]'s final fates:
    /// only the element's own attributes are considered.
    pub fn writers(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<&'c solid_plan::effective::Writers> {
        self.facts.writers(self.plans, node, mode)
    }

    /// The namespace the HTML parser creates the native element at `node` in, in `mode`
    /// (`solid_plan::effective::RenderFacts::namespace`: a DOM template's from its root's
    /// wrapper down; the server's markup's from a root whose own tag decides it); `None` when
    /// not decided, or where the parser makes no element of the tag.
    pub fn namespace(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<solid_html::namespace::Namespace> {
        self.facts.namespace(self.plans, node, mode)
    }

    /// The props of the component element at `node` (`solid_plan::effective::ComponentProps`):
    /// per name, the entries that write it, the winner, and the spreads that may supply it.
    pub fn component_props(
        self,
        node: oxc_syntax::node::NodeId,
    ) -> Option<&'c solid_plan::effective::ComponentProps> {
        self.facts.component_props(self.plans, node)
    }
}
