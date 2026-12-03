//! Coverage pragmas (`{/* istanbul ignore next */}`, `{/* c8 ignore next */}`), which legacy
//! moves onto the `children` getter they guard.
//!
//! Oxc attaches a comment to the token after it, so a pragma in an empty container hangs off the
//! container's `}` and goes with the JSX. Legacy re-attaches every pragma of a run (the empty
//! containers before a component's first other child, filtered text skipped, fragments
//! transparent) to the first pragma's start, a position no other node starts at, and gives the
//! component's `children` getter that span, so codegen prints the pragmas ahead of it. A run
//! just before a nested component that writes a `children` getter of its own goes to that
//! component's getter instead (Babel's comment placement); everywhere else (a native element, a
//! lowered `<Show>`) the pragmas are anchored all the same and print nowhere.
//!
//! All of it is syntactic, as legacy decides it before lowering anything: whether a nested
//! component writes a getter is legacy's own estimate (`is_dynamic_deep`, member expressions
//! dynamic whatever they read), not the plan's answer.
//!
//! No decision reads a node's span: the comments a container holds come from the association
//! `solid_syntax` made when the module was built ([`solid_syntax::trivia`]), and components are
//! keyed by node id. Only the pragmas' own spans are positions: the anchor a run is printed at.

use oxc_ast::ast::{BinaryOperator, Expression, JSXChild, JSXElement, JSXExpression, JSXFragment};
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_syntax::Module;

use crate::component::is_component_tag;
use crate::text::{decode_html_entities, trim_jsx_text};

/// The pragmas of a module, and where each component's `children` getter takes them.
#[derive(Debug, Default)]
pub struct Coverage {
    /// Each pragma comment's start, and the start it is re-attached to.
    pub anchors: FxHashMap<u32, u32>,
    /// The span a component's `children` getter takes, by the component element.
    getters: FxHashMap<NodeId, Span>,
}

impl Coverage {
    /// Legacy's `anchor_coverage_pragmas`. Without the word `ignore` the module has none.
    pub(crate) fn of(module: &Module<'_>) -> Self {
        let mut coverage = Coverage::default();
        if !module.source().contains("ignore") {
            return coverage;
        }
        let mut collector = Collector {
            module,
            anchors: FxHashMap::default(),
            incoming: FxHashMap::default(),
            getters: FxHashMap::default(),
        };
        collector.visit_program(&module.program);
        coverage.anchors = collector.anchors;
        coverage.getters = collector.getters;
        coverage
    }

    /// The span the `children` getter of the component at `element` takes, when pragmas lead it.
    pub(crate) fn getter_span(&self, element: &JSXElement<'_>) -> Option<Span> {
        self.getters.get(&element.node_id()).copied()
    }
}

enum Handoff {
    Parent(Vec<Span>),
    ToComponent { element: NodeId, pragmas: Vec<Span> },
}

struct Collector<'m, 'a> {
    module: &'m Module<'a>,
    anchors: FxHashMap<u32, u32>,
    incoming: FxHashMap<NodeId, Span>,
    getters: FxHashMap<NodeId, Span>,
}

impl<'a> Visit<'a> for Collector<'_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        // Legacy's `coverage_pragma_span_for`: a hand-off from the parent first, else the
        // element's own run, unless that run goes on to a nested component. Parents are visited
        // first, so the hand-off is known.
        let incoming = self.incoming.get(&element.node_id()).copied();
        let handoff = handoff(&element.children, self.module);
        let own = match &handoff {
            Some(Handoff::Parent(pragmas)) => pragmas.first().copied(),
            Some(Handoff::ToComponent { .. }) | None => None,
        };
        if let Some(span) = incoming.or(own) {
            self.getters.insert(element.node_id(), span);
        }
        if let Some(handoff) = handoff {
            let pragmas = match &handoff {
                Handoff::Parent(pragmas) | Handoff::ToComponent { pragmas, .. } => pragmas,
            };
            // Stacked incoming and own pragmas share one getter span: the hand-off's.
            if let Some(anchor) = incoming
                .map(|span| span.start)
                .or_else(|| pragmas.first().map(|span| span.start))
            {
                for pragma in pragmas {
                    self.anchors.insert(pragma.start, anchor);
                }
            }
            if let Handoff::ToComponent { element, pragmas } = handoff
                && let Some(first) = pragmas.first()
            {
                self.incoming.insert(element, *first);
            }
        }
        walk::walk_jsx_element(self, element);
    }
}

