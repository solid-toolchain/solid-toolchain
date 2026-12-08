//! JSX classification: whether an expression can change after it is first read.
//!
//! An expression is dynamic when it contains a call, an `import()`, a tagged template, a member
//! access, a spread or an `in` test, outside any nested function. With tags checked, nested JSX
//! counts as dynamic too; without, nested JSX is skipped entirely. A member of an
//! `import * as ns` namespace is static at the top of the expression. A `/*@static*/` comment
//! before the expression marks it static.
//!
//! Every expression inside a JSX root gets both answers, computed bottom-up in one pass over
//! the tree, so a question costs a lookup instead of a walk. The same pass records where each
//! subtree that holds JSX ends ([`Extents`]), which the traversal and the splicers use to find
//! the roots inside a node without reading spans (a generated node has none to read).

use oxc_ast::{AstKind, ast::*};
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::{node::NodeId, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_syntax::Module;

use crate::AnalysisOptions;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dynamic {
    /// Dynamic when nested JSX counts as dynamic.
    pub with_tags: bool,
    /// Dynamic when nested JSX is skipped.
    pub without_tags: bool,
    /// A static-marker comment precedes the expression.
    pub marked: bool,
    /// The expression is JSX or holds JSX, inside functions too: a root of its own.
    pub has_jsx: bool,
    /// A spread attribute that opens with a static-marker comment (`{/*@static*/ ...value}`).
    pub opens_marked: bool,
}

impl Dynamic {
    /// The answer for `check_tags`, honoring the static marker when `use_marker`.
    pub fn is_dynamic(self, check_tags: bool, use_marker: bool) -> bool {
        let dynamic = if check_tags {
            self.with_tags
        } else {
            self.without_tags
        };
        dynamic && !(use_marker && self.marked)
    }
}

#[derive(Debug, Default)]
pub struct JsxFacts {
    /// By node id (semantic analysis numbers nodes densely from 0); `None` outside JSX.
    nodes: Vec<Option<Dynamic>>,
    /// How many nodes have an answer.
    answered: usize,
    extents: Extents,
    /// Whether a `this` lies inside JSX: otherwise no root replaces one.
    this_in_jsx: bool,
    /// Whether a template of the module's native elements may be one the HTML parser rebuilds
    /// (`solid_html::validate::Nesting`, over the JSX tree).
    may_restructure: bool,
    /// The first comment found where a static marker is read ([`JsxFacts::marker_comment`]).
    marker_comment: Option<Span>,
}

/// The nodes whose subtrees hold JSX, each with the last node of its subtree that holds JSX;
/// JSX's own nodes (elements, fragments, their attributes and containers) are left out, the plan
/// knows which roots each root holds. Semantic analysis numbers nodes in pre-order, so a subtree
/// is a range of ids from its node, and its JSX lies in the range up to that last node.
#[derive(Debug, Default)]
pub struct Extents(Vec<(NodeId, NodeId)>);

impl Extents {
    /// The last node holding JSX in `node`'s subtree, when it holds JSX and is not part of a
    /// JSX node.
    pub fn of(&self, node: NodeId) -> Option<NodeId> {
        let index = self.0.binary_search_by_key(&node, |&(node, _)| node).ok()?;
        Some(self.0[index].1)
    }

    /// Whether `node`'s subtree holds `inner`, `node` itself included.
    pub fn holds(&self, node: NodeId, inner: NodeId) -> bool {
        node == inner || (node < inner && self.of(node).is_some_and(|last| inner <= last))
    }
}

impl JsxFacts {
    pub fn get(&self, node: NodeId) -> Option<Dynamic> {
        self.nodes.get(node.index()).copied().flatten()
    }

    fn insert(&mut self, node: NodeId, dynamic: Dynamic) {
        let index = node.index();
        if index >= self.nodes.len() {
            self.nodes.resize(index + 1, None);
        }
        if self.nodes[index].replace(dynamic).is_none() {
            self.answered += 1;
        }
    }

    pub fn extents(&self) -> &Extents {
        &self.extents
    }

    /// Whether a `this` lies inside JSX (an element's or fragment's attributes or children).
    pub fn this_in_jsx(&self) -> bool {
        self.this_in_jsx
    }

    /// Whether a template built of the module's native elements may be one the HTML parser
    /// rebuilds (`solid_html::validate::Nesting` over the JSX tree): `false` when every one
    /// certainly round-trips, which a template validation then need not lay out. A tag-level
    /// superset: `true` says nothing.
    pub fn may_restructure(&self) -> bool {
        self.may_restructure
    }

    /// Whether a comment, whatever its text, sits where the analysis reads a static marker
    /// (`Module::comment_before`, `Module::opens_with_comment`): right before a JSX expression
    /// container's expression, right before a JSX element or fragment (a lowered `<Show>`'s
    /// ternary, and its callback's body), before a property's value in an object written as an
    /// attribute's whole value (a `style` or `class` object's, #323), or opening a spread (`{/*@static*/ ...value}`). Under
    /// some `staticMarker` that comment is the marker; where it is `false`, the module means
    /// the same under every marker. A superset of the analysis's own marker tests (W4).
    pub fn may_be_marked(&self) -> bool {
        self.marker_comment.is_some()
    }

    /// The comment that makes [`JsxFacts::may_be_marked`] hold: the first, in tree order, the
    /// analysis would compare with a marker (a run's first comment, `Module::is_marked`). What
    /// a host names when the build's marker is not attested (W4).
    pub fn marker_comment(&self) -> Option<Span> {
        self.marker_comment
    }

    pub fn len(&self) -> usize {
        self.answered
    }

    pub fn is_empty(&self) -> bool {
        self.answered == 0
    }
}

pub(crate) fn analyze(
    module: &Module<'_>,
    scoping: &Scoping,
    options: &AnalysisOptions<'_>,
    shows: Option<&crate::ShowFacts>,
) -> JsxFacts {
    let mut collector = Collector {
        substitutions: shows
            .map(|shows| shows.substitutions().collect())
            .unwrap_or_default(),
        shows: shows.filter(|shows| !shows.is_empty()),
        module,
        scoping,
        // Most modules spell no marker: the per-node comment search is skipped then.
        marker: Some(options.static_marker).filter(|&marker| module.has_marker(marker)),
        namespaces: namespace_imports(&module.program),
        stack: Vec::new(),
        jsx_depth: 0,
        nesting: solid_html::validate::Nesting::default(),
        xmlns: module.source().contains("xmlns"),
        commented: !module.comments().is_empty(),
        facts: JsxFacts::default(),
        unadjusted: FxHashMap::default(),
    };
    collector.visit_program(&module.program);
    collector.facts.may_restructure = collector.nesting.may_restructure();
    // Recorded as each subtree was left: sorted by node for lookups.
    collector.facts.extents.0.sort_unstable();
    collector.facts
}

/// A node of JSX's own structure: an element or fragment and the parts that can hold JSX.
fn is_jsx_structure(kind: AstKind<'_>) -> bool {
    matches!(
        kind,
        AstKind::JSXElement(_)
            | AstKind::JSXFragment(_)
            | AstKind::JSXOpeningElement(_)
            | AstKind::JSXAttribute(_)
            | AstKind::JSXSpreadAttribute(_)
            | AstKind::JSXExpressionContainer(_)
            | AstKind::JSXSpreadChild(_)
    )
}

/// A native element's tag as written (`None` for a component, a member or `this` tag); for a
/// namespaced one (`svg:rect`) `":"`, a tag [`solid_html::validate::Nesting`] never settles.
fn native_tag<'e>(element: &'e JSXElement<'_>) -> Option<&'e str> {
    match &element.opening_element.name {
        JSXElementName::Identifier(name) => Some(name.name.as_str()),
        JSXElementName::NamespacedName(_) => Some(":"),
        _ => None,
    }
    .filter(|_| !is_component_tag(&element.opening_element.name))
}

/// The locals of `import * as name` declarations.
fn namespace_imports(program: &Program<'_>) -> FxHashSet<SymbolId> {
    let mut symbols = FxHashSet::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) = specifier {
                symbols.insert(namespace.local.symbol_id());
            }
        }
    }
    symbols
}

