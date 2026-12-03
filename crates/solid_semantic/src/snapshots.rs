//! Values read once in a component's body, and when the functions written there run after it
//! (FACTS2 §3 E + S, the base of the `solid/reactivity` stack).
//!
//! Three answers, each computed once and kept by symbol and by [`FnId`]:
//!
//! - **[`Captures::snapshot`]**: does this `const`, written at the top level of a
//!   component-shaped function's body ([`crate::components`]), hold a value read once from a
//!   reactive source that can change, so that code reading the binding later reads the value it
//!   had when the body ran ([`Snapshot`])? One [`Captures`] per component.
//! - **[`Timing::reruns`]**: does this computation (a compute function, a derived signal's or
//!   store's function, a native element's function child) run again later, because its own code
//!   reads, whenever it runs, a source that changes ([`Rerun`])?
//! - **[`Timing::after`]**: can this function, written in the component, run after the code of
//!   an enclosing function of the component (its anchor, [`After::anchor`]) returned, in a later
//!   task, flush or event, by a path the module shows ([`After`])? One [`Timing`] per component,
//!   on the module's premise-free answers ([`Settled`]).
//!
//! # Sources
//!
//! A source is proven reactive and changing by the facts, or by one premise:
//!
//! - the evaluation fact's evidence ([`crate::evaluation::Reruns::Yes`]): a call of a signal's or
//!   a memo's accessor, a member of a store, each one [`Calls::changes`] shows can change;
//! - a memo (or a derived signal or store) whose own function runs again ([`Timing::reruns`]): a
//!   memo over a changing store member or over a prop changes too, which [`Calls::changes`] does
//!   not show ([`Snapshot::pending`]: the caller asks [`Timing::changes`]);
//! - **the props premise** (Solid's component contract): a component-shaped function's props
//!   parameter (a plain identifier, never written) and the objects Solid's `merge`/`mergeProps`,
//!   `omit` and `splitProps` derive from it in `const`s at its top level hold props whoever
//!   renders it may pass as getters of expressions the compiler wraps. A member of one may
//!   change. Not proven in the module: the evaluation fact answers such a read
//!   [`crate::evaluation::Undecided::Props`] or `Member`, since `<Row n={1} />` passes a plain
//!   value. Every answer that rests on it says so ([`Source::Props`], [`Rerun::premise`]).
//! - a candidate the type layer decides ([`Source::Accessor`]): a call with no argument of a
//!   stable binding (a `const` or an import never written), or of a member of one or of a props
//!   object, that the origins do not rule out as an accessor ([`crate::origins::Accessor::No`]);
//!   the answer holds only if every [`Snapshot::candidates`] is proven an accessor.
//!
//! # Snapshots
//!
//! A `const` declarator at the top level of a component-shaped function's body, whose
//! initializer (through TypeScript's wrappers) is made only of:
//!
//! - **leaves read once**: a member chain of a props object (`props.user.name`: no call, no
//!   computed member, no `?.`); a call with no argument, or a static member chain on one, or a
//!   static member chain on a binding, that is a source above;
//! - **neutral leaves**: literals, a binding never written (not a props object, not a reactive
//!   source itself: those are no read), a static member chain of one, a global;
//! - **operators**: template literals, unary (not `delete`), binary and logical operators and
//!   conditionals,
//!
//! with at least one leaf read once evaluated whenever the initializer is (not the right operand
//! of a logical operator, not a conditional's branch: such a read may never run, and is no
//! evidence; a candidate's call there is not decided at all). The binding holds a value computed
//! from reads made once ([`Snapshot::derived`] when the initializer is more than one read).
//! Inlining the initializer where the binding is read means the same names there (the caller
//! checks [`Snapshot::roots`]) and reads every source again. A call read once is an accessor's:
//! no argument, no `?.`, its callee a binding or a static member chain of one (`value().get()`,
//! a method of a value, is no read).
//!
//! A destructuring `const` (`const { a, 'b-c': b } = state`, `const [first] = pair()`) of a
//! store, of a source's call or member chain (not of a props object or a prop's value: that is
//! `solid/no-destructure`'s), with plain bindings at static keys or array positions: each local
//! is a snapshot of that member ([`Snapshot::member`]).
//!
//! [`Snapshot::intended`]: a snapshot spelled as one on purpose (eslint-plugin-solid's
//! convention): the local, or the first key of a prop's chain, named `initial*`, `default*` or
//! `static[A-Z]*`, or a chain on `props.children` (resolved once on purpose, as `children()`
//! does).
//!
//! # Re-runs
//!
//! A function in the [`Scheduled::Computation`] or [`Scheduled::Inserted`] role re-runs when its
//! own code (not a function it holds: an `untrack` callback is another function) reads, at a use
//! evaluated whenever it runs ([`crate::calls::Use::certain`]): a call of an accessor or a memo
//! that changes, a member of a store that changes (not a method call: an inherited method is
//! handed out untracked), or a member of a props object (premise). One worklist over the uses of
//! the sources, to a fixed point through memos: each source's uses are visited once.
//!
//! # After
//!
//! [`After`] holds when a path the module shows runs the function after its anchor's
//! synchronous code returned, and names the first role on it:
//!
//! - [`Scheduled::Handler`] (dispatched later; not under a universal renderer, which binds
//!   event props its own way), [`Scheduled::Timer`], [`Scheduled::Observer`]: anchored at the
//!   holder;
//! - [`Scheduled::Cleanup`]: anchored at the holder, unless the holder is a `createRoot` or
//!   `runWithOwner` callback (that owner's disposal is anyone's: `createRoot(d => { …; d(); })`
//!   disposes at once);
//! - a computation or a function child that re-runs (its untracked code runs again later), an
//!   effect half (`createEffect`, `createRenderEffect`) whose compute function re-runs: anchored
//!   at the holder;
//! - inherited, with the anchor kept: by a function written in one that is [`When::Now`] or
//!   scheduled in any role (it is created by a run of that function, so it runs after it
//!   started), by the function literal a proven `untrack` call there runs at once, and by every
//!   function a synchronous site there calls (a helper a handler calls).
//!
//! Not [`After`]: [`Scheduled::Microtask`] (it runs in the task that queued it, before the
//! flush Solid schedules for a write made after the body; only code that calls `flush()` itself
//! in that task commits a write first: `solid_equiv/tests/stale_captures.rs` shows both),
//! [`Scheduled::Render`], a computation that does not re-run (it runs once, when
//! created), an effect half whose compute does not re-run (once, at the first flush), and any
//! function whose runs the module does not show ([`When::Unknown`] without a synchronous site
//! from a function that is [`After`]).
//!
//! In a module that may be opaque ([`may_be_opaque`]: a classic script, sloppy code, an `eval`
//! anywhere: any name may be rebound) nothing is a snapshot.
//!
//! # Cost
//!
//! Each input is built only when an answer needs it ([`Sources`]): [`Captures::find`] reads a
//! component's own top-level statements, scoping and imports; the call graph, the origins and
//! the evaluation fact (with the constants) only for a leaf that is a call with no argument or
//! a member chain on a binding other than a props object, in a module that imports one of
//! Solid's sources (or for a candidate the type layer would decide). Leaves are found with an
//! explicit stack, so an initializer's nesting costs no stack; each is asked once (the
//! evaluation fact keeps its answers by node). [`Settled`] is one pass over the module's
//! sources' uses (to a fixed point through memos, each use visited once); [`Timing`] one pass
//! over the component's functions, their sites and its props objects' uses. Linear in the
//! component, and in the module for [`Settled`]. A component nested in another is its own
//! component: its functions are walked for each enclosing one that asks.

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::calls::{
    Calls, FnId, Role, Scheduled, SiteKind, SolidPrimitive, Tracked, UseKind, When,
};
use crate::evaluation::{Reruns, Undecided};
use crate::imports::Imports;
use crate::origins::{Accessor, Holds, Origins};

