//! Who calls what in a module, which calls are Solid's own primitives, and which functions are
//! rendered as components (FACTS.md facts G, P and U). One walk of the tree, then one pass over
//! what it recorded: linear in the module, computed once, on demand (no `Needs` flag: the JSX
//! transform does not read it; `solid_check`'s `CheckCx::calls` builds it for the first rule
//! that asks).
//!
//! # Primitive calls
//!
//! [`Calls::primitive`]: whether a call's callee is provably one of Solid 2's primitives
//! ([`SolidPrimitive`]), by import resolution: a named import from `solid-js`, from
//! `@solidjs/signals` (which `solid-js` re-exports) or, for the few it re-exports, from
//! `@solidjs/web`; under any local name, through `const` aliases, or as a member of a namespace
//! import (`import * as S from "solid-js"; S.createSignal()`). Anything else is not Solid's: a
//! re-export through a local module, a 1.x path (`solid-js/store`, `solid-js/web`), a parameter,
//! a global. Each primitive call carries its argument count, the functions it receives with the
//! role each plays ([`Role`]), and the bindings it declares (`const [count, setCount] =
//! createSignal(0)`: the getter and setter; `const total = createMemo(…)`: the result).
//!
//! # Call graph
//!
//! Every function of the module ([`FnId`]: declarations, expressions, arrows, methods; plus the
//! module body and each class body, which run code too) with:
//!
//! - its **proven sites** ([`Calls::sites`]): where this module runs it, each from the function
//!   whose body holds the site: a direct call of a binding that holds it (a function declaration
//!   or a `const`/`let` initializer never reassigned, through `const` aliases, before or after
//!   the declaration in source order); an IIFE; `new`; a tagged template; a callback Solid runs
//!   ([`Role`]: `untrack(fn)`, a setter's `set(fn)`, `createMemo(fn)`, …); a component tag
//!   (`<Row />`, `<Dynamic component={Row} />`, `createComponent(Row, …)`).
//! - whether it **escapes** ([`Escape`]): any other use of it. Passed to a function this module
//!   does not know, returned, stored in an object, array, class or member, exported, assigned,
//!   given to a JSX attribute or child, read as a member (`.call`, `.apply`, `.bind` included),
//!   a method, getter or setter (which run on a member access). An escaping function may run
//!   anywhere, at any time. A direct `eval` or a `with` statement makes every function escape.
//!   Type-only references (`typeof Row` in a type) are not uses.
//!
//! [`Calls::region`] answers "can this function run inside these contexts" (a setter callback,
//! a compute function, component setup) as [`Reach::Yes`] (a chain of synchronous sites leads
//! there), [`Reach::No`] (every way it can run is known and none starts there) or
//! [`Reach::Unknown`], in two breadth-first passes over the sites (no fixed point):
//!
//! - **Synchronous** sites ([`Timing::Sync`]: calls, IIFEs, `untrack`, `createRoot`,
//!   `runWithOwner`, `latest`, `isPending`, a setter's callback) run the function during the
//!   site, and only then.
//! - **Pulled** sites ([`Timing::Pulled`]: compute halves, derived signals and stores,
//!   projections, `mapArray`'s mapper, `onCleanup`, component setup) run it when created and
//!   again whenever something reads it or disposes its owner, which no call in the module
//!   shows: such a function is [`Reach::Unknown`] wherever it is not proven [`Reach::Yes`].
//! - **Later** sites ([`Timing::Later`]: an effect's effect half, `onSettled`) run it from
//!   Solid's scheduler after the current update, never inside the code that created it, unless
//!   that code calls `flush()`: a `flush()` that can run inside the contexts makes every such
//!   function [`Reach::Unknown`].
//!
//! # Component use sites
//!
//! [`Calls::rendered`]: whether a function is rendered as a component here ([`Rendered::Yes`]:
//! a tag, `<Dynamic component>`, `createComponent`), only ever called directly
//! ([`Rendered::No`]: not a component, whatever its shape), unused, or [`Rendered::Unknown`] (it
//! escapes: exported, passed on). An exported function rendered in another module is
//! `Unknown` here: the reverse query over importers' uses is not built (FACTS.md G).
//!
//! # Bindings
//!
//! [`Calls::uses`] lists every value use of any binding, classified ([`UseKind`]), so a rule can
//! ask whether a store, a setter or a props object is closed ([`Calls::closed`]: every use, and
//! every use of its `const` aliases, of shapes the rule allows).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::Imports;

/// One of Solid 2's primitives (2.0.4), recognized by import ([`Calls::primitive`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SolidPrimitive {
    CreateSignal,
    CreateOptimistic,
    CreateStore,
    CreateOptimisticStore,
    CreateProjection,
    CreateMemo,
    CreateDeferred,
    CreateEffect,
    CreateRenderEffect,
    CreateTrackedEffect,
    OnSettled,
    OnCleanup,
    Untrack,
    CreateRoot,
    RunWithOwner,
    Latest,
    IsPending,
    MapArray,
    Flush,
    Action,
    CreateComponent,
}

const PRIMITIVES: [(&str, SolidPrimitive); 21] = [
    ("createSignal", SolidPrimitive::CreateSignal),
    ("createOptimistic", SolidPrimitive::CreateOptimistic),
    ("createStore", SolidPrimitive::CreateStore),
    (
        "createOptimisticStore",
        SolidPrimitive::CreateOptimisticStore,
    ),
    ("createProjection", SolidPrimitive::CreateProjection),
    ("createMemo", SolidPrimitive::CreateMemo),
    ("createDeferred", SolidPrimitive::CreateDeferred),
    ("createEffect", SolidPrimitive::CreateEffect),
    ("createRenderEffect", SolidPrimitive::CreateRenderEffect),
    ("createTrackedEffect", SolidPrimitive::CreateTrackedEffect),
    ("onSettled", SolidPrimitive::OnSettled),
    ("onCleanup", SolidPrimitive::OnCleanup),
    ("untrack", SolidPrimitive::Untrack),
    ("createRoot", SolidPrimitive::CreateRoot),
    ("runWithOwner", SolidPrimitive::RunWithOwner),
    ("latest", SolidPrimitive::Latest),
    ("isPending", SolidPrimitive::IsPending),
    ("mapArray", SolidPrimitive::MapArray),
    ("flush", SolidPrimitive::Flush),
    ("action", SolidPrimitive::Action),
    ("createComponent", SolidPrimitive::CreateComponent),
];

