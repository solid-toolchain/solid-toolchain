//! The JSX a user component is handed as props and may not insert in place
//! ([`CheckCx::in_props_not_in_place`]): the elements written in a component element's
//! children or attribute values, at any depth, unless the component is one of the runtime's
//! control flow built-ins that renders its children in place (`<Show>`, `<Switch>`, `<Match>`,
//! `<For>`, `<Repeat>`), or a component of this module proven to insert that prop in place
//! (#118, below).
//!
//! A component decides when, and whether, what it is handed is created and inserted: it may
//! resolve its children (`children(() => props.children)`, or read the getter) and insert them
//! later, elsewhere or never. During hydration the elements created while outside the document
//! claim the server's hydration keys at a different time than the server rendered them, so two
//! forms that create their elements at different moments (`.map`'s rows when the children are
//! read, `<For>`'s when its accessor is) hydrate the module's later elements differently
//! (`solid/prefer-for`, crates/solid_fuzz README F3).
//!
//! # Inserted in place (#118)
//!
//! A prop `key` of a component `C` is **inserted in place** when the getter is read only where
//! the compiler inserts it, so that whatever reading it creates is created inside that
//! insertion, as `<For>`'s rows are:
//!
//! - The tag names `C`'s binding and the call graph holds the function it is bound to
//!   ([`solid_semantic::Calls::bound`]: a declaration or a plain `const`, through plain
//!   aliases; nothing in an opaque module: a classic script, `eval`, `with`), under Solid's JSX
//!   transform ([`solid_semantic::Calls::solid_jsx`]); not `async` and no generator. The tag
//!   has no spread attribute (a spread merges the props object).
//! - The function has one parameter, a plain identifier (no pattern: destructuring reads every
//!   getter it names when the component runs; no default, no rest), and every use of it is a
//!   static member read (`props.title`): never passed, spread, aliased, written, read at a
//!   computed key or as a tag. Nor reached another way: a `function` whose code reads
//!   `arguments` (`arguments[0]` is the props object; arrows inside it share it, nested
//!   `function`s have their own: `solid_semantic::origins::reads_arguments`' rule, #135 B1) is
//!   not proven.
//! - `props.key` is read at most once, and that read is the whole expression of a JSX child
//!   (`<div>{props.children}</div>`, parentheses and TypeScript wrappers aside) whose parent is
//!   a native element, or that sits in the children or an attribute of a component proven for
//!   that prop, possibly through in-place built-ins' children
//!   (`<Inner><Show when={…}>{props.children}</Show></Inner>`: equal to inlining the read into
//!   `Inner`'s own in-place slot; at the root, `<div><Show>{props.children}</Show></div>` is
//!   not proven), written in the function's own code (no nested function), in JSX the
//!   function returns (an arrow's expression body, or a `return` statement of its body's own
//!   statements) through native elements, fragments, the children of the in-place built-ins,
//!   and the props of components this rule proves for that prop, transitively (at most
//!   [`MAX_HOPS`] components deep; a cycle is not proven). Not read anywhere else: no
//!   `children()` helper, no `.map` over it, no read in an effect, a memo, a condition, an
//!   attribute or a callback. Never read at all is in place too (neither form creates
//!   anything).
//!
//! The compiler inserts such a child with `insert(el, () => props.key)`: the getter runs
//! inside the insertion's render effect, where `.map`'s rows are created, and where `<For>` is
//! created and its rows read, in both programs at the same point of the owner tree.
//!
//! Local only: an imported component is never proven (module summaries do not carry the fact;
//! a follow-up).
//!
//! # Cost
//!
//! One walk of the module on first use (asked by `solid/prefer-for` only once it has a fix to
//! offer), with the call graph ([`CheckCx::calls`]); one proof per (component, key) a region
//! names, memoized; then outermost ranges, binary search. Past the depth gate
//! ([`CheckCx::depth`]: the walk recurses on the tree) nothing is walked and every span counts
//! as handed to a component.

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_kernel::Span;
use solid_semantic::Calls;
use solid_semantic::calls::FnId;

use crate::CheckCx;
use crate::model::built_in_in_scope;
use crate::rules::{Scopes, unwrap_ts};

pub(crate) type Cells = OnceCell<Vec<Span>>;

/// The built-ins that render their children in place, when they render them.
const IN_PLACE: &[&str] = &["Show", "Switch", "Match", "For", "Repeat"];

/// The deepest chain of components a proof follows (`A` inserts its children as `B`'s, `B` as
/// `C`'s, ...): past it, not proven.
pub(crate) const MAX_HOPS: u8 = 8;