/// What the fact reads, each built only when an answer needs it (a host keeps them in slots
/// built on first use: `solid_check`'s `CheckCx`).
pub trait Sources {
    fn scoping(&self) -> &Scoping;
    fn imports(&self) -> &Imports;
    /// The value origins (`crate::origins`): asked only about a candidate for the type layer.
    fn origins(&self) -> &Origins;
    /// The call graph (`crate::calls`), built with the module's host.
    fn calls(&self) -> &Calls;
    /// The evaluation fact's answer for `expression` (`crate::evaluation`), kept by node.
    fn reruns(&self, expression: &Expression<'_>) -> Reruns;
}

/// Whether `program` may be opaque to the facts (a cheap superset of [`Calls::opaque`], which
/// needs the call graph): a possible classic script (no `import`, no `export`:
/// [`crate::script::is_script`]), sloppy code, or a name `eval` anywhere (bound or not: any
/// call of it may be a direct eval). `with` is a syntax error in a strict module.
pub fn may_be_opaque(program: &Program<'_>, scoping: &Scoping) -> bool {
    crate::script::is_script(program)
        || !scoping
            .scope_flags(scoping.root_scope_id())
            .is_strict_mode()
        || scoping.root_unresolved_references().contains_key("eval")
        || scoping.symbol_names().any(|name| name == "eval")
}

/// What a snapshot was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A signal's accessor, called.
    Signal,
    /// A memo's accessor, called.
    Memo,
    /// A store's member.
    Store,
    /// A member of a component's props (the props premise).
    Props,
    /// A call the type layer is asked to prove an accessor's ([`Snapshot::candidates`]).
    Accessor,
}

/// The member a destructured local reads ([`Snapshot::member`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Member {
    /// `const { key } = …`, `const { 'a-b': local } = …`.
    Key(String),
    /// `const [, second] = …`.
    Index(u32),
}

/// A call the type layer is asked to prove an accessor's ([`Source::Accessor`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The token asked about: the callee's name, or the last member's property.
    pub span: Span,
    /// The binding the callee is, or is a member of.
    pub symbol: SymbolId,
    /// `ns.member()` with `symbol` a namespace import: the member's name.
    pub property: Option<String>,
}

/// A `const` holding a value read once ([`Captures::snapshot`]).
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// The read as written: the initializer, without TypeScript's wrappers.
    pub read: Span,
    /// A destructured local: the member of the read it holds.
    pub member: Option<Member>,
    /// The first source read once, in evaluation order.
    pub source: Source,
    /// Computed from more than one leaf (`count() * 2`): inlined in parentheses.
    pub derived: bool,
    /// The identifiers the read refers to (their spans) and their bindings (none: a global):
    /// each must mean the same where the read is inlined.
    pub roots: Vec<(Span, Option<SymbolId>)>,
    /// The calls the type layer must prove accessors for the binding to be a snapshot.
    pub candidates: Vec<Candidate>,
    /// Spelled as a snapshot on purpose (see the module documentation).
    pub intended: bool,
    /// The computed source (a memo, a derived signal or store) the read waits on: a snapshot
    /// only if [`Timing::changes`] says it changes.
    pub pending: Option<SymbolId>,
}

/// A computation that runs again later ([`Timing::reruns`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rerun {
    /// The first read found that makes it re-run.
    pub span: Span,
    /// Proven by the props premise only.
    pub premise: bool,
}

/// A function that can run after its anchor's synchronous code returned ([`Timing::after`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct After {
    /// The first role on the path: [`Scheduled::Handler`], [`Scheduled::Timer`],
    /// [`Scheduled::Observer`], [`Scheduled::Cleanup`], [`Scheduled::Computation`] or
    /// [`Scheduled::Inserted`] (re-run), [`Scheduled::Effect`] (either effect half).
    pub role: Scheduled,
    /// The function whose run the path starts after: the function runs after code of the
    /// anchor ran, in a later task, flush or event.
    pub anchor: FnId,
}

