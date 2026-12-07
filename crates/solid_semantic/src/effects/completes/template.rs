//! Template wholesale, in the client build (fact M6, piece P1): [`Oracle::template`].
//!
//! **Question.** Given that the client build creates a native element (`executes` at its tag),
//! does every compute of the template holding it run at creation, none of them, and none of
//! the template's applies, throwing?
//!
//! **What the client compiler emits** (Solid 2.0.4's `@solidjs/babel-plugin` 2.0.3 and this
//! compiler, `generate: "dom"`, hydratable or not; verified on their output and at runtime in
//! `solid_equiv`'s `structured_class`). A template is one root native element and every native
//! element written directly inside it, recursively (a native element in an expression
//! container, in a component's props or children, or in a fragment or array starts its own).
//! Its code clones the markup and walks it (`firstChild`, `nextSibling`; `getNextElement` and
//! `getNextMarker` when hydrating), then, per element in pre-order, binds its eager parts
//! (event handlers, evaluated now; static-marked attributes; `ref`; a spread's effect) and runs
//! its children's inserts (a function accessor is computed now in an effect, any other value is
//! evaluated as the argument), then marks custom elements' owners, then creates one effect
//! whose compute half reads every remaining dynamic attribute of every element of the template
//! and whose apply half writes them. A part that throws stops every part after it, and the
//! effect never re-runs (without a boundary; under `Errored` the effect's parts still compute:
//! this fact only ever proves that they run, never that they do not).
//!
//! **Answer.** `None` when every part of the template, but the one whose value is at
//! `except` (the caller's own subject), is proven to complete; the first part found not proven
//! otherwise ([`Runs`]: a step of the part, or the part itself with [`Kind::Jsx`]), or an
//! empty span with [`Kind::Unlisted`] where nothing is known. The order among the parts is
//! not relied on (the emitters group one element's eager parts by kind, a comment may move a
//! value to an eager position, the effect's keys are the emitter's choice): every part is
//! required. A part completes when:
//!
//! - its own steps complete (F1's list, [`Oracle::abrupt`] on the chain that reached the
//!   template's function), where this fact also vouches for a read of a plain signal whose
//!   every value is a primitive literal ([`crate::calls::Calls::holds_literal`] and
//!   [`crate::calls::Calls::range`]: Solid 2.0.4's `read` of it returns its value; no hook of
//!   the module's installed, `Templates::hooked`), and for a conversion (a template's
//!   substitution, `+`, `==`, `!=`, `<`, `<=`, `>`, `>=`) whose operands are such primitive
//!   values (no `valueOf` or `toString` of the module's runs; no `BigInt` is admitted, so no
//!   mixed arithmetic throws);
//! - its value is of a kind the renderer takes without running code (`Kind`, the render-safe
//!   value kinds): an insert's a primitive or a native element of the module (an insert calls a
//!   function, walks an array or iterable, reads `nodeType` of an object); an attribute's a
//!   primitive (`setAttribute`, `className`, `style` and a property write convert an object).
//!   The kinds: a primitive literal but a `BigInt`, `undefined`, a template literal, `!`,
//!   `typeof`, `void`, a comparison, `+` over primitives, such a signal's read; a native
//!   element (inserts); `?:`, `&&`, `||`, `??` and sequences over those;
//! - an event handler (`on` and an upper-case letter) holds what F1's `Items::handler` admits:
//!   a function literal, `null`, a string or number literal, a binding holding a function of
//!   the module;
//! - a component child (fact M6, piece P3a) is an insert of what `createComponent` returns:
//!   its steps (the tag's binding, the props' eager values, the tag's own step) complete, the
//!   tag's own step only where F1 proves it (`Hazard::Component`: a props-blind local
//!   component whose body returns a value the renderer takes as is). Its getters' steps are
//!   judged too, though nothing runs them (a recall loss).
//!
//! Anything else in the template is not proven: a `ref`, a spread (on any element), a
//! namespaced attribute or tag, `children` or `is` as an attribute, an attribute whose value
//! is JSX, an imported or member component, a fragment or a spread child, a custom element
//! (cloning one runs its constructor).
//!
//! **Premises**, each checked, the template not proven where one fails: F4 answers that the
//! module leaves intact the built-ins the template's code relies on (the DOM, listeners,
//! `Array`, `Function.prototype`, `Object`'s statics, the timers: an effect created outside a
//! flush schedules one); the template's markup round-trips through the HTML parser (no
//! template of the module may be one the parser rebuilds: `JsxFacts::may_restructure`, the
//! compiler's `validate` not being attested; no `<template>` or raw text element, `script`,
//! `style`, `noscript`, `textarea` or `title`, in the template or among its JSX ancestors); no
//! node of the template has an empty span (a node TSRX synthesizes); the caller's context is
//! known (not ruling E's [`Oracle::contextual`]). The caller proves the rest: the host attests
//! the DOM output (not universal, not `generate: "dynamic"`), and the client build (the server
//! build writes strings, in another order). Hydration's markup matching the server's is the
//! unseen page's, as the lifetime premise is; so are Solid's hooks another module installs.
//! Solid's own verdict-window read (`verdict !== null` in `@solidjs/signals`' `read`) is a
//! runtime read hook `Templates::hook` does not see: it is open only around a verdict's
//! reads, never while a component's render creates a template.
//!
//! **Piece P4** ([`Oracle::insert_limit`], [`Completion::insert`]): the same template code runs
//! an insert container's expression at its place, after the eager parts of every element
//! before it and every earlier insert, and before the effect computing the dynamic
//! attributes. A part P4 judges as P1 does; an attribute it leaves out only where the host
//! attests the effect wrapper (with `effectWrapper: false` every dynamic attribute is set
//! where its element is bound, verified on `@solidjs/babel-plugin` 2.0.3's output) and it is
//! dynamic, holds no comment and is no `on…` attribute (a static-marked or non-dynamic value is
//! set where its element is bound).
//!
//! **Cost.** Each template is recorded once by [`Completion::of`]'s walk, at its root (its
//! elements, attributes and children visited once more there); a question scans the template's
//! parts' own steps, two binary searches each.

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::{
    node::NodeId,
    operator::{BinaryOperator, UnaryOperator},
    symbol::SymbolId,
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::super::{Ask, Builds, Kind, Oracle, Runs};
use super::{Callee, Completion, Hazard, Items, Read, Via};
use crate::calls::{FnId, SolidPrimitive};
use crate::intrinsics::Builtin;
use crate::modes::Run;

/// The built-ins a template's code relies on (module documentation, "Premises").
const BUILTINS: &[Builtin] = &[
    Builtin::Dom,
    Builtin::Listener,
    Builtin::ArrayProto,
    Builtin::FunctionProto,
    Builtin::ObjectStatics,
    Builtin::Timer,
];

/// The tags whose content the HTML parser does not build as written: a `<template>`'s, and the
/// raw text elements'.
const RAW: [&str; 6] = [
    "template", "script", "style", "noscript", "textarea", "title",
];

/// A value the renderer may be handed ([`Items::kind`]): a set of these bits.
const PRIMITIVE: u8 = 1;
const NODE: u8 = 2;
const OTHER: u8 = 4;

/// Every template of the module, by each of its elements ([`Oracle::template`]).
#[derive(Default)]
pub(super) struct Templates {
    of: FxHashMap<NodeId, usize>,
    list: Vec<Template>,
    /// The plain signals' getters ([`Items::signals`]): a read of one completes, whatever it
    /// holds.
    signals: FxHashSet<SymbolId>,
    /// The conversions whose operands are primitives the module shows ([`Items::kind`],
    /// [`Items::discharge`]): no code of the module's runs, nothing throws.
    discharged: FxHashSet<Span>,
    /// The module may install Solid's read hook (`setReadWatch`): no signal read is vouched for.
    hooked: bool,
    /// M14 W-b: each child insert's value (an expression container written directly among a
    /// template element's children), by its start, with its end and the template's index
    /// ([`Completion::hole`]).
    holes: FxHashMap<u32, (u32, usize)>,
    /// Piece P4: each insert container of a native element whose expression the client
    /// compilers pass to `insert` as it is (not dynamic, so evaluated as the call's argument,
    /// in the template's code), by its start: its end and its template ([`Completion::insert`]).
    inserts: FxHashMap<u32, (u32, usize)>,
    /// Piece P4: the host attests the DOM output (`generate` the DOM's or the web's).
    pub(super) dom: bool,
    /// Piece P4: the host attests the compiler binds dynamic attributes in the template's
    /// effect (`effectWrapper` on): with it off they are written where their element is bound,
    /// before the inserts after it (verified on `@solidjs/babel-plugin` 2.0.3's output).
    pub(super) effect_wrapper: bool,
}

struct Template {
    /// Its root element.
    root: Span,
    /// The function whose own code holds it.
    function: Option<FnId>,
    /// The first part found not proven whatever its steps do.
    failed: Option<Runs>,
    parts: Vec<Part>,
    /// Its parts' values read a signal ([`Templates::signals`]).
    reads: bool,
}

/// A dynamic part: an attribute (its span) or a child's expression container.
struct Part {
    span: Span,
    /// The value's expression.
    value: Span,
    /// Its value is of a kind the renderer takes without running code.
    safe: bool,
    /// A component child (fact M6, P3a): its own step is the tag's, proven only as
    /// [`super::Hazard::Component`].
    component: bool,
    /// Piece P4: an attribute the client compilers compute in the template's effect, after
    /// every insert, where the host attests the effect wrapper ([`Templates::effect_wrapper`]):
    /// dynamic (Babel's `isDynamic`, nested JSX skipped or not), no comment in it (a static
    /// marker, whatever the host's, moves it to its element's eager position), not an event
    /// (`on…`, in any case). Every other part runs before the inserts after it.
    effect: bool,
}

/// What the walk keeps while recording templates.
#[derive(Default)]
pub(super) struct Walk {
    /// The native elements of a template recorded at its root.
    inner: FxHashSet<NodeId>,
    /// How many [`RAW`] elements the walk is in.
    raw: u32,
    /// The module evaluates an `import()`.
    pub(super) imports: bool,
}

impl Templates {
    /// The span of template `index`'s root element.
    pub(super) fn root(&self, index: usize) -> Span {
        self.list[index].root
    }

    /// Whether the module may install Solid's read hook: its text names `setReadWatch`, it
    /// reads a global `require` or evaluates an `import()` (`dynamic`), or it imports a Solid
    /// package other than by name (a namespace, a default, a re-export of all).
    pub(super) fn hook(&mut self, program: &Program<'_>, scoping: &Scoping, dynamic: bool) {
        if self.list.iter().all(|template| template.failed.is_some()) {
            return;
        }
        let solid = |source: &str| {
            crate::imports::is_solid_module(source)
                || source.starts_with("solid-js")
                || source.starts_with("@solidjs/")
        };
        let text = program.source_text;
        self.hooked = dynamic
            || text.contains("setReadWatch")
            || scoping.root_unresolved_references().contains_key("require")
            || program.body.iter().any(|statement| match statement {
                Statement::ImportDeclaration(import) => {
                    import.source.value.as_str().is_none_or(solid)
                        && import.specifiers.iter().flatten().any(|specifier| {
                            !matches!(specifier, ImportDeclarationSpecifier::ImportSpecifier(_))
                        })
                }
                Statement::ExportAllDeclaration(export) => {
                    export.source.value.as_str().is_none_or(solid)
                }
                _ => false,
            });
    }
}

impl Items<'_> {
    /// Enters the JSX element `element` in the walk: a [`RAW`] one counts until
    /// [`Items::left`].
    pub(super) fn entered(&mut self, element: &JSXElement<'_>) -> bool {
        let raw = matches!(&element.opening_element.name, JSXElementName::Identifier(name)
            if RAW.contains(&name.name.as_str()));
        self.walk.raw += u32::from(raw);
        raw
    }

    pub(super) fn left(&mut self, raw: bool) {
        self.walk.raw -= u32::from(raw);
    }

    /// Records the template `element` roots, when it is a native element no template recorded
    /// yet.
    pub(super) fn template(&mut self, element: &JSXElement<'_>) {
        if !matches!(element.opening_element.name, JSXElementName::Identifier(_))
            || self.walk.inner.contains(&element.node_id())
        {
            return;
        }
        let index = self.record.templates.list.len();
        let mut template = Template {
            root: element.span,
            function: self.stack.last().copied().flatten(),
            failed: None,
            parts: Vec::new(),
            reads: false,
        };
        if self.jsx.may_restructure() || self.walk.raw > 0 {
            fail(&mut template, element.span);
        }
        self.members(element, index, &mut template);
        if template.failed.is_none() && !template.parts.is_empty() && !self.intact(BUILTINS) {
            fail(&mut template, element.span);
        }
        self.record.templates.list.push(template);
    }

    /// Records the native element `element` of template `index`, and its native children.
    fn members(&mut self, element: &JSXElement<'_>, index: usize, template: &mut Template) {
        solid_kernel::work::tick();
        self.record.templates.of.insert(element.node_id(), index);
        let opening = &element.opening_element;
        let tag = match &opening.name {
            JSXElementName::Identifier(name) => name.name.as_str(),
            _ => "-",
        };
        // A custom element's constructor runs on the clone; a TSRX node has an empty span.
        if tag.contains('-') || RAW.contains(&tag) || element.span.is_empty() {
            fail(template, element.span);
        }
        // The client writes an `<input>`'s `value` as a property, which throws on a file
        // input given a non-empty string: proven only under a static `type` other than `file`.
        let file = tag == "input"
            && opening.attributes.iter().any(|attribute| {
                attribute.as_attribute().is_none_or(|attribute| {
                    attribute.is_identifier("type")
                        && !matches!(&attribute.value, Some(JSXAttributeValue::StringLiteral(value))
                        if value.value.as_str().is_some_and(|value| {
                            !value.trim().eq_ignore_ascii_case("file")
                        }))
                })
            });
        for attribute in &opening.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                fail(template, attribute.span());
                continue;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                fail(template, attribute.span);
                continue;
            };
            let name = name.name.as_str();
            let event =
                name.len() > 2 && name.starts_with("on") && name.as_bytes()[2].is_ascii_uppercase();
            if matches!(name, "ref" | "children" | "is") || attribute.span.is_empty() {
                fail(template, attribute.span);
                continue;
            }
            match &attribute.value {
                // An event handler `true` is no listener.
                None if event => fail(template, attribute.span),
                None | Some(JSXAttributeValue::StringLiteral(_)) => {}
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    let Some(expression) = container.expression.as_expression() else {
                        continue;
                    };
                    if event {
                        if !self.handler(expression) {
                            fail(template, attribute.span);
                        }
                        continue;
                    }
                    let kind = self.kind(expression, template);
                    let effect = !name
                        .get(..2)
                        .is_some_and(|on| on.eq_ignore_ascii_case("on"))
                        && self.dynamic_part(expression)
                        && !self.commented(attribute.span);
                    template.parts.push(Part {
                        span: attribute.span,
                        value: expression.span(),
                        safe: kind == PRIMITIVE && !(file && name == "value"),
                        component: false,
                        effect,
                    });
                }
                Some(_) => fail(template, attribute.span),
            }
        }
        for child in &element.children {
            if child.span().is_empty() {
                fail(template, child.span());
            }
            match child {
                JSXChild::Text(_) => {}
                JSXChild::Element(child)
                    if matches!(child.opening_element.name, JSXElementName::Identifier(_)) =>
                {
                    self.walk.inner.insert(child.node_id());
                    self.members(child, index, template);
                }
                JSXChild::ExpressionContainer(container) => {
                    let Some(expression) = container.expression.as_expression() else {
                        continue;
                    };
                    let kind = self.kind(expression, template);
                    let value = expression.span();
                    self.record
                        .templates
                        .holes
                        .insert(value.start, (value.end, index));
                    // Piece P4: passed to `insert` as it is (Babel's `isDynamic` with nested
                    // JSX skipped, as both compilers ask of a native element's child).
                    if self
                        .jsx
                        .get(expression.node_id())
                        .is_some_and(|dynamic| !dynamic.without_tags)
                    {
                        self.record
                            .templates
                            .inserts
                            .insert(container.span.start, (container.span.end, index));
                    }
                    template.parts.push(Part {
                        span: container.span,
                        value: expression.span(),
                        safe: kind != 0 && kind & OTHER == 0,
                        component: false,
                        effect: false,
                    });
                }
                // A component of the module (fact M6, P3a): an insert of what `createComponent`
                // returns, proven where its tag's step is ([`super::Hazard::Component`]: the
                // value then one the renderer takes as is). Its props' steps are the part's.
                JSXChild::Element(child)
                    if matches!(
                        child.opening_element.name,
                        JSXElementName::IdentifierReference(_)
                    ) =>
                {
                    template.parts.push(Part {
                        span: child.span,
                        value: child.span,
                        safe: true,
                        component: true,
                        effect: false,
                    });
                }
                // A member or namespaced tag; a fragment, a spread: P1 proves none.
                JSXChild::Element(_) | JSXChild::Fragment(_) | JSXChild::Spread(_) => {
                    fail(template, child.span());
                }
            }
        }
    }

    /// What `expression`'s value may be (the render-safe value kinds, module documentation),
    /// recording in `template` the conversions and signal reads it vouches for on the way.
    fn kind(&mut self, expression: &Expression<'_>, template: &mut Template) -> u8 {
        solid_kernel::work::tick();
        if expression.span().is_empty() {
            return OTHER;
        }
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_) => PRIMITIVE,
            Expression::Identifier(identifier)
                if identifier.name == "undefined" && self.symbol(identifier).is_none() =>
            {
                PRIMITIVE
            }
            Expression::TemplateLiteral(literal) => {
                for substitution in &literal.expressions {
                    if self.kind(substitution, template) == PRIMITIVE {
                        self.record.templates.discharged.insert(substitution.span());
                    }
                }
                PRIMITIVE
            }
            Expression::UnaryExpression(unary) => {
                self.kind(&unary.argument, template);
                match unary.operator {
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void => {
                        PRIMITIVE
                    }
                    _ => OTHER,
                }
            }
            Expression::BinaryExpression(binary) => {
                let primitive = (self.kind(&binary.left, template) == PRIMITIVE)
                    & (self.kind(&binary.right, template) == PRIMITIVE);
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => PRIMITIVE,
                    BinaryOperator::Addition
                    | BinaryOperator::Equality
                    | BinaryOperator::Inequality
                    | BinaryOperator::LessThan
                    | BinaryOperator::LessEqualThan
                    | BinaryOperator::GreaterThan
                    | BinaryOperator::GreaterEqualThan
                        if primitive =>
                    {
                        self.record.templates.discharged.insert(binary.span);
                        PRIMITIVE
                    }
                    _ => OTHER,
                }
            }
            Expression::ConditionalExpression(conditional) => {
                self.kind(&conditional.test, template);
                self.kind(&conditional.consequent, template)
                    | self.kind(&conditional.alternate, template)
            }
            Expression::LogicalExpression(logical) => {
                self.kind(&logical.left, template) | self.kind(&logical.right, template)
            }
            Expression::SequenceExpression(sequence) => {
                let mut kind = OTHER;
                for expression in &sequence.expressions {
                    kind = self.kind(expression, template);
                }
                kind
            }
            Expression::ParenthesizedExpression(inner) => self.kind(&inner.expression, template),
            Expression::TSAsExpression(inner) => self.kind(&inner.expression, template),
            Expression::TSSatisfiesExpression(inner) => self.kind(&inner.expression, template),
            Expression::TSTypeAssertion(inner) => self.kind(&inner.expression, template),
            Expression::TSNonNullExpression(inner) => self.kind(&inner.expression, template),
            Expression::CallExpression(call) => match self.signal(call) {
                Some(_) => {
                    template.reads = true;
                    PRIMITIVE
                }
                None => OTHER,
            },
            // Its own steps are F1's (a template of its own: proven only where it is static).
            Expression::JSXElement(element)
                if matches!(&element.opening_element.name, JSXElementName::Identifier(name)
                    if !name.name.contains('-')) =>
            {
                NODE
            }
            _ => OTHER,
        }
    }

    /// Piece P4: whether the client compilers compute the attribute value `expression` in the
    /// template's effect (dynamic even with nested JSX skipped, so under either reading of
    /// Babel's `isDynamic`; the static marker aside, which [`Items::commented`] rules out).
    fn dynamic_part(&self, expression: &Expression<'_>) -> bool {
        self.jsx
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.without_tags)
    }

    /// Piece P4: whether a comment starts inside `span` (any comment: the compiler's static
    /// marker is a free string, `staticMarker`, not attested).
    fn commented(&self, span: Span) -> bool {
        let after = self
            .comments
            .partition_point(|comment| comment.span.start < span.start);
        self.comments
            .get(after)
            .is_some_and(|comment| comment.span.start < span.end)
    }

    /// The getter `call` reads, when it is a plain signal's every value of which is a primitive
    /// literal, called directly with no argument (module documentation).
    fn signal(&self, call: &CallExpression<'_>) -> Option<SymbolId> {
        if call.optional || !call.arguments.is_empty() {
            return None;
        }
        let Expression::Identifier(identifier) = call.callee.get_inner_expression() else {
            return None;
        };
        let getter = self.symbol(identifier)?;
        self.literal(getter).then_some(getter)
    }

    /// Records the conversion `binary` makes, or a template's substitution `expression`
    /// (`binary` `None`) makes, where every operand is a primitive at a glance ([`shallow`]):
    /// what a derived accessor's body (`() => count() > 1`) compares ([`Oracle::inline`]).
    pub(super) fn discharge(
        &mut self,
        binary: Option<&BinaryExpression<'_>>,
        expression: &Expression<'_>,
    ) {
        let primitive =
            |items: &Self, operand: &Expression<'_>| match operand.get_inner_expression() {
                Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::StringLiteral(_) => true,
                Expression::UnaryExpression(unary) => matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
                ),
                Expression::CallExpression(call) => items.signal(call).is_some(),
                _ => false,
            };
        let primitive = match binary {
            Some(binary) => {
                matches!(
                    binary.operator,
                    BinaryOperator::Addition
                        | BinaryOperator::Equality
                        | BinaryOperator::Inequality
                        | BinaryOperator::LessThan
                        | BinaryOperator::LessEqualThan
                        | BinaryOperator::GreaterThan
                        | BinaryOperator::GreaterEqualThan
                ) && primitive(self, &binary.left)
                    && primitive(self, &binary.right)
            }
            None => primitive(self, expression),
        };
        if primitive {
            self.record.templates.discharged.insert(expression.span());
        }
    }

    /// Whether `getter` is a plain signal's whose every value is a primitive literal.
    fn literal(&self, getter: SymbolId) -> bool {
        self.calls.holds_literal(getter) && self.calls.range(getter).is_some()
    }

    /// Records [`Templates::signals`], when the module has a template not already declined:
    /// the getters of the proven `createSignal` calls given a value, never a function, and no
    /// spread, bound by a plain `const` (`PrimitiveCall::getter`). Solid 2.0.4's `read` of a
    /// plain signal returns the value it holds (only an async computation's node may be pending
    /// or errored); development's read hook is no module's here ([`Templates::hook`]).
    pub(super) fn signals(&mut self) {
        if self
            .record
            .templates
            .list
            .iter()
            .all(|template| template.failed.is_some())
        {
            return;
        }
        self.record.templates.signals = self
            .calls
            .primitive_calls()
            .filter(|(_, call)| {
                solid_kernel::work::tick();
                call.proven
                    && call.primitive == SolidPrimitive::CreateSignal
                    && call.value_first
                    && !call.spread
            })
            .filter_map(|(_, call)| call.getter)
            .collect();
    }
}

