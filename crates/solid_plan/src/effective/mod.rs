//! Render facts: what each native element really writes, per output mode, and the backends'
//! own verdicts on it.
//!
//! The emitters' per-mode attribute normalization lives here ([`dom`], [`ssr`], [`universal`]):
//! each emitter lays an element out from it, and [`Effective::of`] reads the same functions, so
//! the fact and the output cannot differ (`solid_diff` holds the emitters to their output).
//!
//! [`RenderFacts`] answers per module: for an element (by node) and a mode, its
//! [`Effective`] (computed for every element of the module the first time that mode is asked,
//! then kept; a mode nobody asks costs nothing); whether the mode renders it at all ([`RenderFacts::rendered`]: an element inside
//! an attribute value the mode drops, or inside children its parent's content replaces, does
//! not render); and the [`Verdict`]s the backend would give.

use std::cell::OnceCell;

use oxc_span::Span;
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};

pub mod dom;
mod fact;
pub mod ssr;
pub mod universal;

pub use fact::{
    Content, ContentKey, ContentWriter, Effective, EffectiveAttr, Fate, Mode, ModeOptions,
    Omission, Renderer, Write, WritePath, WriteValue,
};

use crate::{Element, PlanNode, Plans, RemovedAttribute, RootKey};

/// A compile error or decision the selected backend makes on an element, by mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// `solid/removed-attribute`: a Solid 1.x attribute form the web transforms refuse (every
    /// one, not only the first the compile reports).
    RemovedAttribute(RemovedAttribute),
    /// `solid/option-value-jsx`: JSX in an `<option>`'s value the server reads twice (when the
    /// option is in a `<select>` that binds a value, or outside any select).
    OptionValueJsx(Span),
}

impl Verdict {
    /// The diagnostic code the backend reports it under.
    pub fn code(&self) -> &'static str {
        match self {
            Verdict::RemovedAttribute(_) => "solid/removed-attribute",
            Verdict::OptionValueJsx(_) => crate::OPTION_VALUE_JSX,
        }
    }

    pub fn span(&self) -> Span {
        match self {
            Verdict::RemovedAttribute(removed) => removed.span,
            Verdict::OptionValueJsx(span) => *span,
        }
    }
}

/// The render facts of one module's plans (see the module documentation). It owns what it
/// computed and nothing else: every question takes the plans it was asked of.
#[derive(Default)]
pub struct RenderFacts {
    options: ModeOptions,
    /// Per mode: every element's fact, verdicts, and the elements the mode does not render.
    modes: [OnceCell<ModeFacts>; 5],
}

#[derive(Default)]
struct ModeFacts {
    effective: FxHashMap<NodeId, Effective>,
    unrendered: FxHashSet<NodeId>,
    verdicts: FxHashMap<NodeId, Vec<Verdict>>,
}

impl RenderFacts {
    /// Nothing is computed until asked.
    pub fn new(options: ModeOptions) -> Self {
        Self {
            options,
            modes: Default::default(),
        }
    }