impl CheckCx<'_, '_> {
    /// Whether `span` lies in a user component element's children or attribute values, unless
    /// that component is proven to insert the prop in place (see the module documentation).
    pub fn in_props_not_in_place(&self, span: Span) -> bool {
        let ranges = self.shared.component_props.get_or_init(|| {
            // The walk recurses on the tree: past the depth gate, every span is withheld.
            if self.depth().is_err() {
                return vec![Span::new(0, u32::MAX)];
            }
            let calls = self.calls();
            let mut find = Find {
                cx: self,
                calls,
                scoping: &self.facts.scoping,
                solid_jsx: calls.solid_jsx(),
                scopes: Scopes::default(),
                regions: Vec::new(),
                records: Vec::new(),
                params: FxHashMap::default(),
                frames: Vec::new(),
                context: Vec::new(),
                nones_at: Vec::new(),
                jsx_parent: false,
            };
            find.visit_program(&self.module.program);
            find.unproven()
        });
        let at = ranges.partition_point(|range| range.start <= span.start);
        at > 0 && ranges[at - 1].end >= span.end
    }
}

/// A prop of a component of this module: the function the call graph binds a tag to, and the
/// key.
type Prop<'a> = (FnId, &'a str);

/// How a function with one plain parameter uses it.
struct Record<'a> {
    span: oxc_span::Span,
    /// `async` or a generator.
    deferred: bool,
    /// A use of the parameter that is not a static member read.
    broken: bool,
    /// Each key read: the reads that are in place (with the props they pass through), and the
    /// others.
    keys: FxHashMap<&'a str, Reads<'a>>,
}

#[derive(Default)]
struct Reads<'a> {
    in_place: u32,
    other: u32,
    /// The components the first in-place read passes through, innermost last (a second read
    /// is no proof whatever its path).
    through: Vec<Prop<'a>>,
}

impl<'a> Record<'a> {
    fn key(&mut self, key: &'a str) -> &mut Reads<'a> {
        self.keys.entry(key).or_default()
    }
}

struct Frame {
    /// The function's record, when it has one plain parameter.
    record: Option<usize>,
    /// The JSX it returns, in source order: an arrow's expression body, its body's own
    /// `return` statements'.
    roots: Vec<oxc_span::Span>,
    /// [`Find::context`]'s length at entry.
    base: usize,
    /// The record of the function whose `arguments` this one's code reads: its own for a
    /// `function`, the enclosing one's for an arrow (arrows have none of their own).
    arguments: Option<usize>,
}

struct Find<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    calls: &'s Calls,
    scoping: &'s Scoping,
    solid_jsx: bool,
    scopes: Scopes,
    /// Every component element's prop region: its span, and the prop (`None`: not of a
    /// component of this module, or a spread).
    regions: Vec<(oxc_span::Span, Option<Prop<'a>>)>,
    records: Vec<Record<'a>>,
    /// The records, by parameter.
    params: FxHashMap<SymbolId, usize>,
    frames: Vec<Frame>,
    /// The JSX the walk is in, outermost first: `Some` for a component's prop, `None` for any
    /// other position that is no insertion in place (an attribute of a native element or a
    /// built-in, an expression, a spread, JSX the function does not return).
    context: Vec<Option<Prop<'a>>>,
    /// The `None` entries of [`Find::context`] up to each, inclusive.
    nones_at: Vec<u32>,
    /// The node visited next is JSX written directly in JSX (a child, an attribute's value).
    jsx_parent: bool,
}

/// What a tag renders.
enum Tag {
    Native,
    BuiltIn,
    /// A user component, and its function when it is one of this module's (`None` otherwise).
    Component(Option<FnId>),
}

impl<'a> Find<'_, '_, 'a> {
    fn record_of(&self, identifier: &IdentifierReference<'_>) -> Option<usize> {
        if self.params.is_empty() {
            return None;
        }
        let symbol = self
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        self.params.get(&symbol).copied()
    }

    fn tag(&self, name: &JSXElementName<'a>) -> Tag {
        match name {
            JSXElementName::Identifier(_) | JSXElementName::NamespacedName(_) => Tag::Native,
            JSXElementName::IdentifierReference(name) => {
                let cx = self.cx;
                if IN_PLACE.contains(&name.name.as_str())
                    && built_in_in_scope(
                        &cx.facts.scoping,
                        cx.imports(),
                        cx.options.built_ins,
                        self.scopes.current(),
                        &name.name,
                    )
                {
                    return Tag::BuiltIn;
                }
                let function = self
                    .solid_jsx
                    .then(|| name.reference_id.get())
                    .flatten()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                    .and_then(|symbol| self.calls.bound(symbol));
                Tag::Component(function)
            }
            JSXElementName::MemberExpression(_) | JSXElementName::ThisExpression(_) => {
                Tag::Component(None)
            }
        }
    }

