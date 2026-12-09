//! Type grants (adviser rulings 2026-12-07 §4, the T-gates): what the type layer may establish
//! about a runtime value, for a fix the facts alone cannot offer. [`CheckCx::never_blank_renders`]
//! is the first: the value of an expression is never `0`, `-0`, `0n`, `""` or `NaN`, so as a
//! JSX child it renders nothing whenever it is falsy. [`CheckCx::primitive_items_grant`] is the
//! second (rule: prefer-for, #232 (b)): every item of `Array.from(props.items)` or
//! `[...props.items]` is a primitive, the member read as a prop is here (T5, T6) and the type
//! layer deciding [`Ask::PrimitiveItemsMember`] in T3's place. [`CheckCx::report_granting`] reports a
//! diagnostic with a suggestion offered only where every question of the grant answers yes.
//!
//! A grant is a list of questions for a **fix gate** ([`crate::types::Pending::gate`]), never a
//! report of its own: with no type layer, or any answer but yes, the suggestion is withheld and
//! the diagnostic stands as the rule reports it without types (T0). The facts decide first what
//! the type layer cannot: which shapes are read at all, which producers are visible and
//! honest, and the comments TypeScript's diagnostics cannot show.
//!
//! The gates, as [`CheckCx::never_blank_renders`] applies them:
//!
//! - **T0** the type layer answered: every question must answer yes; unknown withholds. A file
//!   whose pragmas TypeScript 6 and 7 read apart (`solid_semantic::pragmas::ambiguous`) is
//!   never granted.
//! - **T1** the file is checked: [`Ask::Checked`] yes, unless a canonical `// @ts-check` decides
//!   it; `// @ts-nocheck` (or JavaScript no program checks) never grants.
//! - **T2** no error where the grant reads: [`Ask::Unreported`] at the value and at each visible
//!   producer, and no `@ts-ignore` / `@ts-expect-error` comment (any case, any form) ending on
//!   a line of one of them or on the line before it ([`Index::suppressed`]).
//! - **T3** decided by the checker: [`Ask::NeverBlank`] (or [`Ask::NeverBlankCalled`] for an
//!   accessor's call) at each typed producer, and for a prop [`Ask::NeverBlankMember`]: the
//!   property as the props' type declares it, never as narrowed at the read (the props are
//!   read again on every change, and a narrowing holds for one read only); assignability
//!   decides (`any`, `unknown`, `{}`, `Object`, numeric enums, an unconstrained type
//!   parameter: no).
//! - **T4** visible producers are honest: each is a literal that is none of the blank values,
//!   an operator whose result is a boolean whatever its operands (`!`, a comparison, `in`,
//!   `instanceof`), or an identifier, a static member chain or a call of one with no `as`
//!   (`as const` on a literal aside), `<T>` or `!` around it; and no call in the producer's
//!   function or an enclosing one passes the chain's root as an argument or calls a method on
//!   it (a user-defined `x is T`, `asserts x` or `this is T` narrowing is such a call; so is any
//!   other: conservative).
//! - **T5** declared producers: [`Ask::Declared`] at each typed producer's token and at a
//!   prop's name (a checked, non-`.d.ts`, non-ambient declaration).
//! - **T6** unseen producers: a member of a component's props grants under the unseen-caller
//!   premise (every caller is checked and passes no `any`, no cast, no unchecked JavaScript)
//!   only where the module shows no caller (the component is never rendered or called here, and
//!   escapes, if at all, by an export) and reads its props only by static members (and
//!   spreads): nothing in the module writes them; and where what importers see is the props
//!   parameter's own declared type ([`CheckCx::grant_declaration`]: the function itself is the
//!   export, with no cast, alias, wrapper, overload, nor an annotation beside the parameter's;
//!   [`Ask::Unreported`] over the whole exporting statement). The residual, stated in the rule docs: an
//!   unchecked JavaScript caller, a caller passing `any` (a database's `0`/`1` boolean), a
//!   sparse array typed `T[]`.
//!
//! The shapes read: `props.name` (the component's props parameter, a plain identifier never
//! written), and `get()` for the accessor of a proven `createSignal` destructured into `const`s
//! whose first argument is honest without a type (absent, or one of the literal or operator
//! forms), neither of them exported (an importer may write it), and whose setter is only ever
//! called directly with one argument (a producer, or an arrow updater whose expression body is
//! one). A producer's root is an event handler's or updater's first parameter with no default
//! (a default, or a later parameter, holds what the function itself produces), or an honest
//! `const`; an import is refused (what produces it is in a module this one does not read).
//! The signal's identity is the facts' (`Calls::tracked`), so Solid's own declaration of
//! `createSignal` is no declared producer: the values are exactly its first argument and its
//! writes. Anything else: no grant.

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::{Diagnostic, Span, Suggestion};
use solid_semantic::calls::{SolidPrimitive, Tracked};

use crate::types::{Ask, Pending, Question};
use crate::{CheckCx, ComponentFn};

#[derive(Default)]
pub(crate) struct Cells {
    index: OnceCell<Index>,
    narrowing: OnceCell<Narrowing>,
}

/// [`Index::narrowing`] by the function each call runs in: the first call's span, and whether
/// another call (another span) runs there.
type Narrowing = FxHashMap<SymbolId, FxHashMap<solid_semantic::calls::FnId, (Span, bool)>>;

/// The questions of a grant: offered only where each answers yes.
pub type Grant = Vec<Question>;