/// What the module's premises are (see the module documentation).
#[derive(Clone, Copy, Debug, Default)]
pub struct Premises {
    /// The module is compiled for a universal renderer, which binds event props its own way:
    /// no handler is [`After`].
    pub universal: bool,
}

/// One component's props objects and snapshots ([`Captures::find`]).
#[derive(Debug, Default)]
pub struct Captures {
    /// The props objects (the premise), sorted.
    props: Vec<SymbolId>,
    /// The snapshots, in source order.
    snapshots: Vec<(SymbolId, Snapshot)>,
    /// Each snapshot's index in `snapshots`, by symbol.
    index: FxHashMap<SymbolId, usize>,
}

impl Captures {
    /// The props objects and snapshots of the component-shaped function whose parameters and
    /// body statements these are (see the module documentation). `opaque`: the module may be
    /// opaque ([`may_be_opaque`]): nothing is decided.
    pub fn find<'a>(
        params: &FormalParameters<'a>,
        statements: &[Statement<'a>],
        sources: &dyn Sources,
        opaque: bool,
    ) -> Captures {
        if opaque {
            return Captures::default();
        }
        let mut walk = Walk {
            sources,
            imported: OnceCell::new(),
            props: Vec::new(),
            found: Vec::new(),
        };
        walk.component(params, statements);
        let index = walk
            .found
            .iter()
            .enumerate()
            .map(|(at, (symbol, _))| (*symbol, at))
            .collect();
        Captures {
            props: walk.props,
            snapshots: walk.found,
            index,
        }
    }

    /// The snapshot `symbol` holds, if it is one of this component's. Constant time.
    pub fn snapshot(&self, symbol: SymbolId) -> Option<&Snapshot> {
        self.index.get(&symbol).map(|&at| &self.snapshots[at].1)
    }

    /// The snapshots, in source order.
    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, &Snapshot)> + '_ {
        self.snapshots
            .iter()
            .map(|(symbol, snapshot)| (*symbol, snapshot))
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    /// The component's props objects (the props premise), sorted.
    pub fn props(&self) -> &[SymbolId] {
        &self.props
    }
}

/// The module's premise-free answers ([`Settled::find`]): which functions' own code is a tracked
/// position, which computations re-run on a source the module proves changes, which computed
/// sources change.
#[derive(Debug, Default)]
pub struct Settled {
    tracking: Vec<Option<Scheduled>>,
    /// Each function a primitive computes a source with (a memo's, a derived signal's or
    /// store's), and that source.
    computes: FxHashMap<FnId, SymbolId>,
    reruns: Vec<Option<Rerun>>,
    /// The computed sources whose function re-runs.
    changing: FxHashSet<SymbolId>,
    /// An effect half's compute function.
    compute_of: FxHashMap<FnId, FnId>,
    /// Each proven `untrack` call's literal, by the function holding the call (sorted).
    untracked: Vec<(FnId, FnId)>,
    /// The functions written in each function (`children_at` indexes `children`).
    children: Vec<FnId>,
    children_at: Vec<u32>,
}

impl Settled {
    /// The premise-free answers of the module `calls` describes.
    pub fn find(calls: &Calls) -> Settled {
        let (tracking, computes) = tracking(calls);
        let mut settled = Settled {
            reruns: vec![None; tracking.len()],
            tracking,
            computes,
            ..Settled::default()
        };
        let mut seeds = Vec::new();
        for (_, call) in calls.primitive_calls() {
            if !call.proven {
                continue;
            }
            let symbol = match call.primitive {
                SolidPrimitive::CreateMemo
                | SolidPrimitive::CreateProjection
                | SolidPrimitive::CreateDeferred => call.result,
                SolidPrimitive::CreateSignal
                | SolidPrimitive::CreateOptimistic
                | SolidPrimitive::CreateStore
                | SolidPrimitive::CreateOptimisticStore => call.getter,
                SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => {
                    if let [(0, compute), (1, effect), ..] = call.callbacks.as_slice() {
                        settled.compute_of.insert(*effect, *compute);
                    }
                    None
                }
                SolidPrimitive::Untrack => {
                    if let Some(&(0, function)) = call.literals.first() {
                        settled.untracked.push((call.from, function));
                    }
                    None
                }
                _ => None,
            };
            if let Some(symbol) = symbol
                && calls.changes(symbol)
            {
                seeds.push(symbol);
            }
        }
        seeds.sort_unstable();
        settled.untracked.sort_unstable();
        let mut added = Added::default();
        propagate(
            calls,
            &settled,
            &mut added,
            seeds.into_iter().map(|symbol| (symbol, false)),
            &[],
        );
        for (id, rerun) in added.reruns {
            settled.reruns[id.index()] = Some(rerun);
        }
        settled.changing = added.changing;
        // The functions written in each (counting sort by holder).
        let count = calls.functions().len();
        let mut children_at = vec![0u32; count + 1];
        for function in calls.functions() {
            if let Some(parent) = function.parent {
                children_at[parent.index() + 1] += 1;
            }
        }
        for index in 0..count {
            children_at[index + 1] += children_at[index];
        }
        let mut fill = children_at.clone();
        let mut children = vec![FnId::MODULE; children_at[count] as usize];
        for id in calls.ids() {
            if let Some(parent) = calls.get(id).parent {
                let slot = &mut fill[parent.index()];
                children[*slot as usize] = id;
                *slot += 1;
            }
        }
        settled.children = children;
        settled.children_at = children_at;
        settled
    }

    fn children(&self, id: FnId) -> &[FnId] {
        &self.children
            [self.children_at[id.index()] as usize..self.children_at[id.index() + 1] as usize]
    }

    /// Whether the own code of `id` is a tracked position, and the role: a compute function, a
    /// derived signal's or store's function ([`Scheduled::Computation`]), a native element's
    /// function child ([`Scheduled::Inserted`]). A read of a source there subscribes the
    /// computation (outside `untrack`, which is another function). Constant time.
    pub fn tracking(&self, id: FnId) -> Option<Scheduled> {
        self.tracking.get(id.index()).copied().flatten()
    }
}

