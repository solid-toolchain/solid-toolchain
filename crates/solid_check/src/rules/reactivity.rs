//! `solid/reactivity`, a narrow and precise subset of eslint-plugin-solid's `reactivity`: a
//! value read once in a component's body and then shown in JSX, where the compiler would have
//! tracked the read itself.
//!
//! Reported: a `const` at the top level of a component's body that holds a read made once,
//!
//! - a prop read: a member chain on the component's props (`props.user.name`; no call, no
//!   computed member), the props being its parameter or an object Solid derives from it
//!   (`merge`/`mergeProps`, `omit`, `splitProps`);
//! - a store read: a member chain on a store (`state.user.name`, a store from Solid's
//!   `createStore`, `createOptimisticStore`, `createProjection`, `createMutable`), or a member of
//!   it destructured (`const { name } = state.user`);
//! - a signal or memo read: a call with no argument of an accessor declared from Solid's
//!   `createSignal`, `createMemo`, `createOptimistic`, `createDeferred` or `createResource`
//!   (`count()`), a member chain on one (`user().name`), or a member or element of one
//!   destructured (`const { name } = user()`, `const [first] = pair()`),
//!
//! - with the type layer (ARCHITECTURE.md D12): a call with no argument of a `const`, an import
//!   or a member of one (`value()`, `props.count()`, `const { a } = data()`) whose type is one of
//!   Solid's accessor types: a custom primitive's or a library's `Accessor<T>`, a memo passed as
//!   a prop. Asked at the callee's token; only a proven accessor is reported (without a type
//!   layer the case is silent, as before),
//!
//! used as a whole value in a JSX attribute or child expression (not inside a function there,
//! not an event handler or a `ref`, not marked `/*@static*/`). A use that reads through it
//! (`node.kind`, `ctx.format()`) is not reported: the value may be a store or a props object,
//! whose members stay reactive however it was reached. The JSX is the compiler's tracked position
//! for that read: `{props.name}` is inserted in an effect, `title={count()}` written in one, a
//! component's `name={props.name}` passed as a getter. Through the `const`, the compiler sees an
//! identifier initialized once and inserts it once. Each such use is reported, with the fix
//! that reads the source there (`{name}` becomes `{props.name}`, `{first}` becomes `{pair()[0]}`)
//! when the root (`props`, `count`) means the same binding at the use.
//!
//! Destructuring the props object or a prop's value (`const { a } = props.inbox`) is
//! `solid/no-destructure`'s: it is about props, which that rule owns, parameter and body alike,
//! and it reports the pattern once rather than each use.
//!
//! Not reported either: a read of a signal nothing can write (`const [mode] =
//! createSignal("dark")`, its setter not destructured, `Origins::constant_accessor`): it shows
//! the only value it will ever have.
//!
//! Not reported (eslint-plugin-solid's conventions, and what cannot be decided here): names
//! and props spelled `initial*`, `default*` or `static[A-Z]*` (a one-time read on purpose),
//! `props.children` (resolved once on purpose, as `children()` does), `let` (reassigned
//! later), a destructured property with a default or a nested pattern or a rest (what the local
//! holds is not one read), and uses outside JSX: in an effect or a memo, in an event handler,
//! in a function the JSX calls later. eslint-plugin-solid reports most of those as untracked
//! reads; which of them are stale depends on code this rule does not see (when the function
//! runs, whether the prop ever changes), so they are left to it.

use oxc_ast::ast::*;
use oxc_semantic::SymbolId;
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::{Edit, Span, Suggestion};

use super::tracked::{TrackedUses, Use};
use super::{member_access, props_objects, snapshot_name, static_key, unwrap_ts};
use crate::model::{Import, Primitive, is_solid_module};
use crate::types::{Ask, Question};
use crate::{Check, CheckCx, ComponentFn, Needs, Visits};
use solid_semantic::origins::Accessor;

pub struct Reactivity;