impl SolidPrimitive {
    /// The export's name.
    pub fn name(self) -> &'static str {
        PRIMITIVES
            .iter()
            .find(|(_, primitive)| *primitive == self)
            .map_or("", |(name, _)| name)
    }

    /// The primitive `module` exports as `name`: `solid-js` exports every one;
    /// `@solidjs/signals` every reactive one (not `createComponent`); `@solidjs/web` re-exports
    /// `untrack` and `createComponent` from `solid-js`. 1.x paths export none.
    pub fn exported(module: &str, name: &str) -> Option<Self> {
        let primitive = PRIMITIVES
            .iter()
            .find(|(export, _)| *export == name)
            .map(|(_, primitive)| *primitive)?;
        let exported = match module {
            "solid-js" => true,
            "@solidjs/signals" => primitive != Self::CreateComponent,
            "@solidjs/web" => matches!(primitive, Self::Untrack | Self::CreateComponent),
            _ => false,
        };
        exported.then_some(primitive)
    }

    /// The role of the function given as argument `index`, if Solid runs it.
    pub fn role(self, index: usize) -> Option<Role> {
        use SolidPrimitive::*;
        Some(match (self, index) {
            (
                CreateSignal
                | CreateOptimistic
                | CreateStore
                | CreateOptimisticStore
                | CreateProjection
                | CreateMemo
                | CreateDeferred
                | CreateEffect
                | CreateRenderEffect,
                0,
            ) => Role::Compute,
            (CreateEffect | CreateRenderEffect, 1) | (OnSettled, 0) => Role::Effect,
            (CreateTrackedEffect, 0) => Role::TrackedEffect,
            (OnCleanup, 0) => Role::Cleanup,
            (Untrack | Latest | IsPending, 0) => Role::Untracked,
            (CreateRoot, 0) => Role::Root,
            (RunWithOwner, 1) => Role::WithOwner,
            (MapArray, 1) => Role::Compute,
            (CreateComponent, 0) => Role::Render,
            _ => return None,
        })
    }

    /// The tuple it returns: `[getter, setter]` (signals) or `[store, setter]` (stores).
    pub fn returns_tuple(self) -> bool {
        matches!(
            self,
            Self::CreateSignal
                | Self::CreateOptimistic
                | Self::CreateStore
                | Self::CreateOptimisticStore
        )
    }
}

/// How Solid runs a function it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// A compute function (`createMemo`, an effect's first half, a derived signal or store,
    /// `createProjection`, `mapArray`'s mapper): owned and tracked, re-run when what it reads
    /// changes.
    Compute,
    /// An effect half (`createEffect`'s and `createRenderEffect`'s second argument, `onSettled`):
    /// run after the update settles.
    Effect,
    /// `createTrackedEffect`'s function.
    TrackedEffect,
    /// `onCleanup`'s function: run when its owner is disposed or re-runs.
    Cleanup,
    /// `untrack`, `latest`, `isPending`: run now, untracked.
    Untracked,
    /// `createRoot`: run now, under a new root.
    Root,
    /// `runWithOwner`'s function: run now, under the given owner.
    WithOwner,
    /// A signal's or store's setter given a function (`setCount(c => c + 1)`, `setState(draft
    /// => …)`): run now, with the previous value or the store's draft.
    Setter,
    /// A component's setup: rendered as a tag, by `<Dynamic component>` or `createComponent`.
    Render,
}

impl Role {
    pub fn timing(self) -> Timing {
        match self {
            Role::Untracked | Role::Root | Role::WithOwner | Role::Setter => Timing::Sync,
            Role::Effect => Timing::Later,
            Role::Compute | Role::TrackedEffect | Role::Cleanup | Role::Render => Timing::Pulled,
        }
    }
}

/// When a site runs the function (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Timing {
    Sync,
    Pulled,
    Later,
}

/// A function of the module, by index; [`FnId::MODULE`] is the module body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FnId(u32);

impl FnId {
    pub const MODULE: FnId = FnId(0);

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a [`FnId`] stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunctionKind {
    /// The module body: runs once, when the module is first imported.
    Module,
    /// A `Function` or an `ArrowFunctionExpression` node.
    Function,
    /// A class body: its field initializers and static blocks (run on `new` or when the class
    /// is evaluated); it always escapes.
    Class,
}

/// Why a function may run anywhere (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    Exported,
    /// Passed to a function this module does not know.
    Passed,
    /// A method, getter, setter or class body, or read as a member (`f.call`, `f.bind`).
    Member,
    /// The binding holding it is reassigned, or it is assigned to a binding that is.
    Reassigned,
    /// A JSX attribute's or child's value.
    Jsx,
    /// Returned, stored, spread, compared, or any other use.
    Other,
    /// The module calls `eval` directly or holds a `with` statement.
    Eval,
}

/// Whether a function is rendered as a component (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rendered {
    /// A tag, `<Dynamic component>` or `createComponent` renders it in this module.
    Yes,
    /// Only ever called directly (or run by a primitive): not a component.
    No,
    /// Never used, not exported.
    Unused,
    /// It escapes: something else may render it.
    Unknown,
}

/// Whether a function can run inside a region's contexts ([`Calls::region`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Yes,
    No,
    Unknown,
}

/// One function of the module.
#[derive(Clone, Debug)]
pub struct FnInfo {
    pub kind: FunctionKind,
    /// The function's node (the class's for [`FunctionKind::Class`], none for the module).
    pub node: Option<NodeId>,
    pub span: Span,
    /// The function (or class body, or module) whose code holds it.
    pub parent: Option<FnId>,
    pub escape: Option<Escape>,
    pub rendered: Rendered,
    /// `async`, or a generator: the code after its first `await` or `yield` runs later than its
    /// call, so [`Calls::region`] never answers [`Reach::Yes`] for it.
    pub deferred: bool,
}