/// The re-runs a worklist of sources causes (see the module documentation, "Re-runs"): each
/// source's certain reads in a tracked function's own code; a computed source whose function
/// re-runs changes, and joins the worklist. `premise`: the props objects (their members are
/// read through getters that may change). Answers already in `reruns` stand.
fn propagate(
    calls: &Calls,
    settled: &Settled,
    added: &mut Added,
    seeds: impl IntoIterator<Item = (SymbolId, bool)>,
    premise: &[SymbolId],
) {
    let mut queue: Vec<(SymbolId, bool)> = seeds.into_iter().collect();
    // Visit premise-free sources first, so a re-run's evidence prefers a proven one.
    queue.reverse();
    while let Some((symbol, premised)) = queue.pop() {
        let tracked = if premise.binary_search(&symbol).is_ok() {
            Some(Tracked::Props)
        } else {
            calls.tracked(symbol)
        };
        for (_, used) in calls.uses(symbol) {
            solid_kernel::work::tick();
            if !used.certain {
                continue;
            }
            let reads = matches!(
                (tracked, used.kind),
                (
                    Some(Tracked::Accessor | Tracked::Memo),
                    UseKind::Call { .. }
                ) | (
                    Some(Tracked::Store | Tracked::Props),
                    UseKind::Member { write: false } | UseKind::MemberEscape,
                )
            );
            let from = used.from;
            if !reads
                || settled.tracking[from.index()].is_none()
                || settled.reruns[from.index()].is_some()
                || added.reruns.contains_key(&from)
            {
                continue;
            }
            added.reruns.insert(
                from,
                Rerun {
                    span: used.span,
                    premise: premised,
                },
            );
            if let Some(&computed) = settled.computes.get(&from)
                && !settled.changing.contains(&computed)
                && added.changing.insert(computed)
            {
                queue.push((computed, premised));
            }
        }
    }
}

/// What a worklist adds to [`Settled`]'s answers.
#[derive(Debug, Default)]
struct Added {
    reruns: FxHashMap<FnId, Rerun>,
    changing: FxHashSet<SymbolId>,
}

/// One component's re-runs and `After` answers ([`Timing::find`]).
#[derive(Debug)]
pub struct Timing {
    /// The component's function and the functions written in it: `start..end`.
    start: FnId,
    end: usize,
    /// Re-runs the props premise adds, by function.
    reruns: FxHashMap<FnId, Rerun>,
    /// The computed sources whose function re-runs on the component's props.
    changing: FxHashSet<SymbolId>,
    /// `After` for the component's functions, by `FnId` from `start`.
    after: Vec<Option<After>>,
}

impl Timing {
    /// The answers for the component whose function is `component` (see the module
    /// documentation), with `props` its props objects (sorted: [`Captures::props`]).
    pub fn find(
        calls: &Calls,
        settled: &Settled,
        component: FnId,
        props: &[SymbolId],
        premises: Premises,
    ) -> Timing {
        // The functions written in the component: the walk numbers them in pre-order, so they
        // follow it.
        let span = calls.get(component).span;
        let mut end = component.index() + 1;
        while end < calls.functions().len() && calls.functions()[end].span.end <= span.end {
            solid_kernel::work::tick();
            end += 1;
        }
        // The props premise: computations of the component that read its props re-run.
        let mut added = Added::default();
        propagate(
            calls,
            settled,
            &mut added,
            props.iter().map(|&symbol| (symbol, true)),
            props,
        );
        let after = after(calls, settled, &added.reruns, component, end, premises);
        Timing {
            start: component,
            end,
            reruns: added.reruns,
            changing: added.changing,
            after,
        }
    }

    fn within(&self, id: FnId) -> bool {
        self.start.index() <= id.index() && id.index() < self.end
    }

    /// Whether `id`, the component's function or one written in it, is.
    pub fn contains(&self, id: FnId) -> bool {
        self.within(id)
    }

    /// Whether the computation or function child `id` runs again later (see the module
    /// documentation).
    pub fn reruns(&self, settled: &Settled, id: FnId) -> Option<Rerun> {
        settled
            .reruns
            .get(id.index())
            .copied()
            .flatten()
            .or_else(|| self.reruns.get(&id).copied())
    }

    /// Whether the computed source `symbol` (a memo, a derived signal or store) changes: its
    /// function re-runs ([`Snapshot::pending`]).
    pub fn changes(&self, settled: &Settled, symbol: SymbolId) -> bool {
        settled.changing.contains(&symbol) || self.changing.contains(&symbol)
    }

    /// Whether `id`, a function written in the component, can run after its anchor's code
    /// returned (see the module documentation); the anchor is the component's function or one
    /// written in it.
    pub fn after(&self, id: FnId) -> Option<After> {
        if !self.within(id) {
            return None;
        }
        self.after[id.index() - self.start.index()]
    }
}

struct Walk<'s> {
    sources: &'s dyn Sources,
    /// Whether the module imports one of Solid's sources ([`Walk::sources_imported`]).
    imported: OnceCell<bool>,
    /// The component's props objects, sorted.
    props: Vec<SymbolId>,
    found: Vec<(SymbolId, Snapshot)>,
}

/// `expression` without parentheses and TypeScript's wrappers (none of them runs code).
fn strip<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSInstantiationExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// Spelled as a one-time read on purpose: `initial*`, `default*`, `static[A-Z]*`.
pub fn intended_name(name: &str) -> bool {
    name.starts_with("initial")
        || name.starts_with("default")
        || name
            .strip_prefix("static")
            .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_uppercase()))
}

/// The base of a static member chain (no `?.`, no computed member) and its first member's name.
fn chain<'b, 'a>(expression: &'b Expression<'a>) -> Option<(&'b Expression<'a>, &'b str)> {
    let Expression::StaticMemberExpression(member) = expression else {
        return None;
    };
    crate::evaluation::static_chain(member)
}

/// A static key of a destructuring property.
fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
            key.value.as_str()
        }
        _ => None,
    }
}