/// What a node's subtree contributes to its parent, for both settings of `check_tags`.
#[derive(Clone, Copy, Default)]
struct Bits {
    with_tags: bool,
    without_tags: bool,
    /// JSX in the subtree (not part of the classification).
    jsx: bool,
    /// The last node of the subtree that holds JSX (not part of the classification).
    last: NodeId,
}

impl Bits {
    const BOTH: Self = Self {
        with_tags: true,
        without_tags: true,
        jsx: false,
        last: NodeId::ROOT,
    };
    const NONE: Self = Self {
        with_tags: false,
        without_tags: false,
        jsx: false,
        last: NodeId::ROOT,
    };

    fn or(self, other: Self) -> Self {
        Self {
            with_tags: self.with_tags || other.with_tags,
            without_tags: self.without_tags || other.without_tags,
            jsx: self.jsx || other.jsx,
            last: self.last.max(other.last),
        }
    }

    /// The classification of `self`, with the JSX of `children`.
    fn keeping(self, children: Bits) -> Self {
        Self {
            jsx: children.jsx,
            ..self
        }
    }
}

struct Collector<'m, 'a> {
    /// Each `u()` of a lowered `<Show>` callback, by the `when` legacy reads it as.
    substitutions: FxHashMap<NodeId, NodeId>,
    /// The `<Show>` elements legacy lowers, when there are any.
    shows: Option<&'m crate::ShowFacts>,
    module: &'m Module<'a>,
    scoping: &'m Scoping,
    /// The static marker, when a comment of the module reads it.
    marker: Option<&'m str>,
    namespaces: FxHashSet<SymbolId>,
    /// One entry per open node: the OR of what its finished children contribute.
    stack: Vec<Bits>,
    /// How many JSX roots enclose the current node; only nodes inside one are recorded.
    jsx_depth: u32,
    /// The native elements' nesting, for [`JsxFacts::may_restructure`].
    nesting: solid_html::validate::Nesting,
    /// Whether the source spells `xmlns` anywhere: otherwise no element has the attribute.
    xmlns: bool,
    /// Whether the module has a comment ([`JsxFacts::may_be_marked`] asks only then).
    commented: bool,
    facts: JsxFacts,
    /// Answers before the namespace rule, for the nodes it changed.
    unadjusted: FxHashMap<NodeId, Bits>,
}