/// Where a function is run (see [`Calls::sites`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    /// The function whose body holds the site.
    pub from: FnId,
    pub to: FnId,
    /// The call, the tag, or the argument.
    pub span: Span,
    pub kind: SiteKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKind {
    /// A direct call, an IIFE, `new` or a tagged template.
    Call,
    /// Given to Solid, which runs it in this role (a component tag is [`Role::Render`]).
    Callback(Role),
}

impl SiteKind {
    pub fn timing(self) -> Timing {
        match self {
            SiteKind::Call => Timing::Sync,
            SiteKind::Callback(role) => role.timing(),
        }
    }
}

/// A call to one of Solid's primitives.
#[derive(Clone, Debug)]
pub struct PrimitiveCall {
    pub primitive: SolidPrimitive,
    pub span: Span,
    /// The function whose body holds the call.
    pub from: FnId,
    pub arguments: usize,
    /// The functions it is given, by argument index, each with [`SolidPrimitive::role`].
    pub callbacks: Vec<(usize, FnId)>,
    /// `const [getter, setter] = …` (a tuple's first and second element, each a plain binding
    /// never reassigned) or `const result = …`.
    pub getter: Option<SymbolId>,
    pub setter: Option<SymbolId>,
    pub result: Option<SymbolId>,
}

/// One value use of a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
    pub span: Span,
    /// The function whose body holds it.
    pub from: FnId,
    pub kind: UseKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseKind {
    /// The callee of a call, `new` or tagged template (`f()`, `f?.()`, `new f()`, ``f`…` ``).
    Call { call: NodeId },
    /// The initializer of a plain binding (`const g = f`).
    Alias(SymbolId),
    /// A JSX tag (`<F />`).
    Tag,
    /// Argument `index` of a call.
    Argument { call: NodeId, index: usize },
    /// The object of a member access; `write` when the member is assigned, updated or deleted.
    Member { write: bool },
    /// The object of a member call (`f.call()`, `state.list.push()` is `Member` on `state`).
    MethodCall,
    /// A JSX attribute's value (`component` of Solid's `<Dynamic>` when `dynamic`).
    JsxAttribute { dynamic: bool },
    /// `typeof f`.
    Typeof,
    /// Assigned or updated (`f = …`, `f++`).
    Write,
    /// `export { f }`, `export default f`, `export function f`, `export const f = …`.
    Export,
    /// Anything else: returned, stored, spread, a JSX child, an operand.
    Other,
}

/// The facts (see the module documentation).
#[derive(Debug, Default)]
pub struct Calls {
    functions: Vec<FnInfo>,
    by_node: FxHashMap<NodeId, FnId>,
    /// Sites by target, and the offsets of each target's.
    sites: Vec<Site>,
    sites_at: Vec<u32>,
    /// Sites by source, as indexes into `sites`.
    out: Vec<u32>,
    out_at: Vec<u32>,
    bindings: FxHashMap<SymbolId, FnId>,
    aliases: FxHashMap<SymbolId, SymbolId>,
    uses: Vec<(SymbolId, Use)>,
    /// Offsets into `uses` by symbol index.
    uses_at: Vec<u32>,
    primitives: FxHashMap<NodeId, PrimitiveCall>,
    callbacks: Vec<(FnId, Role, NodeId)>,
    /// The functions holding a `flush()` call.
    flushes: Vec<FnId>,
}

impl Calls {
    /// The facts of `program`, resolved through `scoping` (built on this tree) and `imports`
    /// ([`Imports::find`]).
    pub fn find(program: &Program<'_>, scoping: &Scoping, imports: &Imports) -> Self {
        let mut walk = Walk {
            scoping,
            imports,
            functions: vec![FnInfo {
                kind: FunctionKind::Module,
                node: None,
                span: program.span,
                parent: None,
                escape: None,
                rendered: Rendered::Unused,
                deferred: false,
            }],
            roles: Vec::new(),
            stack: vec![FnId::MODULE],
            pending: FxHashMap::default(),
            classified: vec![false; scoping.references_len()],
            uses: Vec::new(),
            calls: Vec::new(),
            declared: Vec::new(),
            dynamic_tags: Vec::new(),
            eval: false,
            by_node: FxHashMap::default(),
            bodiless: FxHashSet::default(),
        };
        walk.visit_program(program);
        walk.finish()
    }

    pub fn functions(&self) -> &[FnInfo] {
        &self.functions
    }

    pub fn get(&self, id: FnId) -> &FnInfo {
        &self.functions[id.index()]
    }

    /// The function a `Function` or `ArrowFunctionExpression` node is.
    pub fn function(&self, node: NodeId) -> Option<FnId> {
        self.by_node.get(&node).copied()
    }

    /// The innermost function (or class body) whose span holds `offset`; the module otherwise.
    /// `O(log n + depth)`.
    pub fn enclosing(&self, offset: u32) -> FnId {
        let after = self
            .functions
            .partition_point(|function| function.span.start <= offset);
        let mut id = FnId(after.saturating_sub(1) as u32);
        loop {
            let function = &self.functions[id.index()];
            if function.span.start <= offset && offset < function.span.end || id == FnId::MODULE {
                return id;
            }
            id = function.parent.unwrap_or(FnId::MODULE);
        }
    }

    pub fn escapes(&self, id: FnId) -> bool {
        self.get(id).escape.is_some()
    }

    pub fn rendered(&self, id: FnId) -> Rendered {
        self.get(id).rendered
    }

    /// The proven sites that run `id` (see the module documentation); a function that escapes
    /// may also run elsewhere.
    pub fn sites(&self, id: FnId) -> &[Site] {
        let start = self.sites_at[id.index()] as usize;
        let end = self.sites_at[id.index() + 1] as usize;
        &self.sites[start..end]
    }

    /// The sites in `id`'s own body (not in the functions it holds).
    pub fn sites_from(&self, id: FnId) -> impl Iterator<Item = &Site> {
        let start = self.out_at[id.index()] as usize;
        let end = self.out_at[id.index() + 1] as usize;
        self.out[start..end]
            .iter()
            .map(|&site| &self.sites[site as usize])
    }

    /// The function `symbol` holds (a declaration's, or a plain binding's initializer, never
    /// reassigned, through `const` aliases).
    pub fn bound(&self, symbol: SymbolId) -> Option<FnId> {
        self.bindings.get(&self.canonical(symbol)).copied()
    }