impl Check for Reactivity {
    fn rule(&self) -> &'static str {
        "solid/reactivity"
    }

    fn description(&self) -> &'static str {
        "a prop, store or signal read once in a component's body and shown in JSX, which then never updates"
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::TYPES
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            ..Visits::default()
        }
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        if !component.has_block() {
            return;
        }
        let found = Scan { cx: &*cx }.component(component);
        for (span, message, suggestion, questions) in found {
            if questions.is_empty() {
                cx.report(span, message, suggestion.into_iter().collect());
            } else {
                // Read once only if every callee asked about is an accessor.
                let diagnostic = cx.diagnostic(span, message, suggestion.into_iter().collect());
                for asked in &questions {
                    if let Some(import) = &asked.import {
                        cx.imported_token(asked.span, import);
                    }
                }
                let questions = questions
                    .into_iter()
                    .map(|asked| Question::new(Ask::Accessor, asked.span))
                    .collect();
                cx.ask(questions, Some(diagnostic), None, None);
            }
        }
    }
}

type Found = Vec<(Span, String, Option<Suggestion>, Vec<Asked>)>;

/// A callee the type layer is asked to prove an accessor: its token, and the import it reads
/// (the callee itself, or a namespace's member) when it is one, for the project host to decide
/// from the module summaries first (D8).
#[derive(Clone)]
struct Asked {
    span: Span,
    import: Option<Import>,
}

/// What a read was made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Prop,
    Store,
    Signal,
    /// A call of something the type layer is asked to prove an accessor.
    Accessor,
}

/// A `const` (or a local of a destructuring `const`) holding a read made once.
struct Capture {
    name: String,
    /// The read as written (`props.name`, `count()`, `user().name`, `pair()[0]`).
    read: String,
    /// The names the read refers to and their bindings (none for a global): each must mean
    /// the same at a use for the fix to read it there.
    roots: Vec<(String, Option<SymbolId>)>,
    source: Source,
    /// Computed from reads (`count() * 2`, `props.first + props.last`), not one read.
    derived: bool,
    /// The callees whose reads count only if the type layer proves them accessors.
    questions: Vec<Asked>,
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
}

impl<'a> Scan<'_, '_, 'a> {
    /// The uses of the component's captures in its JSX.
    fn component(&self, component: ComponentFn<'_, 'a>) -> Found {
        let captures = self.captures(component.params(), component.statements());
        if captures.is_empty() {
            return Vec::new();
        }
        let mut found = Vec::new();
        let cx = self.cx;
        let mut uses = TrackedUses::new(
            cx,
            |symbol| captures.contains_key(&symbol),
            |symbol, at, scope| {
                let capture = &captures[&symbol];
                // A derived read inlined as one operand: `{(count() * 2)}`.
                let read = if capture.derived {
                    format!("({})", capture.read)
                } else {
                    capture.read.clone()
                };
                let (span, replacement) = match at {
                    Use::Whole(span) => (span, read),
                    Use::Shorthand(span) => (span, format!("{}: {read}", capture.name)),
                    Use::Through(_) => return,
                };
                let (span, message, suggestion) = report(cx, scope, span, capture, replacement);
                found.push((span, message, suggestion, capture.questions.clone()));
            },
        );
        component.visit(&mut uses);
        found
    }

    /// What `symbol` holds when Solid's primitive declared it: only a `const` can be one, so
    /// nothing else looks the module's primitives up.
    fn primitive(&self, symbol: SymbolId) -> Option<Primitive> {
        if !self
            .cx
            .facts
            .scoping
            .symbol_flags(symbol)
            .is_const_variable()
        {
            return None;
        }
        self.cx.origins().primitive(symbol)
    }

