//! The order roots are laid out in: [`Plans::order`], source order.
//!
//! Every root is laid out after the root holding it, so a parent's layout already says which of
//! its expressions its output drops (an SSR event handler, an extra element of a `[handler,
//! data]` array): a root under one of those is never laid out. Each `this` capture is named
//! just before the first root laid out that writes it.

use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;

use crate::{CaptureSite, Plans, RootKey};

/// One `const _self$ = this;` (Babel's `transformThis`) as an output writes it: its name, the
/// roots that write it, and where it goes.
#[derive(Debug, PartialEq, Eq)]
pub struct Capture {
    pub name: String,
    pub roots: Vec<RootKey>,
    pub placement: CapturePlacement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePlacement {
    /// At the top of this source function or arrow (an expression body becomes a block),
    /// spanned like it.
    FunctionTop(NodeId),
    /// Before this source statement (and the setup hoisted before it), in a class method.
    BeforeStatement(NodeId),
    /// Around this root's value: `(() => { const _self$ = this; return value; })()`.
    Wrap(RootKey),
    /// At the top of this class property arrow's body, before its root's value.
    ArrowField(RootKey),
}

/// What lays roots out: an emitter's module-wide layout state.
pub trait LayOut {
    type Error;

    /// Whether the JSX node `jsx` lies in an expression a laid-out root's output drops.
    fn dropped(&self, jsx: NodeId) -> bool;

    /// A new `_self$`.
    fn capture_name(&mut self) -> String;

    /// Lays `key` out, allocating its names now.
    fn lay_out(&mut self, key: RootKey) -> Result<(), Self::Error>;
}

/// Lays out the roots of `plans` in source order, and returns the captures their roots make,
/// placed for the DOM (`dom`: a class property arrow's root writes its capture in the arrow's
/// body) or for SSR and universal output (at the top of the arrow).
pub fn lay_out<L: LayOut>(
    plans: &Plans,
    lower: &mut L,
    dom: bool,
) -> Result<Vec<Capture>, L::Error> {
    // The capture each capturing root writes, by root.
    let groups: FxHashMap<RootKey, usize> = plans
        .captures
        .iter()
        .enumerate()
        .flat_map(|(index, capture)| capture.roots.iter().map(move |&root| (root, index)))
        .collect();
    let mut made: Vec<Option<Capture>> = Vec::new();
    made.resize_with(plans.captures.len(), || None);
    let mut order = Vec::with_capacity(plans.captures.len());
    // The roots left out: so are the roots in their expressions.
    let mut left_out = rustc_hash::FxHashSet::default();
    for &key in &plans.order {
        let root = plans.root(key);
        if root.parent.is_some_and(|parent| left_out.contains(&parent)) || lower.dropped(root.jsx) {
            left_out.insert(key);
            continue;
        }
        if let Some(&index) = groups.get(&key) {
            match &mut made[index] {
                Some(capture) => capture.roots.push(key),
                slot @ None => {
                    *slot = Some(Capture {
                        name: lower.capture_name(),
                        roots: vec![key],
                        placement: placement(plans.captures[index].site, dom),
                    });
                    order.push(index);
                }
            }
        }
        lower.lay_out(key)?;
    }
    Ok(order
        .into_iter()
        .filter_map(|index| made[index].take())
        .collect())
}

/// Where a capture goes in the output.
fn placement(site: CaptureSite, dom: bool) -> CapturePlacement {
    match site {
        CaptureSite::FunctionTop(node) => CapturePlacement::FunctionTop(node),
        CaptureSite::BeforeStatement(node) => CapturePlacement::BeforeStatement(node),
        CaptureSite::Wrap(root) => CapturePlacement::Wrap(root),
        CaptureSite::ClassArrowBody { root, .. } if dom => CapturePlacement::ArrowField(root),
        CaptureSite::ClassArrowBody { arrow, .. } => CapturePlacement::FunctionTop(arrow),
    }
}

/// The source subtrees laid-out roots' outputs drop, each as its first and last node, and the
/// ones they keep (an attribute's value written, inside the attributes dropped by default). The
/// innermost decision around a node holds: an extra element of a kept handler array is dropped.
#[derive(Debug, Default)]
pub struct Dropped(Innermost, Innermost);

impl Dropped {
    /// The subtree of `node` is left out of the output.
    pub fn push(&mut self, extents: &solid_semantic::Extents, node: NodeId) {
        self.0.push(node, extents.of(node).unwrap_or(node));
    }