    /// The binding `symbol` aliases, through every `const g = f`; itself otherwise.
    pub fn canonical(&self, symbol: SymbolId) -> SymbolId {
        let mut symbol = symbol;
        let mut steps = 0;
        while let Some(&next) = self.aliases.get(&symbol) {
            symbol = next;
            steps += 1;
            if steps > self.aliases.len() {
                break;
            }
        }
        symbol
    }

    /// `symbol`'s own value uses, in source order (its aliases' are under theirs).
    pub fn uses(&self, symbol: SymbolId) -> &[(SymbolId, Use)] {
        match (
            self.uses_at.get(symbol.index()),
            self.uses_at.get(symbol.index() + 1),
        ) {
            (Some(&start), Some(&end)) => &self.uses[start as usize..end as usize],
            _ => &[],
        }
    }

    /// Whether every value use of `symbol` and of its plain aliases satisfies `allow`; an alias
    /// (`const g = symbol`) counts as allowed when its own uses are.
    pub fn closed(&self, symbol: SymbolId, mut allow: impl FnMut(&Use) -> bool) -> bool {
        let mut stack = vec![symbol];
        let mut seen = FxHashSet::default();
        while let Some(symbol) = stack.pop() {
            if !seen.insert(symbol) {
                continue;
            }
            for (_, used) in self.uses(symbol) {
                match used.kind {
                    UseKind::Alias(alias) if self.aliases.get(&alias) == Some(&symbol) => {
                        stack.push(alias);
                    }
                    _ if allow(used) => {}
                    _ => return false,
                }
            }
        }
        true
    }

    /// The primitive call at `call` (a `CallExpression`'s node).
    pub fn primitive(&self, call: NodeId) -> Option<&PrimitiveCall> {
        self.primitives.get(&call)
    }

    pub fn primitive_calls(&self) -> impl Iterator<Item = (NodeId, &PrimitiveCall)> {
        self.primitives.iter().map(|(node, call)| (*node, call))
    }

    /// Every function Solid runs, with its role and the call (or tag) that gives it.
    pub fn callbacks(&self) -> impl Iterator<Item = (FnId, Role, NodeId)> + '_ {
        self.callbacks.iter().copied()
    }

    /// Whether each function can run inside `contexts` (see the module documentation): two
    /// breadth-first passes over the sites, linear in functions and sites.
    pub fn region(&self, contexts: impl IntoIterator<Item = FnId>) -> Region {
        let count = self.functions.len();
        let mut reach = vec![Reach::No; count];
        let mut queue: Vec<FnId> = Vec::new();
        // An `async` function or a generator runs its code after an `await` or `yield` later:
        // reached synchronously, it is `Unknown`, and so is what it calls.
        let mut later: Vec<FnId> = Vec::new();
        let mut enter = |reach: &mut Vec<Reach>, queue: &mut Vec<FnId>, id: FnId| {
            if self.functions[id.index()].deferred {
                later.push(id);
            } else if reach[id.index()] != Reach::Yes {
                reach[id.index()] = Reach::Yes;
                queue.push(id);
            }
        };
        for context in contexts {
            enter(&mut reach, &mut queue, context);
        }
        while let Some(id) = queue.pop() {
            for site in self.sites_from(id) {
                if site.kind.timing() == Timing::Sync {
                    enter(&mut reach, &mut queue, site.to);
                }
            }
        }
        let seed = |reach: &mut Vec<Reach>, queue: &mut Vec<FnId>, id: FnId| {
            if reach[id.index()] == Reach::No {
                reach[id.index()] = Reach::Unknown;
                queue.push(id);
            }
        };
        for id in later {
            seed(&mut reach, &mut queue, id);
        }
        for (index, function) in self.functions.iter().enumerate() {
            if function.escape.is_some() {
                seed(&mut reach, &mut queue, FnId(index as u32));
            }
        }
        for site in &self.sites {
            if site.kind.timing() == Timing::Pulled {
                seed(&mut reach, &mut queue, site.to);
            }
        }
        let spread = |reach: &mut Vec<Reach>, queue: &mut Vec<FnId>| {
            while let Some(id) = queue.pop() {
                for site in self.sites_from(id) {
                    if site.kind.timing() != Timing::Later && reach[site.to.index()] == Reach::No {
                        reach[site.to.index()] = Reach::Unknown;
                        queue.push(site.to);
                    }
                }
            }
        };
        spread(&mut reach, &mut queue);
        // A `flush()` that may run inside the contexts runs pending effects there.
        if self
            .flushes
            .iter()
            .any(|from| reach[from.index()] != Reach::No)
        {
            for site in &self.sites {
                if site.kind.timing() == Timing::Later {
                    seed(&mut reach, &mut queue, site.to);
                }
            }
            spread(&mut reach, &mut queue);
        }
        Region { reach }
    }

    /// Whether `function` can run inside `context` ([`Calls::region`] of one context; build a
    /// region once to ask about many functions).
    pub fn runs_in(&self, function: FnId, context: FnId) -> Reach {
        self.region([context]).get(function)
    }
}

/// The answer of [`Calls::region`] for every function.
#[derive(Clone, Debug)]
pub struct Region {
    reach: Vec<Reach>,
}

impl Region {
    pub fn get(&self, id: FnId) -> Reach {
        self.reach[id.index()]
    }

    /// The answer for the code at `offset` ([`Calls::enclosing`]).
    pub fn at(&self, calls: &Calls, offset: u32) -> Reach {
        self.get(calls.enclosing(offset))
    }
}

/// What the walk knows of a function from where it is written.
#[derive(Clone, Copy)]
enum Pending {
    /// Bound to a plain binding (a declarator's, a declaration's or its own name).
    Bound(SymbolId),
    /// The callee of a call (an IIFE) or of `new`: run there.
    Callee {
        call: u32,
    },
    /// Argument `index` of the recorded call `call`.
    Argument {
        call: u32,
        index: usize,
    },
    /// `export default` of an anonymous function.
    Exported,
    Member,
    /// A JSX attribute's or child's value.
    Jsx,
}

/// What a callee is, as written.
#[derive(Clone)]
enum Callee {
    Symbol(SymbolId),
    /// `ns.name` with `ns` a namespace import: the primitive it names, if any.
    Namespace(Option<SolidPrimitive>),
    Other,
}