impl<'a> CheckCx<'_, 'a> {
    /// The grant that `value`, an expression of `component`'s body, is never `0`, `-0`, `0n`,
    /// `""` or `NaN` (the module documentation's T-gates): the questions to gate a fix on, or
    /// `None` where the facts refuse it already (no type layer for the rule, an unchecked or
    /// ambiguous file, a shape not read, a dishonest or unseen local producer). One walk of
    /// the module, on the first question.
    pub fn never_blank_renders(
        &self,
        value: &Expression<'a>,
        component: ComponentFn<'_, 'a>,
    ) -> Option<Grant> {
        let mut questions = self.grant_prelude(value.span())?;
        let index = self.grants_index();
        let mut spans: Vec<Span> = vec![value.span()];
        let mut roots: Vec<(SymbolId, Span, Option<SymbolId>)> = Vec::new();
        let value = parenthesized(value);
        match value {
            Expression::StaticMemberExpression(member) => {
                let props = self.props_member(
                    index,
                    member,
                    |_| Some(PropsFn::from(component)),
                    Ask::NeverBlankMember,
                    &mut questions,
                    &mut spans,
                )?;
                roots.push((props, member.span, None));
            }
            Expression::CallExpression(call) if !call.optional && call.arguments.is_empty() => {
                let Expression::Identifier(callee) = &call.callee else {
                    return None;
                };
                let getter = self.symbol_of(callee)?;
                if self.calls().tracked(getter) != Some(Tracked::Accessor) {
                    return None;
                }
                let signal = index.signals.get(&getter)?;
                if self.calls().primitive(signal.call).is_none_or(|primitive| {
                    !primitive.proven || primitive.primitive != SolidPrimitive::CreateSignal
                }) || !signal.honest
                    || signal.exported
                    || index.exported.contains(&getter)
                    || signal
                        .setter
                        .is_some_and(|setter| index.exported.contains(&setter))
                    || self.calls().setter(getter) != signal.setter
                {
                    return None;
                }
                questions.push(Question::new(Ask::NeverBlankCalled, callee.span));
                if let Some(setter) = signal.setter {
                    let uses = index.uses.get(&setter);
                    if uses.is_some_and(|uses| uses.other) {
                        return None;
                    }
                    let mut chain = Chain {
                        setter,
                        questions: &mut questions,
                        spans: &mut spans,
                        roots: &mut roots,
                    };
                    for write in uses.map_or(&[][..], |uses| &uses.calls) {
                        if !index.follow(write.producer, &mut chain, 0) {
                            return None;
                        }
                    }
                }
            }
            _ => return None,
        }
        self.grant_settle(index, questions, &spans, roots)
    }

    /// The grant that every item of `receiver`, the receiver of a `.map` whose callback's item
    /// a row reads (rule: prefer-for, #232 (b)), is a primitive: the questions to gate the
    /// `<For>` fix on, or `None` where the facts refuse it already. The receiver is
    /// `Array.from(props.name)` (one argument, the global `Array`) or `[...props.name]` (one
    /// element, a spread), whose items are those of the array the props member holds; the
    /// member is read as [`CheckCx::never_blank_renders`] reads one (the T-gates, T6's
    /// unseen-caller premise included), and the type layer decides
    /// [`Ask::PrimitiveItemsMember`]: the property as the props' type declares it is an array
    /// of primitives. T2 asks [`Ask::Unreported`] over the whole receiver.
    pub fn primitive_items_grant(&self, receiver: &Expression<'a>) -> Option<Grant> {
        let member = self.copied_props_member(receiver)?;
        let mut questions = self.grant_prelude(receiver.span())?;
        let index = self.grants_index();
        let mut spans: Vec<Span> = vec![receiver.span()];
        let props = self.props_member(
            index,
            member,
            |props| index.props_functions.get(&props).copied(),
            Ask::PrimitiveItemsMember,
            &mut questions,
            &mut spans,
        )?;
        // The array the member holds is only ever copied: nothing in the module hands it on,
        // writes into it or casts it (`props.items.push(JSON.parse(text))` in a handler puts
        // an `any` the type does not state in it; review opus-type-grant).
        if !index.only_copied(props, member.property.name.as_str()) {
            return None;
        }
        // T4 at the receiver: `Array.from(props.items)` is itself a call handed the member (the
        // global's, which narrows nothing), not one that may narrow it.
        self.grant_settle(
            index,
            questions,
            &spans,
            vec![(props, receiver.span(), None)],
        )
    }

    /// The member `props.name` whose items `receiver` copies, for
    /// [`CheckCx::primitive_items_grant`]: `Array.from(props.name)` (one argument, the global
    /// `Array`) or `[...props.name]` (one element, a spread). A syntactic test, asked before any
    /// walk.
    pub fn copied_props_member<'e>(
        &self,
        receiver: &'e Expression<'a>,
    ) -> Option<&'e StaticMemberExpression<'a>> {
        let member = match parenthesized(receiver) {
            Expression::CallExpression(call)
                if !call.optional
                    && call.arguments.len() == 1
                    && matches!(&call.callee, Expression::StaticMemberExpression(callee)
                        if !callee.optional
                            && callee.property.name == "from"
                            && matches!(&callee.object, Expression::Identifier(array)
                                if array.name == "Array" && self.global(array))) =>
            {
                call.arguments[0].as_expression()?
            }
            Expression::ArrayExpression(array) => match array.elements.as_slice() {
                [ArrayExpressionElement::SpreadElement(spread)] => &spread.argument,
                _ => return None,
            },
            _ => return None,
        };
        match parenthesized(member) {
            Expression::StaticMemberExpression(member)
                if !member.optional && matches!(member.object, Expression::Identifier(_)) =>
            {
                Some(member)
            }
            _ => None,
        }
    }

    /// Whether `identifier` resolves to no binding of the module.
    fn global(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier.reference_id.get().is_some_and(|reference| {
            self.facts
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_none()
        })
    }

    /// T0 and T1 of a grant over a value at `span`: the first questions, or `None` where the
    /// facts refuse it (no type layer for the rule, a module with `eval` or `with`, pragmas
    /// TypeScript versions read apart, `// @ts-nocheck`, server-only code).
    fn grant_prelude(&self, span: Span) -> Option<Vec<Question>> {
        if !self.types
            || self.calls().opaque()
            || solid_semantic::pragmas::ambiguous(&self.module.program)
        {
            return None;
        }
        // T1: a canonical `// @ts-check` decides it; otherwise the programs do.
        let questions = match solid_semantic::pragmas::ts_check(&self.module.program) {
            Some(true) => Vec::new(),
            Some(false) => return None,
            None => vec![Question::checked()],
        };
        if self.server_code().holds(span) {
            return None;
        }
        Some(questions)
    }

    /// A props member `member` (`props.name`) as a grant reads it (T5, T6): `ask` of the
    /// property as the props' type declares it, and the props' symbol, or `None` where the
    /// facts refuse it. `function` gives the function whose first parameter the props are.
    fn props_member(
        &self,
        index: &Index,
        member: &StaticMemberExpression<'a>,
        function: impl FnOnce(SymbolId) -> Option<PropsFn>,
        ask: Ask,
        questions: &mut Vec<Question>,
        spans: &mut Vec<Span>,
    ) -> Option<SymbolId> {
        if member.optional {
            return None;
        }
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        let props = self.symbol_of(object)?;
        let component = function(props)?;
        let parameter = self.grant_props_parameter(component, props)?;
        if !index.only_member_reads(props) {
            return None;
        }
        // T6: no caller the module shows; an export at most.
        let calls = self.calls();
        let function = calls.function(component.node)?;
        if !calls.sites(function).is_empty()
            || (calls.escapes(function) && !calls.exported_only(function))
        {
            return None;
        }
        // B5-B7 of the review: the type importers see is the parameter's own.
        let declaration = self.grant_declaration(index, component)?;
        spans.push(declaration);
        let name = member.property.span;
        // No escape in the name: the type layer reads it from the text.
        if self
            .module
            .source()
            .get(name.start as usize..name.end as usize)
            != Some(member.property.name.as_str())
        {
            return None;
        }
        // The property as the props' type declares it, not as narrowed at the read: the props
        // are read again whenever they change (`Ask::NeverBlankMember`).
        questions.extend([
            Question::new(ask, Span::new(parameter.start, name.end)),
            Question::new(Ask::Declared, name),
            // No error over the whole declaration (an annotation, an overload).
            Question::new(Ask::Unreported, declaration),
        ]);
        Some(props)
    }

    /// T2 and T4 of a grant whose value is at `spans[0]`, read through `spans` and `roots`: the
    /// grant's questions, or `None` where the facts refuse it.
    fn grant_settle(
        &self,
        index: &Index,
        mut questions: Vec<Question>,
        spans: &[Span],
        roots: Vec<(SymbolId, Span, Option<SymbolId>)>,
    ) -> Option<Grant> {
        // T2: no error at the value, no suppression over the chain.
        questions.push(Question::new(Ask::Unreported, spans[0]));
        if spans.iter().any(|span| index.suppressed(*span)) {
            return None;
        }
        // T4: no call that may narrow a root where the read is.
        for (root, span, setter) in roots {
            if self.narrowed(index, root, span, setter) {
                return None;
            }
        }
        questions.sort_unstable();
        questions.dedup();
        Some(questions)
    }

    /// Reports `diagnostic` (under this rule's id and severity) with `suggestions`, and `granted`
    /// first among them offered only where every question of `grant` answers yes (a fix gate:
    /// withheld with no type layer). Nothing in server-only code, nor where the rule's build
    /// filter does not prove the node runs ([`CheckCx::push`]'s).
    pub fn report_granting(
        &mut self,
        span: Span,
        message: impl Into<String>,
        suggestions: Vec<Suggestion>,
        granted: Suggestion,
        grant: Grant,
    ) {
        self.report_granting_unless(span, message, suggestions, granted, grant, Vec::new());
    }

    /// [`CheckCx::report_granting`], the report itself dropped where every question of
    /// `unless` answers yes (none: reported). PR2 X1's importers' questions
    /// (`CheckCx::assuming_foreign`).
    pub fn report_granting_unless(
        &mut self,
        span: Span,
        message: impl Into<String>,
        mut suggestions: Vec<Suggestion>,
        granted: Suggestion,
        grant: Grant,
        unless: Vec<Question>,
    ) {
        debug_assert!(self.types, "{} grants without Needs::TYPES", self.rule);
        if self.server_code().holds(span) || !self.runs(span) {
            return;
        }
        // The fix-offer gate (`CheckCx::push`, #232 part A): no fix, granted or not.
        if self.withholds_fixes() {
            if unless.is_empty() {
                self.report(span, message, Vec::new());
            } else {
                let diagnostic = self.diagnostic(span, message, Vec::new());
                self.ask(unless, None, Some(diagnostic.clone()), Some(diagnostic));
            }
            return;
        }
        // T7: the fix gate too (`Ask::Verify`), asked with the grant's own questions.
        let mut questions = grant;
        questions.extend(Question::verify(&granted));
        suggestions.insert(0, granted.clone());
        let diagnostic: Diagnostic = self.diagnostic(span, message, suggestions);
        let yes = if unless.is_empty() {
            vec![diagnostic.clone()]
        } else {
            Vec::new()
        };
        let mut case = Pending::new(unless, yes, vec![diagnostic.clone()], vec![diagnostic]);
        case.gate(granted, questions);
        self.out.pending.push(case);
    }

    fn grants_index(&self) -> &Index {
        self.shared.grants.index.get_or_init(|| {
            let source = self.module.source();
            let mut builder = Builder::new(source, &self.facts.scoping);
            for comment in &self.module.program.comments {
                let span = comment.span;
                let lower = source[span.start as usize..span.end as usize].to_ascii_lowercase();
                if lower.contains("ts-ignore") || lower.contains("ts-expect-error") {
                    let line = builder.index.line(span.end);
                    builder.index.directives.push(line);
                }
            }
            builder.index.directives.sort_unstable();
            builder.visit_program(&self.module.program);
            builder.settle()
        })
    }

    fn symbol_of(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.facts.scoping.get_reference(reference).symbol_id()
    }

    /// The span of the statement exporting `component`, where what importers see of it is its
    /// own signature (its props parameter's declared type): the function itself is the export
    /// (`export function A`, `export default function`, `export const A = (props) => …` and
    /// `export default (props) => …`, parentheses aside), with no cast, `satisfies`, alias or
    /// wrapper around it, no reference to its binding anywhere (`export { A as B }`, `export
    /// default A`, `const B: T = A`, `wrap(A)` all refer to it), no overload signature of its
    /// name, and a binding annotated only where its props parameter is not (then contextually
    /// typed by the annotation, exactly; annotated both, `strictFunctionTypes` off compares them
    /// bivariantly and silently). Anything else: none.
    fn grant_declaration(&self, index: &Index, component: PropsFn) -> Option<Span> {
        let placement = index.placements.get(&component.span)?;
        let scoping = &self.facts.scoping;
        (!(placement.annotated && component.annotated)
            && !placement
                .name
                .as_ref()
                .is_some_and(|name| index.overloads.contains(name))
            && placement
                .bindings
                .iter()
                .all(|&binding| scoping.get_resolved_reference_ids(binding).is_empty()))
        .then_some(placement.statement)
    }

    /// The binding identifier's span, where `symbol` is `component`'s first parameter, a plain
    /// identifier with no default, never written.
    fn grant_props_parameter(&self, component: PropsFn, symbol: SymbolId) -> Option<Span> {
        let (binding, parameter) = component.parameter?;
        let scoping = &self.facts.scoping;
        (parameter == symbol
            && scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .all(|&reference| !scoping.get_reference(reference).is_write()))
        .then_some(binding)
    }

    /// Whether a call the module holds may narrow the reference rooted at `root` read at
    /// `span`: it passes such a reference as an argument or calls a method on it, and runs in
    /// the function holding `span` or one enclosing it (TypeScript narrows across closures,
    /// never out of one). The call at `span` itself and calls of `setter` (Solid's own) aside.
    fn narrowed(
        &self,
        index: &Index,
        root: SymbolId,
        span: Span,
        setter: Option<SymbolId>,
    ) -> bool {
        let calls = self.calls();
        let mut enclosing = FxHashSet::default();
        let mut function = Some(calls.enclosing(span.start));
        while let Some(id) = function {
            if !enclosing.insert(id) {
                break;
            }
            function = calls.get(id).parent;
        }
        if setter.is_none() {
            // By function, built once: a grant's question costs the depth of `span`'s
            // functions, not a scan of every call the root is handed.
            let by_function = self.shared.grants.narrowing.get_or_init(|| {
                let mut by_function: Narrowing = FxHashMap::default();
                for (&root, found) in &index.narrowing {
                    let functions = by_function.entry(root).or_default();
                    for &(call, _) in found {
                        functions
                            .entry(calls.enclosing(call.start))
                            .and_modify(|(first, more)| *more |= *first != call)
                            .or_insert((call, false));
                    }
                }
                by_function
            });
            return by_function.get(&root).is_some_and(|functions| {
                enclosing.iter().any(|function| {
                    solid_kernel::work::tick();
                    functions
                        .get(function)
                        .is_some_and(|&(first, more)| more || first != span)
                })
            });
        }
        index.narrowing.get(&root).is_some_and(|found| {
            found.iter().any(|(call, callee)| {
                *call != span
                    && (setter.is_none() || *callee != setter)
                    && enclosing.contains(&calls.enclosing(call.start))
            })
        })
    }
}