/// Records `span` as `template`'s first failure, unless one is recorded.
fn fail(template: &mut Template, span: Span) {
    template.failed.get_or_insert(Runs {
        span,
        kind: Kind::Jsx,
    });
}

/// The code a template's part is judged in: the function holding it, on the chain `via`, in
/// the build `ask` asks about.
#[derive(Clone, Copy)]
struct Judged<'v> {
    function: FnId,
    via: Option<Via<'v>>,
    ask: Ask,
}

/// What [`Oracle::template`] found of one template: its first two parts not proven (two
/// leave none out, whichever part a caller excepts), each with its value's span when it is a
/// part with a value. `Unknown` where nothing is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stops {
    Known(Vec<(Option<Span>, Runs)>),
    Unknown,
}

impl Stops {
    /// The first part not proven but the one whose value is at `except` (`None` when every
    /// other part is proven); an empty span with [`Kind::Unlisted`] where nothing is known.
    pub fn but(&self, except: Option<Span>) -> Option<Runs> {
        match self {
            Stops::Known(stops) => stops
                .iter()
                .find(|(value, _)| except.is_none() || *value != except)
                .map(|(_, runs)| runs.clone()),
            Stops::Unknown => Some(Runs {
                span: Span::empty(0),
                kind: Kind::Unlisted,
            }),
        }
    }
}