struct CallRecord {
    node: NodeId,
    span: Span,
    from: FnId,
    callee: Callee,
    arguments: usize,
    /// `new`, or a tagged template: never one of Solid's primitives.
    plain: bool,
}

struct RawUse {
    symbol: SymbolId,
    used: Use,
    /// The recorded call of a [`UseKind::Argument`] or [`UseKind::Call`]; the `<Dynamic>`
    /// candidate tag of a [`UseKind::JsxAttribute`].
    link: Option<u32>,
}

/// `const <pattern> = <call>`: the plain bindings it declares.
struct Declared {
    call: NodeId,
    first: Option<SymbolId>,
    second: Option<SymbolId>,
    whole: Option<SymbolId>,
}

struct Walk<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    functions: Vec<FnInfo>,
    /// Each function's pending role, by `FnId` (none for the module and classes).
    roles: Vec<[Option<Pending>; 2]>,
    stack: Vec<FnId>,
    /// Function nodes not entered yet, with what their parent knows.
    pending: FxHashMap<NodeId, Pending>,
    /// References already classified by their parent.
    classified: Vec<bool>,
    uses: Vec<RawUse>,
    calls: Vec<CallRecord>,
    declared: Vec<Declared>,
    /// Tags whose `component` attribute renders (`<Dynamic>` candidates): the tag's symbol.
    dynamic_tags: Vec<SymbolId>,
    eval: bool,
    by_node: FxHashMap<NodeId, FnId>,
    /// Functions without a body.
    bodiless: FxHashSet<FnId>,
}

/// `expression` without parentheses and TypeScript wrappers: what the runtime evaluates.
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