/// A visible producer of a value ([`Index`]).
#[derive(Clone, Copy, Debug)]
enum Producer {
    /// A literal none of the blank values, or an operator whose result is a boolean.
    Fixed {
        span: Span,
    },
    /// An identifier, a static member chain or a call of one: the type layer decides, at
    /// `token` (`ask`); `root` is the chain's binding.
    Typed {
        ask: Ask,
        token: Span,
        span: Span,
        root: SymbolId,
    },
    Refused,
}

/// What following a signal's producers adds to a grant ([`Index::follow`]).
struct Chain<'c> {
    setter: SymbolId,
    questions: &'c mut Vec<Question>,
    spans: &'c mut Vec<Span>,
    roots: &'c mut Vec<(SymbolId, Span, Option<SymbolId>)>,
}

/// How far [`Index::follow`] follows `const` initializers.
const FOLLOWED: u8 = 4;

/// A direct call of a binding: a write, for a setter.
struct Call {
    producer: Producer,
}

#[derive(Default)]
struct Uses {
    /// A reference that is not a direct call's callee (an alias, an export, a hand-off).
    other: bool,
    /// A reference that is not a static member read, nor a spread (a write, `delete`, a
    /// hand-off of the object).
    not_member: bool,
    calls: Vec<Call>,
}