impl<'a> Visit<'a> for Collector<'_, 'a> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        if self.facts.marker_comment.is_none() && self.commented {
            let module = self.module;
            self.facts.marker_comment = match kind {
                AstKind::JSXExpressionContainer(container) => container
                    .expression
                    .as_expression()
                    .and_then(|expression| module.marker_comment_before(expression.span().start)),
                AstKind::JSXElement(element) => module.marker_comment_before(element.span.start),
                AstKind::JSXFragment(fragment) => module.marker_comment_before(fragment.span.start),
                // A property's value in an object written (through parentheses) as an
                // attribute's whole value (`style={{ color: /*m*/ v }}`, #323: the compiler reads
                // the marker on a split `style` or `class` object's values, and the analysis
                // there only, `Placement::part`). Not any object inside JSX: a comment in a
                // handler's `setState({ a: /* note */ 1 })` is no marker anywhere.
                AstKind::JSXAttribute(attribute) => match &attribute.value {
                    Some(JSXAttributeValue::ExpressionContainer(container)) => container
                        .expression
                        .as_expression()
                        .and_then(|expression| match expression.without_parentheses() {
                            Expression::ObjectExpression(object) => object
                                .properties
                                .iter()
                                .find_map(|property| match property {
                                    ObjectPropertyKind::ObjectProperty(property) => {
                                        module.marker_comment_before(property.value.span().start)
                                    }
                                    _ => None,
                                }),
                            _ => None,
                        }),
                    _ => None,
                },
                // `{/*m*/ ...value}`, and `{.../*m*/ value}` (the argument's leading comment).
                AstKind::JSXSpreadAttribute(spread) => module
                    .opening_comment(spread.span.start + 1, spread.argument.span().start)
                    .or_else(|| module.marker_comment_before(spread.argument.span().start)),
                AstKind::JSXSpreadChild(spread) => module
                    .opening_comment(spread.span.start + 1, spread.expression.span().start)
                    .or_else(|| module.marker_comment_before(spread.expression.span().start)),
                _ => None,
            };
        }
        match kind {
            AstKind::JSXElement(element) => {
                self.jsx_depth += 1;
                // Once a template may restructure, the tracker reads nothing more.
                if !self.nesting.may_restructure()
                    && let Some(tag) = native_tag(element)
                {
                    let xmlns = || {
                        self.xmlns
                            && element.opening_element.attributes.iter().any(|attribute| {
                                matches!(attribute, JSXAttributeItem::Attribute(attribute)
                                if attribute.is_identifier("xmlns"))
                            })
                    };
                    // The open nodes' count: an element's JSX child enters one deeper (a
                    // child has no node of its own).
                    self.nesting
                        .enter(tag, self.stack.len(), !element.children.is_empty(), xmlns);
                }
            }
            AstKind::JSXFragment(_) => self.jsx_depth += 1,
            AstKind::ThisExpression(_) if self.jsx_depth > 0 => self.facts.this_in_jsx = true,
            _ => {}
        }
        self.stack.push(Bits::NONE);
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        let children = self.stack.pop().unwrap_or_default();
        let substituted = if self.substitutions.is_empty() {
            None
        } else {
            self.substitutions.get(&kind.node_id())
        };
        let (root, contribution) = match substituted {
            // A lowered `<Show>` callback's `u()` is a copy of `when`, classified (and
            // contributing) as `when` is; `when` is classified before the children.
            Some(when) => {
                let when = self.facts.get(*when).unwrap_or_default();
                let bits = Bits {
                    with_tags: when.with_tags,
                    without_tags: when.without_tags,
                    ..Bits::NONE
                };
                (bits, bits)
            }
            None => {
                let (root, contribution) = self.classify(kind, children);
                (root, self.lowered_show(kind).unwrap_or(contribution))
            }
        };
        // Only a subtree that holds JSX has an extent, and only its children that hold JSX
        // extend it: the roots it holds lie in them.
        let node = (contribution.jsx || self.jsx_depth > 0).then(|| kind.node_id());
        let last = match node {
            Some(node) if contribution.jsx => children.last.max(node),
            _ => NodeId::ROOT,
        };
        if let Some(node) = node.filter(|_| self.jsx_depth > 0) {
            let adjusted = self.namespace_member(kind, root);
            if adjusted.with_tags != root.with_tags || adjusted.without_tags != root.without_tags {
                self.unadjusted.insert(node, root);
            }
            let root = adjusted;
            // A copy of `when` lies where no comment precedes it.
            let marked = substituted.is_none()
                && self
                    .marker
                    .is_some_and(|marker| self.module.is_marked(kind.span().start, marker));
            let opens_marked = match (kind, self.marker) {
                (AstKind::JSXSpreadAttribute(spread), Some(marker)) => self
                    .module
                    .opens_with_marker(spread.span.start + 1, spread.argument.span().start, marker),
                _ => false,
            };
            self.facts.insert(
                node,
                Dynamic {
                    with_tags: root.with_tags,
                    without_tags: root.without_tags,
                    marked,
                    has_jsx: root.jsx,
                    opens_marked,
                },
            );
        }
        if let Some(node) = node
            && contribution.jsx
            && !is_jsx_structure(kind)
        {
            self.facts.extents.0.push((node, last));
        }
        if let Some(parent) = self.stack.last_mut() {
            *parent = parent.or(Bits {
                last,
                ..contribution
            });
        }
        if let AstKind::JSXElement(element) = kind
            && !self.nesting.may_restructure()
            && let Some(tag) = native_tag(element)
        {
            // Popped above: the depth it was entered at.
            self.nesting.leave(tag, self.stack.len());
        }
        if matches!(kind, AstKind::JSXElement(_) | AstKind::JSXFragment(_)) {
            self.jsx_depth -= 1;
        }
    }
}