impl Completion {
    /// M14 W-b: the template (its index) one of whose child inserts has its value at exactly
    /// `span`: an expression container written directly among the children of one of its
    /// native elements, whose value the client build's `insert` reads in a render effect it
    /// computes at creation (`@solidjs/web` 2.0.4's `insert`: `effect(() => … accessor() …)`,
    /// a `createRenderEffect`), or as its argument where the compiler passes it unwrapped.
    /// With the index, the function whose own code holds the template.
    pub fn hole(&self, span: Span) -> Option<(usize, Option<FnId>)> {
        self.templates
            .holes
            .get(&span.start)
            .filter(|(end, _)| *end == span.end)
            .map(|&(_, index)| (index, self.templates.list[index].function))
    }

    /// Fact M6, piece P4: the insert container holding `span` (the template's index, the
    /// container's span), where it is the one place the renderer defers holding `span`
    /// ([`Completion::deferred`]: the container is in no component's props or children, no
    /// other native element's expression container) and its expression is passed to `insert`
    /// as it is ([`Templates::inserts`]), in a module whose host attests the DOM output.
    pub fn insert(&self, span: Span) -> Option<(usize, Span)> {
        if !self.templates.dom || !self.deferred(span) {
            return None;
        }
        let at = self
            .nested
            .partition_point(|(region, _, _)| region.start <= span.start)
            .checked_sub(1)?;
        let (mut region, mut tag, mut parent) = self.nested[at];
        // The innermost place holding `span`: that place or one holding it.
        while !(region.start <= span.start && span.start < region.end) {
            solid_kernel::work::tick();
            (region, tag, parent) = self.nested[parent?];
        }
        if tag.is_some() || parent.is_some() || span.end > region.end {
            return None;
        }
        let &(end, index) = self.templates.inserts.get(&region.start)?;
        (end == region.end).then_some((index, region))
    }