    /// A binding whose value never changes after it is made: a `const` or an import, never
    /// written. Only a call of one reads the same accessor wherever the fix inlines it.
    fn stable(&self, symbol: SymbolId) -> bool {
        let scoping = &self.cx.facts.scoping;
        let flags = scoping.symbol_flags(symbol);
        (flags.is_const_variable() || flags.is_import())
            && !scoping
                .get_resolved_references(symbol)
                .any(|reference| reference.is_write())
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    /// The source a read made once starts at: its root identifier and what it reads. `whole`
    /// is whether the binding takes the read as a whole (a destructuring takes its members).
    fn source<'b>(
        &self,
        init: &'b Expression<'a>,
        props: &FxHashSet<SymbolId>,
        whole: bool,
    ) -> Option<(&'b IdentifierReference<'a>, Source, Option<Asked>)> {
        // A call with no argument of an accessor: Solid's primitive (known), or a stable name or
        // a member of one the type layer is asked about (the callee's token), unless the facts
        // know the callee is no accessor (`solid_semantic::origins`: a function or value of its
        // own type, anything imported from Solid).
        let accessor_call = |call: &'b CallExpression<'a>| {
            if !call.arguments.is_empty() || call.optional {
                return None;
            }
            let cx = self.cx;
            match &call.callee {
                Expression::Identifier(callee) => {
                    let symbol = self.symbol(callee)?;
                    match self.primitive(symbol) {
                        // Nothing writes a signal destructured without its setter.
                        Some(Primitive::Accessor) if cx.origins().constant_accessor(symbol) => None,
                        Some(Primitive::Accessor) => Some((&**callee, Source::Signal, None)),
                        Some(Primitive::Store) => None,
                        None => {
                            if cx.origins().accessor(symbol, cx.imports()) == Accessor::No
                                || !self.stable(symbol)
                            {
                                return None;
                            }
                            let import = cx.imports().get(symbol).cloned();
                            Some((
                                &**callee,
                                Source::Accessor,
                                Some(Asked {
                                    span: callee.span,
                                    import,
                                }),
                            ))
                        }
                    }
                }
                Expression::StaticMemberExpression(member) if !member.optional => {
                    let (Expression::Identifier(root), _) = member_chain(member)? else {
                        return None;
                    };
                    let symbol = self.symbol(root)?;
                    if !(self.stable(symbol) || props.contains(&symbol)) {
                        return None;
                    }
                    // A member of a namespace import: that module's export.
                    let namespace = cx
                        .imports()
                        .get(symbol)
                        .filter(|import| import.is_namespace());
                    let import = match (namespace, &member.object) {
                        (Some(namespace), Expression::Identifier(_)) => {
                            if is_solid_module(&namespace.source) {
                                return None;
                            }
                            Some(Import {
                                source: namespace.source.clone(),
                                imported: member.property.name.to_string(),
                            })
                        }
                        _ => None,
                    };
                    Some((
                        &**root,
                        Source::Accessor,
                        Some(Asked {
                            span: member.property.span,
                            import,
                        }),
                    ))
                }
                _ => None,
            }
        };
        match init {
            Expression::CallExpression(call) => accessor_call(call),
            Expression::StaticMemberExpression(member) => {
                let (base, first) = member_chain(member)?;
                if snapshot_name(first) {
                    return None;
                }
                match base {
                    Expression::Identifier(root) => {
                        let symbol = self.symbol(root)?;
                        if props.contains(&symbol) {
                            // Destructuring a prop's value is `solid/no-destructure`'s.
                            (whole && first != "children").then_some((&**root, Source::Prop, None))
                        } else if self.primitive(symbol) == Some(Primitive::Store) {
                            Some((&**root, Source::Store, None))
                        } else {
                            None
                        }
                    }
                    Expression::CallExpression(call) => accessor_call(call),
                    _ => None,
                }
            }
            // A store destructured (`const { a } = state`): its members read once.
            Expression::Identifier(root) if !whole => {
                let symbol = self.symbol(root)?;
                (self.primitive(symbol) == Some(Primitive::Store)).then_some((
                    &**root,
                    Source::Store,
                    None,
                ))
            }
            _ => None,
        }
    }