    fn push(&mut self, entry: Option<Prop<'a>>) {
        let nones = self.nones() + u32::from(entry.is_none());
        self.context.push(entry);
        self.nones_at.push(nones);
    }

    fn pop(&mut self) {
        self.context.pop();
        self.nones_at.pop();
    }

    /// The `None` entries in the context.
    fn nones(&self) -> u32 {
        self.nones_at.last().copied().unwrap_or(0)
    }

    /// The `None` entries in the context's first `len`.
    fn nones_before(&self, len: usize) -> u32 {
        len.checked_sub(1).map_or(0, |last| self.nones_at[last])
    }

    /// Walks `f` under `entry` in the context.
    fn under(&mut self, entry: Option<Prop<'a>>, jsx_parent: bool, f: impl FnOnce(&mut Self)) {
        self.push(entry);
        let outer = std::mem::replace(&mut self.jsx_parent, jsx_parent);
        f(self);
        self.jsx_parent = outer;
        self.pop();
    }

    /// An attribute's or a child's expression container: JSX written directly stays in the
    /// insertion (`header={<div />}`, under `entry` when it is an attribute's: `None` for a
    /// child), anything else is not.
    fn container(
        &mut self,
        container: &JSXExpressionContainer<'a>,
        entry: Option<Option<Prop<'a>>>,
    ) {
        solid_kernel::work::tick();
        match &container.expression {
            JSXExpression::EmptyExpression(_) => {}
            expression => {
                let expression = expression.to_expression();
                let direct = matches!(
                    unwrap_ts(expression),
                    Expression::JSXElement(_) | Expression::JSXFragment(_)
                );
                match (direct, entry) {
                    (true, None) => {
                        let outer = std::mem::replace(&mut self.jsx_parent, true);
                        self.visit_expression(expression);
                        self.jsx_parent = outer;
                    }
                    (true, Some(entry)) => {
                        self.under(entry, true, |find| find.visit_expression(expression));
                    }
                    (false, _) => self.under(None, false, |find| find.visit_expression(expression)),
                }
            }
        }
    }

    /// A child `{props.key}` of `parent` read in place: records it and answers `true`.
    fn child_read(&mut self, container: &JSXExpressionContainer<'a>, native_parent: bool) -> bool {
        let Some(expression) = container.expression.as_expression() else {
            return false;
        };
        let Expression::StaticMemberExpression(member) = unwrap_ts(expression) else {
            return false;
        };
        let Expression::Identifier(object) = &member.object else {
            return false;
        };
        let Some(record) = self.record_of(object) else {
            return false;
        };
        let Some(frame) = self.frames.last() else {
            return false;
        };
        let base = frame.base;
        // Every entry since the function's own is a component's prop: no `None` among them
        // (counted, not scanned).
        let in_place = frame.record == Some(record)
            && (native_parent
                || matches!(self.context.last(), Some(Some(_))) && self.context.len() > base)
            && self.nones() == self.nones_before(base);
        if !in_place {
            return false;
        }
        let key = member.property.name.as_str();
        let first = self.records[record]
            .keys
            .get(key)
            .is_none_or(|reads| reads.in_place == 0);
        // A second read is no proof whatever its path: the path is kept for the first only.
        let through: Vec<Prop<'a>> = if first {
            self.context[base..].iter().flatten().copied().collect()
        } else {
            Vec::new()
        };
        let reads = self.records[record].key(key);
        reads.in_place += 1;
        reads.through = through;
        solid_kernel::work::tick();
        true
    }

