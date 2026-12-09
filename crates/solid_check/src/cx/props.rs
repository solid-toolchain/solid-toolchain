//! Per-prop constancy (facts-gaps F12, `solid_semantic::prop_constancy`):
//! [`CheckCx::prop_constancy`].
//!
//! Question: does `props.key` of a component read the same value at every read, at every render
//! site? Answer: `Constancy::{Constant, Unknown(why)}`, `Constant` only when every render site
//! is a tag of this module (the component neither escapes nor is called: an exported component
//! is `Unknown`, its other modules' tags unseen) and every tag passes there a value the compiler
//! writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a
//! forwarded `ctx={ctx}`), a constant, or nothing (no spread, no namespaced attribute). A tag
//! may name the component itself, a member of a `const` object holding it, or (#385) a `const`
//! looked up in such an object (`const C = icons[name]; <C id={name} />`); a tag may spread a
//! keyed `<For>` item over a `const` list of data literals, or forward the props object of a
//! component whose own code only reads it (#385 R3). Built on
//! first use, by a rule about to report on the props premise (never before its cheaper checks),
//! from the call graph ([`CheckCx::calls`]), the JSX facts (the compiler's plain-or-getter
//! decision) and the evaluation fact ([`CheckCx::reruns`]); one walk of the module, skipped when
//! no function qualifies. The same whichever rule asks first. Underneath, what each render site
//! passes at a key (research C1): [`CheckCx::prop_values`] (one `SiteValue` per site) and
//! [`CheckCx::props_aliased`] (one site passing the same binding at two keys).
//!
//! A value passed plain is a data property of the props object, which code holding the object
//! can write (`props.text = …`, `Object.assign(props, …)`, a helper given `props`): a later read
//! then returns the new value. So a component is asked about only while none of its props
//! objects (the parameter, its aliases, `merge`/`omit` of it) is used but to read its members
//! ([`CheckCx::props_unwritten`], opus-pr151 B1): no member written (`Calls::uses`'
//! `Member { write: true }`, at any key and depth), and no reference that may hand the object
//! on (`solid_semantic::prop_constancy::HandedOn`: anything but a member read that is not a
//! method's receiver (a method called on the parameter at a static key whose every site's value
//! is inert, `PropConstancy::inert_method`, #207, is no hand-off), an object
//! pattern's initializer, a JSX spread at a tag that also passes
//! an attribute or a kept child (else the component may get the object itself:
//! `createComponent(D, props)`, or `merge`'s one truthy source), or the initializer of
//! another of its props objects); and, for a `function`, its code never reads its `arguments`
//! (`arguments[0]` is the props object: `solid_semantic::origins::reads_arguments`' rule).

use std::cell::{Cell, OnceCell, RefCell};

use rustc_hash::{FxHashMap, FxHashSet};

use oxc_semantic::{ScopeId, SymbolId};
use solid_semantic::calls::{FnId, Tracked, UseKind};
use solid_semantic::prop_constancy::{
    Aliasing, Constancy, HandedOn, PropConstancy, SiteValue, Unproven,
};
use solid_semantic::snapshots::{Captures, Snapshot};
use solid_semantic::values::Const;

use crate::types::{Ask, Question};
use crate::{CheckCx, ComponentFn};

/// [`Cells::unwritten`]'s entry: the answer, and the questions it rests on.
type Unwritten = (bool, Vec<Question>);

#[derive(Default)]
pub(crate) struct Cells {
    constancy: OnceCell<PropConstancy>,
    /// [`CheckCx::renders_alone`]'s answers, by function: each asked once.
    alone: RefCell<FxHashMap<FnId, bool>>,
    /// [`CheckCx::props_unwritten`]'s answers, by function and whether asked under the X1
    /// assumption, with the questions that answer rests on: each asked once.
    unwritten: RefCell<FxHashMap<(FnId, bool), Unwritten>>,
    /// [`CheckCx::parameter_component`]'s unwritten test, by function: each asked once.
    /// Keyed by the function though computed from the parameter: `Calls::tracked` gives `Props`
    /// to a function's first parameter only, so one function has one such parameter.
    parameter: RefCell<FxHashMap<FnId, bool>>,
    /// The scopes of the `function`s whose code reads their `arguments`, found once.
    arguments: OnceCell<FxHashSet<ScopeId>>,
    /// Where each binding may be handed on, found once.
    handed: OnceCell<HandedOn>,
    /// Whether a reader decides under the X1 assumption ([`CheckCx::assuming_foreign`]).
    assume: Cell<bool>,
    /// The importers' answers that decision rested on, in the order asked.
    assumed: RefCell<Vec<Question>>,
}