impl Collector<'_, '_> {
    /// What a `<Show>` legacy lowers in place (`{when ? <>children</> : fallback}`, the child of
    /// an element or fragment) contributes to its parent: what the ternary reads, not an
    /// opaque element. Legacy classifies the parent after the rewrite.
    fn lowered_show(&self, kind: AstKind<'_>) -> Option<Bits> {
        let AstKind::JSXElement(element) = kind else {
            return None;
        };
        let lowering = self.shows?.get(element.node_id())?;
        if lowering.form != crate::ShowForm::Container {
            return None;
        }
        let ternary = crate::show::dynamics(&self.facts, element, lowering)?.ternary;
        Some(Bits {
            with_tags: ternary.with_tags,
            without_tags: ternary.without_tags,
            jsx: true,
            ..Bits::NONE
        })
    }

    /// The node's answer when asked about directly, and what it contributes to its parent.
    fn classify(&self, kind: AstKind<'_>, children: Bits) -> (Bits, Bits) {
        let (root, contribution) = classify_dynamic(kind, children);
        let jsx = matches!(kind, AstKind::JSXElement(_) | AstKind::JSXFragment(_));
        let with_jsx = |bits: Bits| Bits {
            jsx: jsx || children.jsx,
            ..bits
        };
        (with_jsx(root), with_jsx(contribution))
    }