/// What one leaf of an initializer is.
enum Leaf {
    /// Read once from a source.
    Source(Source),
    /// A read of a computed source (a memo, a derived signal or store) the module does not show
    /// changes: read once only if its function re-runs.
    Pending(SymbolId, Source),
    /// A call the type layer is asked about.
    Candidate(Candidate),
    /// Reads nothing reactive and means the same where it is inlined.
    Neutral,
}

impl Walk<'_> {
    fn scoping(&self) -> &Scoping {
        self.sources.scoping()
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping()
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    fn written(&self, symbol: SymbolId) -> bool {
        self.scoping()
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
    }

    /// A `const` or an import never written: a call of it calls the same function wherever it
    /// is inlined.
    fn stable(&self, symbol: SymbolId) -> bool {
        let flags = self.scoping().symbol_flags(symbol);
        (flags.is_const_variable() || flags.is_import()) && !self.written(symbol)
    }

    /// The component's props objects (premise) and its snapshots.
    fn component<'a>(&mut self, params: &FormalParameters<'a>, statements: &[Statement<'a>]) {
        let mut props: FxHashSet<SymbolId> = FxHashSet::default();
        if let [parameter] = params.items.as_slice()
            && params.rest.is_none()
            && let BindingPattern::BindingIdentifier(id) = &parameter.pattern
            && let Some(symbol) = id.symbol_id.get()
            && !self.written(symbol)
        {
            props.insert(symbol);
            self.derived_props(statements, &mut props);
        }
        self.props = props.iter().copied().collect();
        self.props.sort_unstable();
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.kind != VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &declaration.declarations {
                if let Some(init) = &declarator.init {
                    self.declarator(&props, &declarator.id, strip(init));
                }
            }
        }
    }

    /// The objects Solid's `merge`/`mergeProps`, `omit` and `splitProps` derive from a props
    /// object in a `const` at the top level, never written.
    fn derived_props(&self, statements: &[Statement<'_>], props: &mut FxHashSet<SymbolId>) {
        let imports = self.sources.imports();
        if !imports.imports_solid(&["merge", "mergeProps", "omit", "splitProps"]) {
            return;
        }
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.kind != VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &declaration.declarations {
                let Some(Expression::CallExpression(call)) = declarator.init.as_ref().map(strip)
                else {
                    continue;
                };
                let Expression::Identifier(callee) = strip(&call.callee) else {
                    continue;
                };
                let Some(callee) = self.symbol(callee) else {
                    continue;
                };
                let solid = |name| imports.is_solid(callee, name);
                let from_props = |index: usize| {
                    call.arguments
                        .get(index)
                        .and_then(Argument::as_expression)
                        .and_then(|argument| match strip(argument) {
                            Expression::Identifier(identifier) => self.symbol(identifier),
                            _ => None,
                        })
                        .is_some_and(|symbol| props.contains(&symbol))
                };
                let mut derived: Vec<SymbolId> = Vec::new();
                match &declarator.id {
                    BindingPattern::BindingIdentifier(id)
                        if ((solid("merge") || solid("mergeProps"))
                            && (0..call.arguments.len()).any(from_props))
                            || (solid("omit") && from_props(0)) =>
                    {
                        derived.extend(id.symbol_id.get());
                    }
                    BindingPattern::ArrayPattern(pattern)
                        if solid("splitProps") && from_props(0) =>
                    {
                        derived.extend(pattern.elements.iter().filter_map(
                            |element| match element {
                                Some(BindingPattern::BindingIdentifier(id)) => id.symbol_id.get(),
                                _ => None,
                            },
                        ));
                    }
                    _ => {}
                }
                props.extend(derived.into_iter().filter(|symbol| !self.written(*symbol)));
            }
        }
    }

    fn declarator<'a>(
        &mut self,
        props: &FxHashSet<SymbolId>,
        pattern: &BindingPattern<'a>,
        init: &Expression<'a>,
    ) {
        match pattern {
            BindingPattern::BindingIdentifier(local) => {
                let Some(symbol) = local.symbol_id.get() else {
                    return;
                };
                let Some(snapshot) = self.whole(props, init) else {
                    return;
                };
                let intended = snapshot.intended || intended_name(&local.name);
                self.found.push((
                    symbol,
                    Snapshot {
                        intended,
                        ..snapshot
                    },
                ));
            }
            BindingPattern::ObjectPattern(pattern) => {
                let members = pattern.properties.iter().filter_map(|property| {
                    let BindingPattern::BindingIdentifier(local) = &property.value else {
                        return None;
                    };
                    let key = static_key(&property.key)?;
                    Some((&**local, Member::Key(key.to_owned()), intended_name(key)))
                });
                let members: Vec<_> = members.collect();
                self.destructured(props, init, members);
            }
            BindingPattern::ArrayPattern(pattern) => {
                let members: Vec<_> = pattern
                    .elements
                    .iter()
                    .enumerate()
                    .filter_map(|(index, element)| match element {
                        Some(BindingPattern::BindingIdentifier(local)) => {
                            Some((local.as_ref(), Member::Index(index as u32), false))
                        }
                        _ => None,
                    })
                    .collect();
                self.destructured(props, init, members);
            }
            BindingPattern::AssignmentPattern(_) => {}
        }
    }

    /// A destructuring of a store, or of a source's call or member chain: each local holds that
    /// member read once.
    fn destructured<'a>(
        &mut self,
        props: &FxHashSet<SymbolId>,
        init: &Expression<'a>,
        members: Vec<(&BindingIdentifier<'a>, Member, bool)>,
    ) {
        if members.is_empty() {
            return;
        }
        let mut roots = Vec::new();
        let (leaf, intended) = match init {
            // A store destructured: its members read through the proxy.
            Expression::Identifier(identifier) => {
                let Some(symbol) = self.symbol(identifier) else {
                    return;
                };
                if !self.sources_imported() {
                    return;
                }
                let calls = self.sources.calls();
                if calls.tracked(symbol) != Some(Tracked::Store) || !calls.changes(symbol) {
                    return;
                }
                roots.push((identifier.span, Some(symbol)));
                (Leaf::Source(Source::Store), false)
            }
            Expression::CallExpression(_) | Expression::StaticMemberExpression(_) => {
                // Destructuring the props object or a prop's value is `solid/no-destructure`'s.
                if let Some((Expression::Identifier(base), _)) = chain(init)
                    && self
                        .symbol(base)
                        .is_some_and(|symbol| props.contains(&symbol))
                {
                    return;
                }
                let Some(found) = self.read(props, init, &mut roots) else {
                    return;
                };
                found
            }
            _ => return,
        };
        let (source, pending, candidates) = match leaf {
            Leaf::Source(source) => (source, None, Vec::new()),
            Leaf::Pending(computed, source) => (source, Some(computed), Vec::new()),
            Leaf::Candidate(candidate) => (Source::Accessor, None, vec![candidate]),
            Leaf::Neutral => return,
        };
        for (local, member, intended_key) in members {
            let Some(symbol) = local.symbol_id.get() else {
                continue;
            };
            self.found.push((
                symbol,
                Snapshot {
                    read: init.span(),
                    member: Some(member),
                    source,
                    derived: false,
                    roots: roots.clone(),
                    candidates: candidates.clone(),
                    intended: intended || intended_key || intended_name(&local.name),
                    pending,
                },
            ));
        }
    }

    /// A call or a static member chain read once: `Some((leaf, intended))`, `None` when it is
    /// not a read the fact decides (it is no snapshot, nor a neutral leaf).
    fn read<'a>(
        &self,
        props: &FxHashSet<SymbolId>,
        expression: &Expression<'a>,
        roots: &mut Vec<(Span, Option<SymbolId>)>,
    ) -> Option<(Leaf, bool)> {
        // The call a chain starts at, or the expression itself.
        let (base, first) = match expression {
            Expression::StaticMemberExpression(_) => {
                let (base, first) = chain(expression)?;
                (base, Some(first))
            }
            Expression::CallExpression(_) => (expression, None),
            _ => return None,
        };
        // A call read once is an accessor's: no argument, no `?.`, a callee that is a binding
        // or a static member chain of one (a method of a value, `value().get()`, is no read).
        if let Expression::CallExpression(call) = base {
            if !call.arguments.is_empty() || call.optional {
                return None;
            }
            match strip(&call.callee) {
                Expression::Identifier(_) => {}
                callee @ Expression::StaticMemberExpression(_)
                    if matches!(chain(callee), Some((Expression::Identifier(_), _))) => {}
                _ => return None,
            }
        }
        if let Expression::Identifier(identifier) = base {
            let symbol = self.symbol(identifier);
            roots.push((identifier.span, symbol));
            let first = first?;
            if let Some(symbol) = symbol
                && props.contains(&symbol)
            {
                // The props premise.
                let intended = first == "children" || intended_name(first);
                return Some((Leaf::Source(Source::Props), intended));
            }
        }
        // Past the props premise only the call graph proves a source, and only of a `const` of
        // the module's own (`Calls::tracked`: the binding of a proven primitive's result) when
        // the module imports one of Solid's sources. Anything else (an import, a parameter, a
        // function, a global) is no source: a call of it is a candidate the type layer may
        // decide, a chain on it a neutral leaf.
        let root: Option<&IdentifierReference<'_>> = match base {
            Expression::Identifier(identifier) => Some(identifier),
            Expression::CallExpression(call) => match strip(&call.callee) {
                Expression::Identifier(callee) => Some(callee),
                callee => match chain(callee) {
                    Some((Expression::Identifier(root), _)) => Some(root),
                    _ => None,
                },
            },
            _ => None,
        };
        // A `const` the origins know holds a function, an array or a plain value is no
        // primitive's result (its initializer is that literal, not a call): no source either.
        let local_const = root
            .and_then(|root| self.symbol(root))
            .is_some_and(|symbol| {
                let flags = self.scoping().symbol_flags(symbol);
                flags.is_const_variable()
                    && !flags.is_import()
                    && !matches!(
                        self.sources.origins().holds(symbol),
                        Some(Holds::Function | Holds::Array | Holds::Value)
                    )
            });
        // The call graph opaque (an `eval`, a module past the depth gate): a local `const` may be
        // any source, and nothing proves which.
        if local_const && self.sources_imported() && self.sources.calls().opaque() {
            return None;
        }
        if !(local_const && self.sources_imported()) {
            return match base {
                Expression::CallExpression(call) => {
                    let candidate = self.candidate(props, call, roots)?;
                    Some((Leaf::Candidate(candidate), false))
                }
                Expression::Identifier(identifier) => match self.symbol(identifier) {
                    Some(symbol) if self.written(symbol) => None,
                    _ => Some((Leaf::Neutral, false)),
                },
                _ => None,
            };
        }
        let calls = self.sources.calls();
        match self.sources.reruns(expression) {
            Reruns::Yes(evidence) => {
                let source = match evidence.kind {
                    Tracked::Accessor => Source::Signal,
                    Tracked::Memo => Source::Memo,
                    Tracked::Store => Source::Store,
                    Tracked::Props => Source::Props,
                };
                if let Expression::CallExpression(call) = base
                    && let Expression::Identifier(callee) = strip(&call.callee)
                {
                    roots.push((callee.span, self.symbol(callee)));
                }
                return Some((Leaf::Source(source), false));
            }
            Reruns::Unknown(why) if why.kind == Undecided::Unchanging => {
                // A computed source's read: a source if its function re-runs.
                match base {
                    Expression::CallExpression(call)
                        if call.arguments.is_empty()
                            && let Expression::Identifier(callee) = strip(&call.callee)
                            && let Some(symbol) = self.symbol(callee) =>
                    {
                        let source = match calls.tracked(symbol) {
                            Some(Tracked::Memo) => Source::Memo,
                            Some(Tracked::Accessor) => Source::Signal,
                            _ => return None,
                        };
                        roots.push((callee.span, Some(symbol)));
                        return Some((Leaf::Pending(symbol, source), false));
                    }
                    Expression::Identifier(identifier)
                        if let Some(symbol) = self.symbol(identifier)
                            && calls.tracked(symbol) == Some(Tracked::Store) =>
                    {
                        return Some((Leaf::Pending(symbol, Source::Store), false));
                    }
                    _ => return None,
                }
            }
            _ => {}
        }
        if let Expression::CallExpression(call) = base {
            let candidate = self.candidate(props, call, roots)?;
            return Some((Leaf::Candidate(candidate), false));
        }
        // A static member chain of a binding never written, which is no source itself: a
        // constant's member (`SIZES.md`), a global's.
        let Expression::Identifier(identifier) = base else {
            return None;
        };
        match self.symbol(identifier) {
            Some(symbol) if self.written(symbol) || calls.tracked(symbol).is_some() => None,
            _ => Some((Leaf::Neutral, false)),
        }
    }

    /// Whether the module imports one of Solid's sources (a signal's, a memo's, a store's
    /// primitive): only then can the call graph prove one ([`Calls::tracked`] needs a proven
    /// import).
    fn sources_imported(&self) -> bool {
        *self.imported.get_or_init(|| {
            self.sources.imports().imports_solid(&[
                "createSignal",
                "createOptimistic",
                "createStore",
                "createOptimisticStore",
                "createProjection",
                "createMemo",
                "createDeferred",
            ])
        })
    }

    /// A call with no argument the type layer is asked to prove an accessor's: of a stable
    /// binding the origins do not rule out, or of a static member chain on a stable binding or
    /// a props object (a namespace import's member: not Solid's).
    fn candidate(
        &self,
        props: &FxHashSet<SymbolId>,
        call: &CallExpression<'_>,
        roots: &mut Vec<(Span, Option<SymbolId>)>,
    ) -> Option<Candidate> {
        if !call.arguments.is_empty() || call.optional {
            return None;
        }
        let sources = self.sources;
        match &call.callee {
            Expression::Identifier(callee) => {
                let symbol = self.symbol(callee)?;
                let flags = self.scoping().symbol_flags(symbol);
                if !self.stable(symbol)
                    || (flags.is_const_variable()
                        && !flags.is_import()
                        && self.sources_imported()
                        && sources.calls().tracked(symbol).is_some())
                    || sources.origins().accessor(symbol, sources.imports()) == Accessor::No
                {
                    return None;
                }
                roots.push((callee.span, Some(symbol)));
                Some(Candidate {
                    span: callee.span,
                    symbol,
                    property: None,
                })
            }
            Expression::StaticMemberExpression(member) if !member.optional => {
                let (Expression::Identifier(root), _) = crate::evaluation::static_chain(member)?
                else {
                    return None;
                };
                let symbol = self.symbol(root)?;
                if !(self.stable(symbol) || props.contains(&symbol)) {
                    return None;
                }
                let namespace = sources
                    .imports()
                    .get(symbol)
                    .filter(|import| import.is_namespace());
                let property = match (namespace, &member.object) {
                    (Some(namespace), Expression::Identifier(_)) => {
                        if crate::imports::is_solid_module(&namespace.source) {
                            return None;
                        }
                        Some(member.property.name.to_string())
                    }
                    (Some(_), _) => return None,
                    _ => None,
                };
                roots.push((root.span, Some(symbol)));
                Some(Candidate {
                    span: member.property.span,
                    symbol,
                    property,
                })
            }
            _ => None,
        }
    }

    /// An initializer computed from reads made once (see the module documentation), as a
    /// snapshot, and the memo it waits on.
    fn whole(&self, props: &FxHashSet<SymbolId>, init: &Expression<'_>) -> Option<Snapshot> {
        let mut roots = Vec::new();
        let mut candidates = Vec::new();
        let mut source: Option<Source> = None;
        let mut memo = None;
        let mut intended = false;
        // (expression, evaluated only on a branch that may not run)
        let mut stack: Vec<(&Expression<'_>, bool)> = vec![(init, false)];
        while let Some((expression, conditional)) = stack.pop() {
            solid_kernel::work::tick();
            let expression = strip(expression);
            match expression {
                Expression::StringLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::BigIntLiteral(_) => {}
                Expression::TemplateLiteral(template) => {
                    for part in template.expressions.iter().rev() {
                        stack.push((part, conditional));
                    }
                }
                Expression::UnaryExpression(unary) if unary.operator != UnaryOperator::Delete => {
                    stack.push((&unary.argument, conditional));
                }
                Expression::BinaryExpression(binary) => {
                    stack.push((&binary.right, conditional));
                    stack.push((&binary.left, conditional));
                }
                Expression::LogicalExpression(logical) => {
                    stack.push((&logical.right, true));
                    stack.push((&logical.left, conditional));
                }
                Expression::ConditionalExpression(choice) => {
                    stack.push((&choice.alternate, true));
                    stack.push((&choice.consequent, true));
                    stack.push((&choice.test, conditional));
                }
                Expression::Identifier(identifier) => {
                    let symbol = self.symbol(identifier);
                    // The props object itself is no read (and a source's binding read whole, an
                    // accessor or a store, reads nothing either: inlined, it means the same).
                    if let Some(symbol) = symbol
                        && (props.contains(&symbol) || self.written(symbol))
                    {
                        return None;
                    }
                    roots.push((identifier.span, symbol));
                }
                Expression::StaticMemberExpression(_) | Expression::CallExpression(_) => {
                    let (leaf, chosen) = self.read(props, expression, &mut roots)?;
                    intended |= chosen;
                    if conditional {
                        // A read on a branch that may not run is no evidence. Inlined, a source's
                        // or a computed source's read reads the same; a candidate's call, not
                        // proven an accessor, might not.
                        if matches!(leaf, Leaf::Candidate(_)) {
                            return None;
                        }
                        continue;
                    }
                    match leaf {
                        Leaf::Source(found) => {
                            source.get_or_insert(found);
                        }
                        Leaf::Pending(symbol, found) => {
                            if source.is_none() && memo.is_none() {
                                memo = Some((symbol, found));
                            }
                        }
                        Leaf::Candidate(candidate) => {
                            candidates.push(candidate);
                        }
                        Leaf::Neutral => {}
                    }
                }
                _ => return None,
            }
        }
        // A proven source wins over a memo that may not change; candidates count only when
        // nothing else is read once.
        let (source, memo) = match (source, memo) {
            (Some(source), _) => (source, None),
            (None, Some((computed, found))) => (found, Some((computed, found))),
            (None, None) if !candidates.is_empty() => (Source::Accessor, None),
            (None, None) => return None,
        };
        if source != Source::Accessor {
            candidates.clear();
        }
        Some(Snapshot {
            read: init.span(),
            member: None,
            source,
            derived: !matches!(
                init,
                Expression::StaticMemberExpression(_) | Expression::CallExpression(_)
            ),
            roots,
            candidates,
            intended,
            pending: memo.map(|(computed, _)| computed),
        })
    }
}