/// A function the module exports as itself ([`CheckCx::grant_declaration`]).
struct Placement {
    /// The bindings naming it: a declaration's or a `const`'s, and a function expression's own.
    bindings: Vec<SymbolId>,
    /// The name of a function declaration's or a `const`'s binding.
    name: Option<String>,
    /// The exporting statement.
    statement: Span,
    /// The `const`'s binding has a type annotation.
    annotated: bool,
}

/// The function whose first parameter holds the props a grant reads (T6): a component
/// ([`ComponentFn`]), or a function the module exports as itself ([`Index::props_functions`]).
#[derive(Clone, Copy)]
pub(crate) struct PropsFn {
    span: Span,
    node: oxc_syntax::node::NodeId,
    /// The first parameter's binding (its span, its symbol), a plain identifier with no
    /// default.
    parameter: Option<(Span, SymbolId)>,
    /// The first parameter has a type annotation.
    annotated: bool,
}

impl PropsFn {
    fn new(span: Span, node: oxc_syntax::node::NodeId, params: &FormalParameters<'_>) -> Self {
        let first = params.items.first();
        Self {
            span,
            node,
            parameter: first.and_then(|parameter| match &parameter.pattern {
                BindingPattern::BindingIdentifier(binding) if parameter.initializer.is_none() => {
                    Some((binding.span, binding.symbol_id.get()?))
                }
                _ => None,
            }),
            annotated: first.is_some_and(|parameter| parameter.type_annotation.is_some()),
        }
    }
}

impl From<ComponentFn<'_, '_>> for PropsFn {
    fn from(component: ComponentFn<'_, '_>) -> Self {
        let span = match component {
            ComponentFn::Function(function) => function.span,
            ComponentFn::Arrow(arrow) => arrow.span,
        };
        Self::new(span, component.node_id(), component.params())
    }
}

/// A `const [get, set] = createSignal(…)` declarator.
struct Signal {
    call: oxc_syntax::node::NodeId,
    setter: Option<SymbolId>,
    /// Its first argument is absent or [`Producer::Fixed`], and nothing else in the pattern.
    honest: bool,
    /// Declared by an `export`: an importer may write it.
    exported: bool,
}