    /// The subtree of `node` is in the output, inside a dropped one.
    pub fn keep(&mut self, extents: &solid_semantic::Extents, node: NodeId) {
        self.1.push(node, extents.of(node).unwrap_or(node));
    }

    /// The part of `container`'s subtree from `first` on is left out of the output.
    pub fn push_tail(
        &mut self,
        extents: &solid_semantic::Extents,
        first: NodeId,
        container: NodeId,
    ) {
        self.0.push(first, extents.of(container).unwrap_or(first));
    }

    /// Each node `node`'s expressions start at is left out of the output.
    pub fn push_node(&mut self, extents: &solid_semantic::Extents, node: &crate::PlanNode) {
        node.source_nodes(&mut |source| self.push(extents, source));
    }

    /// Whether `jsx` lies in a dropped subtree.
    pub fn holds(&self, jsx: NodeId) -> bool {
        match (self.0.innermost(jsx), self.1.innermost(jsx)) {
            (Some(dropped), Some(kept)) => dropped > kept,
            (dropped, _) => dropped.is_some(),
        }
    }
}

/// Ranges of node ids, and for any id the innermost range holding it: the greatest first id
/// among the ranges with `first <= id <= last`. Each range is recorded as its first id over the
/// ids it covers in a max segment tree, so a range and a question cost O(log n) each, in any
/// order (a scan of every range per question made laying out n roots that each drop an
/// expression Θ(n²), FACTS2 §5 debt 7). The tree spans the ranges recorded so far, not the
/// module: a question past every range is answered without a walk.
#[derive(Debug, Default)]
struct Innermost {
    /// Leaves: a power of two above every id recorded (0 before the first range).
    leaves: usize,
    /// 1 + the greatest first id of a range covering each tree node's span; 0 for none.
    tree: Vec<u32>,
}

impl Innermost {
    fn push(&mut self, first: NodeId, last: NodeId) {
        let (first, last) = (first.index() as u32, last.index() as u32);
        if first > last {
            // Empty: holds no id.
            return;
        }
        let needed = last as usize + 1;
        if needed > self.leaves {
            self.grow(needed.next_power_of_two().max(64));
        }
        self.record(first, last);
    }

    /// Widens the tree to `leaves`, the old one becoming its leftmost subtree: each level is
    /// copied down `levels` levels (node `i` at depth `k` to `i + (2^levels - 1)·2^k`), what
    /// the ranges recorded hold unchanged. Linear in the old tree, so the doublings cost O(n)
    /// in all (recording every range again at each doubling was an n·log n the scaling gate's
    /// baseline saw).
    fn grow(&mut self, leaves: usize) {
        let mut tree = vec![0; 2 * leaves];
        if let Some(ratio) = leaves.checked_div(self.leaves) {
            let levels = ratio.trailing_zeros();
            let mut width = 1;
            while width <= self.leaves {
                let to = width << levels;
                tree[to..to + width].copy_from_slice(&self.tree[width..2 * width]);
                width <<= 1;
            }
        }
        self.leaves = leaves;
        self.tree = tree;
    }

    fn record(&mut self, first: u32, last: u32) {
        let value = first + 1;
        let mut low = first as usize + self.leaves;
        let mut high = last as usize + self.leaves + 1;
        while low < high {
            if low & 1 == 1 {
                self.tree[low] = self.tree[low].max(value);
                low += 1;
            }
            if high & 1 == 1 {
                high -= 1;
                self.tree[high] = self.tree[high].max(value);
            }
            low >>= 1;
            high >>= 1;
        }
    }