    /// Whether `expression` is computed from reads made once and nothing else: plain reads
    /// ([`Self::source`]), literals, operators, conditionals, template literals, and names
    /// that are never written (constants, imports, globals). `Ok(Some(source))` when it holds
    /// a read (the first one's source), `Ok(None)` when it holds none, `Err` when it holds
    /// anything else (a call, a function, an object or array, a computed member, an
    /// assignment), whose value inlined at a use would not be the same. `roots` receives every
    /// name it refers to.
    fn derived(
        &self,
        expression: &Expression<'a>,
        props: &FxHashSet<SymbolId>,
        roots: &mut Vec<(String, Option<SymbolId>)>,
        questions: &mut Vec<Asked>,
    ) -> Result<Option<Source>, ()> {
        let expression = unwrap_ts(expression);
        let both = |a: Option<Source>, b: Option<Source>| a.or(b);
        match expression {
            Expression::StaticMemberExpression(_) | Expression::CallExpression(_) => {
                if let Some((root, source, question)) = self.source(expression, props, true) {
                    roots.push((root.name.to_string(), self.symbol(root)));
                    questions.extend(question);
                    return Ok(Some(source));
                }
                // A member of a constant (`SIZES.md`), which reads nothing reactive.
                let Expression::StaticMemberExpression(member) = expression else {
                    return Err(());
                };
                match member_chain(member) {
                    Some((Expression::Identifier(_), _)) => {
                        self.derived(&member.object, props, roots, questions)
                    }
                    _ => Err(()),
                }
            }
            Expression::Identifier(identifier) => {
                let symbol = self.symbol(identifier);
                if let Some(symbol) = symbol {
                    let scoping = &self.cx.facts.scoping;
                    // The props object, a store or an accessor themselves are not reads, and a
                    // name written later would not hold the same value at a use.
                    if props.contains(&symbol)
                        || self.primitive(symbol).is_some()
                        || scoping
                            .get_resolved_references(symbol)
                            .any(|reference| reference.is_write())
                    {
                        return Err(());
                    }
                }
                roots.push((identifier.name.to_string(), symbol));
                Ok(None)
            }
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_) => Ok(None),
            Expression::TemplateLiteral(template) => {
                let mut found = None;
                for part in &template.expressions {
                    found = both(found, self.derived(part, props, roots, questions)?);
                }
                Ok(found)
            }
            Expression::UnaryExpression(unary) if unary.operator != UnaryOperator::Delete => {
                self.derived(&unary.argument, props, roots, questions)
            }
            Expression::BinaryExpression(binary) => Ok(both(
                self.derived(&binary.left, props, roots, questions)?,
                self.derived(&binary.right, props, roots, questions)?,
            )),
            Expression::LogicalExpression(logical) => Ok(both(
                self.derived(&logical.left, props, roots, questions)?,
                self.derived(&logical.right, props, roots, questions)?,
            )),
            Expression::ConditionalExpression(conditional) => {
                let test = self.derived(&conditional.test, props, roots, questions)?;
                let consequent = self.derived(&conditional.consequent, props, roots, questions)?;
                let alternate = self.derived(&conditional.alternate, props, roots, questions)?;
                Ok(both(both(test, consequent), alternate))
            }
            _ => Err(()),
        }
    }

    /// The component's top-level `const`s that hold a read made once.
    fn captures(
        &self,
        params: &FormalParameters<'a>,
        statements: &[Statement<'a>],
    ) -> FxHashMap<SymbolId, Capture> {
        let props = props_objects(self.cx, params, statements);
        let mut captures = FxHashMap::default();
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.kind != VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &declaration.declarations {
                let Some(init) = &declarator.init else {
                    continue;
                };
                let init = unwrap_ts(init);
                let read = self.cx.text(init);
                if let BindingPattern::BindingIdentifier(local) = &declarator.id {
                    let mut roots = Vec::new();
                    let mut questions = Vec::new();
                    if let Ok(Some(source)) = self.derived(init, &props, &mut roots, &mut questions)
                        && !snapshot_name(&local.name)
                        && let Some(symbol) = local.symbol_id.get()
                    {
                        let derived = !matches!(
                            init,
                            Expression::StaticMemberExpression(_) | Expression::CallExpression(_)
                        );
                        captures.insert(
                            symbol,
                            Capture {
                                name: local.name.to_string(),
                                read: read.to_owned(),
                                roots,
                                source,
                                derived,
                                questions,
                            },
                        );
                    }
                    continue;
                }
                let Some((root, source, question)) = self.source(init, &props, false) else {
                    continue;
                };
                let Some(root_symbol) = self.symbol(root) else {
                    continue;
                };
                let mut capture = |local: &BindingIdentifier<'a>, read: String| {
                    if snapshot_name(&local.name) {
                        return;
                    }
                    if let Some(symbol) = local.symbol_id.get() {
                        captures.insert(
                            symbol,
                            Capture {
                                name: local.name.to_string(),
                                read,
                                roots: vec![(root.name.to_string(), Some(root_symbol))],
                                source,
                                derived: false,
                                questions: question.clone().into_iter().collect(),
                            },
                        );
                    }
                };
                match &declarator.id {
                    BindingPattern::BindingIdentifier(_) => {}
                    BindingPattern::ObjectPattern(pattern) => {
                        for property in &pattern.properties {
                            let BindingPattern::BindingIdentifier(local) = &property.value else {
                                continue;
                            };
                            let Some(key) = static_key(&property.key) else {
                                continue;
                            };
                            if snapshot_name(key) {
                                continue;
                            }
                            capture(local, format!("{read}{}", member_access(key)));
                        }
                    }
                    BindingPattern::ArrayPattern(pattern) => {
                        for (index, element) in pattern.elements.iter().enumerate() {
                            if let Some(BindingPattern::BindingIdentifier(local)) = element {
                                capture(local, format!("{read}[{index}]"));
                            }
                        }
                    }
                    BindingPattern::AssignmentPattern(_) => {}
                }
            }
        }
        captures
    }
}

