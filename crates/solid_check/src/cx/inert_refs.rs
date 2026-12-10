//! Whether a native element's `ref` runs no code that writes the element
//! ([`CheckCx::ref_writes_nothing`]): what a rule that reads the attributes an element is left
//! with asks before setting aside [`solid_plan::effective::Reasons::REF_MAY_WRITE`], which every
//! client `ref` carries.

use std::cell::OnceCell;

use oxc_ast::ast::{
    ArrowFunctionBody, AssignmentOperator, AssignmentTarget, BindingPattern, Expression,
    JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement, ObjectExpression,
    ObjectPropertyKind, PropertyKey, Statement, StaticMemberExpression, TSModuleBlock,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::SolidPrimitive;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Bindings>;

/// The module's bindings a `ref` may name and run no code through.
#[derive(Default)]
pub(crate) struct Bindings {
    /// `let x;` and `var x;`: one name, no initializer, outside a TypeScript namespace.
    unset: FxHashSet<SymbolId>,
    /// The setter of a proven `createSignal` or `createOptimistic` tuple whose getter is read
    /// only where it writes nothing ([`Uses`]), with that getter.
    setters: FxHashSet<SymbolId>,
    /// The read references the module reads an element through and writes nothing
    /// ([`Uses`], review lane-a B6).
    safe: FxHashSet<ReferenceId>,
    /// The getter of a proven `createSignal` or `createOptimistic` tuple whose first argument
    /// is a value, not a function (`PrimitiveCall::value_first`): called as a `ref`, it reads
    /// the signal and ignores the element (review 4 F2).
    getters: FxHashSet<SymbolId>,
    /// The bindings another module may read: exported.
    exported: FxHashSet<SymbolId>,
    /// A `const` holding an object literal of plain data properties, read only as the object of
    /// a static member (`r.current`, never passed, spread or returned): its keys.
    objects: FxHashMap<SymbolId, Vec<String>>,
    /// The spans of the JSX elements with a `ref` not answered by
    /// [`CheckCx::ref_writes_nothing`], in source order of their start.
    unanswered: OnceCell<Vec<Span>>,
}

impl CheckCx<'_, '_> {
    /// Whether `value`, a native element's `ref` value, runs no code that writes the element on
    /// a client (Solid 2.0.4's `ref` compiles to `typeof r === "function" ? r(el) : r = el`, an
    /// array of refs to each):
    ///
    /// - a name the module declares with `let` or `var`, alone, with no initializer, before
    ///   the `ref` in source order, never written and never declared again: it holds
    ///   `undefined` or an element a `ref` assigned it, never a function, so the `ref` assigns
    ///   the element and calls nothing;
    /// - the setter of a proven `createSignal` or `createOptimistic` tuple: Solid's setter
    ///   stores the element (no function: no updater) and schedules what reads the signal,
    ///   which runs after the mount, as any effect does;
    /// - the getter of such a tuple whose first argument is a value (not a function: no
    ///   derived signal, whose getter runs user code): it ignores the element (review 4 F2);
    /// - an arrow function with one plain parameter whose body only assigns that parameter to
    ///   such a `let` or `var` name (or any other `let` or `var` the module declares, never a
    ///   `const`, which throws) or passes it to such a setter (`(el) => { input = el; }`,
    ///   `(el) => setEl(el)`).
    ///
    /// The arrow may also assign it to a key of a `const` object literal of plain data
    /// properties (no spread, accessor, computed key or `__proto__`), which the module reads
    /// only as the object of a static member (never passed, spread, returned or written): an
    /// own data property, which no setter or freeze can reach (`(el) => (r.current = el)`).
    ///
    /// What keeps the element (the binding, the getter, the object) is read only where no code
    /// runs with it ([`Uses`]: a test, `!`, `typeof`, `===`, the left of `&&`) and is not
    /// exported: code handed the element may write it under a key no token names (review
    /// lane-a B6).
    ///
    /// Anything else (another function, a call, another member assigned, an array) is not
    /// answered. One walk of the module on first use; a lookup after.
    pub(crate) fn ref_writes_nothing(&self, value: &Expression<'_>) -> bool {
        let bindings = self.inert_ref_bindings();
        let scoping = &self.facts.scoping;
        ref_answered(scoping, bindings, value)
    }

    /// Whether every JSX element around `span` (its JSX ancestors, through any expression
    /// between them) has only `ref`s [`CheckCx::ref_writes_nothing`] answers, or none.
    pub(crate) fn refs_around_write_nothing(&self, span: Span) -> bool {
        let bindings = self.inert_ref_bindings();
        let unanswered = bindings.unanswered.get_or_init(|| {
            let mut walk = Refs {
                cx: self,
                scoping: &self.facts.scoping,
                bindings,
                found: Vec::new(),
            };
            walk.visit_program(&self.module.program);
            walk.found
        });
        !unanswered
            .iter()
            .take_while(|around| around.start < span.start)
            .any(|around| span.end <= around.end)
    }

    /// Whether code outside the element written with `items` may write it after Solid does
    /// (review 4 B1): [`Outside::reaches`].
    pub(crate) fn writers_outside(&self, items: &[JSXAttributeItem<'_>]) -> bool {
        self.outside_writers().reaches(items)
    }

    /// Whether code outside an element may write it after Solid does (review 4 B1): the
    /// writer set of every element of the module is then unknown. Code that reaches an element
    /// it was not handed (a parent's or a sibling's `ref` through `firstElementChild`, a query
    /// in `onSettled` or an effect, a subtree replaced) runs at mount, before the printed
    /// value is seen. So: any module or page script of the program (with no root read, the
    /// module alone), this one included, that may reach the DOM
    /// ([`solid_semantic::program::flags::DOM`]); or a `ref` anywhere in the module that
    /// [`CheckCx::ref_writes_nothing`] does not answer (an object's `ref` key: any but a
    /// literal). Code that reaches one element by an id the module or another spells
    /// (`document.getElementById("banner").title = …`) writes only an element that may carry
    /// that id ([`Outside::ids`], review 5 FN1). One walk on first use, kept for the module's
    /// host rule ([`crate::Shared::writers_outside`]).
    pub(crate) fn outside_writers(&self) -> &Outside {
        self.shared.outside.get_or_init(|| {
            let (own, own_ids) =
                solid_semantic::program::walk_scan(&self.module.program, &self.facts.scoping);
            let path = self.options.host.module_path;
            let (reaches, mut ids) = match self.options.host.program {
                Some(scan) => (
                    scan.reaches_dom(path, own),
                    scan.page_reached
                        .iter()
                        .chain(
                            scan.module_ids
                                .iter()
                                .filter(|(module, _)| Some(&**module) != path)
                                .flat_map(|(_, ids)| ids.iter()),
                        )
                        .chain(own_ids.iter())
                        .cloned()
                        .collect::<Vec<Box<str>>>(),
                ),
                // No root read: the module as a compile host checks it, alone (the other
                // modules are the root's question, as `Host::compiles` reads them elsewhere).
                None => (own & solid_semantic::program::flags::DOM != 0, own_ids),
            };
            ids.sort_unstable();
            ids.dedup();
            if reaches {
                return Outside { any: true, ids };
            }
            let mut any = AnyRef {
                scoping: &self.facts.scoping,
                bindings: None,
                cx: self,
                unanswered: false,
            };
            any.visit_program(&self.module.program);
            Outside {
                any: any.unanswered,
                ids,
            }
        })
    }

    fn inert_ref_bindings(&self) -> &Bindings {
        self.shared.inert_refs.get_or_init(|| {
            find_bindings(
                &self.module.program,
                &self.facts.scoping,
                |kept_safely, exported| {
                    let calls = self.calls();
                    if calls.opaque() {
                        return (FxHashSet::default(), FxHashSet::default());
                    }
                    let signals = || {
                        calls.primitive_calls().filter(|(_, call)| {
                            call.proven
                                && matches!(
                                    call.primitive,
                                    SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic
                                )
                        })
                    };
                    let setters = signals()
                        .filter(|(_, call)| call.getter.is_some_and(kept_safely))
                        .filter_map(|(_, call)| call.setter)
                        .filter(|setter| !exported.contains(setter))
                        .collect();
                    let getters = signals()
                        .filter(|(_, call)| call.value_first && !call.spread)
                        .filter_map(|(_, call)| call.getter)
                        .filter(|getter| {
                            !exported.contains(getter) && unwritten(&self.facts.scoping, *getter)
                        })
                        .collect();
                    (setters, getters)
                },
            )
        })
    }
}

/// What code outside an element may write ([`CheckCx::outside_writers`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct Outside {
    /// Code that may reach any element.
    any: bool,
    /// The ids code reaches one element by and writes it, sorted (review 5 FN1).
    ids: Vec<Box<str>>,
}

impl Outside {
    /// Whether that code may write the element written with `items`: any element, or one that
    /// may carry an id it reaches (a spread, an `id` the module does not spell as a literal, or
    /// one of those ids).
    pub(crate) fn reaches(&self, items: &[JSXAttributeItem<'_>]) -> bool {
        self.any || (!self.ids.is_empty() && may_carry(items, &self.ids))
    }
}

/// Whether the element written with `items` may carry one of `ids` (sorted).
fn may_carry(items: &[JSXAttributeItem<'_>], ids: &[Box<str>]) -> bool {
    items.iter().any(|item| match item {
        JSXAttributeItem::SpreadAttribute(_) => true,
        JSXAttributeItem::Attribute(attribute) => {
            let name = match &attribute.name {
                JSXAttributeName::Identifier(name) => name.name.as_str(),
                JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
            };
            if !name.eq_ignore_ascii_case("id") {
                return false;
            }
            match &attribute.value {
                Some(JSXAttributeValue::StringLiteral(id)) => match id.value.as_str() {
                    // A character reference: the text is not the value.
                    Some(id) if !id.contains('&') => {
                        ids.binary_search_by(|known| (**known).cmp(id)).is_ok()
                    }
                    _ => true,
                },
                _ => true,
            }
        }
    })
}

impl crate::Shared {
    /// [`CheckCx::writers_outside`] for a host's rule that has no facts of the module
    /// (`solid_project`'s no-accessor-as-prop): the run's answer, else unknown (`true`).
    pub fn writers_outside(&self, items: &[JSXAttributeItem<'_>]) -> bool {
        self.outside
            .get()
            .is_none_or(|outside| outside.reaches(items))
    }

    /// [`CheckCx::ref_writes_nothing`] for a host's rule that has no facts of the module
    /// (`solid_project`'s no-accessor-as-prop): the run's answer where its rules asked, else
    /// one that knows no signal setter (a setter `ref` is then not answered).
    pub fn ref_writes_nothing(
        &self,
        module: &solid_syntax::Module<'_>,
        scoping: &Scoping,
        value: &Expression<'_>,
    ) -> bool {
        let bindings = match self.inert_refs.get() {
            Some(bindings) => bindings,
            None => self.inert_refs_plain.get_or_init(|| {
                find_bindings(&module.program, scoping, |_, _| {
                    (FxHashSet::default(), FxHashSet::default())
                })
            }),
        };
        ref_answered(scoping, bindings, value)
    }
}

/// The module's [`Bindings`]; `setters` gives the signal setters a `ref` may name, from what
/// keeps a getter safely and the exported bindings.
fn find_bindings(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &Scoping,
    signals: impl FnOnce(
        &dyn Fn(SymbolId) -> bool,
        &FxHashSet<SymbolId>,
    ) -> (FxHashSet<SymbolId>, FxHashSet<SymbolId>),
) -> Bindings {
    let mut walk = Unset {
        namespaces: 0,
        found: FxHashSet::default(),
        objects: FxHashMap::default(),
        members: FxHashSet::default(),
    };
    walk.visit_program(program);
    let mut uses = Uses {
        safe: FxHashSet::default(),
        keys_written: FxHashSet::default(),
        exported: FxHashSet::default(),
    };
    uses.visit_program(program);
    let members = walk.members;
    let kept_safely = |symbol: SymbolId| kept_safely(scoping, &uses.safe, &uses.exported, symbol);
    let objects = walk
        .objects
        .into_iter()
        .filter(|(symbol, _)| {
            !uses.exported.contains(symbol)
                && scoping
                    .get_resolved_reference_ids(*symbol)
                    .iter()
                    .all(|reference| {
                        uses.safe.contains(reference) || uses.keys_written.contains(reference)
                    })
                && scoping.symbol_redeclarations(*symbol).is_empty()
                && scoping
                    .get_resolved_reference_ids(*symbol)
                    .iter()
                    .all(|reference| {
                        members.contains(reference) && !scoping.get_reference(*reference).is_write()
                    })
        })
        .collect();
    let (setters, getters) = signals(&kept_safely, &uses.exported);
    Bindings {
        unset: walk
            .found
            .into_iter()
            .filter(|symbol| kept_safely(*symbol))
            .collect(),
        setters,
        getters,
        safe: uses.safe,
        exported: uses.exported,
        objects,
        unanswered: OnceCell::new(),
    }
}

/// [`CheckCx::ref_writes_nothing`].
fn ref_answered(scoping: &Scoping, bindings: &Bindings, value: &Expression<'_>) -> bool {
    match crate::rules::unwrap_ts(value) {
        Expression::Identifier(identifier) => {
            let Some(symbol) = resolve(scoping, identifier) else {
                return false;
            };
            bindings.setters.contains(&symbol)
                || bindings.getters.contains(&symbol)
                || (bindings.unset.contains(&symbol)
                    && scoping.symbol_span(symbol).end <= identifier.span.start
                    && unwritten(scoping, symbol))
        }
        Expression::ArrowFunctionExpression(arrow) => {
            let params = &arrow.params;
            let ([parameter], None) = (params.items.as_slice(), &params.rest) else {
                return false;
            };
            let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
                return false;
            };
            let Some(element) = binding.symbol_id.get() else {
                return false;
            };
            if arrow.r#async || parameter.initializer.is_some() {
                return false;
            }
            stores(scoping, bindings, &arrow.body, element)
        }
        _ => false,
    }
}

/// Whether `body` (each statement of a block, or the expression) only stores `element` in a
/// `let` or `var` binding or passes it to a proven signal setter.
fn stores(
    scoping: &Scoping,
    bindings: &Bindings,
    body: &ArrowFunctionBody<'_>,
    element: SymbolId,
) -> bool {
    match body {
        ArrowFunctionBody::FunctionBody(body) => {
            !body.statements.is_empty()
                && body.directives.is_empty()
                && body.statements.iter().all(|statement| match statement {
                    Statement::ExpressionStatement(statement) => {
                        stores_one(scoping, bindings, &statement.expression, element)
                    }
                    _ => false,
                })
        }
        body => body
            .as_expression()
            .is_some_and(|expression| stores_one(scoping, bindings, expression, element)),
    }
}

/// `x = element`, `x` a `let` or `var` binding, or `setter(element)`.
fn stores_one(
    scoping: &Scoping,
    bindings: &Bindings,
    expression: &Expression<'_>,
    element: SymbolId,
) -> bool {
    let is_element = |expression: &Expression<'_>| match crate::rules::unwrap_ts(expression) {
        Expression::Identifier(identifier) => resolve(scoping, identifier) == Some(element),
        _ => false,
    };
    match expression.without_parentheses() {
        Expression::AssignmentExpression(assignment) => {
            if assignment.operator != AssignmentOperator::Assign {
                return false;
            }
            // `x = true`: a literal stored in a `let` or `var` binding runs nothing.
            let literal = matches!(
                assignment.right.without_parentheses(),
                Expression::BooleanLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::StringLiteral(_)
            );
            if !literal && !is_element(&assignment.right) {
                return false;
            }
            if literal
                && !matches!(
                    &assignment.left,
                    AssignmentTarget::AssignmentTargetIdentifier(_)
                )
            {
                return false;
            }
            if let AssignmentTarget::StaticMemberExpression(member) = &assignment.left {
                return match member.object.without_parentheses() {
                    Expression::Identifier(object) => resolve(scoping, object)
                        .and_then(|symbol| bindings.objects.get(&symbol))
                        .is_some_and(|keys| {
                            keys.iter().any(|key| key == member.property.name.as_str())
                        }),
                    _ => false,
                };
            }
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                return false;
            };
            resolve(scoping, target).is_some_and(|symbol| {
                let flags = scoping.symbol_flags(symbol);
                symbol != element
                    && kept_safely(scoping, &bindings.safe, &bindings.exported, symbol)
                    && flags.intersects(
                        SymbolFlags::BlockScopedVariable | SymbolFlags::FunctionScopedVariable,
                    )
                    && !flags.is_const_variable()
                    && !flags.contains(SymbolFlags::CatchVariable)
            })
        }
        Expression::CallExpression(call) => {
            !call.optional
                && matches!(&call.arguments[..], [argument]
                    if argument.as_expression().is_some_and(is_element))
                && match call.callee.without_parentheses() {
                    Expression::Identifier(callee) => resolve(scoping, callee)
                        .is_some_and(|symbol| bindings.setters.contains(&symbol)),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Whether every read of `symbol` writes nothing through the element it may hold ([`Uses`]),
/// and no other module reads it (review lane-a B6).
fn kept_safely(
    scoping: &Scoping,
    safe: &FxHashSet<ReferenceId>,
    exported: &FxHashSet<SymbolId>,
    symbol: SymbolId,
) -> bool {
    !exported.contains(&symbol)
        && scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .all(|reference| {
                scoping.get_reference(*reference).is_write() || safe.contains(reference)
            })
}

fn resolve(
    scoping: &Scoping,
    identifier: &oxc_ast::ast::IdentifierReference<'_>,
) -> Option<SymbolId> {
    scoping
        .get_reference(identifier.reference_id.get()?)
        .symbol_id()
}

/// Never written, and declared once (a later declarator's initializer writes a `var` with no
/// write reference).
fn unwritten(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && !scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
}

/// The module's `let x;` and `var x;` declarators, outside TypeScript namespaces (whose members
/// another module may reassign).
struct Unset {
    namespaces: usize,
    found: FxHashSet<SymbolId>,
    objects: FxHashMap<SymbolId, Vec<String>>,
    /// The references read as the object of a static member.
    members: FxHashSet<ReferenceId>,
}

impl<'a> Visit<'a> for Unset {
    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        self.namespaces += 1;
        walk::walk_ts_module_block(self, block);
        self.namespaces -= 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        // Not `declare let x;`, which another script defines.
        if self.namespaces == 0
            && !declaration.declare
            && matches!(
                declaration.kind,
                VariableDeclarationKind::Let | VariableDeclarationKind::Var
            )
        {
            for declarator in &declaration.declarations {
                if declarator.init.is_none()
                    && let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && let Some(symbol) = binding.symbol_id.get()
                {
                    self.found.insert(symbol);
                }
            }
        }
        if self.namespaces == 0
            && !declaration.declare
            && declaration.kind == VariableDeclarationKind::Const
        {
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && let Some(symbol) = binding.symbol_id.get()
                    && let Some(init) = &declarator.init
                    && let Expression::ObjectExpression(object) = crate::rules::unwrap_ts(init)
                    && let Some(keys) = plain_keys(object)
                {
                    self.objects.insert(symbol, keys);
                }
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(reference) = object.reference_id.get()
        {
            self.members.insert(reference);
        }
        walk::walk_static_member_expression(self, member);
    }
}

/// The keys of an object literal of plain data properties, each named by an identifier: no
/// spread, method, accessor, computed or quoted key, or `__proto__` (which sets the prototype).
fn plain_keys(object: &ObjectExpression<'_>) -> Option<Vec<String>> {
    object
        .properties
        .iter()
        .map(|property| match property {
            ObjectPropertyKind::ObjectProperty(property) => match &property.key {
                PropertyKey::StaticIdentifier(key) if key.name != "__proto__" => {
                    Some(key.name.to_string())
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The read references through which the module reads an element and runs no code with it
/// (review lane-a B6): a test (`if (r)`, `r ? a : b`, `while (r)`), `!r`, `typeof r`, `void r`,
/// `r === x`, `r !== x`, `r && …` (the left of `&&`: its value is the right's or a falsy one),
/// for `r` a binding, `r.current` (an object holding it) or `node()` (a getter called with no
/// argument); `ref={r}` itself; `r.current = el` (the holder's own key written). Any other
/// read hands the element to code that may write it: an argument
/// (`createEffect(node, (el) => { el["drag" + "gable"] = false })`), a value stored, returned
/// or spread, a member read or called (the platform's own may be replaced by another module,
/// and the events a method fires run listeners: review-a B4), `==` (which may convert the
/// element).
struct Uses {
    safe: FxHashSet<ReferenceId>,
    /// `r.k = v`'s `r`: safe for a holder only.
    keys_written: FxHashSet<ReferenceId>,
    exported: FxHashSet<SymbolId>,
}

impl Uses {
    /// The reference an element expression reads through: `r`, `r.k`, `g()`.
    fn candidate(expression: &Expression<'_>) -> Option<ReferenceId> {
        match crate::rules::unwrap_ts(expression) {
            Expression::Identifier(identifier) => identifier.reference_id.get(),
            Expression::StaticMemberExpression(member) => {
                match crate::rules::unwrap_ts(&member.object) {
                    Expression::Identifier(identifier) => identifier.reference_id.get(),
                    _ => None,
                }
            }
            Expression::CallExpression(call) if call.arguments.is_empty() => {
                match crate::rules::unwrap_ts(&call.callee) {
                    Expression::Identifier(identifier) => identifier.reference_id.get(),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn mark(&mut self, expression: &Expression<'_>) {
        if let Some(reference) = Self::candidate(expression) {
            self.safe.insert(reference);
        }
    }
}

impl<'a> Visit<'a> for Uses {
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
        match expression.without_parentheses() {
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
                ) =>
            {
                self.mark(&unary.argument);
            }
            Expression::BinaryExpression(binary)
                if matches!(
                    binary.operator,
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                ) =>
            {
                self.mark(&binary.left);
                self.mark(&binary.right);
            }
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                self.mark(&logical.left);
            }
            Expression::ConditionalExpression(conditional) => self.mark(&conditional.test),
            _ => {}
        }
        walk::walk_expression(self, expression);
    }

    // `ref={r}`: the `ref` assigns the element to `r` (`ref_answered`).
    fn visit_jsx_attribute(&mut self, attribute: &oxc_ast::ast::JSXAttribute<'a>) {
        if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
            && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(Expression::Identifier(identifier)) = container
                .expression
                .as_expression()
                .map(crate::rules::unwrap_ts)
            && let Some(reference) = identifier.reference_id.get()
        {
            self.safe.insert(reference);
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_assignment_expression(&mut self, assignment: &oxc_ast::ast::AssignmentExpression<'a>) {
        // `r.current = el`: a key written, of a holder (an object literal's own data property,
        // `Bindings::objects`), no element's.
        if let AssignmentTarget::StaticMemberExpression(member) = &assignment.left
            && let Expression::Identifier(holder) = crate::rules::unwrap_ts(&member.object)
            && let Some(reference) = holder.reference_id.get()
        {
            self.keys_written.insert(reference);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        match statement {
            Statement::IfStatement(statement) => self.mark(&statement.test),
            Statement::WhileStatement(statement) => self.mark(&statement.test),
            Statement::DoWhileStatement(statement) => self.mark(&statement.test),
            // `export let r;` (`export { r }` and `export default r` read `r`: not safe).
            Statement::ExportDeclaration(export) => {
                if let oxc_ast::ast::Declaration::VariableDeclaration(declaration) =
                    &export.declaration
                {
                    for declarator in &declaration.declarations {
                        for binding in declarator.id.get_binding_identifiers() {
                            if let Some(symbol) = binding.symbol_id.get() {
                                self.exported.insert(symbol);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        walk::walk_statement(self, statement);
    }
}

/// The JSX elements with a `ref` [`ref_answered`] does not answer.
struct Refs<'s, 'x, 'y> {
    cx: &'s CheckCx<'x, 'y>,
    scoping: &'s Scoping,
    bindings: &'s Bindings,
    found: Vec<Span>,
}

impl<'a> Visit<'a> for Refs<'_, '_, '_> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let answered = element.opening_element.attributes.iter().all(|item| {
            let JSXAttributeItem::Attribute(attribute) = item else {
                return true;
            };
            if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
            {
                return true;
            }
            match &attribute.value {
                Some(JSXAttributeValue::ExpressionContainer(container)) => container
                    .expression
                    .as_expression()
                    .is_some_and(|value| ref_answered(self.scoping, self.bindings, value)),
                _ => false,
            }
        });
        // A spread whose keys the module spells, each an attribute's, holds no `ref` and no
        // content (`CheckCx::spreads_closed`).
        if !answered || !self.cx.spreads_closed(element, &[]) {
            self.found.push(element.span);
        }
        walk::walk_jsx_element(self, element);
    }
}

/// [`CheckCx::writers_outside`]'s walk: whether any `ref` of the module is not answered.
struct AnyRef<'s, 'x, 'y> {
    scoping: &'s Scoping,
    bindings: Option<&'s Bindings>,
    cx: &'s CheckCx<'x, 'y>,
    unanswered: bool,
}

impl<'s> AnyRef<'s, '_, '_> {
    /// Whether the `ref` value `value` writes no element but its own: answered
    /// ([`ref_answered`]), or local ([`local_ref`]). Its own element's writers are its own
    /// question (`Writers::of`'s `refs_write_nothing`, `refs_around_write_nothing`).
    fn answered(&mut self, value: &Expression<'_>) -> bool {
        let cx = self.cx;
        let bindings = *self.bindings.get_or_insert_with(|| cx.inert_ref_bindings());
        ref_answered(self.scoping, bindings, value)
            || local_ref(self.scoping, &cx.module.program, value)
    }
}

/// Whether the `ref` value `value` reaches no element but the one it is handed: a function
/// (written in place, or a `const`/function declaration of the module's top level never
/// written) of one plain parameter, which it reads only as the object of a static member that
/// is no [`solid_semantic::program::DOM_REACH`] member and is not called (`el.title = "c"`,
/// not `el.focus()`, `el.parentElement`, `f(el)`); or an array of such. What else the module
/// reaches is [`solid_semantic::program::flags::DOM`]'s.
fn local_ref(
    scoping: &Scoping,
    program: &oxc_ast::ast::Program<'_>,
    value: &Expression<'_>,
) -> bool {
    use oxc_ast::ast::{BindingPattern, Declaration, FormalParameters, FunctionBody};
    let local = |params: &FormalParameters<'_>, body: &FunctionBody<'_>| {
        let ([parameter], None) = (params.items.as_slice(), &params.rest) else {
            return false;
        };
        let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
            return false;
        };
        let Some(element) = binding.symbol_id.get() else {
            return false;
        };
        if parameter.initializer.is_some() {
            return false;
        }
        let mut walk = OwnElement {
            scoping,
            element,
            escapes: false,
        };
        walk.visit_function_body(body);
        !walk.escapes
    };
    match crate::rules::unwrap_ts(value) {
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
            element
                .as_expression()
                .is_some_and(|element| local_ref(scoping, program, element))
        }),
        Expression::ArrowFunctionExpression(arrow) => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => local(&arrow.params, body),
            body => body.as_expression().is_some_and(|expression| {
                let ([parameter], None) = (arrow.params.items.as_slice(), &arrow.params.rest)
                else {
                    return false;
                };
                let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
                    return false;
                };
                let Some(element) = binding.symbol_id.get() else {
                    return false;
                };
                let mut walk = OwnElement {
                    scoping,
                    element,
                    escapes: false,
                };
                walk.visit_expression(expression);
                parameter.initializer.is_none() && !walk.escapes
            }),
        },
        Expression::FunctionExpression(function) => function
            .body
            .as_ref()
            .is_some_and(|body| local(&function.params, body)),
        Expression::Identifier(identifier) => {
            let Some(symbol) = resolve(scoping, identifier) else {
                return false;
            };
            if !unwritten(scoping, symbol) {
                return false;
            }
            program.body.iter().any(|statement| {
                let declaration = match statement {
                    Statement::ExportDeclaration(export) => Some(&export.declaration),
                    statement => statement.as_declaration(),
                };
                match declaration {
                    Some(Declaration::FunctionDeclaration(function)) => {
                        function.id.as_ref().and_then(|id| id.symbol_id.get()) == Some(symbol)
                            && function
                                .body
                                .as_ref()
                                .is_some_and(|body| local(&function.params, body))
                    }
                    Some(Declaration::VariableDeclaration(declaration))
                        if declaration.kind == VariableDeclarationKind::Const =>
                    {
                        declaration.declarations.iter().any(|declarator| {
                            matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
                                if id.symbol_id.get() == Some(symbol))
                                && declarator.init.as_ref().is_some_and(|init| {
                                    matches!(
                                        crate::rules::unwrap_ts(init),
                                        Expression::ArrowFunctionExpression(_)
                                            | Expression::FunctionExpression(_)
                                    ) && local_ref(scoping, program, init)
                                })
                        })
                    }
                    _ => false,
                }
            })
        }
        _ => false,
    }
}

/// [`local_ref`]'s walk of a function's body: whether its element parameter escapes (read but
/// as an uncalled static member's object that reaches no other element).
struct OwnElement<'s> {
    scoping: &'s Scoping,
    element: SymbolId,
    escapes: bool,
}

impl OwnElement<'_> {
    fn is_element(&self, expression: &Expression<'_>) -> bool {
        matches!(crate::rules::unwrap_ts(expression), Expression::Identifier(identifier)
            if resolve(self.scoping, identifier) == Some(self.element))
    }
}

impl<'a> Visit<'a> for OwnElement<'_> {
    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        if let Some(member) = call.callee.as_member_expression()
            && self.is_element(member.object())
        {
            self.escapes = true;
            return;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if self.is_element(&member.object) {
            if solid_semantic::program::DOM_REACH.contains(&member.property.name.as_str()) {
                self.escapes = true;
            }
            return;
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        if resolve(self.scoping, identifier) == Some(self.element) {
            self.escapes = true;
        }
    }
}

impl<'a> Visit<'a> for AnyRef<'_, '_, '_> {
    fn visit_jsx_attribute(&mut self, attribute: &oxc_ast::ast::JSXAttribute<'a>) {
        if self.unanswered {
            return;
        }
        if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref") {
            let answered = match &attribute.value {
                Some(JSXAttributeValue::ExpressionContainer(container)) => container
                    .expression
                    .as_expression()
                    .is_some_and(|value| self.answered(value)),
                _ => false,
            };
            if !answered {
                self.unanswered = true;
                return;
            }
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &oxc_ast::ast::JSXSpreadAttribute<'a>) {
        // An object literal spread on an element: the compiler writes its keys as attributes,
        // and a `ref` key there is never called (`p4/w1` a1, a2: the function's text stays).
        if let Expression::ObjectExpression(object) = crate::rules::unwrap_ts(&spread.argument) {
            for item in &object.properties {
                match item {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        self.visit_expression(&property.value)
                    }
                    ObjectPropertyKind::SpreadProperty(inner) => {
                        self.visit_expression(&inner.argument)
                    }
                    ObjectPropertyKind::MethodProperty(method) => {
                        self.visit_object_method_property(method)
                    }
                }
            }
            return;
        }
        walk::walk_jsx_spread_attribute(self, spread);
    }

    fn visit_object_property(&mut self, property: &oxc_ast::ast::ObjectProperty<'a>) {
        if self.unanswered {
            return;
        }
        // `{ ref: fn }`, spread on an element or merged into props: a `ref` too.
        if property.key.static_name().is_some_and(|key| key == "ref")
            && !matches!(
                property.value.without_parentheses(),
                Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::TemplateLiteral(_)
            )
            && !self.answered(&property.value)
        {
            self.unanswered = true;
            return;
        }
        walk::walk_object_property(self, property);
    }
}