    /// What the element at `node` (its `JSXElement`) writes in `mode`; `None` for a node that
    /// is not a planned native element.
    pub fn effective(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<&Effective> {
        self.mode(plans, mode).effective.get(&node)
    }

    /// Whether `mode` renders the planned native element at `node` at all.
    pub fn rendered(&self, plans: &Plans, node: NodeId, mode: Mode) -> bool {
        let facts = self.mode(plans, mode);
        facts.effective.contains_key(&node) && !facts.unrendered.contains(&node)
    }

    /// The backend's verdicts on the element at `node` in `mode`, in source order.
    pub fn verdicts(&self, plans: &Plans, node: NodeId, mode: Mode) -> &[Verdict] {
        self.mode(plans, mode)
            .verdicts
            .get(&node)
            .map_or(&[], Vec::as_slice)
    }

    /// Every planned native element's fact in `mode`, in no order.
    pub fn all(&self, plans: &Plans, mode: Mode) -> impl Iterator<Item = (NodeId, &Effective)> {
        self.mode(plans, mode)
            .effective
            .iter()
            .map(|(node, effective)| (*node, effective))
    }

    fn mode(&self, plans: &Plans, mode: Mode) -> &ModeFacts {
        self.modes[mode as usize].get_or_init(|| self.compute(plans, mode))
    }

    fn compute(&self, plans: &Plans, mode: Mode) -> ModeFacts {
        let mut facts = ModeFacts::default();
        // The spans a mode drops (attribute values never evaluated, children never rendered),
        // per root: a root nested in one of its parent's dropped spans does not render.
        let mut dropped: FxHashMap<RootKey, Vec<Span>> = FxHashMap::default();
        let mut unrendered_roots: FxHashSet<RootKey> = FxHashSet::default();
        for &key in &plans.order {
            let root = plans.root(key);
            let rendered = match root.parent {
                None => true,
                Some(parent) => {
                    !unrendered_roots.contains(&parent)
                        && !dropped.get(&parent).is_some_and(|spans| {
                            spans.iter().any(|span| {
                                span.start <= root.span.start && root.span.end <= span.end
                            })
                        })
                }
            };
            if !rendered {
                unrendered_roots.insert(key);
            }
            let mut spans = Vec::new();
            self.walk(&root.node, mode, rendered, &mut facts, &mut spans);
            dropped.insert(key, spans);
        }
        facts
    }

    fn walk(
        &self,
        node: &PlanNode,
        mode: Mode,
        rendered: bool,
        facts: &mut ModeFacts,
        dropped: &mut Vec<Span>,
    ) {
        match node {
            PlanNode::Element(element) => {
                let effective = Effective::of(element, mode, &self.options);
                if !rendered {
                    facts.unrendered.insert(element.node);
                }
                for attribute in &effective.attributes {
                    if !attribute.evaluated() && !matches!(attribute.fate, Fate::MergedInto(_)) {
                        dropped.push(attribute.span);
                    }
                }
                let verdicts = verdicts(element, mode);
                if !verdicts.is_empty() {
                    facts.verdicts.insert(element.node, verdicts);
                }
                let mut renders = effective.content.children.iter().peekable();
                for (index, child) in element.children.iter().enumerate() {
                    let child_rendered = renders.next_if_eq(&&index).is_some();
                    if !child_rendered {
                        dropped.push(span_of(child));
                    }
                    self.walk(child, mode, rendered && child_rendered, facts, dropped);
                }
                facts.effective.insert(element.node, effective);
            }
            PlanNode::Component(component) => {
                for child in &component.children {
                    if let crate::ComponentChild::Node(node) = child {
                        self.walk(node, mode, rendered, facts, dropped);
                    }
                }
            }
            PlanNode::Fragment(fragment) => {
                for child in &fragment.children {
                    if let crate::FragmentChild::Node(node) = child {
                        self.walk(node, mode, rendered, facts, dropped);
                    }
                }
            }
            PlanNode::Text { .. } | PlanNode::Insert(_) | PlanNode::Foreign(_) => {}
        }
    }
}

/// The backend's verdicts on `element` in `mode`, in source order.
fn verdicts(element: &Element, mode: Mode) -> Vec<Verdict> {
    let mut verdicts = Vec::new();
    // The universal transform plans a removed form as written.
    if !(element.universal || mode == Mode::Universal) {
        verdicts.extend(
            element
                .removed
                .iter()
                .cloned()
                .map(Verdict::RemovedAttribute),
        );
    }
    if mode.server()
        && element.tag == "option"
        && let Some(crate::Selection::Option {
            jsx: Some(span), ..
        }) = element.selection.as_deref()
    {
        verdicts.push(Verdict::OptionValueJsx(*span));
    }
    verdicts
}

fn span_of(node: &PlanNode) -> Span {
    match node {
        PlanNode::Element(element) => element.span,
        PlanNode::Component(component) => component.span,
        PlanNode::Text { span, .. } => *span,
        PlanNode::Insert(insert) => insert.span,
        PlanNode::Fragment(fragment) => fragment.span,
        // Another renderer's element is a root of its own, checked there.
        PlanNode::Foreign(_) => Span::default(),
    }
}