/// The functions whose own code is a tracked position, and the role ([`Settled::tracking`]):
/// the compute functions and function children [`Calls::runs`] names, and the function a
/// proven `createSignal`, `createOptimistic`, `createStore`, `createOptimisticStore` or
/// `createProjection` is given in place as its first argument (a derived signal or store, which
/// Solid 2.0.4 computes as a memo does: [`Scheduled::Computation`]). With, for those that
/// compute a source, the source (a memo's, a derived signal's or store's binding).
fn tracking(calls: &Calls) -> (Vec<Option<Scheduled>>, FxHashMap<FnId, SymbolId>) {
    let mut tracking: Vec<Option<Scheduled>> = calls
        .ids()
        .map(|id| match calls.runs(id).when {
            When::Scheduled(role @ (Scheduled::Computation | Scheduled::Inserted)) => Some(role),
            _ => None,
        })
        .collect();
    let mut computes: FxHashMap<FnId, SymbolId> = FxHashMap::default();
    for (_, call) in calls.primitive_calls() {
        if !call.proven {
            continue;
        }
        match call.primitive {
            SolidPrimitive::CreateMemo => {
                if let (Some(result), Some(&(0, function))) = (call.result, call.callbacks.first())
                {
                    computes.insert(function, result);
                }
            }
            SolidPrimitive::CreateSignal
            | SolidPrimitive::CreateOptimistic
            | SolidPrimitive::CreateStore
            | SolidPrimitive::CreateOptimisticStore
            | SolidPrimitive::CreateProjection => {
                let Some(&(0, function)) = call.literals.first() else {
                    continue;
                };
                tracking[function.index()] = Some(Scheduled::Computation);
                let source = if call.primitive == SolidPrimitive::CreateProjection {
                    call.result
                } else {
                    call.getter
                };
                if let Some(source) = source {
                    computes.insert(function, source);
                }
            }
            _ => {}
        }
    }
    (tracking, computes)
}