/// One walk of the module, for every grant of a run.
struct Index {
    line_starts: Vec<u32>,
    /// The lines on which a `@ts-ignore` or `@ts-expect-error` comment ends, sorted.
    directives: Vec<u32>,
    uses: FxHashMap<SymbolId, Uses>,
    signals: FxHashMap<SymbolId, Signal>,
    /// For each root binding, the calls that pass a reference rooted at it as an argument or
    /// call a method on one: the call's span and its callee's binding.
    narrowing: FxHashMap<SymbolId, Vec<(Span, Option<SymbolId>)>>,
    /// The first parameters, with no default, of functions written in place as a native
    /// element's event handler (`on…`) or `ref`: the event, or the element.
    handler_parameters: FxHashSet<SymbolId>,
    /// The first parameter, with no default, of an arrow given alone to a direct call, with the
    /// callee's binding: a setter's updater gets the signal's value (and only it).
    updater_parameters: FxHashMap<SymbolId, SymbolId>,
    /// Each `const` binding written as a plain identifier with an initializer: what produces
    /// it, and the declarator's span.
    consts: FxHashMap<SymbolId, (Producer, Span)>,
    /// The local bindings an `export { … }` specifier or `export default` names.
    exported: FxHashSet<SymbolId>,
    /// The functions exported as themselves, by span.
    placements: FxHashMap<Span, Placement>,
    /// Each function [`Index::placements`] holds, by its first parameter's symbol (a plain
    /// identifier with no default).
    props_functions: FxHashMap<SymbolId, PropsFn>,
    /// The names of function signatures with no body (overloads, `declare function`).
    overloads: FxHashSet<String>,
    /// Each static member `x.name` of a binding `x` the module reads anywhere but as what a
    /// copy iterates (the one argument of the global `Array.from`, a spread's argument): its
    /// value may be handed on, written into or cast (`x.name.push(v as any)`).
    uncopied: FxHashSet<(SymbolId, String)>,
}

impl Index {
    fn line(&self, offset: u32) -> u32 {
        self.line_starts.partition_point(|&start| start <= offset) as u32
    }

    /// Whether a `@ts-ignore`/`@ts-expect-error` comment ends on a line of `span`, or on the
    /// line before it.
    fn suppressed(&self, span: Span) -> bool {
        let (first, last) = (self.line(span.start), self.line(span.end));
        let from = first.saturating_sub(1);
        let at = self.directives.partition_point(|&line| line < from);
        self.directives.get(at).is_some_and(|&line| line <= last)
    }

    fn only_member_reads(&self, symbol: SymbolId) -> bool {
        self.uses.get(&symbol).is_none_or(|uses| !uses.not_member)
    }

    /// Whether every read of `symbol`'s member `name` in the module is one a copy iterates.
    fn only_copied(&self, symbol: SymbolId, name: &str) -> bool {
        !self.uncopied.contains(&(symbol, name.to_owned()))
    }

    /// Whether `producer`, a value written to the signal whose setter is `chain.setter`, is
    /// honest to its roots (T4, T5), adding its questions, spans and roots to `chain`: a fixed
    /// value is; a typed one is asked of the type layer at its token, and its root binding must
    /// be produced where the module shows it honestly or nowhere in it:
    ///
    /// - a parameter of a function written as an event handler or `ref` of a native element
    ///   (the browser, or Solid's runtime, gives it: declared in TypeScript's own library or
    ///   Solid's types, [`Ask::Declared`] at the token);
    /// - the parameter of an updater of this setter (the signal's own value);
    /// - a `const` whose initializer is itself honest (followed [`FOLLOWED`] times).
    ///
    /// Anything else (a `let`, another parameter, a local function's return, an import: what
    /// produces it is in another module, unread here) is refused.
    fn follow(&self, producer: Producer, chain: &mut Chain<'_>, depth: u8) -> bool {
        match producer {
            Producer::Refused => false,
            Producer::Fixed { span } => {
                chain.spans.push(span);
                true
            }
            Producer::Typed {
                ask,
                token,
                span,
                root,
            } => {
                chain.questions.extend([
                    Question::new(ask, token),
                    Question::new(Ask::Declared, token),
                    Question::new(Ask::Unreported, span),
                ]);
                chain.spans.push(span);
                chain.roots.push((root, span, Some(chain.setter)));
                if self.handler_parameters.contains(&root)
                    || self.updater_parameters.get(&root) == Some(&chain.setter)
                {
                    return true;
                }
                match self.consts.get(&root) {
                    Some(&(initializer, declarator)) if depth < FOLLOWED => {
                        chain.spans.push(declarator);
                        self.follow(initializer, chain, depth + 1)
                    }
                    _ => false,
                }
            }
        }
    }
}

/// The walk that builds an [`Index`].
struct Builder<'s> {
    scoping: &'s oxc_semantic::Scoping,
    index: Index,
    /// The references accounted for as a callee, as a static member's object (or a spread),
    /// and as `delete`'s operand's object.
    callees: FxHashSet<ReferenceId>,
    members: FxHashSet<ReferenceId>,
    deleted: FxHashSet<ReferenceId>,
    references: Vec<(ReferenceId, SymbolId)>,
    /// The static members `x.name` of a binding, by span, with their object's reference.
    member_reads: Vec<(Span, ReferenceId, String)>,
    /// The spans of the static members a copy iterates ([`Index::uncopied`]).
    copied: FxHashSet<Span>,
    in_const: bool,
    /// Inside an `export` declaration (`export const [g, s] = …`).
    in_export: bool,
}