/// `props.a.b`, `user().a.b`: the base the chain starts at and the first member's name, when
/// every link is a plain static member.
fn member_chain<'b, 'a>(
    member: &'b StaticMemberExpression<'a>,
) -> Option<(&'b Expression<'a>, &'b str)> {
    if member.optional {
        return None;
    }
    let mut first = member.property.name.as_str();
    let mut object = &member.object;
    loop {
        match object {
            Expression::StaticMemberExpression(inner) if !inner.optional => {
                first = inner.property.name.as_str();
                object = &inner.object;
            }
            Expression::Identifier(_) | Expression::CallExpression(_) => {
                return Some((object, first));
            }
            _ => return None,
        }
    }
}

fn report(
    cx: &CheckCx<'_, '_>,
    scope: oxc_syntax::scope::ScopeId,
    span: Span,
    capture: &Capture,
    replacement: String,
) -> (Span, String, Option<Suggestion>) {
    let scoping = &cx.facts.scoping;
    let same_root = capture
        .roots
        .iter()
        .all(|(name, symbol)| scoping.find_binding(scope, Ident::from(name.as_str())) == *symbol);
    let what = match capture.source {
        Source::Prop => "the prop's value",
        Source::Store => "the store's value",
        Source::Signal => "the signal's value",
        Source::Accessor => "the accessor's value",
    };
    let holds = if capture.derived {
        format!("computed from {what}")
    } else {
        what.to_owned()
    };
    let message = format!(
        "`{}` holds `{}`, {holds} when the component ran: this JSX shows it once and never updates. Read `{}` here, where the compiler tracks it (or name it `initial{}` if a snapshot is meant)",
        capture.name,
        capture.read,
        capture.read,
        capitalized(&capture.name)
    );
    let suggestion = same_root.then(|| {
        Suggestion::new(
            format!("Read `{}` here", capture.read),
            vec![Edit::new(span, replacement)],
        )
    });
    (span, message, suggestion)
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