/// Which of the component's functions can run after their anchor (see the module
/// documentation): seeded by the roles, then one breadth-first pass along nesting, `untrack`
/// callbacks and synchronous sites, within the component.
fn after(
    calls: &Calls,
    settled: &Settled,
    added: &FxHashMap<FnId, Rerun>,
    component: FnId,
    end: usize,
    premises: Premises,
) -> Vec<Option<After>> {
    let start = component.index();
    let within = |id: FnId| start <= id.index() && id.index() < end;
    let mut after: Vec<Option<After>> = vec![None; end - start];
    let rerun = |id: FnId| settled.reruns[id.index()].is_some() || added.contains_key(&id);
    let owned_elsewhere = |holder: FnId| {
        calls
            .sites(holder)
            .iter()
            .any(|site| matches!(site.kind, SiteKind::Callback(Role::Root | Role::WithOwner)))
    };
    let mut queue: Vec<FnId> = Vec::new();
    for id in calls.ids().skip(start + 1).take(end - start - 1) {
        solid_kernel::work::tick();
        let index = id.index();
        let Some(holder) = calls.get(id).parent else {
            continue;
        };
        let role = match (calls.runs(id).when, settled.tracking[index]) {
            (When::Scheduled(role), _) => role,
            // A derived signal's or store's function.
            (_, Some(role)) => role,
            _ => continue,
        };
        let role = match role {
            Scheduled::Handler if premises.universal => continue,
            Scheduled::Handler | Scheduled::Timer | Scheduled::Observer => role,
            Scheduled::Cleanup if !owned_elsewhere(holder) => role,
            Scheduled::Computation | Scheduled::Inserted if rerun(id) => role,
            Scheduled::Effect | Scheduled::RenderEffect
                if settled
                    .compute_of
                    .get(&id)
                    .is_some_and(|&compute| rerun(compute)) =>
            {
                Scheduled::Effect
            }
            _ => continue,
        };
        after[index - start] = Some(After {
            role,
            anchor: holder,
        });
        queue.push(id);
    }
    let mut head = 0;
    while head < queue.len() {
        solid_kernel::work::tick();
        let id = queue[head];
        head += 1;
        let Some(found) = after[id.index() - start] else {
            continue;
        };
        let mut reach = |to: FnId, queue: &mut Vec<FnId>| {
            if within(to) && after[to.index() - start].is_none() {
                after[to.index() - start] = Some(found);
                queue.push(to);
            }
        };
        for &child in settled.children(id) {
            if matches!(calls.runs(child).when, When::Now | When::Scheduled(_))
                || settled.tracking[child.index()].is_some()
            {
                reach(child, &mut queue);
            }
        }
        let first = settled.untracked.partition_point(|&(from, _)| from < id);
        for &(from, function) in &settled.untracked[first..] {
            if from != id {
                break;
            }
            reach(function, &mut queue);
        }
        for site in calls.sites_from(id) {
            if site.kind == SiteKind::Call {
                reach(site.to, &mut queue);
            }
        }
    }
    after
}