impl<'s> Builder<'s> {
    fn new(source: &str, scoping: &'s oxc_semantic::Scoping) -> Self {
        let mut line_starts = vec![0u32];
        let bytes = source.as_bytes();
        let mut at = 0usize;
        while at < bytes.len() {
            // `\r\n`, `\n`, `\r`, U+2028 and U+2029 end a line (ECMAScript's line terminators).
            let end = match bytes[at] {
                b'\r' if bytes.get(at + 1) == Some(&b'\n') => Some(at + 2),
                b'\n' | b'\r' => Some(at + 1),
                0xE2 if bytes.get(at + 1) == Some(&0x80)
                    && matches!(bytes.get(at + 2), Some(0xA8 | 0xA9)) =>
                {
                    Some(at + 3)
                }
                _ => None,
            };
            match end {
                Some(end) => {
                    line_starts.push(end as u32);
                    at = end;
                }
                None => at += 1,
            }
        }
        Self {
            scoping,
            index: Index {
                line_starts,
                directives: Vec::new(),
                uses: FxHashMap::default(),
                signals: FxHashMap::default(),
                narrowing: FxHashMap::default(),
                handler_parameters: FxHashSet::default(),
                updater_parameters: FxHashMap::default(),
                consts: FxHashMap::default(),
                exported: FxHashSet::default(),
                placements: FxHashMap::default(),
                props_functions: FxHashMap::default(),
                overloads: FxHashSet::default(),
                uncopied: FxHashSet::default(),
            },
            callees: FxHashSet::default(),
            members: FxHashSet::default(),
            deleted: FxHashSet::default(),
            references: Vec::new(),
            member_reads: Vec::new(),
            copied: FxHashSet::default(),
            in_const: false,
            in_export: false,
        }
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    /// `function`, exported as itself by `statement`.
    fn place_function(&mut self, function: &Function<'_>, statement: Span) {
        let id = function.id.as_ref();
        self.place(
            PropsFn::new(function.span, function.node_id(), &function.params),
            Placement {
                bindings: id.and_then(|id| id.symbol_id.get()).into_iter().collect(),
                name: id.map(|id| id.name.to_string()),
                statement,
                annotated: false,
            },
        );
    }

    /// The function `function`, exported as `placement` says.
    fn place(&mut self, function: PropsFn, placement: Placement) {
        if let Some((_, props)) = function.parameter {
            self.index.props_functions.insert(props, function);
        }
        self.index.placements.insert(function.span, placement);
    }

    /// Each reference's verdict, once the walk is done.
    fn settle(mut self) -> Index {
        // A parameter written in the function holds what the write gives: no longer the
        // caller's.
        let mut written = FxHashSet::default();
        for &(reference, symbol) in &self.references {
            if self.scoping.get_reference(reference).is_write() {
                written.insert(symbol);
            }
        }
        let index = &mut self.index;
        index
            .handler_parameters
            .retain(|symbol| !written.contains(symbol));
        index
            .updater_parameters
            .retain(|symbol, _| !written.contains(symbol));
        index.consts.retain(|symbol, _| !written.contains(symbol));
        for &(reference, symbol) in &self.references {
            solid_kernel::work::tick();
            let uses = self.index.uses.entry(symbol).or_default();
            if !self.callees.contains(&reference) {
                uses.other = true;
            }
            if !self.members.contains(&reference) || self.deleted.contains(&reference) {
                uses.not_member = true;
            }
        }
        for (span, reference, name) in std::mem::take(&mut self.member_reads) {
            solid_kernel::work::tick();
            if !self.copied.contains(&span)
                && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
            {
                self.index.uncopied.insert((symbol, name));
            }
        }
        self.index
    }

    /// The binding a reference chain (`x`, `x.a`, `x["a"]`, `x.a.b`; parentheses and
    /// TypeScript's wrappers aside) is rooted at.
    fn root(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let mut node = expression;
        loop {
            node = node.get_inner_expression();
            match node {
                Expression::Identifier(identifier) => return self.symbol(identifier),
                Expression::StaticMemberExpression(member) => node = &member.object,
                Expression::ComputedMemberExpression(member) => node = &member.object,
                Expression::PrivateFieldExpression(member) => node = &member.object,
                _ => return None,
            }
        }
    }

    /// What a value written by a setter or given as an initial value is (T4).
    fn producer(&self, expression: &Expression<'_>) -> Producer {
        let node = parenthesized(expression);
        let fixed = Producer::Fixed {
            span: expression.span(),
        };
        match node {
            Expression::BooleanLiteral(_) | Expression::NullLiteral(_) => fixed,
            Expression::StringLiteral(literal) if !literal.value.is_empty() => fixed,
            Expression::NumericLiteral(literal)
                if literal.value != 0.0 && !literal.value.is_nan() =>
            {
                fixed
            }
            // Its value in base 10: any digit but `0` makes it truthy.
            Expression::BigIntLiteral(literal)
                if literal.value.bytes().all(|digit| digit.is_ascii_digit())
                    && literal.value.bytes().any(|digit| digit != b'0') =>
            {
                fixed
            }
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    oxc_syntax::operator::UnaryOperator::LogicalNot
                        | oxc_syntax::operator::UnaryOperator::Void
                ) =>
            {
                fixed
            }
            Expression::BinaryExpression(binary)
                if binary.operator.is_equality()
                    || binary.operator.is_compare()
                    || matches!(
                        binary.operator,
                        BinaryOperator::In | BinaryOperator::Instanceof
                    ) =>
            {
                fixed
            }
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                None if identifier.name == "undefined" => fixed,
                None => Producer::Refused,
                Some(root) => Producer::Typed {
                    ask: Ask::NeverBlank,
                    token: identifier.span,
                    span: expression.span(),
                    root,
                },
            },
            Expression::StaticMemberExpression(member) if !member.optional => {
                match self.chain_root(&member.object) {
                    Some(root) => Producer::Typed {
                        ask: Ask::NeverBlank,
                        token: member.property.span,
                        span: expression.span(),
                        root,
                    },
                    None => Producer::Refused,
                }
            }
            Expression::CallExpression(call) if !call.optional => {
                let (token, root) = match &call.callee {
                    Expression::Identifier(identifier) => {
                        (identifier.span, self.symbol(identifier))
                    }
                    Expression::StaticMemberExpression(member) if !member.optional => {
                        (member.property.span, self.chain_root(&member.object))
                    }
                    _ => return Producer::Refused,
                };
                match root {
                    Some(root) => Producer::Typed {
                        ask: Ask::NeverBlankCalled,
                        token,
                        span: expression.span(),
                        root,
                    },
                    None => Producer::Refused,
                }
            }
            // `as const` on a literal is the literal.
            Expression::TSAsExpression(cast)
                if matches!(&cast.type_annotation, TSType::TSTypeReference(reference)
                    if matches!(&reference.type_name, TSTypeName::IdentifierReference(name) if name.name == "const"))
                    && matches!(
                        parenthesized(&cast.expression),
                        Expression::BooleanLiteral(_)
                            | Expression::StringLiteral(_)
                            | Expression::NumericLiteral(_)
                            | Expression::BigIntLiteral(_)
                    ) =>
            {
                match self.producer(&cast.expression) {
                    Producer::Fixed { .. } => fixed,
                    _ => Producer::Refused,
                }
            }
            // `as`, `<T>`, `!` and anything else.
            _ => Producer::Refused,
        }
    }

    /// The binding a static member chain's object (`e` in `e.currentTarget.checked`) is rooted
    /// at: identifiers and non-optional static members only.
    fn chain_root(&self, object: &Expression<'_>) -> Option<SymbolId> {
        let mut node = parenthesized(object);
        loop {
            match node {
                Expression::Identifier(identifier) => return self.symbol(identifier),
                Expression::StaticMemberExpression(member) if !member.optional => {
                    node = parenthesized(&member.object);
                }
                _ => return None,
            }
        }
    }

    /// A setter's argument: an updater arrow (not `async`) is its expression body.
    fn written(&self, argument: &Argument<'_>) -> Producer {
        let Some(expression) = argument.as_expression() else {
            return Producer::Refused;
        };
        match parenthesized(expression) {
            Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => {
                match arrow.get_expression() {
                    Some(body) => self.producer(body),
                    None => Producer::Refused,
                }
            }
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                Producer::Refused
            }
            _ => self.producer(expression),
        }
    }
}

