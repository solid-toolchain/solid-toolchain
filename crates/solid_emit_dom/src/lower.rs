//! Lays out one template root: its markup, the positional walks to the nodes it touches, and the
//! operations that set it up, allocating names in the order legacy does.

use oxc_span::{SPAN, Span};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Diagnostic;
use solid_plan::{Element, Hole, Insert, InsertKind, PlanNode, Unsupported};

use crate::html::*;
use crate::{
    Declaration, DeclarationInit, DomEmitter, EffectSlot, InsertCall, Label, Marker, NodeInsert,
    NodeLayout, Operation, Refusal, RootLayout, RootLowering, Shape, Walk, register,
};

/// Where an element sits, for closing-tag omission.
#[derive(Clone, Default)]
pub(crate) struct CloseContext {
    last_element: bool,
    to_be_closed: Option<Vec<String>>,
}

impl CloseContext {
    fn root() -> Self {
        Self {
            last_element: true,
            to_be_closed: None,
        }
    }
}

/// A template under construction: the markup, and the `validate` variant (attribute-free,
/// every non-void tag closed).
pub(crate) struct TemplateHtml {
    pub(crate) html: String,
    pub(crate) closed: String,
    /// The attributes in `html` that decide how the parser builds their element
    /// (`solid_html::validate::decided_attributes`), each with the offset in `closed` where
    /// its tag's name ends: for [`TemplateHtml::decided`]. Empty for nearly every template.
    decided: Vec<(usize, String)>,
}

impl TemplateHtml {
    fn open(tag: &str) -> Self {
        Self {
            html: format!("<{tag}"),
            closed: format!("<{tag}"),
            decided: Vec::new(),
        }
    }

    /// After `tag`'s attributes were written to `html` from byte `start`: records those that
    /// decide its parse, at the end of `closed` (its `<tag`).
    fn decide(&mut self, tag: &str, start: usize) {
        if !solid_html::validate::attribute_decided(tag) {
            return;
        }
        let attributes = solid_html::validate::decided_attributes(tag, &self.html[start..]);
        if !attributes.is_empty() {
            self.decided.push((self.closed.len(), attributes));
        }
    }

    /// `closed` with the attributes that decide a parse (`decided`) in their tags: the markup
    /// the HTML parser builds as it builds `html`. `None` when no attribute decides.
    pub(crate) fn decided(&self) -> Option<String> {
        if self.decided.is_empty() {
            return None;
        }
        let mut markup = String::with_capacity(self.closed.len() + 32);
        let mut kept = 0;
        for (at, attributes) in &self.decided {
            markup.push_str(&self.closed[kept..*at]);
            markup.push_str(attributes);
            kept = *at;
        }
        markup.push_str(&self.closed[kept..]);
        Some(markup)
    }

    fn push_both(&mut self, text: &str) {
        // The scaling gate's work counter: the bytes copied.
        solid_kernel::work::add(2 * text.len());
        self.html.push_str(text);
        self.closed.push_str(text);
    }

    /// A nested element's opening `<tag`, written in place: an element's markup goes straight
    /// into its root's (a template per element appended to its parent's copied the markup once
    /// per ancestor, Θ(depth²)).
    fn push_open(&mut self, tag: &str) {
        self.push_both("<");
        self.push_both(tag);
    }

    fn len(&self) -> (usize, usize) {
        (self.html.len(), self.closed.len())
    }

    fn truncate(&mut self, (html, closed): (usize, usize)) {
        self.html.truncate(html);
        self.closed.truncate(closed);
        self.decided.retain(|(at, _)| *at <= closed);
    }
}

/// The state of laying out one template root, and the module-wide state every root shares
/// (through the [`RootLowering`] it lays out for).
pub(crate) struct Lowering<'r, 'e, 'o, 'n, 't, 'p> {
    pub(crate) emitter: &'e DomEmitter<'o>,
    pub(crate) source: &'e str,
    /// The module's names, imports, templates and delegated events, and the roots laid out so
    /// far.
    pub(crate) cx: &'r mut RootLowering<'e, 'o, 'n, 't, 'p>,
    pub(crate) declarations: Vec<Declaration>,
    pub(crate) operations: Vec<Operation<'p>>,
    /// The root's dynamic attribute bindings, for its one effect.
    pub(crate) effect_slots: Vec<EffectSlot>,
    /// Claim targets with a binding, claimed at the effect's tail.
    pub(crate) claims: Vec<String>,
    /// The last positional walk of the current parent, and its child index.
    last_walk: Option<(String, usize)>,
    /// A walk name a hole claimed as its marker, for the next template child to declare.
    pending_walk: Option<String>,
    /// The child the parked walk was claimed for: only it may declare the walk.
    pending_for: Option<*const PlanNode>,
    /// How many leading children the current parent drops (`<pre>`'s line break).
    dropped: usize,
    /// Whether an element of this root, or anything under it, compiles to an expression
    /// (`detect_expressions` of the element as a child): decided once per element, read by
    /// each [`Siblings`] table that holds it.
    expressions: FxHashMap<*const Element, bool>,
    /// The elements of this root found not to inline into their parent's template: each is
    /// tried once ([`DomEmitter::static_template`] answers from the element alone; trying it
    /// again at each ancestor made a deep root Θ(depth²)).
    not_static: FxHashSet<*const Element>,
    /// Hydratable output: the root holds a delegated event or a spread, so its setup ends by
    /// replaying the events the server-rendered DOM saw before hydration.
    pub(crate) replay_events: bool,
    /// The universal renderer lays out the element the components and fragments being laid
    /// out sit in (or the root has none): which transform's protocol they follow.
    pub(crate) universal: bool,
}

impl<'r, 'e, 'o, 'n, 't, 'p> Lowering<'r, 'e, 'o, 'n, 't, 'p> {
    /// A dev label's `loc`: `base:line:column` of `offset`, the column 1-based.
    pub(crate) fn loc(&self, base: &str, offset: u32) -> String {
        let (line, column) = self.cx.lines.line_column(self.source, offset);
        format!("{base}:{line}:{}", column + 1)
    }

    pub(crate) fn new(cx: &'r mut RootLowering<'e, 'o, 'n, 't, 'p>) -> Self {
        Self {
            universal: cx.emitter.is_universal(),
            emitter: cx.emitter,
            source: cx.source,
            cx,
            declarations: Vec::new(),
            operations: Vec::new(),
            effect_slots: Vec::new(),
            claims: Vec::new(),
            last_walk: None,
            pending_walk: None,
            pending_for: None,
            dropped: 0,
            expressions: FxHashMap::default(),
            not_static: FxHashSet::default(),
            replay_events: false,
        }
    }