fn function_node(expression: &Expression<'_>) -> Option<NodeId> {
    match strip(expression) {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl Walk<'_> {
    fn from(&self) -> FnId {
        *self.stack.last().expect("module")
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// Records `kind` for `expression` when it is a binding's reference, and marks it so the
    /// generic visit does not record it again; returns its symbol.
    fn classify(
        &mut self,
        expression: &Expression<'_>,
        kind: UseKind,
        call: Option<u32>,
    ) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = strip(expression) else {
            return None;
        };
        self.classify_reference(identifier, kind, call)
    }

    fn classify_reference(
        &mut self,
        identifier: &IdentifierReference<'_>,
        kind: UseKind,
        call: Option<u32>,
    ) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        match self.classified.get_mut(reference.index()) {
            // Classified by a nearer parent already (a member callee's object).
            Some(true) => return self.scoping.get_reference(reference).symbol_id(),
            Some(seen) => *seen = true,
            None => {}
        }
        let symbol = self.scoping.get_reference(reference).symbol_id()?;
        self.uses.push(RawUse {
            symbol,
            used: Use {
                span: identifier.span,
                from: self.from(),
                kind,
            },
            link: call,
        });
        Some(symbol)
    }

    fn pend(&mut self, expression: &Expression<'_>, pending: Pending) {
        if let Some(node) = function_node(expression) {
            self.pending.insert(node, pending);
        }
    }

    fn enter_function(&mut self, node: NodeId, span: Span, own: Option<Pending>, deferred: bool) {
        let id = FnId(self.functions.len() as u32);
        self.functions.push(FnInfo {
            kind: FunctionKind::Function,
            node: Some(node),
            span,
            parent: Some(self.from()),
            escape: None,
            rendered: Rendered::Unused,
            deferred,
        });
        let pending = if self.pending.is_empty() {
            None
        } else {
            self.pending.remove(&node)
        };
        self.roles.resize(id.index(), [None, None]);
        self.roles.push([pending, own]);
        self.by_node.insert(node, id);
        self.stack.push(id);
    }

    fn record_call(
        &mut self,
        node: NodeId,
        span: Span,
        callee: &Expression<'_>,
        arguments: &[Argument<'_>],
        plain: bool,
    ) -> u32 {
        let index = self.calls.len() as u32;
        let callee_kind = match strip(callee) {
            Expression::Identifier(identifier) => self
                .classify_reference(identifier, UseKind::Call { call: node }, Some(index))
                .map_or(Callee::Other, Callee::Symbol),
            Expression::StaticMemberExpression(member) => {
                match self.classify(&member.object, UseKind::MethodCall, None) {
                    Some(object) => match self.imports.get(object) {
                        Some(import) if import.is_namespace() => Callee::Namespace(
                            SolidPrimitive::exported(&import.source, &member.property.name),
                        ),
                        _ => Callee::Other,
                    },
                    None => Callee::Other,
                }
            }
            Expression::ComputedMemberExpression(member) => {
                self.classify(&member.object, UseKind::MethodCall, None);
                Callee::Other
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => {
                    self.classify(&member.object, UseKind::MethodCall, None);
                    Callee::Other
                }
                _ => Callee::Other,
            },
            _ => Callee::Other,
        };
        if let Some(node) = function_node(callee) {
            self.pending.insert(node, Pending::Callee { call: index });
        }
        self.calls.push(CallRecord {
            node,
            span,
            from: self.from(),
            callee: callee_kind,
            arguments: arguments.len(),
            plain,
        });
        for (position, argument) in arguments.iter().enumerate() {
            let Some(argument) = argument.as_expression() else {
                continue;
            };
            self.classify(
                argument,
                UseKind::Argument {
                    call: node,
                    index: position,
                },
                Some(index),
            );
            self.pend(
                argument,
                Pending::Argument {
                    call: index,
                    index: position,
                },
            );
        }
        index
    }

    fn exported_binding(&mut self, id: &BindingIdentifier<'_>) {
        if let Some(symbol) = id.symbol_id.get() {
            self.uses.push(RawUse {
                symbol,
                used: Use {
                    span: id.span,
                    from: self.from(),
                    kind: UseKind::Export,
                },
                link: None,
            });
        }
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_type_annotation(&mut self, _: &TSTypeAnnotation<'a>) {}

    fn visit_ts_type_parameter_instantiation(&mut self, _: &TSTypeParameterInstantiation<'a>) {}

    fn visit_ts_type_alias_declaration(&mut self, _: &TSTypeAliasDeclaration<'a>) {}

    fn visit_ts_interface_declaration(&mut self, _: &TSInterfaceDeclaration<'a>) {}

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        if self
            .classified
            .get(reference.index())
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        let reference = self.scoping.get_reference(reference);
        let flags = reference.flags();
        if !flags.is_value() {
            return;
        }
        let Some(symbol) = reference.symbol_id() else {
            return;
        };
        let kind = if flags.is_write() {
            UseKind::Write
        } else {
            UseKind::Other
        };
        self.uses.push(RawUse {
            symbol,
            used: Use {
                span: identifier.span,
                from: self.from(),
                kind,
            },
            link: None,
        });
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = strip(&call.callee)
            && callee.name == "eval"
            && self.symbol(callee).is_none()
        {
            self.eval = true;
        }
        self.record_call(
            call.node_id(),
            call.span,
            &call.callee,
            &call.arguments,
            false,
        );
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.record_call(new.node_id(), new.span, &new.callee, &new.arguments, true);
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.record_call(tagged.node_id(), tagged.span, &tagged.tag, &[], true);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        self.eval = true;
        walk::walk_with_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some(init) = &declarator.init {
            match &declarator.id {
                BindingPattern::BindingIdentifier(id) => {
                    if let Some(symbol) = id.symbol_id.get() {
                        self.classify(init, UseKind::Alias(symbol), None);
                        self.pend(init, Pending::Bound(symbol));
                        if let Expression::CallExpression(call) = strip(init) {
                            self.declared.push(Declared {
                                call: call.node_id(),
                                first: None,
                                second: None,
                                whole: Some(symbol),
                            });
                        }
                    }
                }
                BindingPattern::ArrayPattern(pattern) => {
                    if let Expression::CallExpression(call) = strip(init) {
                        let plain = |index: usize| match pattern.elements.get(index) {
                            Some(Some(BindingPattern::BindingIdentifier(id))) => id.symbol_id.get(),
                            _ => None,
                        };
                        self.declared.push(Declared {
                            call: call.node_id(),
                            first: plain(0),
                            second: plain(1),
                            whole: None,
                        });
                    }
                }
                _ => {}
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Typeof {
            self.classify(&unary.argument, UseKind::Typeof, None);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = strip(&member.object) {
            let write = object.reference_id.get().is_some_and(|reference| {
                self.scoping
                    .get_reference(reference)
                    .flags()
                    .is_member_write_target()
            });
            self.classify_reference(object, UseKind::Member { write }, None);
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Expression::Identifier(object) = strip(&member.object) {
            let write = object.reference_id.get().is_some_and(|reference| {
                self.scoping
                    .get_reference(reference)
                    .flags()
                    .is_member_write_target()
            });
            self.classify_reference(object, UseKind::Member { write }, None);
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        match &export.declaration {
            Declaration::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    self.exported_binding(id);
                }
            }
            Declaration::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    self.exported_binding(id);
                }
            }
            Declaration::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    for id in declarator.id.get_binding_identifiers() {
                        self.exported_binding(id);
                    }
                }
            }
            _ => {}
        }
        walk::walk_export_declaration(self, export);
    }

    fn visit_export_named_declaration(&mut self, export: &ExportNamedDeclaration<'a>) {
        if !export.export_kind.is_type() {
            for specifier in &export.specifiers {
                if !specifier.export_kind.is_type()
                    && let ModuleExportName::IdentifierReference(local) = &specifier.local
                {
                    self.classify_reference(local, UseKind::Export, None);
                }
            }
        }
        walk::walk_export_named_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => match &function.id {
                Some(id) => self.exported_binding(id),
                None => {
                    self.pending.insert(function.node_id(), Pending::Exported);
                }
            },
            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    self.exported_binding(id);
                }
            }
            declaration => {
                if let Some(expression) = declaration.as_expression() {
                    self.classify(expression, UseKind::Export, None);
                    self.pend(expression, Pending::Exported);
                }
            }
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        let mut tag = None;
        match &element.name {
            JSXElementName::IdentifierReference(identifier) => {
                tag = self.classify_reference(identifier, UseKind::Tag, None);
            }
            JSXElementName::MemberExpression(member) => {
                let mut object = &member.object;
                while let JSXMemberExpressionObject::MemberExpression(inner) = object {
                    object = &inner.object;
                }
                if let JSXMemberExpressionObject::IdentifierReference(identifier) = object {
                    self.classify_reference(identifier, UseKind::Member { write: false }, None);
                }
            }
            _ => {}
        }
        for attribute in &element.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                continue;
            };
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                continue;
            };
            let Some(value) = container.expression.as_expression() else {
                continue;
            };
            let dynamic = tag.is_some()
                && matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "component");
            if dynamic {
                self.dynamic_tags.extend(tag);
            }
            let index = dynamic.then(|| self.dynamic_tags.len() as u32 - 1);
            self.classify(value, UseKind::JsxAttribute { dynamic }, index);
            self.pend(value, Pending::Jsx);
        }
        walk::walk_jsx_opening_element(self, element);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // A declaration binds its name in the enclosing scope; an expression's own name binds it
        // inside: either way the name holds this function and nothing else.
        // A declaration without a body (an overload signature, `declare function`) never runs.
        let own = function
            .id
            .as_ref()
            .filter(|_| function.body.is_some())
            .and_then(|id| id.symbol_id.get())
            .map(Pending::Bound);
        self.enter_function(
            function.node_id(),
            function.span,
            own,
            function.r#async || function.generator,
        );
        if function.body.is_none() {
            self.bodiless.insert(self.from());
        }
        walk::walk_function(self, function, flags);
        self.stack.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter_function(arrow.node_id(), arrow.span, None, arrow.r#async);
        walk::walk_arrow_function_expression(self, arrow);
        self.stack.pop();
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    self.pending.insert(method.value.node_id(), Pending::Member);
                }
                ClassElement::PropertyDefinition(property) => {
                    if let Some(value) = &property.value {
                        self.pend(value, Pending::Member);
                    }
                }
                ClassElement::AccessorProperty(property) => {
                    if let Some(value) = &property.value {
                        self.pend(value, Pending::Member);
                    }
                }
                _ => {}
            }
        }
        let id = FnId(self.functions.len() as u32);
        self.functions.push(FnInfo {
            kind: FunctionKind::Class,
            node: Some(class.node_id()),
            span: class.span,
            parent: Some(self.from()),
            escape: Some(Escape::Member),
            rendered: Rendered::Unknown,
            deferred: false,
        });
        self.roles.resize(id.index() + 1, [None, None]);
        self.stack.push(id);
        walk::walk_class(self, class);
        self.stack.pop();
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        self.pend(&property.value, Pending::Member);
        walk::walk_object_property(self, property);
    }
}