    /// `ns.member` and `ns[static]` of a namespace import are static at the top of the question.
    fn namespace_member(&self, kind: AstKind<'_>, root: Bits) -> Bits {
        match kind {
            AstKind::StaticMemberExpression(member) if self.is_namespace(&member.object) => {
                Bits::NONE.keeping(root)
            }
            // Static when the property is: decided without the namespace rule on the property.
            AstKind::ComputedMemberExpression(member) if self.is_namespace(&member.object) => {
                let id = member.expression.node_id();
                self.unadjusted
                    .get(&id)
                    .copied()
                    .or_else(|| {
                        self.facts.get(id).map(|p| Bits {
                            with_tags: p.with_tags,
                            without_tags: p.without_tags,
                            ..Bits::NONE
                        })
                    })
                    .unwrap_or(root)
                    .keeping(root)
            }
            _ => root,
        }
    }

    fn is_namespace(&self, object: &Expression<'_>) -> bool {
        let Expression::Identifier(identifier) = object else {
            return false;
        };
        self.scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
            .is_some_and(|symbol| self.namespaces.contains(&symbol))
    }
}

/// A node's answer when asked about directly, and what it contributes to its parent, from what
/// its children contribute (the rule in the module documentation).
fn classify_dynamic(kind: AstKind<'_>, children: Bits) -> (Bits, Bits) {
    match kind {
        AstKind::CallExpression(_)
        | AstKind::ImportExpression(_)
        | AstKind::TaggedTemplateExpression(_)
        | AstKind::StaticMemberExpression(_)
        | AstKind::ComputedMemberExpression(_)
        | AstKind::PrivateFieldExpression(_)
        | AstKind::SpreadElement(_) => (Bits::BOTH, Bits::BOTH),
        AstKind::BinaryExpression(binary) if binary.operator == BinaryOperator::In => {
            (Bits::BOTH, Bits::BOTH)
        }
        // Function bodies run later; nothing inside makes the function itself dynamic.
        AstKind::Function(_) | AstKind::ArrowFunctionExpression(_) => (Bits::NONE, Bits::NONE),
        // Asked about directly, a JSX root is dynamic with tags checked; without, its own
        // attributes and children decide. Nested, it is opaque.
        AstKind::JSXElement(_) => (
            Bits {
                with_tags: true,
                without_tags: children.without_tags,
                ..Bits::NONE
            },
            Bits {
                with_tags: true,
                without_tags: false,
                ..Bits::NONE
            },
        ),
        AstKind::JSXFragment(fragment) => {
            let has_children = !fragment.children.is_empty();
            (
                Bits {
                    with_tags: has_children || children.with_tags,
                    without_tags: children.without_tags,
                    ..Bits::NONE
                },
                Bits {
                    with_tags: has_children,
                    without_tags: false,
                    ..Bits::NONE
                },
            )
        }
        _ => (children, children),
    }
}

/// Whether `expression`, asked about on its own (outside any JSX root, as a condition is), is
/// static by the rule in the module documentation, nested JSX counting as dynamic: no call,
/// `import()`, tagged template, member access, spread or `in` test outside a nested function,
/// and no JSX. A namespace import's member counts as a member access here.
///
/// An expression nested deeper than the constants' [`MAX_DEPTH`](crate::values::MAX_DEPTH) is
/// not static (fail closed): the walk recurses on the tree and stops descending there
/// ([`crate::depth`]), so asking costs a bounded stack however deep the expression (a member
/// chain of tens of thousands of links overflowed a 2 MiB thread, where the parser did not).
pub fn is_static_expression(expression: &Expression<'_>) -> bool {
    let mut standalone = Standalone {
        stack: vec![Bits::NONE],
        deeper: false,
    };
    standalone.visit_expression(expression);
    !standalone.deeper && !standalone.stack.pop().unwrap_or_default().with_tags
}

/// [`classify_dynamic`] over one expression's subtree.
struct Standalone {
    stack: Vec<Bits>,
    /// The subtree nests deeper than the walk descends.
    deeper: bool,
}

fn standalone_stop(standalone: &mut Standalone) -> bool {
    standalone.deeper
}