/// The binding of a function's first parameter, a plain identifier with no default and no
/// annotation (typed by its context alone): what the
/// caller passes, and nothing else (a default may produce any value, a later parameter is
/// never passed by a native handler's or an updater's caller).
fn first_parameter(params: &FormalParameters<'_>) -> Option<SymbolId> {
    let parameter = params.items.first()?;
    let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
        return None;
    };
    // A default may produce any value; an annotation is a claim the contextual type (the
    // browser's, Solid's) does not check where `strictFunctionTypes` is off (bivariance).
    if parameter.initializer.is_some() || parameter.type_annotation.is_some() {
        return None;
    }
    binding.symbol_id.get()
}

/// `expression` without its parentheses (TypeScript's wrappers kept: they are casts).
fn parenthesized<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
    let mut node = expression;
    while let Expression::ParenthesizedExpression(inner) = node {
        node = &inner.expression;
    }
    node
}

impl<'a> Visit<'a> for Builder<'_> {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(reference) = identifier.reference_id.get()
            && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
        {
            self.references.push((reference, symbol));
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if let Expression::StaticMemberExpression(member) = expression
            && let Expression::Identifier(object) = &member.object
            && let Some(reference) = object.reference_id.get()
        {
            self.members.insert(reference);
            self.member_reads
                .push((member.span, reference, member.property.name.to_string()));
        }
        if let Expression::UnaryExpression(unary) = expression
            && unary.operator == oxc_syntax::operator::UnaryOperator::Delete
            && let Some(member) = parenthesized(&unary.argument).as_member_expression()
            && let Expression::Identifier(object) = parenthesized(member.object())
            && let Some(reference) = object.reference_id.get()
        {
            self.deleted.insert(reference);
        }
        walk::walk_expression(self, expression);
    }

    fn visit_spread_element(&mut self, spread: &SpreadElement<'a>) {
        if let Expression::StaticMemberExpression(member) = parenthesized(&spread.argument) {
            self.copied.insert(member.span);
        }
        // `{ ...props }` reads the members (an array or argument spread iterates: also a read).
        if let Expression::Identifier(object) = parenthesized(&spread.argument)
            && let Some(reference) = object.reference_id.get()
        {
            self.members.insert(reference);
        }
        walk::walk_spread_element(self, spread);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        if let Expression::Identifier(object) = parenthesized(&spread.argument)
            && let Some(reference) = object.reference_id.get()
        {
            self.members.insert(reference);
        }
        walk::walk_jsx_spread_attribute(self, spread);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        let mut callee_symbol = None;
        if let Expression::Identifier(callee) = &call.callee
            && let Some(reference) = callee.reference_id.get()
            && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
        {
            callee_symbol = Some(symbol);
            self.callees.insert(reference);
            let producer = match call.arguments.as_slice() {
                [argument] if !call.optional => self.written(argument),
                _ => Producer::Refused,
            };
            self.index
                .uses
                .entry(symbol)
                .or_default()
                .calls
                .push(Call { producer });
            if let [argument] = call.arguments.as_slice()
                && let Some(Expression::ArrowFunctionExpression(arrow)) =
                    argument.as_expression().map(parenthesized)
                && let Some(parameter) = first_parameter(&arrow.params)
            {
                self.index.updater_parameters.insert(parameter, symbol);
            }
        }
        // The global `Array.from` given one argument copies it: its signature narrows
        // nothing, and it writes nothing (an intact built-in: the fix-offer gate, F4).
        let copies = !call.optional
            && call.arguments.len() == 1
            && matches!(&call.callee, Expression::StaticMemberExpression(callee)
                if !callee.optional
                    && callee.property.name == "from"
                    && matches!(&callee.object, Expression::Identifier(array)
                        if array.name == "Array" && self.symbol(array).is_none()));
        if copies
            && let Some(Expression::StaticMemberExpression(member)) =
                call.arguments[0].as_expression().map(parenthesized)
        {
            self.copied.insert(member.span);
        }
        for argument in call.arguments.iter().filter(|_| !copies) {
            let root = match argument {
                Argument::SpreadElement(spread) => self.root(&spread.argument),
                _ => argument.as_expression().and_then(|value| self.root(value)),
            };
            if let Some(root) = root {
                self.index
                    .narrowing
                    .entry(root)
                    .or_default()
                    .push((call.span, callee_symbol));
            }
        }
        if let Some(member) = call.callee.get_inner_expression().as_member_expression()
            && let Some(root) = self.root(member.object())
        {
            self.index
                .narrowing
                .entry(root)
                .or_default()
                .push((call.span, callee_symbol));
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        let outer = self.in_const;
        self.in_const = declaration.kind == VariableDeclarationKind::Const;
        walk::walk_variable_declaration(self, declaration);
        self.in_const = outer;
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        // A native element: its handlers are called by the browser (or Solid's runtime).
        if matches!(element.name, JSXElementName::Identifier(_)) {
            for attribute in &element.attributes {
                let JSXAttributeItem::Attribute(attribute) = attribute else {
                    continue;
                };
                let JSXAttributeName::Identifier(name) = &attribute.name else {
                    continue;
                };
                if !(name.name.starts_with("on") || name.name == "ref") {
                    continue;
                }
                let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                else {
                    continue;
                };
                let Some(value) = container.expression.as_expression() else {
                    continue;
                };
                let params = match parenthesized(value) {
                    Expression::ArrowFunctionExpression(arrow) => &arrow.params,
                    Expression::FunctionExpression(function) => &function.params,
                    _ => continue,
                };
                if let Some(parameter) = first_parameter(params) {
                    self.index.handler_parameters.insert(parameter);
                }
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }

    fn visit_export_named_declaration(&mut self, declaration: &ExportNamedDeclaration<'a>) {
        for specifier in &declaration.specifiers {
            if let ModuleExportName::IdentifierReference(local) = &specifier.local
                && let Some(symbol) = self.symbol(local)
            {
                self.index.exported.insert(symbol);
            }
        }
        walk::walk_export_named_declaration(self, declaration);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if function.body.is_none()
            && let Some(id) = &function.id
        {
            self.index.overloads.insert(id.name.to_string());
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_export_declaration(&mut self, declaration: &ExportDeclaration<'a>) {
        match &declaration.declaration {
            Declaration::FunctionDeclaration(function) => {
                self.place_function(function, declaration.span);
            }
            Declaration::VariableDeclaration(variables)
                if variables.kind == VariableDeclarationKind::Const =>
            {
                for declarator in &variables.declarations {
                    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                        continue;
                    };
                    let Some(init) = &declarator.init else {
                        continue;
                    };
                    let (function, own) = match parenthesized(init) {
                        Expression::ArrowFunctionExpression(arrow) => (
                            PropsFn::new(arrow.span, arrow.node_id(), &arrow.params),
                            None,
                        ),
                        Expression::FunctionExpression(function) => (
                            PropsFn::new(function.span, function.node_id(), &function.params),
                            function.id.as_ref().and_then(|id| id.symbol_id.get()),
                        ),
                        _ => continue,
                    };
                    let bindings = binding.symbol_id.get().into_iter().chain(own).collect();
                    self.place(
                        function,
                        Placement {
                            bindings,
                            name: Some(binding.name.to_string()),
                            statement: declaration.span,
                            annotated: declarator.type_annotation.is_some(),
                        },
                    );
                }
            }
            _ => {}
        }
        // `export const …`: its own declarators (not what their initializers hold).
        let outer = self.in_export;
        self.in_export = matches!(declaration.declaration, Declaration::VariableDeclaration(_));
        walk::walk_export_declaration(self, declaration);
        self.in_export = outer;
    }

    fn visit_export_default_declaration(&mut self, declaration: &ExportDefaultDeclaration<'a>) {
        match &declaration.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                self.place_function(function, declaration.span);
            }
            kind => {
                if let Some(expression) = kind.as_expression() {
                    match parenthesized(expression) {
                        Expression::ArrowFunctionExpression(arrow) => {
                            self.place(
                                PropsFn::new(arrow.span, arrow.node_id(), &arrow.params),
                                Placement {
                                    bindings: Vec::new(),
                                    name: None,
                                    statement: declaration.span,
                                    annotated: false,
                                },
                            );
                        }
                        Expression::FunctionExpression(function) => {
                            self.place_function(function, declaration.span);
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(expression) = declaration.declaration.as_expression()
            && let Expression::Identifier(local) = parenthesized(expression)
            && let Some(symbol) = self.symbol(local)
        {
            self.index.exported.insert(symbol);
        }
        walk::walk_export_default_declaration(self, declaration);
    }

    fn visit_ts_export_assignment(&mut self, assignment: &TSExportAssignment<'a>) {
        if let Expression::Identifier(local) = parenthesized(&assignment.expression)
            && let Some(symbol) = self.symbol(local)
        {
            self.index.exported.insert(symbol);
        }
        walk::walk_ts_export_assignment(self, assignment);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if self.in_const
            && !declarator.definite
            && let BindingPattern::BindingIdentifier(binding) = &declarator.id
            && let Some(init) = &declarator.init
            && let Some(symbol) = binding.symbol_id.get()
        {
            let producer = self.producer(init);
            self.index
                .consts
                .insert(symbol, (producer, declarator.span));
        }
        if self.in_const
            && !declarator.definite
            && let BindingPattern::ArrayPattern(pattern) = &declarator.id
            && let Some(Expression::CallExpression(call)) = &declarator.init
            && let Some(ArrayPatternElement::BindingIdentifier(getter)) = pattern.elements.first()
            && let Some(getter) = getter.symbol_id.get()
        {
            let setter = match pattern.elements.get(1) {
                None | Some(ArrayPatternElement::Elision(_)) => Some(None),
                Some(ArrayPatternElement::BindingIdentifier(setter)) => {
                    setter.symbol_id.get().map(Some)
                }
                Some(_) => None,
            };
            let first = match call.arguments.first() {
                None => true,
                Some(argument) => argument
                    .as_expression()
                    .is_some_and(|value| matches!(self.producer(value), Producer::Fixed { .. })),
            };
            let honest = first
                && setter.is_some()
                && pattern.elements.len() <= 2
                && pattern.rest.is_none()
                && !call.arguments.iter().any(Argument::is_spread);
            self.index.signals.insert(
                getter,
                Signal {
                    call: call.node_id(),
                    setter: setter.flatten(),
                    honest,
                    exported: self.in_export,
                },
            );
        }
        let outer = self.in_export;
        self.in_export = false;
        walk::walk_variable_declarator(self, declarator);
        self.in_export = outer;
    }
}