    pub(crate) fn request(&mut self, helper: &str) {
        self.request_as(helper, helper);
    }

    /// Leaves the source subtree of `node` out of the output: the roots in it are never laid
    /// out.
    pub(crate) fn drop_source(&mut self, node: oxc_syntax::node::NodeId) {
        self.cx.layout.dropped.push(self.cx.extents, node);
    }

    /// Keeps the source subtree of `node` in the output, inside a dropped one.
    pub(crate) fn keep_source(&mut self, node: oxc_syntax::node::NodeId) {
        self.cx.layout.dropped.keep(self.cx.extents, node);
    }

    /// A textarea's default value replaces its children: they are dropped, with the roots in
    /// them.
    pub(crate) fn drop_children(&mut self, children: &[PlanNode]) {
        for child in children {
            self.cx.layout.dropped.push_node(self.cx.extents, child);
        }
    }

    /// `helper`'s import under the name it is `imported` as (a configured wrapper's).
    pub(crate) fn request_as(&mut self, helper: &str, imported: &str) {
        let import = self.emitter.helper_import(helper, self.universal);
        let suffix = if import.suffixed { "2" } else { "" };
        self.cx
            .imports
            .request_helper(import.rank, import.module, imported, suffix);
    }

    /// The memo helper, when `memoWrapper` is on.
    pub(crate) fn request_memo(&mut self) {
        if let Some(memo) = self.emitter.options.memo_wrapper {
            self.request_as("memo", memo);
        }
    }

    /// A lowering for another template root, sharing this one's module state.
    pub(crate) fn fresh(&mut self) -> Lowering<'_, 'e, 'o, 'n, 't, 'p> {
        Lowering::new(self.cx)
    }