impl<'a> Visit<'a> for Standalone {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
        self.stack.push(Bits::NONE);
        if self.stack.len() > crate::values::MAX_DEPTH {
            self.deeper = true;
        }
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        let children = self.stack.pop().unwrap_or_default();
        let (_, contribution) = classify_dynamic(kind, children);
        if let Some(parent) = self.stack.last_mut() {
            *parent = parent.or(contribution);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if !self.deeper {
            oxc_ast_visit::walk::walk_expression(self, it);
        }
    }

    crate::depth::pruned!(standalone_stop);
}

/// `onX` with an upper-case `X`: an event handler, which the DOM output binds to a native
/// element's event and never tracks (the render plan's event slot, the SSR spread's skip).
pub fn is_event_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 2 && bytes[0] == b'o' && bytes[1] == b'n' && bytes[2].is_ascii_uppercase()
}

/// Babel's `trimWhitespace`: drop `\r`; in multiline text drop each continuation line's
/// indentation and every all-whitespace line, then join the lines with spaces (the first line
/// keeps its leading and the last its trailing whitespace); finally collapse whitespace runs to
/// one space.
pub fn trim_jsx_text(value: &str) -> String {
    let text = if value.contains('\r') {
        std::borrow::Cow::Owned(value.replace('\r', ""))
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    // Collapsing is a scan with one bit of state, so the kept lines are collapsed as they are
    // joined, with no joined copy.
    let mut collapsed = String::with_capacity(text.len());
    let mut in_whitespace = false;
    let mut collapse = |part: &str| {
        for character in part.chars() {
            if character.is_whitespace() {
                if !in_whitespace {
                    collapsed.push(' ');
                    in_whitespace = true;
                }
            } else {
                collapsed.push(character);
                in_whitespace = false;
            }
        }
    };
    if text.contains('\n') {
        let mut joined = false;
        for (index, line) in text.split('\n').enumerate() {
            let line = if index > 0 {
                line.trim_start_matches(char::is_whitespace)
            } else {
                line
            };
            if line.chars().all(char::is_whitespace) {
                continue;
            }
            if joined {
                collapse(" ");
            }
            collapse(line);
            joined = true;
        }
    } else {
        collapse(&text);
    }
    collapsed
}

/// Whether the transform keeps `child` among a component's `children` (`solid_plan`'s
/// component children, Babel's `filterChildren` with its `trimWhitespace`): an element, a
/// fragment, a spread child, an expression container with an expression, or text that trimming
/// leaves non-empty. A whitespace-only run with a line break, `{}` and `{/* … */}` are dropped.
pub fn component_child_kept(child: &JSXChild<'_>) -> bool {
    match child {
        JSXChild::Text(text) => !trim_jsx_text(&text.value).is_empty(),
        JSXChild::ExpressionContainer(container) => container.expression.as_expression().is_some(),
        JSXChild::Element(_) | JSXChild::Fragment(_) | JSXChild::Spread(_) => true,
    }
}

/// How many of a native element's JSX children render something (Babel's `filterChildren` and
/// `checkLength` count, which the render plans read): text but a whitespace-only run that starts with a
/// line break (a run of spaces alone counts), an expression container with an expression, an
/// element, a fragment, a spread child. `{}`, `{/* … */}` and a line break are none.
pub fn significant_children(children: &[JSXChild<'_>]) -> usize {
    children
        .iter()
        .filter(|child| match child {
            JSXChild::Text(text) => {
                let raw = text.value.as_str();
                let filtered = matches!(raw.chars().next(), Some('\r' | '\n'))
                    && raw.chars().all(char::is_whitespace);
                !filtered
                    && (raw.chars().any(|c| !c.is_whitespace()) || raw.chars().all(|c| c == ' '))
            }
            JSXChild::ExpressionContainer(container) => {
                !matches!(container.expression, JSXExpression::EmptyExpression(_))
            }
            _ => true,
        })
        .count()
}

/// The `children` attributes of `element` that hold a value in every build of Solid's JSX
/// transform: named `children` (not namespaced), a string or an expression container with an
/// expression. A bare one, `children={}` and a JSX value without braces are not: the
/// transforms disagree on them (official 2.0.3's DOM renders `<i>` for
/// `<div children={<i/>} children />`, its server nothing; the universal transform takes
/// `children={}` as no child).
fn valued_children_attributes<'e, 'a>(
    element: &'e JSXElement<'a>,
) -> impl Iterator<Item = &'e JSXAttribute<'a>> {
    element
        .opening_element
        .attributes
        .iter()
        .filter_map(|item| match item {
            JSXAttributeItem::Attribute(attribute)
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "children")
                    && match &attribute.value {
                        Some(JSXAttributeValue::StringLiteral(_)) => true,
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            container.expression.as_expression().is_some()
                        }
                        _ => false,
                    } =>
            {
                Some(&**attribute)
            }
            _ => None,
        })
}