/// Where a run of pragmas belongs after Babel's `filterChildren`: the parent's getter, or the
/// getter of the nested component they sit just before (fragments transparent).
fn handoff(children: &[JSXChild<'_>], module: &Module<'_>) -> Option<Handoff> {
    let mut pending = Vec::new();
    for child in children {
        match child {
            JSXChild::ExpressionContainer(container)
                if matches!(container.expression, JSXExpression::EmptyExpression(_)) =>
            {
                pending.extend(pragma_comments(module, container));
            }
            JSXChild::Text(text) if is_filtered_text(&text.value) => {}
            JSXChild::Fragment(fragment) if pending.is_empty() => {
                return handoff(&fragment.children, module);
            }
            JSXChild::Element(element) if !pending.is_empty() => {
                return Some(
                    if is_component_tag(&element.opening_element.name)
                        && writes_children_getter(element, module)
                    {
                        Handoff::ToComponent {
                            element: element.node_id(),
                            pragmas: pending,
                        }
                    } else {
                        Handoff::Parent(pending)
                    },
                );
            }
            _ if !pending.is_empty() => return Some(Handoff::Parent(pending)),
            _ => {}
        }
    }
    None
}

/// Babel's `filterChildren` drops text that starts with a line break and is all whitespace.
fn is_filtered_text(raw: &str) -> bool {
    matches!(raw.chars().next(), Some('\r' | '\n')) && raw.chars().all(char::is_whitespace)
}

/// Legacy's estimate of whether a nested component writes a `children` getter.
fn writes_children_getter(element: &JSXElement<'_>, module: &Module<'_>) -> bool {
    let mut kinds = Vec::new();
    for child in &element.children {
        match child {
            JSXChild::Text(text) => {
                if !decode_html_entities(&trim_jsx_text(&text.value)).is_empty() {
                    kinds.push(false);
                }
            }
            JSXChild::ExpressionContainer(container) => {
                let Some(expression) = container.expression.as_expression() else {
                    continue;
                };
                // Legacy's own marker test: `@static`, whatever the option says.
                let marked = module
                    .jsx_trivia()
                    .container(container)
                    .and_then(|trivia| trivia.leading)
                    .is_some_and(|comment| module.comment_text(comment) == "@static");
                kinds.push(!marked && is_dynamic_deep(expression, true));
            }
            JSXChild::Element(_) | JSXChild::Fragment(_) => kinds.push(true),
            JSXChild::Spread(spread) => kinds.push(is_dynamic_deep(&spread.expression, false)),
        }
    }
    match kinds.as_slice() {
        [] => false,
        [only] => *only,
        _ => true,
    }
}

/// The spans of the pragma block comments in an empty container (line comments never count).
fn pragma_comments(
    module: &Module<'_>,
    container: &oxc_ast::ast::JSXExpressionContainer<'_>,
) -> Vec<Span> {
    let Some(trivia) = module.jsx_trivia().container(container) else {
        return Vec::new();
    };
    trivia
        .block_comments
        .iter()
        .copied()
        .filter(|&comment| is_pragma(module.comment_text(comment)))
        .collect()
}

/// `/^\s*(istanbul|c8)\s+ignore\b/`, `\b` ASCII-word based as in JS.
fn is_pragma(comment: &str) -> bool {
    let comment = comment.trim_start();
    ["istanbul", "c8"].iter().any(|tool| {
        let Some(rest) = comment.strip_prefix(tool) else {
            return false;
        };
        if !rest.chars().next().is_some_and(char::is_whitespace) {
            return false;
        }
        let Some(rest) = rest.trim_start().strip_prefix("ignore") else {
            return false;
        };
        !rest
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
    })
}

/// Babel's `isDynamic(expr, { checkMember: true, checkTags })` without bindings: any call,
/// tagged template, member access, spread or `in`, function bodies skipped; with `check_tags`,
/// JSX elements and non-empty fragments too.
fn is_dynamic_deep(value: &Expression<'_>, check_tags: bool) -> bool {
    if matches!(
        value,
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
    ) {
        return false;
    }
    let mut detector = Detector {
        dynamic: false,
        check_tags,
    };
    // Babel's traversal starts below the root: a root element's own attributes and children
    // are scanned even when tags do not count.
    match value {
        Expression::JSXElement(element) => {
            if check_tags {
                return true;
            }
            walk::walk_jsx_element(&mut detector, element);
        }
        Expression::JSXFragment(fragment) => {
            if check_tags && !fragment.children.is_empty() {
                return true;
            }
            walk::walk_jsx_fragment(&mut detector, fragment);
        }
        _ => detector.visit_expression(value),
    }
    detector.dynamic
}

struct Detector {
    dynamic: bool,
    check_tags: bool,
}

impl<'b> Visit<'b> for Detector {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'b>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, _: &oxc_ast::ast::CallExpression<'b>) {
        self.dynamic = true;
    }
    fn visit_import_expression(&mut self, _: &oxc_ast::ast::ImportExpression<'b>) {
        self.dynamic = true;
    }
    fn visit_tagged_template_expression(&mut self, _: &oxc_ast::ast::TaggedTemplateExpression<'b>) {
        self.dynamic = true;
    }
    fn visit_static_member_expression(&mut self, _: &oxc_ast::ast::StaticMemberExpression<'b>) {
        self.dynamic = true;
    }
    fn visit_computed_member_expression(&mut self, _: &oxc_ast::ast::ComputedMemberExpression<'b>) {
        self.dynamic = true;
    }
    fn visit_private_field_expression(&mut self, _: &oxc_ast::ast::PrivateFieldExpression<'b>) {
        self.dynamic = true;
    }
    fn visit_spread_element(&mut self, _: &oxc_ast::ast::SpreadElement<'b>) {
        self.dynamic = true;
    }
    fn visit_binary_expression(&mut self, it: &oxc_ast::ast::BinaryExpression<'b>) {
        if it.operator == BinaryOperator::In {
            self.dynamic = true;
            return;
        }
        walk::walk_binary_expression(self, it);
    }
    fn visit_jsx_element(&mut self, _: &JSXElement<'b>) {
        if self.check_tags {
            self.dynamic = true;
        }
    }
    fn visit_jsx_fragment(&mut self, it: &JSXFragment<'b>) {
        if self.check_tags && !it.children.is_empty() {
            self.dynamic = true;
        }
    }
    fn visit_function(&mut self, _: &oxc_ast::ast::Function<'b>, _: oxc_syntax::scope::ScopeFlags) {
    }
    fn visit_arrow_function_expression(&mut self, _: &oxc_ast::ast::ArrowFunctionExpression<'b>) {}
}