impl CheckCx<'_, '_> {
    /// The module's per-prop constancy, built on first use.
    pub fn prop_constancy(&self) -> &PropConstancy {
        self.shared.props.constancy.get_or_init(|| {
            PropConstancy::find_reading(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                self.facts.jsx(),
                &|expression| self.reruns(expression).never_changes(),
                &|expression| self.reads_value_signal(expression),
                self.values(),
            )
        })
    }

    /// Whether the prop `key` of the component `id` never changes
    /// ([`PropConstancy::prop`]). The module's walk is built only for a component this module
    /// renders alone ([`CheckCx::renders_alone`]).
    pub fn prop_constant(&self, id: FnId, key: &str) -> Constancy {
        if !self.renders_alone(id) {
            return Constancy::Unknown(Unproven::Sites);
        }
        self.prop_constancy().prop(id, key)
    }

    /// What each render site of the component `id` passes at `key` (research C1,
    /// [`PropConstancy::values`]): `Err(Unproven::Sites)` unless this module renders it alone
    /// ([`CheckCx::renders_alone`]) and the walk matched every site.
    pub fn prop_values(
        &self,
        id: FnId,
        key: &str,
    ) -> Result<impl Iterator<Item = SiteValue> + '_, Unproven> {
        if !self.renders_alone(id) {
            return Err(Unproven::Sites);
        }
        self.prop_constancy().values(id, key)
    }

    /// The one primitive every render site of the component `id` passes at `key` (research C1,
    /// [`PropConstancy::constant`]): `None` unless this module renders it alone
    /// ([`CheckCx::renders_alone`]), the walk matched every site, and each passes there the same
    /// value the module's constants know ([`CheckCx::value`]'s `Known`), or nothing
    /// (`undefined`).
    pub fn prop_value(&self, id: FnId, key: &str) -> Option<Const> {
        if !self.renders_alone(id) {
            return None;
        }
        self.prop_constancy().constant(id, key)
    }

    /// Whether some render site of the component `id` passes the same binding at `a` and `b`
    /// (research C1, [`PropConstancy::aliased`]). Built only for a component this module renders
    /// alone.
    pub fn props_aliased(&self, id: FnId, a: &str, b: &str) -> Aliasing {
        if !self.renders_alone(id) {
            return Aliasing::Unknown(Unproven::Sites);
        }
        self.prop_constancy().aliased(id, a, b)
    }

    /// Whether `props.key` of the component `id` reads the same value, the same object, at every
    /// read until a reactive write, at every render site ([`PropConstancy::stable`]): passed
    /// plain, a constant that builds no object, or a bare read of a signal holding a value
    /// ([`CheckCx::reads_value_signal`]). Built only for a component this module renders alone.
    pub fn prop_stable(&self, id: FnId, key: &str) -> bool {
        self.renders_alone(id) && self.prop_constancy().stable(id, key)
    }

    /// Whether `expression` is a bare call of a signal's accessor holding a value (`count()`,
    /// `Origins::value_signal`): what it returns only the signal's setter changes.
    fn reads_value_signal(&self, expression: &oxc_ast::ast::Expression<'_>) -> bool {
        use oxc_ast::ast::Expression;
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return false;
        };
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return false;
        };
        call.arguments.is_empty()
            && callee
                .reference_id
                .get()
                .and_then(|reference| self.facts.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.origins().value_signal(symbol))
    }

    /// Whether every render site of the component `id` is a tag passing, along `path`, object
    /// literals of data properties down to a stable value ([`PropConstancy::literal`]). Built
    /// only for a component this module renders alone.
    pub fn props_literal_path(&self, id: FnId, path: &[&str]) -> bool {
        self.renders_alone(id) && self.prop_constancy().literal(id, path)
    }

    /// Whether every render site of `id` is a tag of this module, from the call graph alone
    /// ([`PropConstancy::qualifies`]): the cheap test before the walk, kept by function.
    pub fn renders_alone(&self, id: FnId) -> bool {
        if let Some(&alone) = self.shared.props.alone.borrow().get(&id) {
            return alone;
        }
        let alone = PropConstancy::qualifies(self.calls(), id);
        self.shared.props.alone.borrow_mut().insert(id, alone);
        alone
    }

    /// Runs `decide` under the X1 assumption (PR2): a component this module renders alone but
    /// for its export ([`PropConstancy::foreign`]) counts as rendered alone, a prop it keeps
    /// constant at every site here ([`PropConstancy::local`]) as constant, and each such prop
    /// read is returned as a question for the project host ([`Ask::PropsConstant`], at the
    /// component's function): the answer holds only where every one of them answers yes. The
    /// caller reports unless they do (`no` and `unknown` report: without a project host,
    /// every answer is unknown and the report stands, as before). Nothing nests.
    pub fn assuming_foreign<T>(&self, decide: impl FnOnce() -> T) -> (T, Vec<Question>) {
        let props = &self.shared.props;
        let before = props.assume.replace(true);
        let decided = decide();
        props.assume.set(before);
        let mut questions = std::mem::take(&mut *props.assumed.borrow_mut());
        questions.sort_unstable_by_key(|question| (question.span, question.ask));
        questions.dedup();
        (decided, questions)
    }

    /// Whether `id` counts as rendered alone for [`CheckCx::props_member_constant`]: it is, or
    /// it is a [`PropConstancy::foreign`] component under [`CheckCx::assuming_foreign`].
    fn alone_or_assumed(&self, id: FnId) -> Option<bool> {
        if self.renders_alone(id) {
            Some(false)
        } else if self.shared.props.assume.get() && self.prop_constancy().foreign(id) {
            Some(true)
        } else {
            None
        }
    }

    /// Whether the member `key` of `object`, one of `component`'s props objects (`captures`':
    /// the parameter, an alias, `merge`/`omit` of it), never changes
    /// ([`Captures::props_constant`] over [`CheckCx::prop_constant`]). `false` when the
    /// component is not one of the call graph's functions.
    pub fn props_member_constant(
        &self,
        component: ComponentFn<'_, '_>,
        captures: &Captures,
        object: SymbolId,
        key: &str,
    ) -> bool {
        let Some(id) = self.calls().function(component.node_id()) else {
            return false;
        };
        let Some(foreign) = self.alone_or_assumed(id) else {
            return false;
        };
        if !self.props_unwritten(component, id, captures) {
            return false;
        }
        if !foreign {
            return captures.props_constant(object, key, &mut |key| {
                self.prop_constant(id, key).is_constant()
            });
        }
        // Not memoized: each snapshot's answer comes with the questions it rests on.
        captures.props_constant_asking(object, key, &mut |key| {
            let constant = self.prop_constancy().local(id, key).is_constant();
            if constant {
                let span = self.calls().get(id).span;
                self.shared
                    .props
                    .assumed
                    .borrow_mut()
                    .push(Question::new(Ask::PropsConstant(Ask::props_key(key)), span));
            }
            constant
        })
    }

    /// Whether `component`'s own code (`id` in the call graph) writes no member of any of its
    /// props objects (`captures`': the parameter, its aliases, `merge`/`omit` of it; any key,
    /// any depth) and does not read its `arguments` (a `function`'s, which arrows inside it
    /// share): a prop passed plain then keeps the value the tag passed. Kept by function; linear
    /// in the props objects' uses.
    pub fn props_unwritten(
        &self,
        component: ComponentFn<'_, '_>,
        id: FnId,
        captures: &Captures,
    ) -> bool {
        let assume = self.shared.props.assume.get();
        if let Some((unwritten, questions)) =
            self.shared.props.unwritten.borrow().get(&(id, assume))
        {
            self.shared
                .props
                .assumed
                .borrow_mut()
                .extend(questions.iter().copied());
            return *unwritten;
        }
        let before = self.shared.props.assumed.borrow().len();
        let objects: Vec<SymbolId> = captures
            .props()
            .iter()
            .map(|object| object.symbol)
            .collect();
        let function = matches!(component, ComponentFn::Function(_));
        let parameter =
            component
                .params()
                .items
                .first()
                .and_then(|parameter| match &parameter.pattern {
                    oxc_ast::ast::BindingPattern::BindingIdentifier(binding) => {
                        binding.symbol_id.get()
                    }
                    _ => None,
                });
        let unwritten =
            self.objects_unwritten(&objects, function, component.scope(), (id, parameter));
        let questions = self.shared.props.assumed.borrow()[before..].to_vec();
        self.shared
            .props
            .unwritten
            .borrow_mut()
            .insert((id, assume), (unwritten, questions));
        unwritten
    }

    /// [`CheckCx::props_unwritten`]'s test, over the props objects `objects` of a function
    /// whose scope is `scope` (`function`: a non-arrow `function`, which has its own
    /// `arguments`): no member written, none handed on but to another of `objects`, and no
    /// `arguments` read. A method called on the parameter (`parameter`: the component `id`'s
    /// props parameter, `props.f()`) hands it on as `this` unless every render site passes at
    /// that key an inert value ([`PropConstancy::inert_method`]: an arrow function or a
    /// function literal of no parameter returning a constant, naming no `this`, nothing); on
    /// any other props object, it does. Linear in the objects' uses.
    fn objects_unwritten(
        &self,
        objects: &[SymbolId],
        function: bool,
        scope: Option<ScopeId>,
        (id, parameter): (FnId, Option<SymbolId>),
    ) -> bool {
        let calls = self.calls();
        let written = objects.iter().any(|&object| {
            calls.uses(object).iter().any(|(_, used)| {
                solid_kernel::work::tick();
                matches!(used.kind, UseKind::Member { write: true })
            })
        });
        // Handed on: an escaping reference, or a declarator taking it that is not one of the
        // props objects (a set of them, built once for the component: a lookup per hand-off).
        let handed = !written && {
            let handed = self.handed_on();
            let symbols: FxHashSet<SymbolId> = objects.iter().copied().collect();
            objects.iter().any(|&object| {
                let receivers = handed.receivers(object);
                handed.escapes(object)
                    || handed.into(object).iter().any(|into| {
                        solid_kernel::work::tick();
                        !symbols.contains(into)
                    })
                    || (!receivers.is_empty()
                        && (Some(object) != parameter || !self.receivers_free(id, receivers)))
            })
        };
        let arguments =
            function && scope.is_none_or(|scope| self.reads_arguments().contains(&scope));
        !written && !handed && !arguments
    }

    /// Whether no method `props.key(…)` of `receivers` can hand the props parameter of `id` on
    /// as `this` ([`PropConstancy::this_free`]); for a [`PropConstancy::foreign`] component
    /// under [`CheckCx::assuming_foreign`], at its sites here
    /// ([`PropConstancy::local_this_free`]), each key then asked of the importers' sites
    /// ([`Ask::PropsThisFree`]).
    fn receivers_free(&self, id: FnId, receivers: &[oxc_str::CompactStr]) -> bool {
        let constancy = self.prop_constancy();
        if self.renders_alone(id) {
            return receivers.iter().all(|key| {
                solid_kernel::work::tick();
                constancy.this_free(id, key)
            });
        }
        if !(self.shared.props.assume.get() && constancy.foreign(id)) {
            return false;
        }
        let free = receivers.iter().all(|key| {
            solid_kernel::work::tick();
            constancy.local_this_free(id, key)
        });
        if free {
            let span = self.calls().get(id).span;
            self.shared.props.assumed.borrow_mut().extend(
                receivers
                    .iter()
                    .map(|key| Question::new(Ask::PropsThisFree(Ask::props_key(key)), span)),
            );
        }
        free
    }

    /// Whether `props.key`, read on `parameter` itself, never changes: `parameter` is the props
    /// parameter of a rendered component ([`Calls::tracked`](solid_semantic::Calls::tracked)
    /// is `Props`), the component's only props object (nothing takes it in a declarator: no
    /// alias, no `merge`/`omit` of it, [`HandedOn::into`] empty), unwritten
    /// ([`CheckCx::props_unwritten`]'s test over that one object), rendered by this module's
    /// tags alone, and the key constant at every render site ([`CheckCx::prop_constant`]).
    /// For a reader that holds a read of the parameter but not its function. The function is
    /// found from the parameter's scope; the answer is kept by function.
    pub fn parameter_member_constant(&self, parameter: SymbolId, key: &str) -> bool {
        self.parameter_component(parameter)
            .is_some_and(|id| self.prop_constant(id, key).is_constant())
    }

    /// What `props.key`, read on `parameter` itself, reads at every read in every render: the
    /// one primitive every render site passes at `key` ([`CheckCx::prop_value`]), `parameter`
    /// held as for [`CheckCx::parameter_member_constant`] (a rendered component's props
    /// parameter, its only props object, unwritten, rendered by this module's tags alone).
    pub fn parameter_member_value(&self, parameter: SymbolId, key: &str) -> Option<Const> {
        let id = self.parameter_component(parameter)?;
        self.prop_value(id, key)
    }

    /// The component whose props parameter `parameter` is, when the props object is held so
    /// that a read of `parameter.key` returns what the render sites pass: the parameter of a
    /// rendered component ([`Calls::tracked`](solid_semantic::Calls::tracked) is `Props`), the
    /// component's only props object (no alias, no `merge`/`omit` of it: [`HandedOn::into`]
    /// empty), unwritten ([`CheckCx::props_unwritten`]'s test over that one object), rendered
    /// by this module's tags alone. Kept by function.
    fn parameter_component(&self, parameter: SymbolId) -> Option<FnId> {
        let calls = self.calls();
        if calls.tracked(parameter) != Some(Tracked::Props) {
            return None;
        }
        let scoping = &self.facts.scoping;
        let scope = scoping.symbol_scope_id(parameter);
        let flags = scoping.scope_flags(scope);
        if !flags.is_function() {
            return None;
        }
        let id = calls.function(scoping.get_node_id(scope))?;
        if !self.renders_alone(id) {
            return None;
        }
        let cached = self.shared.props.parameter.borrow().get(&id).copied();
        let unwritten = cached.unwrap_or_else(|| {
            let unwritten = self.handed_on().into(parameter).is_empty()
                && self.objects_unwritten(
                    &[parameter],
                    !flags.is_arrow(),
                    Some(scope),
                    (id, Some(parameter)),
                );
            self.shared
                .props
                .parameter
                .borrow_mut()
                .insert(id, unwritten);
            unwritten
        });
        unwritten.then_some(id)
    }

    /// Where each binding of the module may be handed on ([`HandedOn`]), one walk on first use.
    fn handed_on(&self) -> &HandedOn {
        self.shared
            .props
            .handed
            .get_or_init(|| HandedOn::find(&self.module.program, &self.facts.scoping))
    }

    /// The scopes of the `function`s whose code reads their `arguments`: each reference to
    /// `arguments` no binding resolves belongs to the nearest enclosing `function` (arrows have
    /// none of their own: [`solid_semantic::origins::reads_arguments`]' rule). Once per module,
    /// each scope climbed once (the owner found from a scope is kept for every scope below it on
    /// the way); then a lookup per function. Shared by the rules that ask it per function
    /// (`no-destructure`'s fixes, `prefer-for`'s callbacks).
    pub(crate) fn reads_arguments(&self) -> &FxHashSet<ScopeId> {
        self.shared.props.arguments.get_or_init(|| {
            let scoping = &self.facts.scoping;
            let mut found = FxHashSet::default();
            let Some(references) = scoping.root_unresolved_references().get("arguments") else {
                return found;
            };
            // Each scope climbed: the `function` owning its `arguments` (`None`: the module's).
            let mut owners: FxHashMap<ScopeId, Option<ScopeId>> = FxHashMap::default();
            let mut path: Vec<ScopeId> = Vec::new();
            for &reference in references {
                let mut scope = Some(scoping.get_reference(reference).scope_id());
                let owner = loop {
                    solid_kernel::work::tick();
                    let Some(current) = scope else { break None };
                    if let Some(&owner) = owners.get(&current) {
                        break owner;
                    }
                    let flags = scoping.scope_flags(current);
                    if flags.is_function() && !flags.is_arrow() {
                        break Some(current);
                    }
                    path.push(current);
                    scope = scoping.scope_parent_id(current);
                };
                for climbed in path.drain(..) {
                    owners.insert(climbed, owner);
                }
                found.extend(owner);
            }
            found
        })
    }

    /// Whether nothing `snapshot` (one of `captures`', `component`'s) holds can change: every
    /// read its initializer makes is a member of a props object ([`Snapshot::props`]: no
    /// signal, memo, store or candidate read, no read declined), and every one of them never
    /// changes ([`CheckCx::props_member_constant`]). A read two keys deep (`props.data.type`,
    /// [`Snapshot::nested`]) needs its object to be the component's parameter itself, and the
    /// member of the prop's value proven fixed too ([`PropConstancy::nested`]). Asked by a rule
    /// about to report the snapshot on the props premise, never before.
    pub fn snapshot_constant(
        &self,
        component: ComponentFn<'_, '_>,
        captures: &Captures,
        snapshot: &Snapshot,
    ) -> bool {
        if !snapshot.pending.is_empty() || !snapshot.candidates.is_empty() {
            return false;
        }
        if let Some(reads) = &snapshot.props {
            return !reads.is_empty()
                && reads.iter().all(|(object, key)| {
                    self.props_member_constant(component, captures, *object, key)
                });
        }
        let Some(reads) = &snapshot.nested else {
            return false;
        };
        let parameter =
            component
                .params()
                .items
                .first()
                .and_then(|parameter| match &parameter.pattern {
                    oxc_ast::ast::BindingPattern::BindingIdentifier(binding) => {
                        binding.symbol_id.get()
                    }
                    _ => None,
                });
        let Some(id) = self.calls().function(component.node_id()) else {
            return false;
        };
        reads.iter().all(|(object, key, member)| {
            self.props_member_constant(component, captures, *object, key)
                && member.as_ref().is_none_or(|member| {
                    Some(*object) == parameter && self.prop_constancy().nested(id, key, member)
                })
        })
    }
}