/// The `children` attributes of a native element that no build renders (#355): the compiler
/// drops their JSX unevaluated, as official 2.0.3 does, in the DOM, the server's and the
/// universal output (#353). On a native element without a spread (a spread takes `children` as
/// a prop, which the DOM's `spread` keeps), each valued `children` attribute
/// ([`valued_children_attributes`]) beside JSX children that render something
/// ([`significant_children`]: both compilers write those), and each one a later valued one
/// shadows (the last is the child). Not one the element alone holds: a void element's (the
/// universal transform renders it), one a later `textContent` resets (the universal transform
/// knows no `textContent`), one beside children that render nothing (official 2.0.3 drops it,
/// ours renders it).
pub fn unrendered_children_attributes<'e, 'a>(
    element: &'e JSXElement<'a>,
) -> impl Iterator<Item = &'e JSXAttribute<'a>> {
    let native = !is_component_tag(&element.opening_element.name)
        && !element
            .opening_element
            .attributes
            .iter()
            .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)));
    let beside = native && significant_children(&element.children) > 0;
    let last = (native && !beside)
        .then(|| valued_children_attributes(element).last())
        .flatten()
        .map(|attribute| attribute.span);
    valued_children_attributes(element)
        .filter(move |attribute| native && (beside || Some(attribute.span) != last))
}

/// The `children` attribute a native element renders as its child in every build of Solid's
/// JSX transform (#355): on an element whose tag is a plain lowercase name, not void and not
/// a `textarea` (whose value replaces it), without a spread, without JSX children that render
/// anything ([`significant_children`]: an empty `{}` or a line break is left out too, which
/// official 2.0.3 lets drop the attribute) and without a content property (`innerHTML`,
/// `textContent`, `innerText`, in any namespace) that may replace it or reset it: the last
/// valued one ([`valued_children_attributes`]), whose value is an expression.
pub fn rendered_children_attribute<'e, 'a>(
    element: &'e JSXElement<'a>,
) -> Option<&'e Expression<'a>> {
    let JSXElementName::Identifier(tag) = &element.opening_element.name else {
        return None;
    };
    if !tag.name.starts_with(|c: char| c.is_ascii_lowercase())
        || solid_html::is_void_element(&tag.name)
        || tag.name == "textarea"
        || !element.children.is_empty()
    {
        return None;
    }
    for item in &element.opening_element.attributes {
        let JSXAttributeItem::Attribute(attribute) = item else {
            return None;
        };
        let name = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.as_str(),
            JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
        if matches!(name, "innerHTML" | "textContent" | "innerText") {
            return None;
        }
        // A `children` attribute the transforms disagree on (bare, `{}`, a JSX value without
        // braces, a namespaced one) beside it.
        if name == "children"
            && !valued_children_attributes(element).any(|valued| valued.span == attribute.span)
        {
            return None;
        }
    }
    match &valued_children_attributes(element).last()?.value {
        Some(JSXAttributeValue::ExpressionContainer(container)) => {
            container.expression.as_expression()
        }
        _ => None,
    }
}

// no-unassigned-vars:begin
/// A component's `ref` value as the compiler applies it: through `as`, `!` and `satisfies`.
pub fn component_ref_target<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

// no-unassigned-vars:end

/// The member of a component ref `a?.b`, or `a?.b!` (oxc keeps the `!` inside the chain): the
/// one optional chain with an assignment, `!!a && (a.b = r$)`.
pub fn guarded_ref_member<'b, 'a>(
    chain: &'b ChainExpression<'a>,
) -> Option<&'b oxc_allocator::Box<'a, StaticMemberExpression<'a>>> {
    let mut expression = match &chain.expression {
        ChainElement::StaticMemberExpression(member) => return guarded(member),
        ChainElement::TSNonNullExpression(inner) => &inner.expression,
        _ => return None,
    };
    loop {
        expression = match expression {
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::StaticMemberExpression(member) => return guarded(member),
            _ => return None,
        };
    }
}