    /// The first id of the innermost range holding `id`.
    fn innermost(&self, id: NodeId) -> Option<u32> {
        let id = id.index();
        if id >= self.leaves {
            return None;
        }
        let mut node = id + self.leaves;
        let mut best = 0;
        while node > 0 {
            best = best.max(self.tree[node]);
            node >>= 1;
        }
        best.checked_sub(1)
    }
}

impl crate::PlanNode {
    /// The source nodes this node's expressions are under, in source order: dropping the node
    /// drops each of their subtrees.
    pub fn source_nodes(&self, found: &mut impl FnMut(NodeId)) {
        use crate::{FragmentChild, PlanExpr, PlanNode};
        // A JSX node's own subtree has no extent: the expressions in it do.
        match self {
            PlanNode::Element(element) => element_sources(element, found),
            PlanNode::Component(component) => component_sources(component, found),
            PlanNode::Foreign(node) => found(*node),
            PlanNode::Text { .. } => {}
            PlanNode::Insert(insert) => match &insert.value {
                PlanExpr::Source(value) => found(value.0),
                PlanExpr::Show(ternary) => ternary.source_nodes(found),
                PlanExpr::Folded(_) | PlanExpr::Synth(_) => {}
            },
            PlanNode::Fragment(fragment) => {
                for child in &fragment.children {
                    match child {
                        FragmentChild::Text { .. } => {}
                        FragmentChild::Expression { value, .. }
                        | FragmentChild::Spread { value, .. } => found(value.0),
                        FragmentChild::Node(node) => node.source_nodes(found),
                        FragmentChild::Show { ternary, .. } => ternary.source_nodes(found),
                    }
                }
            }
        }
    }
}

impl crate::ShowTernary {
    /// The `<Show>` (its consequent's root stands at it) and its expressions.
    fn source_nodes(&self, found: &mut impl FnMut(NodeId)) {
        found(self.show);
        found(self.when.0);
        if let Some(fallback) = self.fallback {
            found(fallback.0);
        }
        if let Some(callback) = &self.callback {
            found(callback.callback.0);
        }
    }
}

fn element_sources(element: &crate::Element, found: &mut impl FnMut(NodeId)) {
    use crate::{AttrSlot, PlanExpr, SpreadEntry, SpreadValue};
    for slot in &element.attrs {
        let value = match slot {
            AttrSlot::Inline { expression, .. } => {
                if let Some((value, _)) = expression {
                    found(value.0);
                }
                continue;
            }
            AttrSlot::Write { value, .. } => value,
            AttrSlot::Children(children) => match &children.child {
                Some(child) => &child.value,
                None => continue,
            },
            AttrSlot::Event { handler, .. } => &handler.value,
            AttrSlot::Ref(reference) => &reference.value,
        };
        if let PlanExpr::Source(value) = value {
            found(value.0);
        }
    }
    if let Some(spread) = &element.spread {
        for entry in &spread.entries {
            match entry {
                SpreadEntry::Source { value, .. }
                | SpreadEntry::Prop {
                    value: SpreadValue::Expression { value, .. },
                    ..
                }
                | SpreadEntry::Key {
                    value: SpreadValue::Expression { value, .. },
                    ..
                } => {
                    found(value.0);
                }
                SpreadEntry::Prop { .. } | SpreadEntry::Key { .. } => {}
            }
        }
    }
    for child in &element.children {
        child.source_nodes(found);
    }
}

fn component_sources(component: &crate::Component, found: &mut impl FnMut(NodeId)) {
    use crate::{ComponentChild, PropEntry};
    for prop in &component.props {
        match prop {
            PropEntry::Value { value, .. }
            | PropEntry::Spread { value, .. }
            | PropEntry::Ref { value, .. } => found(value.0),
            PropEntry::Bare { .. } | PropEntry::Text { .. } => {}
        }
    }
    for child in &component.children {
        match child {
            ComponentChild::Text { .. } => {}
            ComponentChild::Expression { value, .. } | ComponentChild::Spread { value, .. } => {
                found(value.0);
            }
            ComponentChild::Node(node) => node.source_nodes(found),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Innermost;
    use oxc_syntax::node::NodeId;

    /// The tree against a scan of every range, ranges and questions interleaved, across the
    /// tree's growth (ids up to 5,000 from a tree of 64 leaves).
    #[test]
    fn innermost_is_the_scan() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |bound: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % u64::from(bound)) as u32
        };
        for round in 0..20 {
            let mut tree = Innermost::default();
            let mut ranges: Vec<(u32, u32)> = Vec::new();
            let span = 100 + 250 * round;
            for _ in 0..200 {
                let first = next(span);
                let last = first + next(span / 4 + 1);
                tree.push(
                    NodeId::from_usize(first as usize),
                    NodeId::from_usize(last as usize),
                );
                ranges.push((first, last));
                for _ in 0..10 {
                    let id = next(span * 2);
                    let scan = ranges
                        .iter()
                        .filter(|&&(first, last)| first <= id && id <= last)
                        .map(|&(first, _)| first)
                        .max();
                    assert_eq!(
                        tree.innermost(NodeId::from_usize(id as usize)),
                        scan,
                        "{id}"
                    );
                }
            }
        }
    }
}