impl Walk<'_> {
    fn finish(mut self) -> Calls {
        let imports = self.imports;
        self.roles.resize(self.functions.len(), [None, None]);
        let scoping = self.scoping;
        // A binding initialized more than once (`var f = a; var f = b;`) holds either.
        let mut initialized: FxHashMap<SymbolId, u32> = FxHashMap::default();
        for roles in &self.roles {
            for role in roles.iter().flatten() {
                if let Pending::Bound(symbol) = role {
                    *initialized.entry(*symbol).or_default() += 1;
                }
            }
        }
        for raw in &self.uses {
            if let UseKind::Alias(alias) = raw.used.kind {
                *initialized.entry(alias).or_default() += 1;
            }
        }
        for declared in &self.declared {
            for symbol in [declared.first, declared.second, declared.whole]
                .into_iter()
                .flatten()
            {
                *initialized.entry(symbol).or_default() += 1;
            }
        }
        let never_written = |symbol: SymbolId| {
            initialized.get(&symbol).is_none_or(|&count| count <= 1)
                && !scoping
                    .get_resolved_references(symbol)
                    .any(|reference| reference.is_write())
        };

        // Plain aliases (`const g = f`, never reassigned): `g` stands for `f`.
        let mut aliases = FxHashMap::default();
        for raw in &self.uses {
            if let UseKind::Alias(alias) = raw.used.kind
                && alias != raw.symbol
                && never_written(alias)
            {
                aliases.insert(alias, raw.symbol);
            }
        }
        let mut canonical_memo: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
        let mut canonical = |symbol: SymbolId| -> SymbolId {
            if let Some(&known) = canonical_memo.get(&symbol) {
                return known;
            }
            let mut path = vec![symbol];
            let mut current = symbol;
            while let Some(&next) = aliases.get(&current) {
                if let Some(&known) = canonical_memo.get(&next) {
                    current = known;
                    break;
                }
                if path.contains(&next) || path.len() > aliases.len() {
                    break;
                }
                path.push(next);
                current = next;
            }
            for step in path {
                canonical_memo.insert(step, current);
            }
            current
        };

        // Primitive calls, by their callee's import.
        let solid = |symbol: SymbolId| -> Option<SolidPrimitive> {
            let import = imports.get(symbol)?;
            (!import.is_namespace())
                .then(|| SolidPrimitive::exported(&import.source, &import.imported))
                .flatten()
        };
        let mut primitive_of: Vec<Option<SolidPrimitive>> = Vec::with_capacity(self.calls.len());
        for record in &self.calls {
            let primitive = match (&record.callee, record.plain) {
                (Callee::Symbol(symbol), false) => solid(canonical(*symbol)),
                (Callee::Namespace(primitive), false) => *primitive,
                _ => None,
            };
            primitive_of.push(primitive);
        }
        let mut primitives: FxHashMap<NodeId, PrimitiveCall> = FxHashMap::default();
        for (index, record) in self.calls.iter().enumerate() {
            if let Some(primitive) = primitive_of[index] {
                primitives.insert(
                    record.node,
                    PrimitiveCall {
                        primitive,
                        span: record.span,
                        from: record.from,
                        arguments: record.arguments,
                        callbacks: Vec::new(),
                        getter: None,
                        setter: None,
                        result: None,
                    },
                );
            }
        }
        let mut setters: FxHashSet<SymbolId> = FxHashSet::default();
        for declared in &self.declared {
            let Some(call) = primitives.get_mut(&declared.call) else {
                continue;
            };
            let plain = |symbol: Option<SymbolId>| symbol.filter(|&symbol| never_written(symbol));
            if call.primitive.returns_tuple() {
                call.getter = plain(declared.first);
                call.setter = plain(declared.second);
                setters.extend(call.setter);
            } else {
                call.result = plain(declared.whole);
            }
        }
        // What runs a function given as argument `index` of recorded call `call`.
        let runner = |call: u32, index: usize, canonical: &mut dyn FnMut(SymbolId) -> SymbolId| {
            let record = &self.calls[call as usize];
            if let Some(primitive) = primitive_of[call as usize] {
                return primitive.role(index);
            }
            match (&record.callee, record.plain, index) {
                (Callee::Symbol(symbol), false, 0) if setters.contains(&canonical(*symbol)) => {
                    Some(Role::Setter)
                }
                _ => None,
            }
        };
        let dynamic = |tag: SymbolId, canonical: &mut dyn FnMut(SymbolId) -> SymbolId| {
            let tag = canonical(tag);
            imports.get(tag).is_some_and(|import| {
                import.imported == "Dynamic"
                    && matches!(import.source.as_str(), "solid-js" | "@solidjs/web")
            })
        };

        // The functions each binding holds.
        let mut functions = std::mem::take(&mut self.functions);
        let mut bindings: FxHashMap<SymbolId, FnId> = FxHashMap::default();
        let mut sites: Vec<Site> = Vec::new();
        let mut callbacks: Vec<(FnId, Role, NodeId, usize)> = Vec::new();
        let escape = |functions: &mut Vec<FnInfo>, id: FnId, why: Escape| {
            let function = &mut functions[id.index()];
            if function.escape.is_none() {
                function.escape = Some(why);
            }
        };
        for (index, roles) in self.roles.iter().enumerate() {
            let id = FnId(index as u32);
            if functions[index].kind != FunctionKind::Function || self.bodiless.contains(&id) {
                continue;
            }
            if roles.iter().all(Option::is_none) {
                escape(&mut functions, id, Escape::Other);
            }
            for role in roles.iter().flatten() {
                match *role {
                    Pending::Bound(symbol) => {
                        if never_written(symbol) {
                            bindings.insert(symbol, id);
                        } else {
                            escape(&mut functions, id, Escape::Reassigned);
                        }
                    }
                    Pending::Callee { call } => {
                        let record = &self.calls[call as usize];
                        sites.push(Site {
                            from: record.from,
                            to: id,
                            span: record.span,
                            kind: SiteKind::Call,
                        });
                    }
                    Pending::Argument { call, index } => {
                        match runner(call, index, &mut canonical) {
                            Some(role) => {
                                let record = &self.calls[call as usize];
                                sites.push(Site {
                                    from: record.from,
                                    to: id,
                                    span: functions[id.index()].span,
                                    kind: SiteKind::Callback(role),
                                });
                                callbacks.push((id, role, record.node, index));
                                if role == Role::Render {
                                    functions[id.index()].rendered = Rendered::Yes;
                                }
                            }
                            None => escape(&mut functions, id, Escape::Passed),
                        }
                    }
                    Pending::Exported => escape(&mut functions, id, Escape::Exported),
                    Pending::Member => escape(&mut functions, id, Escape::Member),
                    Pending::Jsx => escape(&mut functions, id, Escape::Jsx),
                }
            }
        }

        // Every use of a binding that holds a function: a site, or an escape.
        let mut flushes = Vec::new();
        for (index, record) in self.calls.iter().enumerate() {
            if primitive_of[index] == Some(SolidPrimitive::Flush) {
                flushes.push(record.from);
            }
        }
        for raw in &self.uses {
            let Some(&id) = bindings.get(&canonical(raw.symbol)) else {
                continue;
            };
            let used = raw.used;
            match used.kind {
                UseKind::Call { .. } => {
                    let record = &self.calls[raw.link.expect("recorded") as usize];
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: record.span,
                        kind: SiteKind::Call,
                    });
                }
                UseKind::Alias(alias) => {
                    if aliases.get(&alias) != Some(&raw.symbol) {
                        escape(&mut functions, id, Escape::Reassigned);
                    }
                }
                UseKind::Tag => {
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: used.span,
                        kind: SiteKind::Callback(Role::Render),
                    });
                    functions[id.index()].rendered = Rendered::Yes;
                }
                UseKind::Argument { call, index } => {
                    match runner(raw.link.expect("recorded"), index, &mut canonical) {
                        Some(role) => {
                            sites.push(Site {
                                from: used.from,
                                to: id,
                                span: used.span,
                                kind: SiteKind::Callback(role),
                            });
                            callbacks.push((id, role, call, index));
                            if role == Role::Render {
                                functions[id.index()].rendered = Rendered::Yes;
                            }
                        }
                        None => escape(&mut functions, id, Escape::Passed),
                    }
                }
                UseKind::JsxAttribute { dynamic: true }
                    if raw.link.is_some_and(|tag| {
                        dynamic(self.dynamic_tags[tag as usize], &mut canonical)
                    }) =>
                {
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: used.span,
                        kind: SiteKind::Callback(Role::Render),
                    });
                    functions[id.index()].rendered = Rendered::Yes;
                }
                UseKind::JsxAttribute { .. } => escape(&mut functions, id, Escape::Jsx),
                UseKind::Typeof => {}
                UseKind::Write => escape(&mut functions, id, Escape::Reassigned),
                UseKind::Export => escape(&mut functions, id, Escape::Exported),
                UseKind::Member { .. } | UseKind::MethodCall => {
                    escape(&mut functions, id, Escape::Member);
                }
                UseKind::Other => escape(&mut functions, id, Escape::Other),
            }
        }
        if self.eval {
            for function in functions.iter_mut().skip(1) {
                function.escape.get_or_insert(Escape::Eval);
            }
        }

        // Rendered: a render site; else escaping; else called; else unused.
        let mut called = vec![false; functions.len()];
        for site in &sites {
            called[site.to.index()] = true;
        }
        for (index, function) in functions.iter_mut().enumerate() {
            if function.kind != FunctionKind::Function || function.rendered == Rendered::Yes {
                continue;
            }
            function.rendered = if function.escape.is_some() {
                Rendered::Unknown
            } else if called[index] {
                Rendered::No
            } else {
                Rendered::Unused
            };
        }

        for &(function, _, call, index) in &callbacks {
            if let Some(primitive) = primitives.get_mut(&call) {
                primitive.callbacks.push((index, function));
            }
        }
        for primitive in primitives.values_mut() {
            primitive.callbacks.sort_unstable();
        }

        // Sites by target and by source.
        let count = functions.len();
        sites.sort_by_key(|site| (site.to, site.span.start));
        let mut sites_at = vec![0u32; count + 1];
        for site in &sites {
            sites_at[site.to.index() + 1] += 1;
        }
        for index in 0..count {
            sites_at[index + 1] += sites_at[index];
        }
        let mut out_at = vec![0u32; count + 1];
        for site in &sites {
            out_at[site.from.index() + 1] += 1;
        }
        for index in 0..count {
            out_at[index + 1] += out_at[index];
        }
        let mut fill = out_at.clone();
        let mut out = vec![0u32; sites.len()];
        for (index, site) in sites.iter().enumerate() {
            let slot = &mut fill[site.from.index()];
            out[*slot as usize] = index as u32;
            *slot += 1;
        }

        // Uses by symbol, in source order within each (a counting sort: linear).
        let symbols = scoping.symbols_len();
        let mut uses_at = vec![0u32; symbols + 1];
        for raw in &self.uses {
            uses_at[raw.symbol.index() + 1] += 1;
        }
        for index in 0..symbols {
            uses_at[index + 1] += uses_at[index];
        }
        let mut fill = uses_at.clone();
        let mut slots: Vec<Option<(SymbolId, Use)>> = vec![None; self.uses.len()];
        for raw in &self.uses {
            let slot = &mut fill[raw.symbol.index()];
            slots[*slot as usize] = Some((raw.symbol, raw.used));
            *slot += 1;
        }
        let uses: Vec<(SymbolId, Use)> = slots.into_iter().flatten().collect();

        Calls {
            functions,
            by_node: self.by_node,
            sites,
            sites_at,
            out,
            out_at,
            bindings,
            aliases,
            uses,
            uses_at,
            primitives,
            callbacks: callbacks
                .into_iter()
                .map(|(function, role, call, _)| (function, role, call))
                .collect(),
            flushes,
        }
    }
}