    fn children(&mut self, children: &[JSXChild<'a>], native: bool) {
        for child in children {
            match child {
                JSXChild::Text(_) => {}
                JSXChild::ExpressionContainer(container) => {
                    if !self.child_read(container, native) {
                        self.container(container, None);
                    }
                }
                JSXChild::Element(element) => {
                    let outer = std::mem::replace(&mut self.jsx_parent, true);
                    self.visit_jsx_element(element);
                    self.jsx_parent = outer;
                }
                JSXChild::Fragment(fragment) => {
                    let outer = std::mem::replace(&mut self.jsx_parent, true);
                    self.visit_jsx_fragment(fragment);
                    self.jsx_parent = outer;
                }
                JSXChild::Spread(spread) => {
                    self.under(None, false, |find| find.visit_jsx_spread_child(spread));
                }
            }
        }
    }

    /// The JSX the walk enters here is no insertion in place unless written in JSX or returned
    /// by the function.
    fn rooted(&self, span: oxc_span::Span) -> bool {
        self.jsx_parent
            || self.frames.last().is_some_and(|frame| {
                frame
                    .roots
                    .binary_search_by_key(&span.start, |root| root.start)
                    .is_ok_and(|at| frame.roots[at] == span)
            })
    }

    fn function(
        &mut self,
        params: &FormalParameters<'a>,
        deferred: bool,
        arrow: bool,
        span: oxc_span::Span,
    ) -> Frame {
        let record = match (params.items.as_slice(), &params.rest) {
            ([param], None)
                if param.initializer.is_none()
                    && let BindingPattern::BindingIdentifier(binding) = &param.pattern
                    && let Some(symbol) = binding.symbol_id.get() =>
            {
                self.records.push(Record {
                    span,
                    deferred,
                    broken: false,
                    keys: FxHashMap::default(),
                });
                let at = self.records.len() - 1;
                self.params.insert(symbol, at);
                Some(at)
            }
            _ => None,
        };
        Frame {
            record,
            roots: Vec::new(),
            base: self.context.len(),
            arguments: if arrow {
                self.frames.last().and_then(|frame| frame.arguments)
            } else {
                record
            },
        }
    }

    fn enter(&mut self, frame: Frame) -> bool {
        self.frames.push(frame);
        std::mem::replace(&mut self.jsx_parent, false)
    }

    fn leave(&mut self, jsx_parent: bool) {
        self.frames.pop();
        self.jsx_parent = jsx_parent;
    }

    /// The regions no proof covers, outermost, in source order.
    fn unproven(self) -> Vec<Span> {
        // By start: should two functions ever start at one offset, the later one wins and the
        // proof checks the whole span (`record.span != info.span`), so a collision is unproven.
        let mut by_span: FxHashMap<u32, usize> = FxHashMap::default();
        for (at, record) in self.records.iter().enumerate() {
            by_span.insert(record.span.start, at);
        }
        let mut proofs = Proofs {
            calls: self.calls,
            records: &self.records,
            by_span,
            memo: FxHashMap::default(),
        };
        let mut unproven: Vec<Span> = self
            .regions
            .iter()
            .filter(|(_, prop)| !prop.is_some_and(|prop| proofs.proven(prop, 0)))
            .map(|(span, _)| Span::new(span.start, span.end))
            .collect();
        unproven.sort_unstable_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
        let mut ranges: Vec<Span> = Vec::new();
        for span in unproven {
            if ranges.last().is_none_or(|last| span.start >= last.end) {
                ranges.push(span);
            }
        }
        ranges
    }
}

/// The JSX `statements` return, each the argument of one of them (not a nested statement's).
fn returned(statements: &[Statement<'_>]) -> Vec<oxc_span::Span> {
    statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::ReturnStatement(ret) => ret.argument.as_ref().map(unwrap_ts),
            _ => None,
        })
        .filter(|root| matches!(root, Expression::JSXElement(_) | Expression::JSXFragment(_)))
        .map(GetSpan::span)
        .collect()
}

struct Proofs<'r, 'a> {
    calls: &'r Calls,
    records: &'r [Record<'a>],
    by_span: FxHashMap<u32, usize>,
    /// Each prop proven or not; `false` while its proof runs (a cycle is not proven).
    memo: FxHashMap<Prop<'a>, bool>,
}

impl<'a> Proofs<'_, 'a> {
    fn proven(&mut self, prop: Prop<'a>, hops: u8) -> bool {
        if let Some(&known) = self.memo.get(&prop) {
            return known;
        }
        if hops >= MAX_HOPS {
            return false;
        }
        solid_kernel::work::tick();
        self.memo.insert(prop, false);
        let (id, key) = prop;
        let info = self.calls.get(id);
        let Some(&at) = self.by_span.get(&info.span.start) else {
            return false;
        };
        let record = &self.records[at];
        if record.broken || record.deferred || info.deferred || record.span != info.span {
            return false;
        }
        let proven = match record.keys.get(key) {
            None => true,
            Some(reads) => {
                reads.other == 0
                    && reads.in_place <= 1
                    && reads
                        .through
                        .iter()
                        .all(|&inner| self.proven(inner, hops + 1))
            }
        };
        self.memo.insert(prop, proven);
        proven
    }
}