    /// Lays out a node lowered in place: a template root, a universal root, a component call
    /// or a fragment, or another renderer's element laid out as a root of its own.
    pub(crate) fn node(&mut self, node: &'p PlanNode) -> Result<NodeLayout<'p>, Refusal> {
        match node {
            PlanNode::Element(element) if element.universal => self
                .native_root(element)
                .map(|native| NodeLayout::Native(Box::new(native))),
            PlanNode::Element(element) => {
                let mut lowering = self.fresh();
                lowering.universal = false;
                lowering.root(element).map(NodeLayout::Template)
            }
            PlanNode::Component(component) => self
                .component(component)
                .map(|component| NodeLayout::Component(Box::new(component))),
            PlanNode::Fragment(fragment) => self.fragment(fragment).map(NodeLayout::Fragment),
            PlanNode::Foreign(node) => Ok(NodeLayout::Root(solid_plan::RootKey::Jsx(*node))),
            PlanNode::Text { .. } | PlanNode::Insert(_) => {
                unreachable!("not lowered on its own")
            }
        }
    }

    /// Lays out a template root and registers its template, after its children's.
    pub(crate) fn root(mut self, element: &'p Element) -> Result<RootLayout<'p>, Refusal> {
        if let Some(error) = removed_attribute(element, self.source) {
            return Err(Refusal::Error(error));
        }
        let tag = element.tag.as_str();
        let element_id = self.cx.names.fresh("_el$");
        let wrapper = solid_html::xml_wrapper(tag, element.xmlns.as_deref());
        let skip_xmlns = wrapper.is_some() || tag == "svg" || tag == "math";
        let mut template = TemplateHtml::open(tag);
        let start = template.html.len();
        let (placeholder, content) =
            self.element_attributes(element, &element_id, skip_xmlns, &mut template.html)?;
        template.decide(tag, start);
        self.owner_context(element, &element_id);
        template.push_both(">");
        // Legacy checks the root as it replaced its children (a nested element as written).
        let replaced = content.is_some();
        if !is_void_element(tag) {
            if let Some(content) = content {
                // A textarea's default value replaces its children.
                self.drop_children(&element.children);
                template.push_both(&content);
            } else if placeholder && !element.flags.has_jsx_children {
                // A dynamic `textContent` writes into a single-space text node.
                template.html.push(' ');
            } else if tag != "noscript" {
                self.children(element, &element_id, &CloseContext::root(), &mut template)?;
            } else {
                // The DOM never renders a `<noscript>`'s children.
                self.drop_children(&element.children);
            }
        } else {
            // A void element has no children: they are dropped (#282).
            self.drop_children(&element.children);
        }
        // Every claimed marker is declared by the node it was claimed for (legacy left one
        // undeclared and gave its name to the next element walked, in another root).
        if self.pending_walk.is_some() {
            return Err(Unsupported::internal(element.span, "DOM marker never declared").into());
        }
        self.effect();
        if self.emitter.should_close(tag, &CloseContext::root()) {
            push_close(&mut template.html, tag);
        }
        if !is_void_element(tag) {
            push_close(&mut template.closed, tag);
        }
        let mut decided = template.decided();
        if let Some(wrapper) = wrapper {
            template.html = format!("<{wrapper}>{}</{wrapper}>", template.html);
            template.closed = format!("<{wrapper}>{}</{wrapper}>", template.closed);
            decided = decided.map(|decided| format!("<{wrapper}>{decided}</{wrapper}>"));
        }
        let declarations = std::mem::take(&mut self.declarations);
        let declarations = prune_unused_walks(declarations, &self.operations);
        // Every marker an insert uses is a node of this root.
        let names: FxHashSet<&str> = declarations
            .iter()
            .map(|declaration| declaration.name.as_str())
            .collect();
        let declared = |name: &str| name == element_id || names.contains(name);
        if self
            .operations
            .iter()
            .inspect(|_| solid_kernel::work::tick())
            .any(|operation| match operation {
                Operation::Insert(InsertCall {
                    marker: Some(Marker::Node(name)),
                    ..
                })
                | Operation::InsertNode(NodeInsert {
                    marker: Some(Marker::Node(name)),
                    ..
                }) => !declared(name),
                Operation::Insert(_)
                | Operation::InsertNode(_)
                | Operation::ClaimElement { .. }
                | Operation::OwnerContext { .. }
                | Operation::Write(_)
                | Operation::Event(_)
                | Operation::Ref(_)
                | Operation::Effect(_)
                | Operation::Spread(_) => false,
            })
        {
            return Err(Unsupported::internal(element.span, "DOM marker never declared").into());
        }
        let import_node = if replaced {
            element.flags.custom_element || element.flags.lazy_media
        } else {
            needs_import_node(element)
        };
        let flag = if wrapper.is_some() {
            Some(2)
        } else if import_node {
            Some(1)
        } else {
            None
        };
        let hydrate = self.emitter.options.hydratable;
        // A hydrating client adopts a document shell or a server-only element as the server
        // rendered it: it never builds its markup.
        let adopted =
            hydrate && (element.flags.server_only || matches!(tag, "html" | "head" | "body"));
        let template = (!adopted)
            .then(|| {
                self.request("template");
                register(
                    &mut self.cx.layout,
                    self.cx.names,
                    template,
                    decided,
                    flag,
                    element.span,
                )
            })
            .transpose()?;
        if hydrate {
            self.request("getNextElement");
        }
        if self.replay_events {
            self.request("runHydrationEvents");
        }
        Ok(RootLayout {
            span: element.span,
            template,
            hydrate,
            replay_events: self.replay_events,
            element: element_id,
            declarations,
            operations: self.operations,
        })
    }

    /// The custom-element owner context, right after the attribute operations.
    fn owner_context(&mut self, element: &Element, element_id: &str) {
        if self.emitter.captures_owner(element) {
            self.operations.push(Operation::OwnerContext {
                element: element_id.to_owned(),
                span: element.span,
            });
            self.request("getOwner");
        }
    }

    /// The children of an element with its own reference: template text and elements, the
    /// walks to the nodes that need one, and an `insert` per hole.
    fn children(
        &mut self,
        element: &'p Element,
        element_id: &str,
        context: &CloseContext,
        template: &mut TemplateHtml,
    ) -> Result<(), Refusal> {
        let saved_walk = self.last_walk.take();
        let saved_dropped = self.dropped;
        let result = self.children_inner(element, element_id, context, template);
        self.last_walk = saved_walk;
        self.dropped = saved_dropped;
        result
    }

    fn children_inner(
        &mut self,
        element: &'p Element,
        element_id: &str,
        context: &CloseContext,
        template: &mut TemplateHtml,
    ) -> Result<(), Refusal> {
        let emitter = self.emitter;
        let hydratable = emitter.options.hydratable;
        let children = &element.children;
        let child_context = emitter.child_close_context(&element.tag, context);
        let last = find_last_element(children, element.empty_value_at, hydratable);
        // Two or more holes: each gets its own truthy marker (solidjs/solid#2830). Hydratable
        // holes get a marker pair each instead.
        let per_slot = !hydratable && slot_count(children) > 1;
        // A hydrating client finds the children of `<html>` by tag (`getNextMatch`, from the
        // previous one found): browsers normalize the document shell.
        let match_tags = hydratable && element.tag == "html";
        let mut previous_match: Option<String> = None;
        let dropped = leading_line_break(&element.tag, children);
        self.dropped = dropped;
        let siblings = Siblings::new(children, dropped, |element| self.expressions(element));
        if dropped > 0 {
            template.push_both("\n");
        }
        let mut node_index = 0;
        let mut in_text_run = false;
        let mut index = dropped;
        while index < children.len() {
            #[cfg(solid_scaling)]
            {
                // The scaling gate's mutant (`solid_kernel::work::mutant`): a nested loop over
                // the siblings per child, uncounted.
                if solid_kernel::work::mutant("emitter-nested-loop") {
                    for sibling in children {
                        std::hint::black_box(sibling);
                    }
                }
            }
            match &children[index] {
                PlanNode::Text { value: text, .. } => {
                    template.push_both(&escape_text(text));
                    if !in_text_run {
                        self.text_walk(
                            children,
                            &siblings,
                            index,
                            element,
                            element_id,
                            &mut node_index,
                        )?;
                        in_text_run = true;
                    }
                }
                PlanNode::Insert(insert) if !insert.spread && insert.folded.is_some() => {
                    // The folded text replaces the expression, and the roots in it.
                    self.drop_children(std::slice::from_ref(&children[index]));
                    let text = insert
                        .folded
                        .clone()
                        .map(|v| v.into_text())
                        .unwrap_or_default();
                    template.push_both(&escape_text_value(&text));
                    if !in_text_run {
                        self.text_walk(
                            children,
                            &siblings,
                            index,
                            element,
                            element_id,
                            &mut node_index,
                        )?;
                        in_text_run = true;
                    }
                }
                PlanNode::Insert(insert) if !insert.spread => {
                    in_text_run = false;
                    let end = run_end(children, index);
                    // One hole boxed by text shares a `<!>` placeholder.
                    let shared = (!hydratable
                        && !per_slot
                        && siblings.static_text_before(index)
                        && siblings.static_text_from(end))
                    .then(|| {
                        template.push_both("<!>");
                        self.placeholder_walk(element, element_id, &mut node_index)
                    });
                    for run_index in index..end {
                        let PlanNode::Insert(insert) = &children[run_index] else {
                            unreachable!("a run holds holes only");
                        };
                        let marker = match &shared {
                            Some(name) => Some(Marker::Node(name.clone())),
                            None => self.slot_marker(
                                children,
                                &siblings,
                                run_index,
                                end,
                                per_slot,
                                element,
                                element_id,
                                &mut node_index,
                                template,
                            ),
                        };
                        self.insert(element, element_id, insert, marker);
                    }
                    index = end;
                    continue;
                }
                PlanNode::Insert(insert) => {
                    in_text_run = false;
                    let marker = self.slot_marker(
                        children,
                        &siblings,
                        index,
                        index + 1,
                        per_slot,
                        element,
                        element_id,
                        &mut node_index,
                        template,
                    );
                    self.insert(element, element_id, insert, marker);
                }
                PlanNode::Element(child) if child.universal => {
                    return Err(nesting_error(child, element, 6));
                }
                PlanNode::Element(child) => {
                    in_text_run = false;
                    let child_context = CloseContext {
                        last_element: Some(index) == last,
                        to_be_closed: child_context.clone(),
                    };
                    let mut dropped = Vec::new();
                    if emitter.static_template(
                        child,
                        &child_context,
                        &mut dropped,
                        &mut self.not_static,
                        template,
                    )? {
                        for node in dropped {
                            self.drop_source(node);
                        }
                        let claimed = self.take_claim(&children[index])?;
                        if claimed.is_some() || siblings.detect_expressions(children, index) {
                            let name = claimed.unwrap_or_else(|| self.cx.names.fresh("_el$"));
                            let lookup =
                                self.element_walk(child.span, element_id, node_index, &child.tag);
                            self.declarations.push(Declaration {
                                name: name.clone(),
                                span: element.span,
                                init: DeclarationInit::Walk(lookup),
                            });
                            self.last_walk = Some((name, node_index));
                            node_index += 1;
                        }
                    } else {
                        let claimed = self.take_claim(&children[index])?;
                        let child_id = self.dynamic_element(
                            child,
                            &child_context,
                            element_id,
                            node_index,
                            match_tags.then(|| previous_match.take()),
                            template,
                            claimed,
                        )?;
                        if match_tags {
                            previous_match = Some(child_id.clone());
                        }
                        self.last_walk = Some((child_id, node_index));
                        node_index += 1;
                    }
                }
                PlanNode::Component(component) => {
                    in_text_run = false;
                    self.request("insert");
                    // The component lowers before its marker is decided, so its names come first.
                    let node = self.component(component)?;
                    let marker = self.slot_marker(
                        children,
                        &siblings,
                        index,
                        index + 1,
                        per_slot,
                        element,
                        element_id,
                        &mut node_index,
                        template,
                    );
                    self.operations.push(Operation::InsertNode(NodeInsert {
                        span: element.span,
                        parent: element_id.to_owned(),
                        node: NodeLayout::Component(Box::new(node)),
                        marker,
                    }));
                }
                PlanNode::Fragment(fragment) => {
                    return Err(Refusal::Error(Diagnostic::error(
                        "solid/fragment-child",
                        fragment.span,
                        "Fragments and spread children are not implemented yet",
                    )));
                }
                PlanNode::Foreign(_) => {
                    return Err(
                        Unsupported::internal(element.span, "foreign child of an element").into(),
                    );
                }
            }
            index += 1;
        }
        if let Some(target) = self.pending_for
            && children.as_ptr_range().contains(&target)
        {
            return Err(Unsupported::internal(element.span, "DOM marker never declared").into());
        }
        Ok(())
    }

    /// A text run's start gets a walk when a hole claimed it, or when anything at or after it
    /// compiles to an expression.
    fn text_walk(
        &mut self,
        children: &[PlanNode],
        siblings: &Siblings,
        index: usize,
        element: &Element,
        element_id: &str,
        node_index: &mut usize,
    ) -> Result<(), Refusal> {
        let claimed = self.take_claim(&children[index])?;
        if claimed.is_some() || siblings.detect_expressions(children, index) {
            let name = claimed.unwrap_or_else(|| self.cx.names.fresh("_el$"));
            let lookup = self.walk(element.span, element_id, *node_index);
            self.declarations.push(Declaration {
                name: name.clone(),
                span: element.span,
                init: DeclarationInit::Walk(lookup),
            });
            self.last_walk = Some((name, *node_index));
            *node_index += 1;
        }
        Ok(())
    }

    /// A positional walk: from the parent's last walk when there is one before `index`, else
    /// `parent.firstChild.nextSibling...`.
    pub(crate) fn walk(&self, span: Span, parent: &str, index: usize) -> Walk {
        match &self.last_walk {
            Some((name, walk_index)) if *walk_index < index => Walk {
                span,
                base: name.clone(),
                first_child: false,
                siblings: index - walk_index,
                check: None,
            },
            _ => Walk {
                span,
                base: parent.to_owned(),
                first_child: true,
                siblings: index,
                check: None,
            },
        }
    }

    /// The walk to a child element: in dev hydratable output its last step checks the tag.
    fn element_walk(&mut self, span: Span, parent: &str, index: usize, tag: &str) -> Walk {
        let mut walk = self.walk(span, parent, index);
        let options = self.emitter.options;
        if options.hydratable && options.dev {
            self.request(if walk.first_child && walk.siblings == 0 {
                "getFirstChild"
            } else {
                "getNextSibling"
            });
            walk.check = Some(tag.to_owned());
        }
        walk
    }

    /// Hydratable output: a `<!$><!/>` pair around the nodes the server rendered for a hole, a
    /// walk to its start and `getNextMarker` to its end, unless the hole is its parent's only
    /// child.
    fn hydration_marker(
        &mut self,
        element: &Element,
        element_id: &str,
        node_index: &mut usize,
        template: &mut TemplateHtml,
    ) -> Option<Marker> {
        if !element.flags.several_children {
            return None;
        }
        template.push_both("<!$><!/>");
        let start = self.cx.names.fresh("_el$");
        let lookup = self.walk(element.span, element_id, *node_index);
        self.declarations.push(Declaration {
            name: start.clone(),
            span: element.span,
            init: DeclarationInit::Walk(lookup),
        });
        let end = self.cx.names.fresh("_el$");
        let current = self.cx.names.fresh("_el$");
        self.request("getNextMarker");
        self.declarations.push(Declaration {
            name: end.clone(),
            span: element.span,
            init: DeclarationInit::NextMarker {
                start,
                current: current.clone(),
            },
        });
        // What the server rendered between the pair is unknown: later walks start at its end.
        self.last_walk = Some((end.clone(), *node_index + 1));
        *node_index += 2;
        Some(Marker::Hydration { end, current })
    }

    /// A dedicated `<!>` placeholder's walk; the template text is the caller's.
    fn placeholder_walk(
        &mut self,
        element: &Element,
        element_id: &str,
        node_index: &mut usize,
    ) -> String {
        let name = self.cx.names.fresh("_el$");
        let lookup = self.walk(element.span, element_id, *node_index);
        self.declarations.push(Declaration {
            name: name.clone(),
            span: element.span,
            init: DeclarationInit::Walk(lookup),
        });
        self.last_walk = Some((name.clone(), *node_index));
        *node_index += 1;
        name
    }

    /// The marker a hole inserts before.
    #[allow(clippy::too_many_arguments)]
    fn slot_marker(
        &mut self,
        children: &[PlanNode],
        siblings: &Siblings,
        index: usize,
        following: usize,
        per_slot: bool,
        element: &Element,
        element_id: &str,
        node_index: &mut usize,
        template: &mut TemplateHtml,
    ) -> Option<Marker> {
        if self.emitter.options.hydratable {
            return self.hydration_marker(element, element_id, node_index, template);
        }
        if per_slot {
            if !siblings.boxed_by_text(index)
                && let Some(name) = self.claim_following_walk(children, siblings, index + 1)
            {
                return Some(Marker::Node(name));
            }
            template.push_both("<!>");
            return Some(Marker::Node(
                self.placeholder_walk(element, element_id, node_index),
            ));
        }
        // Between two texts the parser would merge them: a placeholder keeps them apart.
        if siblings.boxed_by_text(index) {
            template.push_both("<!>");
            return Some(Marker::Node(
                self.placeholder_walk(element, element_id, node_index),
            ));
        }
        if let Some(name) = self.claim_following_walk(children, siblings, following) {
            return Some(Marker::Node(name));
        }
        element.flags.several_children.then_some(Marker::Null)
    }

    /// The following template node's walk name, when it will get one: allocated now and parked
    /// for the node to declare.
    fn claim_following_walk(
        &mut self,
        children: &[PlanNode],
        siblings: &Siblings,
        start: usize,
    ) -> Option<String> {
        let (position, child) = children.iter().enumerate().nth(start)?;
        let template_node = match child {
            PlanNode::Text { .. } | PlanNode::Element(_) => true,
            PlanNode::Insert(insert) => !insert.spread && insert.folded.is_some(),
            PlanNode::Component(_) | PlanNode::Fragment(_) | PlanNode::Foreign(_) => false,
        };
        if !template_node || !siblings.detect_expressions(children, position) {
            return None;
        }
        let name = self.cx.names.fresh("_el$");
        self.pending_walk = Some(name.clone());
        self.pending_for = Some(child);
        Some(name)
    }

    /// The walk parked for `node`, if any. Only that node may take it: legacy let whatever node
    /// was walked next take a parked walk, and the check keeps that from coming back.
    fn take_claim(&mut self, node: &PlanNode) -> Result<Option<String>, Refusal> {
        if self.pending_walk.is_none() {
            return Ok(None);
        }
        if self.pending_for != Some(std::ptr::from_ref(node)) {
            return Err(Unsupported::internal(SPAN, "DOM marker never declared").into());
        }
        self.pending_for = None;
        Ok(self.pending_walk.take())
    }

    /// `insert(parent, value, marker)` for one hole.
    fn insert(
        &mut self,
        element: &Element,
        element_id: &str,
        insert: &'p Insert,
        marker: Option<Marker>,
    ) {
        self.request("insert");
        let options = self.emitter.options;
        let shape = match &insert.hole {
            Hole::Raw => Shape::Raw,
            Hole::Thunk => Shape::Thunk,
            Hole::Callee => Shape::Callee,
            Hole::Condition(condition) => {
                self.request_memo();
                let memoized = condition.memoizes().then(|| self.cx.names.fresh("_c$"));
                Shape::Condition {
                    condition: condition.clone(),
                    memoized,
                }
            }
        };
        let accessor = insert.kind == InsertKind::Dynamic || insert.function;
        // A hydrating hole read later that can render nodes gets an owner scope of its own.
        let scope = (options.hydratable && accessor && insert.renders_nodes).then(|| {
            self.request("scope");
            let function = match shape {
                Shape::Thunk | Shape::Condition { .. } => true,
                Shape::Raw | Shape::Callee | Shape::LoweredCallee => insert.bare_function,
            };
            if function {
                crate::Scope::Function
            } else {
                crate::Scope::Call
            }
        });
        let label = (options.binding_names && accessor).then(|| Label {
            name: format!("{}.children", element.tag),
            loc: options
                .location_base
                .map(|base| self.loc(base, insert.span.start)),
        });
        let value = match &insert.value {
            solid_plan::PlanExpr::Source(value) => crate::HoleValue::Source(*value),
            solid_plan::PlanExpr::Show(ternary) => crate::HoleValue::Show(ternary),
            solid_plan::PlanExpr::Folded(_) | solid_plan::PlanExpr::Synth(_) => {
                unreachable!("holes come from source")
            }
        };
        self.operations.push(Operation::Insert(InsertCall {
            span: element.span,
            parent: element_id.to_owned(),
            value,
            value_span: insert.span,
            shape,
            scope,
            marker,
            label,
        }));
    }

    /// A nested element that needs its own reference: its walk, its operations and its
    /// children's.
    #[allow(clippy::too_many_arguments)]
    fn dynamic_element(
        &mut self,
        element: &'p Element,
        context: &CloseContext,
        parent_id: &str,
        node_index: usize,
        // Under a hydrating `<html>`: the previous child found by its tag, if any.
        match_after: Option<Option<String>>,
        parent: &mut TemplateHtml,
        // The walk a hole parked for it.
        claimed: Option<String>,
    ) -> Result<String, Refusal> {
        let tag = element.tag.as_str();
        let element_id = claimed.unwrap_or_else(|| self.cx.names.fresh("_el$"));
        // The element's walk comes before its descendants': its slot is taken now and filled
        // once they are laid out (an insert at the position shifted every descendant's
        // declaration once per ancestor).
        let position = self.declarations.len();
        self.declarations.push(Declaration {
            name: element_id.clone(),
            span: element.span,
            init: DeclarationInit::Owner,
        });
        let template = parent;
        template.push_open(tag);
        let start = template.html.len();
        let (placeholder, content) =
            self.element_attributes(element, &element_id, false, &mut template.html)?;
        template.decide(tag, start);
        self.owner_context(element, &element_id);
        template.push_both(">");
        if let Some(content) = content {
            // A textarea's default value replaces its children.
            self.drop_children(&element.children);
            template.push_both(&content);
        } else if placeholder && !element.flags.has_jsx_children {
            template.html.push(' ');
        } else if tag != "noscript" && !is_void_element(tag) {
            self.children(element, &element_id, context, template)?;
        } else {
            // The DOM never renders a `<noscript>`'s children, and a void element has none:
            // its children are dropped, as the official compiler and the SSR build drop them
            // (#282: kept, they ran in the client only, and hydration then failed).
            self.drop_children(&element.children);
        }
        if self.emitter.should_close(tag, context) {
            push_close(&mut template.html, tag);
        }
        if !is_void_element(tag) {
            push_close(&mut template.closed, tag);
        }
        let init = match match_after {
            Some(previous) => {
                self.request("getNextMatch");
                let walk = match previous {
                    Some(previous) => Walk {
                        span: element.span,
                        base: previous,
                        first_child: false,
                        siblings: 1,
                        check: None,
                    },
                    None => Walk {
                        span: element.span,
                        base: parent_id.to_owned(),
                        first_child: true,
                        siblings: 0,
                        check: None,
                    },
                };
                DeclarationInit::NextMatch {
                    walk,
                    tag: tag.to_owned(),
                }
            }
            None => {
                DeclarationInit::Walk(self.element_walk(element.span, parent_id, node_index, tag))
            }
        };
        self.declarations[position].init = init;
        Ok(element_id)
    }
}

/// The error for the first removed 1.x attribute in a template root's native subtree, in
/// document order: the root lowers its whole template, so it reports it before anything else.
/// Components, fragments and holes are lowered (and checked) on their own.
fn removed_attribute(element: &Element, source: &str) -> Option<Diagnostic> {
    if let Some(removed) = element.removed.first() {
        let (line, column) = solid_kernel::location::line_column(source, removed.span.start);
        return Some(Diagnostic::error(
            "solid/removed-attribute",
            removed.span,
            format!("{} ({line}:{})", removed.message(&element.tag), column + 1),
        ));
    }
    element.children.iter().find_map(|child| match child {
        // Another renderer's element is lowered (and checked) on its own.
        PlanNode::Element(child) if child.universal => None,
        PlanNode::Element(child) => removed_attribute(child, source),
        PlanNode::Text { .. }
        | PlanNode::Insert(_)
        | PlanNode::Component(_)
        | PlanNode::Fragment(_)
        | PlanNode::Foreign(_) => None,
    })
}

/// Dynamic mode: a native element directly in another renderer's element is a compile error
/// (renderer boundaries need a component). Legacy's two transforms indent the hint by
/// `indent` spaces: the DOM's six, the universal one's eight.
pub(crate) fn nesting_error(child: &Element, parent: &Element, indent: usize) -> Refusal {
    Refusal::Error(Diagnostic::error(
        "solid/renderer-nesting",
        child.span,
        format!(
            "<{}> is not supported in <{}>.\n{:indent$}Wrap the usage with a component that would \
             render this element, eg. Canvas",
            child.tag, parent.tag, ""
        ),
    ))
}

/// Holes, components and spread children: the children that compile to `insert` calls.
fn slot_count(children: &[PlanNode]) -> usize {
    children
        .iter()
        .filter(|child| match child {
            PlanNode::Insert(insert) => insert.spread || insert.folded.is_none(),
            PlanNode::Component(_) => true,
            PlanNode::Text { .. }
            | PlanNode::Element(_)
            | PlanNode::Fragment(_)
            | PlanNode::Foreign(_) => false,
        })
        .count()
}

/// The last child that ends the template content: text, a folded value or a native element. With
/// two or more holes a trailing hole appends its own `<!>`, so nothing before it is last. In
/// hydratable output every hole appends markup, so the last child is. A value that folds to the
/// empty string (`empty_value_at`, no child) counts as content too, as in Babel.
fn find_last_element(
    children: &[PlanNode],
    empty_value_at: Option<usize>,
    hydratable: bool,
) -> Option<usize> {
    let last = find_last_child(children, hydratable)?;
    empty_value_at.is_none_or(|at| at <= last).then_some(last)
}

fn find_last_child(children: &[PlanNode], hydratable: bool) -> Option<usize> {
    if hydratable {
        return children.len().checked_sub(1);
    }
    let per_slot = slot_count(children) > 1;
    for (index, child) in children.iter().enumerate().rev() {
        let qualifies = match child {
            PlanNode::Text { .. } | PlanNode::Element(_) => true,
            PlanNode::Insert(insert) => !insert.spread && insert.folded.is_some(),
            PlanNode::Component(_) | PlanNode::Fragment(_) | PlanNode::Foreign(_) => false,
        };
        if qualifies {
            return Some(index);
        }
        if per_slot {
            return None;
        }
    }
    None
}

/// The end of the run of adjacent holes starting at `start`: written next to each other, none a
/// value that folds to text. A value that folds to text, as a literal or through a binding
/// (`` {` ${unit}`} `` with a `const unit`), is a text node of the template, as in Babel, and the
/// holes before it take it as their marker. (A value that folds to the empty string is no child.)
fn run_end(children: &[PlanNode], start: usize) -> usize {
    let mut index = start + 1;
    while let Some(PlanNode::Insert(insert)) = children.get(index) {
        if insert.spread || insert.folded.is_some() || !insert.follows_expression {
            break;
        }
        index += 1;
    }
    index
}

/// Text or a literal.
fn is_static_text(child: &PlanNode) -> bool {
    match child {
        PlanNode::Text { .. } => true,
        PlanNode::Insert(insert) => !insert.spread && insert.literal,
        PlanNode::Element(_)
        | PlanNode::Component(_)
        | PlanNode::Fragment(_)
        | PlanNode::Foreign(_) => false,
    }
}

/// What a child is to the nearest-text search: text ends it with yes, an element with no, and
/// holes and components are transparent (`None`).
fn nearest_text(child: &PlanNode) -> Option<bool> {
    match child {
        PlanNode::Text { .. } => Some(true),
        PlanNode::Insert(insert) if !insert.spread && insert.folded.is_some() => Some(true),
        PlanNode::Element(_) => Some(false),
        PlanNode::Insert(_)
        | PlanNode::Component(_)
        | PlanNode::Fragment(_)
        | PlanNode::Foreign(_) => None,
    }
}

/// The questions the children loop asks about the siblings before and after a child, answered
/// for every position of one parent's children in a forward and a reverse pass, so each answer
/// is a read (before, each was a scan of the prefix or the suffix: a parent of n children was
/// Θ(n²), FACTS2 §5 debt 2). Positions run from 0 to `children.len()`; the "before" answers
/// start at the parent's dropped leading children.
pub(crate) struct Siblings {
    flags: Vec<u8>,
}

impl Siblings {
    /// Anything at or after the position compiles to an expression.
    const EXPRESSIONS_FROM: u8 = 1;
    /// Text or a literal at or after the position.
    const STATIC_TEXT_FROM: u8 = 1 << 1;
    /// Text or a literal between the dropped children and the position.
    const STATIC_TEXT_BEFORE: u8 = 1 << 2;
    /// The nearest template-contributing child at or after the position is text.
    const TEXT_FROM: u8 = 1 << 3;
    /// The nearest template-contributing child before the position (after the dropped ones)
    /// is text.
    const TEXT_BEFORE: u8 = 1 << 4;

    /// `element_expressions` answers for an element child: whether it, or anything under it,
    /// compiles to an expression.
    fn new(
        children: &[PlanNode],
        dropped: usize,
        mut element_expressions: impl FnMut(&Element) -> bool,
    ) -> Self {
        let mut flags = vec![0u8; children.len() + 1];
        let mut after = 0u8;
        for (index, child) in children.iter().enumerate().rev() {
            solid_kernel::work::tick();
            let expression = match child {
                PlanNode::Insert(insert) => !insert.spread && insert.folded.is_none(),
                PlanNode::Component(_) => true,
                PlanNode::Element(element) => element_expressions(element),
                PlanNode::Text { .. } | PlanNode::Fragment(_) | PlanNode::Foreign(_) => false,
            };
            if expression {
                after |= Self::EXPRESSIONS_FROM;
            }
            if is_static_text(child) {
                after |= Self::STATIC_TEXT_FROM;
            }
            match nearest_text(child) {
                Some(true) => after |= Self::TEXT_FROM,
                Some(false) => after &= !Self::TEXT_FROM,
                None => {}
            }
            flags[index] = after;
        }
        let mut before = 0u8;
        for (index, child) in children.iter().enumerate().skip(dropped) {
            solid_kernel::work::tick();
            flags[index] |= before;
            if is_static_text(child) {
                before |= Self::STATIC_TEXT_BEFORE;
            }
            match nearest_text(child) {
                Some(true) => before |= Self::TEXT_BEFORE,
                Some(false) => before &= !Self::TEXT_BEFORE,
                None => {}
            }
        }
        if dropped <= children.len() {
            flags[children.len()] |= before;
        }
        Self { flags }
    }

    fn has(&self, index: usize, flag: u8) -> bool {
        self.flags.get(index).is_some_and(|flags| flags & flag != 0)
    }

    fn static_text_before(&self, index: usize) -> bool {
        self.has(index, Self::STATIC_TEXT_BEFORE)
    }

    fn static_text_from(&self, index: usize) -> bool {
        self.has(index, Self::STATIC_TEXT_FROM)
    }

    /// The nearest template-contributing siblings on both sides are text: holes and
    /// components are transparent, an element is not.
    fn boxed_by_text(&self, index: usize) -> bool {
        self.has(index, Self::TEXT_BEFORE) && self.has(index + 1, Self::TEXT_FROM)
    }

    /// Babel's `detectExpressions`: whether the child at `index` needs a positional reference,
    /// because the sibling before it is a hole or a component, or anything at or after it
    /// compiles to an expression.
    fn detect_expressions(&self, children: &[PlanNode], index: usize) -> bool {
        if index > 0 {
            match &children[index - 1] {
                PlanNode::Insert(insert) if !insert.spread && insert.folded.is_none() => {
                    return true;
                }
                PlanNode::Component(_) => return true,
                PlanNode::Insert(_)
                | PlanNode::Text { .. }
                | PlanNode::Element(_)
                | PlanNode::Fragment(_)
                | PlanNode::Foreign(_) => {}
            }
        }
        self.has(index, Self::EXPRESSIONS_FROM)
    }
}

impl Lowering<'_, '_, '_, '_, '_, '_> {
    /// Whether `element` as a child, or anything under it, compiles to an expression: once per
    /// element of the root (each parent's [`Siblings`] reads it).
    fn expressions(&mut self, element: &Element) -> bool {
        element_expressions(self.emitter, element, &mut self.expressions)
    }
}

fn element_expressions(
    emitter: &DomEmitter<'_>,
    element: &Element,
    memo: &mut FxHashMap<*const Element, bool>,
) -> bool {
    if let Some(&known) = memo.get(&std::ptr::from_ref(element)) {
        return known;
    }
    let own = emitter.captures_owner(element)
        || element.flags.claim_target
        || element.flags.expression_attrs
        || element.flags.runtime_named_attrs
        || (!emitter.options.inline_styles && element.flags.style_attribute);
    let expressions = own
        || element
            .children
            .iter()
            .inspect(|_| solid_kernel::work::tick())
            .any(|child| match child {
                PlanNode::Insert(insert) => !insert.spread && insert.folded.is_none(),
                PlanNode::Component(_) => true,
                PlanNode::Element(element) => element_expressions(emitter, element, memo),
                PlanNode::Text { .. } | PlanNode::Fragment(_) | PlanNode::Foreign(_) => false,
            });
    memo.insert(std::ptr::from_ref(element), expressions);
    expressions
}

/// Drops `var _el$N = _el$M.firstChild` / `.nextSibling` walks nothing reads (from the last
/// back, so a walk that only fed a dropped one goes too). Longer walks always stay.
fn prune_unused_walks(
    declarations: Vec<Declaration>,
    operations: &[Operation<'_>],
) -> Vec<Declaration> {
    let mut read: FxHashSet<&str> = FxHashSet::default();
    for operation in operations {
        solid_kernel::work::tick();
        match operation {
            Operation::ClaimElement { element }
            | Operation::OwnerContext { element, .. }
            | Operation::Write(crate::WriteCall { element, .. })
            | Operation::Event(crate::EventCall { element, .. })
            | Operation::Ref(crate::RefCall { element, .. })
            | Operation::Spread(crate::SpreadCall { element, .. }) => {
                read.insert(element);
            }
            Operation::Insert(InsertCall { parent, marker, .. })
            | Operation::InsertNode(NodeInsert { parent, marker, .. }) => {
                read.insert(parent);
                match marker {
                    Some(Marker::Node(name)) => {
                        read.insert(name);
                    }
                    Some(Marker::Hydration { end, current }) => {
                        read.insert(end);
                        read.insert(current);
                    }
                    Some(Marker::Null) | None => {}
                }
            }
            Operation::Effect(effect) => {
                read.extend(effect.slots.iter().map(|slot| slot.element.as_str()));
                read.extend(effect.claims.iter().map(String::as_str));
                read.extend(effect.owner.as_deref());
            }
        }
    }
    // The names read, and then the bases of the walks kept (a set: one lookup per walk; a
    // list made a root of n walks Θ(n²), FACTS2 §5 debt 2).
    let mut read: FxHashSet<String> = read.into_iter().map(str::to_owned).collect();
    let mut kept = Vec::with_capacity(declarations.len());
    for declaration in declarations.into_iter().rev() {
        match &declaration.init {
            DeclarationInit::Walk(walk) => {
                solid_kernel::work::tick();
                if walk.is_single_step() && !read.contains(&declaration.name) {
                    continue;
                }
                read.insert(walk.base.clone());
            }
            DeclarationInit::NextMatch { walk, .. } => {
                read.insert(walk.base.clone());
            }
            DeclarationInit::NextMarker { start, .. } => {
                read.insert(start.clone());
            }
            DeclarationInit::Owner => {}
        }
        kept.push(declaration);
    }
    kept.reverse();
    kept
}

impl DomEmitter<'_> {
    /// Whether the element gets its owner context at creation (custom elements, customized
    /// built-ins and slots).
    pub(crate) fn captures_owner(&self, element: &Element) -> bool {
        self.options.context_to_custom_elements
            && (element.tag == "slot" || element.flags.custom_element)
    }

    /// A nested element inlined into its parent's template, or `None` when it needs its own
    /// reference; `replaced` gets the source nodes of the children a textarea's default value
    /// replaces.
    ///
    /// Whether it is `None` depends on the element alone (the close context only decides the
    /// closing tags): `not_static` holds the elements already found `None`, answered again
    /// without a walk.
    fn static_template(
        &self,
        element: &Element,
        context: &CloseContext,
        replaced: &mut Vec<oxc_syntax::node::NodeId>,
        not_static: &mut FxHashSet<*const Element>,
        out: &mut TemplateHtml,
    ) -> Result<bool, Refusal> {
        let key = std::ptr::from_ref(element);
        if not_static.contains(&key) {
            return Ok(false);
        }
        let start = out.len();
        let inlined = self.inline_template(element, context, replaced, not_static, out)?;
        if !inlined {
            out.truncate(start);
            not_static.insert(key);
        }
        Ok(inlined)
    }

    fn inline_template(
        &self,
        element: &Element,
        context: &CloseContext,
        replaced: &mut Vec<oxc_syntax::node::NodeId>,
        not_static: &mut FxHashSet<*const Element>,
        template: &mut TemplateHtml,
    ) -> Result<bool, Refusal> {
        let tag = element.tag.as_str();
        if element.flags.claim_target || self.captures_owner(element) || element.spread.is_some() {
            return Ok(false);
        }
        template.push_open(tag);
        let start = template.html.len();
        let Some(content) = self.static_attributes(element, &mut template.html)? else {
            return Ok(false);
        };
        template.decide(tag, start);
        // A template attribute is a literal: the expressions it folds are dropped.
        for slot in &element.attrs {
            crate::attrs::slot_source(slot, &mut |node| replaced.push(node));
        }
        template.push_both(">");
        if let Some(content) = content {
            // A textarea's default value replaces its children.
            for child in &element.children {
                child.source_nodes(&mut |node| replaced.push(node));
            }
            template.push_both(&content);
        } else if tag != "noscript" && !is_void_element(tag) {
            let child_context = self.child_close_context(tag, context);
            let children = &element.children;
            let last = find_last_element(children, element.empty_value_at, self.options.hydratable);
            let dropped = leading_line_break(tag, children);
            if dropped > 0 {
                template.push_both("\n");
            }
            for (index, child) in children.iter().enumerate().skip(dropped) {
                match child {
                    PlanNode::Text { value: text, .. } => template.push_both(&escape_text(text)),
                    PlanNode::Insert(insert) if !insert.spread => {
                        let Some(value) = &insert.folded else {
                            return Ok(false);
                        };
                        // The folded text replaces the expression.
                        child.source_nodes(&mut |node| replaced.push(node));
                        template.push_both(&escape_text_value(&value.clone().into_text()));
                    }
                    PlanNode::Element(child) if child.universal => {
                        return Err(nesting_error(child, element, 6));
                    }
                    PlanNode::Element(child) => {
                        if !self.static_template(
                            child,
                            &CloseContext {
                                last_element: Some(index) == last,
                                to_be_closed: child_context.clone(),
                            },
                            replaced,
                            not_static,
                            template,
                        )? {
                            return Ok(false);
                        }
                    }
                    PlanNode::Insert(_)
                    | PlanNode::Component(_)
                    | PlanNode::Fragment(_)
                    | PlanNode::Foreign(_) => return Ok(false),
                }
            }
        } else {
            // The DOM never renders a `<noscript>`'s children, and a void element has none
            // (#282).
            for child in &element.children {
                child.source_nodes(&mut |node| replaced.push(node));
            }
        }
        if self.should_close(tag, context) {
            push_close(&mut template.html, tag);
        }
        if !is_void_element(tag) {
            push_close(&mut template.closed, tag);
        }
        Ok(true)
    }

    fn should_close(&self, tag: &str, context: &CloseContext) -> bool {
        if is_void_element(tag) {
            return false;
        }
        !context.last_element
            || !self.options.omit_last_closing_tag
            || context.to_be_closed.as_ref().is_some_and(|to_be_closed| {
                !self.options.omit_nested_closing_tags
                    || to_be_closed
                        .iter()
                        .any(|candidate| candidate == tag || candidate == "*")
            })
    }

    /// The closing context an element's children inherit.
    fn child_close_context(&self, tag: &str, context: &CloseContext) -> Option<Vec<String>> {
        if !self.should_close(tag, context) {
            return context.to_be_closed.clone().map(|mut to_be_closed| {
                if is_integration_point(tag) {
                    push_unique(&mut to_be_closed, "*");
                }
                to_be_closed
            });
        }
        if !self.options.omit_nested_closing_tags {
            return Some(Vec::new());
        }
        let mut to_be_closed = context.to_be_closed.clone().unwrap_or_else(|| {
            ALWAYS_CLOSE_ELEMENTS
                .iter()
                .map(|name| (*name).to_owned())
                .collect()
        });
        to_be_closed.retain(|name| name != "*");
        push_unique(&mut to_be_closed, tag);
        if tag == "form" || is_integration_point(tag) {
            push_unique(&mut to_be_closed, "*");
        }
        if tag == "li" {
            push_unique(&mut to_be_closed, "ol");
            push_unique(&mut to_be_closed, "ul");
        }
        if !BLOCK_ELEMENTS.contains(&tag) {
            for element in BLOCK_ELEMENTS {
                push_unique(&mut to_be_closed, element);
            }
        }
        Some(to_be_closed)
    }
}

fn push_unique(values: &mut Vec<String>, value: &str) {
    if !values.iter().any(|existing| existing == value) {
        values.push(value.to_owned());
    }
}

fn push_close(html: &mut String, tag: &str) {
    html.push_str("</");
    html.push_str(tag);
    html.push('>');
}

/// How many leading children a `<pre>` or `<listing>` drops: a leading run of text that is
/// exactly one line break, which the HTML parser would eat (the template writes `\n` instead).
fn leading_line_break(tag: &str, children: &[PlanNode]) -> usize {
    if !matches!(tag, "pre" | "listing") {
        return 0;
    }
    let mut html = String::new();
    let mut count = 0;
    for child in children {
        match child {
            PlanNode::Text { value: text, .. } => html.push_str(text),
            PlanNode::Insert(insert) if !insert.spread && insert.folded.is_some() => {
                let text = insert
                    .folded
                    .clone()
                    .map(|v| v.into_text())
                    .unwrap_or_default();
                html.push_str(&escape_text_value(&text));
            }
            PlanNode::Insert(_)
            | PlanNode::Element(_)
            | PlanNode::Component(_)
            | PlanNode::Fragment(_)
            | PlanNode::Foreign(_) => break,
        }
        count += 1;
    }
    let html = html.replace("\r\n", "\n").replace('\r', "\n");
    // The parser drops the line break the text decodes to.
    let line_break = if html.contains('&') {
        solid_plan::text::decode_html_entities(&html) == "\n"
    } else {
        html == "\n"
    };
    if line_break { count } else { 0 }
}

/// Whether the template must be cloned with `importNode`: a custom element, customized
/// built-in or lazy-loading media anywhere in it.
pub(crate) fn needs_import_node(element: &Element) -> bool {
    element.flags.custom_element
        || element.flags.lazy_media
        || element.children.iter().any(|child| match child {
            PlanNode::Element(child) => needs_import_node(child),
            PlanNode::Text { .. }
            | PlanNode::Insert(_)
            | PlanNode::Component(_)
            | PlanNode::Fragment(_)
            | PlanNode::Foreign(_) => false,
        })
}