fn guarded<'b, 'a>(
    member: &'b oxc_allocator::Box<'a, StaticMemberExpression<'a>>,
) -> Option<&'b oxc_allocator::Box<'a, StaticMemberExpression<'a>>> {
    (member.optional && matches!(member.object, Expression::Identifier(_))).then_some(member)
}

/// Whether every build of Solid's JSX transform drops a component's `ref` value unevaluated
/// (`solid_plan`'s `ComponentRef::Dropped`, as official 2.0.3 and the Babel plugin 2.0.3 do,
/// spread or not): through `as`, `!` and `satisfies` ([`component_ref_target`]), it is no ref
/// target, none of a function, an array, a call, `this`, an identifier, a member, or a guarded
/// `a?.b` ([`guarded_ref_member`]). Any other optional chain is not claimed: it is this
/// compiler's error (`solid/ref-optional-target`).
pub fn component_ref_dropped(expression: &Expression<'_>) -> bool {
    !matches!(
        component_ref_target(expression),
        Expression::Identifier(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::CallExpression(_)
            | Expression::ThisExpression(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::ChainExpression(_)
    )
}

/// The `ref` attributes of a component element that every build drops unevaluated
/// ([`component_ref_dropped`]).
pub fn dropped_component_refs<'e, 'a>(
    element: &'e JSXElement<'a>,
) -> impl Iterator<Item = &'e JSXAttribute<'a>> {
    let component = is_component_tag(&element.opening_element.name);
    element
        .opening_element
        .attributes
        .iter()
        .filter_map(move |item| match item {
            JSXAttributeItem::Attribute(attribute)
                if component
                    && matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
                    && matches!(&attribute.value, Some(JSXAttributeValue::ExpressionContainer(container))
                        if container.expression.as_expression().is_some_and(component_ref_dropped)) =>
            {
                Some(&**attribute)
            }
            _ => None,
        })
}

/// Whether evaluating `expression` calls anything (Babel's `callsOutsideFunctions`): a call,
/// `new`, a tagged template or `import()`, outside the functions in it.
pub fn calls_outside_functions(expression: &Expression<'_>) -> bool {
    #[derive(Default)]
    struct Calls(bool);
    impl<'a> Visit<'a> for Calls {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_call_expression(&mut self, _: &CallExpression<'a>) {
            self.0 = true;
        }
        fn visit_import_expression(&mut self, _: &ImportExpression<'a>) {
            self.0 = true;
        }
        fn visit_new_expression(&mut self, _: &NewExpression<'a>) {
            self.0 = true;
        }
        fn visit_tagged_template_expression(&mut self, _: &TaggedTemplateExpression<'a>) {
            self.0 = true;
        }
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
    }
    let mut calls = Calls::default();
    calls.visit_expression(expression);
    calls.0
}

/// The `ref` attributes of a native element beside a spread whose evaluation calls nothing
/// ([`calls_outside_functions`]): the server build drops them unevaluated, with the JSX in them
/// (#355; official 2.0.3 and the Babel plugin 2.0.3 alike, plain and hydratable), while the
/// client builds apply them.
pub fn server_dropped_refs<'e, 'a>(
    element: &'e JSXElement<'a>,
) -> impl Iterator<Item = &'e JSXAttribute<'a>> {
    let attributes = &element.opening_element.attributes;
    let spread = !is_component_tag(&element.opening_element.name)
        && attributes
            .iter()
            .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)));
    attributes.iter().filter_map(move |item| match item {
        JSXAttributeItem::Attribute(attribute)
            if spread
                && matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
                && matches!(&attribute.value, Some(JSXAttributeValue::ExpressionContainer(container))
                    if container.expression.as_expression().is_some_and(|value| !calls_outside_functions(value))) =>
        {
            Some(&**attribute)
        }
        _ => None,
    })
}

/// Whether the compiler renders a tag as a component (Babel's `isComponent`, which the render
/// plans follow): a capitalized, `_` or `$` initial, a member expression or `this`.
#[inline]
pub fn is_component_tag(name: &JSXElementName<'_>) -> bool {
    match name {
        JSXElementName::Identifier(_) | JSXElementName::NamespacedName(_) => false,
        JSXElementName::IdentifierReference(identifier) => identifier
            .name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_uppercase() || first == '_' || first == '$'),
        JSXElementName::MemberExpression(_) | JSXElementName::ThisExpression(_) => true,
    }
}