impl<'a> Visit<'a> for Find<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn enter_scope(
        &mut self,
        _: ScopeFlags,
        scope: &std::cell::Cell<Option<oxc_syntax::scope::ScopeId>>,
    ) {
        self.scopes.enter(scope);
    }

    fn leave_scope(&mut self) {
        self.scopes.leave();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let mut frame = self.function(
            &function.params,
            function.r#async || function.generator,
            false,
            function.span,
        );
        if frame.record.is_some()
            && let Some(body) = &function.body
        {
            frame.roots = returned(&body.statements);
        }
        let outer = self.enter(frame);
        walk::walk_function(self, function, flags);
        self.leave(outer);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let mut frame = self.function(&arrow.params, arrow.r#async, true, arrow.span);
        if frame.record.is_some() {
            frame.roots = match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => returned(&body.statements),
                body => body
                    .as_expression()
                    .map(unwrap_ts)
                    .filter(|root| {
                        matches!(root, Expression::JSXElement(_) | Expression::JSXFragment(_))
                    })
                    .map(|root| vec![root.span()])
                    .unwrap_or_default(),
            };
        }
        let outer = self.enter(frame);
        walk::walk_arrow_function_expression(self, arrow);
        self.leave(outer);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(record) = self.record_of(object)
        {
            solid_kernel::work::tick();
            self.records[record]
                .key(member.property.name.as_str())
                .other += 1;
            return;
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = target.as_member_expression()
            && let Expression::Identifier(object) = member.object()
            && let Some(record) = self.record_of(object)
        {
            self.records[record].broken = true;
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(record) = self.record_of(identifier) {
            self.records[record].broken = true;
        } else if identifier.name == "arguments"
            && let Some(reference) = identifier.reference_id.get()
            && self.scoping.get_reference(reference).symbol_id().is_none()
            && let Some(record) = self.frames.last().and_then(|frame| frame.arguments)
        {
            // `arguments[0]` is the props object: another way to read it
            // (`solid_semantic::origins::reads_arguments`' rule: the nearest `function`'s,
            // through arrows), one frame lookup per reference.
            self.records[record].broken = true;
        }
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        solid_kernel::work::tick();
        let rooted = self.rooted(fragment.span);
        if !rooted {
            self.push(None);
        }
        self.children(&fragment.children, false);
        if !rooted {
            self.pop();
        }
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let rooted = self.rooted(element.span);
        if !rooted {
            self.push(None);
        }
        let opening = &element.opening_element;
        self.visit_jsx_element_name(&opening.name);
        let tag = self.tag(&opening.name);
        let spread = matches!(tag, Tag::Component(..))
            && opening
                .attributes
                .iter()
                .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)));
        // The prop a value of this element is handed as, `None` when it is no component of
        // this module's (or the tag spreads).
        let prop = |key: Option<&'a str>| match (&tag, spread, key) {
            (Tag::Component(Some(id)), false, Some(key)) => Some((*id, key)),
            _ => None,
        };
        let component = matches!(tag, Tag::Component(..));
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    if component {
                        self.regions.push((spread.span, None));
                    }
                    self.under(None, false, |find| find.visit_jsx_spread_attribute(spread));
                }
                JSXAttributeItem::Attribute(attribute) => {
                    let Some(value) = &attribute.value else {
                        continue;
                    };
                    let key = match &attribute.name {
                        JSXAttributeName::Identifier(name) => Some(name.name.as_str()),
                        JSXAttributeName::NamespacedName(_) => None,
                    };
                    let entry = if component { prop(key) } else { None };
                    if component {
                        self.regions.push((value.span(), entry));
                    }
                    match value {
                        JSXAttributeValue::StringLiteral(_) => {}
                        JSXAttributeValue::ExpressionContainer(container) => {
                            self.container(container, Some(entry));
                        }
                        JSXAttributeValue::Element(inner) => {
                            self.under(entry, true, |find| find.visit_jsx_element(inner));
                        }
                        JSXAttributeValue::Fragment(inner) => {
                            self.under(entry, true, |find| find.visit_jsx_fragment(inner));
                        }
                    }
                }
            }
        }
        match tag {
            Tag::Native => self.children(&element.children, true),
            Tag::BuiltIn => self.children(&element.children, false),
            Tag::Component(..) => {
                if !element.children.is_empty() {
                    self.regions.push((
                        oxc_span::Span::new(opening.span.end, element.span.end),
                        prop(Some("children")),
                    ));
                }
                let entry = prop(Some("children"));
                self.under(entry, true, |find| find.children(&element.children, false));
            }
        }
        if !rooted {
            self.pop();
        }
    }
}