    /// The function whose own code holds template `index`.
    pub fn template_function(&self, index: usize) -> Option<FnId> {
        self.templates.list[index].function
    }

    /// The template holding the native element `element` (its `JSXElement`'s node), by its
    /// index, and the function whose own code holds it.
    pub fn template(&self, element: NodeId) -> Option<(usize, Option<FnId>)> {
        let index = *self.templates.of.get(&element)?;
        Some((index, self.templates.list[index].function))
    }
}

impl Oracle<'_> {
    /// The parts of template `index` ([`Completion::template`]) not proven to complete in the
    /// client build (module documentation), at most two ([`Stops::but`] answers for a part a
    /// caller excepts): `Stops::Unknown` in another build, in ruling E's context, for a
    /// template no function holds. `via`: the chain that reached the template's function, as
    /// [`Oracle::completes`]' (`crate::executes::Executes::template` asks it, once per
    /// template).
    pub fn template(
        &self,
        completion: &Completion,
        index: usize,
        via: Option<Via<'_>>,
        ask: Ask,
    ) -> Stops {
        let templates = &completion.templates;
        let template = &templates.list[index];
        if let Some(failed) = &template.failed {
            return Stops::Known(vec![(None, failed.clone())]);
        }
        let vouched = !templates.hooked;
        if template.reads && !vouched {
            return Stops::Unknown;
        }
        let Some(function) = template.function else {
            return Stops::Unknown;
        };
        if ask.builds != Builds::Client || self.contextual || !completion.walked[function.index()] {
            return Stops::Unknown;
        }
        let mut proving = Vec::new();
        // Each inlined callee proven once: from the earliest call start (a later call's
        // bindings are initialized wherever an earlier one's are).
        let mut inlined: FxHashMap<FnId, u32> = FxHashMap::default();
        let mut stops = Vec::new();
        for part in &template.parts {
            if stops.len() == 2 {
                break;
            }
            let judged = Judged { function, via, ask };
            if let Some(stop) = self.part(completion, part, judged, &mut inlined, &mut proving) {
                stops.push((Some(part.value), stop));
            }
        }
        Stops::Known(stops)
    }

    /// The first step of `part`, of a template in `judged.function`'s own code, not proven to
    /// complete (module documentation: its own steps, its value's kind), or `None`.
    fn part(
        &self,
        completion: &Completion,
        part: &Part,
        judged: Judged<'_>,
        inlined: &mut FxHashMap<FnId, u32>,
        proving: &mut Vec<FnId>,
    ) -> Option<Runs> {
        let Judged { function, via, ask } = judged;
        if !part.safe {
            return Some(Runs {
                span: part.span,
                kind: Kind::Jsx,
            });
        }
        let templates = &completion.templates;
        let vouched = !templates.hooked;
        let items = &completion.items[function.index()];
        // The part's own steps: those that start and end inside it.
        let from = items.partition_point(|item| item.span.end < part.span.start);
        for item in &items[from..] {
            solid_kernel::work::tick();
            if item.span.end > part.span.end {
                break;
            }
            if item.span.start < part.span.start {
                continue;
            }
            let proven = match &item.hazard {
                // The part itself, which F1 does not prove: this fact does.
                Hazard::Always(Kind::Jsx) => item.span == part.span && !part.component,
                Hazard::Always(Kind::Conversion) => templates.discharged.contains(&item.span),
                Hazard::Read(Read::Call(getter)) => vouched && templates.signals.contains(getter),
                Hazard::Call(Callee::Function(Some(callee)))
                    if vouched && (self.reach)(item.span) != Run::Never =>
                {
                    let start = item.span.start;
                    inlined
                        .get(callee)
                        .is_some_and(|&earliest| earliest <= start)
                        || (self.inline(completion, function, *callee, start, via, ask) && {
                            inlined.insert(*callee, start);
                            true
                        })
                }
                _ => false,
            };
            if !proven
                && self
                    .abrupt(completion, function, item, via, ask, proving)
                    .unwrap_or(true)
            {
                return Some(Runs {
                    span: item.span,
                    kind: item.kind(),
                });
            }
        }
        None
    }

    /// Fact M6, piece P4: of template `index` ([`Completion::template`]), in the client build,
    /// the position up to which every part the client compilers run before an insert is
    /// proven to complete: an insert container of the template starting before it runs once
    /// the template's code reaches it. `0` where nothing is proven (another build, ruling E's
    /// context, a template no function holds, one P1 declines whatever its steps, a module that
    /// may install the read hook while a part reads a signal).
    ///
    /// The template's code binds, in pre-order, each element's eager parts (a handler, a
    /// static-marked or non-dynamic attribute, a `ref`, a spread: the last two make P1 decline
    /// the whole template), then runs its children's inserts, and computes its dynamic
    /// attributes in one effect after every insert ([`Part::effect`], only where the host
    /// attests the effect wrapper). So the position is the end of the first of: a part not
    /// proven ([`Oracle::part`]) that is no effect attribute; a step of the function's own code
    /// inside the template, in no part (a handler's binding read, an element's own step), that
    /// may complete abruptly. Kept per template by the caller
    /// (`crate::executes::Executes`).
    pub fn insert_limit(
        &self,
        completion: &Completion,
        index: usize,
        via: Option<Via<'_>>,
        ask: Ask,
    ) -> u32 {
        let templates = &completion.templates;
        let template = &templates.list[index];
        let Some(function) = template.function else {
            return 0;
        };
        if template.failed.is_some()
            || (template.reads && templates.hooked)
            || ask.builds != Builds::Client
            || !templates.dom
            || self.contextual
            || !completion.walked[function.index()]
        {
            return 0;
        }
        let mut limit = template.root.end;
        let mut proving = Vec::new();
        // The steps in no part, in the order they end: the first that may stop.
        let parts = &template.parts;
        let items = &completion.items[function.index()];
        let from = items.partition_point(|item| item.span.end < template.root.start);
        for item in &items[from..] {
            solid_kernel::work::tick();
            if item.span.end > template.root.end {
                break;
            }
            if item.span.start < template.root.start {
                continue;
            }
            let after = parts.partition_point(|part| part.span.start <= item.span.start);
            let held = after
                .checked_sub(1)
                .is_some_and(|last| item.span.end <= parts[last].span.end);
            if !held
                && self
                    .abrupt(completion, function, item, via, ask, &mut proving)
                    .unwrap_or(true)
            {
                limit = item.span.end;
                break;
            }
        }
        let mut inlined: FxHashMap<FnId, u32> = FxHashMap::default();
        for part in parts {
            if part.span.start >= limit {
                break;
            }
            if part.effect && templates.effect_wrapper {
                continue;
            }
            let judged = Judged { function, via, ask };
            if self
                .part(completion, part, judged, &mut inlined, &mut proving)
                .is_some()
            {
                limit = limit.min(part.span.end);
                break;
            }
        }
        limit
    }

    /// Whether the call at `start` in `function`'s own code of `callee`, a function of the
    /// module (a derived accessor: `const on = () => open()`), completes: every one of its own
    /// steps does but its `return`s, judged on the chain through the call, a read of a
    /// [`Templates::signals`] getter vouched for (one level: what it calls is F1's).
    fn inline(
        &self,
        completion: &Completion,
        function: FnId,
        callee: FnId,
        start: u32,
        via: Option<Via<'_>>,
        ask: Ask,
    ) -> bool {
        if !completion.walked[callee.index()] || completion.lazy[callee.index()] {
            return false;
        }
        let through = |of: FnId| {
            if of == callee {
                Some((function, start))
            } else {
                via.and_then(|via| via(of))
            }
        };
        let mut proving = Vec::new();
        completion.items[callee.index()].iter().all(|item| {
            solid_kernel::work::tick();
            match &item.hazard {
                Hazard::Exit(_) => true,
                Hazard::Read(Read::Call(getter)) => completion.templates.signals.contains(getter),
                Hazard::Always(Kind::Conversion) => {
                    completion.templates.discharged.contains(&item.span)
                }
                _ => !self
                    .abrupt(completion, callee, item, Some(&through), ask, &mut proving)
                    .unwrap_or(true),
            }
        })
    }
}
