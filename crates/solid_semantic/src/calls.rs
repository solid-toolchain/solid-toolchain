//! Who calls what in a module, which calls are Solid's own primitives, and which functions are
//! rendered as components (FACTS.md facts G, P and U). One walk of the tree, then one pass over
//! what it recorded: linear in the module (in nesting depth too: ancestry is answered from
//! pre-order intervals), plus a sort of the functions by position, computed once, on demand (no `Needs` flag: the JSX
//! transform does not read it; `solid_check`'s `CheckCx::calls` builds it for the first rule
//! that asks).
//!
//! Every answer is sound in the conservative direction: where this module's text does not prove
//! an answer, the answer is unknown ([`Reach::Unknown`], [`Rendered::Unknown`], an unproven
//! primitive identity, a binding that is not closed). A rule that needs "yes" or "no" is silent
//! on unknown.
//!
//! # Primitive calls
//!
//! [`Calls::primitive`]: whether a call's callee names one of Solid 2's primitives
//! ([`SolidPrimitive`]) by its import: a named import from `solid-js`, from `@solidjs/signals`
//! (which `solid-js` re-exports) or, for the few it re-exports, from `@solidjs/web`; under any
//! local name, through plain aliases, or as a member of a namespace import (`import * as S from
//! "solid-js"; S.createSignal()`). Anything else is not Solid's: a re-export through a local
//! module, a 1.x path (`solid-js/store`, `solid-js/web`), a parameter, a global.
//!
//! The spelled specifier does not prove which module the host installs under it (FACTS.md P: an
//! alias, a compatibility module, another package's own `solid-js`). A call is
//! [`PrimitiveCall::proven`] only when the host attests that its specifier resolves to Solid
//! 2.0.4's packages ([`Host::resolves`]); otherwise it is a candidate, and nothing below treats
//! it as Solid's: its callbacks are passed to an unknown function. The checker targets Solid 2
//! only (Solid 1.x is out of scope), so a check host attests it by premise ([`Host::SOLID`]),
//! unless its bundler aliases any Solid specifier ([`Host::aliased`]: Solid's packages import
//! each other, so then none is proven).
//!
//! Each primitive call carries its argument counts (as written, and at run time: unknown after
//! a spread), the functions it receives with the role each plays ([`Role`]), and the bindings
//! it declares (`const [count, setCount] = createSignal(0)`: the getter and setter; `const total
//! = createMemo(…)`: the result).
//!
//! # Plain bindings
//!
//! A binding holds one known value when it has exactly one declaration (overload signatures
//! aside), no write reference, and is a `const`, `let` or `var` declarator, or a function
//! declaration in a function's or the module's own scope (or a function expression's own name).
//! Parameters, catch bindings, block-level function declarations and anything redeclared are
//! never plain (a redeclaration, a destructuring declarator or a mapped `arguments` write may
//! replace the value), nor, in a script (not a module), a top-level binding other than a
//! `const` (other scripts and the global object reach those). `const g = f` with `g` plain makes
//! `g` an alias of `f`, unless `f` is a `var` that may not hold its value yet where `g`'s
//! initializer reads it.
//!
//! # Call graph
//!
//! Every function of the module ([`FnId`]: declarations, expressions, arrows, methods; plus the
//! module body and each class body, which run code too) with:
//!
//! - its **sites** ([`Calls::sites`]): where this module runs it, each from the function whose
//!   body holds the site: a direct call of a plain binding that holds it (through aliases); an
//!   IIFE; `new`; a tagged template; a callback Solid runs ([`Role`]: `untrack(fn)`, a setter's
//!   `set(fn)`, `createMemo(fn)`, …); a component tag (`<Row />`, `<Dynamic component={Row} />`,
//!   `createComponent(Row, …)`). A site is [`Site::certain`] when it runs whenever its function
//!   runs up to it: not under a branch, a loop, a `switch`, a `catch`, a short-circuit, an
//!   optional chain, a parameter default or JSX (which the compiler defers), not after a
//!   `return`, `throw`, `break` or `continue` anywhere earlier in its function, nor after a loop
//!   that never ends by its test (`while (true)`, `for (;;)`), not `new`, and not through a
//!   binding that may still be uninitialized there: a declarator after the call, one a hoisted
//!   function declaration reads, one under a branch, a `switch` or a `try` block (a statement
//!   before it may throw and resume after the `try`), or a `var` alias whose target was read
//!   before its own initializer ran (`var g = f; var f = H;`: `g` is not an alias of `f`).
//! - whether it **escapes** ([`Escape`]): any other use of it. Passed to a function this module
//!   does not know, returned, stored in an object, array, class or member, exported, assigned,
//!   given to a JSX attribute or child, read as a member (`.call`, `.apply`, `.bind` included),
//!   a method, getter or setter (which run on a member access). An escaping function may run
//!   anywhere, at any time. Type-only references (`typeof Row` in a type) are not uses.
//!
//! A call of `eval` (whatever binds the name), a `with` statement, or sloppy mode (a script
//! without a top-level `"use strict"`: `arguments.callee`, `f.caller` and mapped `arguments`
//! hand out and replace functions) makes the module **opaque**: code can then read and replace
//! any binding by name. Every function escapes, every region
//! answer is unknown, no binding is closed, no primitive is proven and nothing is rendered.
//!
//! [`Calls::region`] answers "can this function run inside these contexts" (a setter callback,
//! a compute function, component setup) as [`Reach::Yes`] (a chain of certain synchronous sites
//! leads there), [`Reach::No`] (every way it can run is known and none starts there) or
//! [`Reach::Unknown`], in two breadth-first passes over the sites (no fixed point):
//!
//! - **Synchronous** sites ([`Timing::Sync`]: calls, IIFEs, `untrack`, `createRoot`,
//!   `runWithOwner`, `latest`, `isPending`, a signal's or store's setter given a function) run
//!   the function during the site, and only then. Only certain ones carry [`Reach::Yes`]; the
//!   others carry [`Reach::Unknown`]. A setter's site is a store's, or a signal's whose first
//!   argument is provably not a function (a derived signal's setter is a no-op on the server).
//! - **Pulled** sites ([`Timing::Pulled`]: compute halves, derived signals and stores,
//!   projections, `mapArray`'s mapper, `onCleanup`, a render effect's apply half, component
//!   setup) run it when created and again whenever something reads it or disposes its owner,
//!   which no call in the module shows.
//! - **Later** sites ([`Timing::Later`]: an effect's effect half, `onSettled`) run it from
//!   Solid's scheduler, which any code that reaches `flush()` drains, through any route
//!   (`flush.call`, a helper module, a renderer's `render`).
//!
//! Functions given to pulled or later sites are [`Reach::Unknown`] wherever they are not proven
//! [`Reach::Yes`], and so is everything they run.
//!
//! # Component use sites
//!
//! [`Calls::rendered`]: whether a render site for a function is written in this module
//! ([`Rendered::Written`]: a tag, `<Dynamic component>`, `createComponent`; syntactic, it does
//! not prove the site runs), never rendered here because every use is a call
//! ([`Rendered::No`]), unused, or [`Rendered::Unknown`] (it escapes: exported, passed on). Tags
//! count only when the host attests Solid's JSX transform ([`Host::solid_jsx`]) and no
//! `@jsx…` pragma in the file says otherwise; `<Dynamic>` only when it is `@solidjs/web`'s,
//! proven, and its `component` attribute is the only one and no spread can replace it. An
//! exported function rendered in another module is `Unknown` here: the reverse query over
//! importers' uses is not built (FACTS.md G).
//!
//! # Bindings
//!
//! [`Calls::uses`] lists every value use of any binding, classified ([`UseKind`]), so a rule can
//! ask whether a store, a setter or a props object is closed ([`Calls::closed`]: every use, and
//! every use of its plain aliases, of shapes the rule allows). A member chain is classified by
//! where its value ends: only read ([`UseKind::Member`]), or passed on ([`UseKind::MemberEscape`],
//! which includes conversions and `instanceof`: they run code the value or another object
//! supplies).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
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
    /// `untrack` and `createComponent` from `solid-js`. 1.x paths export none. (Checked against
    /// the 2.0.4 tarballs under every export condition.)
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

    /// The role of the function given as argument `index` (at run time), if Solid runs it.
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
            (CreateEffect, 1) | (OnSettled, 0) => Role::Effect,
            (CreateRenderEffect, 1) => Role::RenderEffect,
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

    /// Whether its setter runs a function it is given synchronously on the client and the
    /// server, when the call's first argument is `value_first` (provably not a function): a
    /// store's always does; a plain signal's does, but a derived signal's (`createSignal(fn)`)
    /// does not on the server (2.0.4: its setter is a no-op there), so a signal's only when its
    /// first argument is provably not a function; an optimistic one's does on the client and
    /// not on the server. A module alone does not decide the mode.
    fn setter_runs_now(self, value_first: bool) -> bool {
        match self {
            Self::CreateStore => true,
            Self::CreateSignal => value_first,
            _ => false,
        }
    }
}

/// How Solid runs a function it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// A compute function (`createMemo`, an effect's first half, a derived signal or store,
    /// `createProjection`, `mapArray`'s mapper): owned and tracked, re-run when what it reads
    /// changes.
    Compute,
    /// An effect half (`createEffect`'s second argument, `onSettled`): run by the scheduler
    /// after the update settles.
    Effect,
    /// `createRenderEffect`'s second argument: it may run before the registering call returns
    /// (2.0.4, client and server).
    RenderEffect,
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
    /// A store's setter, or a plain signal's (its first argument provably not a function),
    /// given a function (`setCount(c => c + 1)`, `setState(draft => …)`): run now, with the
    /// previous value or the store's draft, on the client and the server. Never a derived
    /// signal's (`createSignal(fn)`, or a first argument that may be a function: a no-op on the
    /// server) nor an optimistic setter's.
    Setter,
    /// A component's setup: rendered as a tag, by `<Dynamic component>` or `createComponent`.
    Render,
}

impl Role {
    pub fn timing(self) -> Timing {
        match self {
            Role::Untracked | Role::Root | Role::WithOwner | Role::Setter => Timing::Sync,
            Role::Effect => Timing::Later,
            Role::Compute
            | Role::RenderEffect
            | Role::TrackedEffect
            | Role::Cleanup
            | Role::Render => Timing::Pulled,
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

/// What the host vouches for (FACTS.md H and P). Without it, the module's text alone proves no
/// primitive identity and no JSX transform: [`Host::UNKNOWN`]. Check hosts target Solid 2 only
/// (Solid 1.x is out of scope), so they pass [`Host::SOLID`], unless their bundler aliases a
/// Solid specifier ([`Host::aliased`], [`Host::regex_aliased`]): then no Solid identity is
/// proven.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// `solid-js`, `@solidjs/signals` and `@solidjs/web` resolve, from this module, to Solid
    /// 2.0.4's own packages and entry points, except those in [`Host::redirected`].
    pub solid_resolved: bool,
    /// The module's JSX is compiled by Solid's transform (a `@jsx…` pragma in the file, or a
    /// redirected `@solidjs/web`, which the transform's output imports, overrides it).
    pub solid_jsx: bool,
    /// The Solid specifiers the host's aliases send elsewhere: their identity is unknown. Since
    /// Solid's packages import each other, [`Host::aliased`] redirects all or none.
    pub redirected: Redirected,
}

/// A set of Solid's package specifiers ([`Host::redirected`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Redirected(u8);

impl Redirected {
    /// The specifiers Solid 2's identity rests on, by bit.
    pub const SPECIFIERS: [&'static str; 3] = ["solid-js", "@solidjs/signals", "@solidjs/web"];

    /// Every specifier.
    pub const ALL: Redirected = Redirected(0b111);

    pub fn contains(self, specifier: &str) -> bool {
        Self::SPECIFIERS
            .iter()
            .position(|known| *known == specifier)
            .is_some_and(|bit| self.0 & (1 << bit) != 0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl Host {
    pub const UNKNOWN: Host = Host {
        solid_resolved: false,
        solid_jsx: false,
        redirected: Redirected(0),
    };
    /// A Solid 2.0.4 project: what a check host is by premise (Solid 1.x is out of scope).
    pub const SOLID: Host = Host {
        solid_resolved: true,
        solid_jsx: true,
        redirected: Redirected(0),
    };

    /// This host with the bundler's string aliases applied, as Vite 7 matches a string `find`
    /// (`resolve.alias`, checked against 7.3.8): the whole specifier, or a prefix of it followed
    /// by `/` (a `find` that already ends in `/` is that prefix as is: `"@solidjs/"` matches
    /// `@solidjs/web`). Vite applies aliases inside `node_modules` too, and Solid's packages
    /// import each other (`solid-js` re-exports `@solidjs/signals`, `@solidjs/web` re-exports
    /// `solid-js`): an alias that matches any of [`Redirected::SPECIFIERS`] redirects them all,
    /// and every Solid identity is unknown.
    pub fn aliased<'a>(self, finds: impl IntoIterator<Item = &'a str>) -> Host {
        let mut host = self;
        for find in finds {
            let matches = Redirected::SPECIFIERS.iter().any(|specifier| {
                specifier.strip_prefix(find).is_some_and(|rest| {
                    rest.is_empty() || find.ends_with('/') || rest.starts_with('/')
                })
            });
            if matches {
                host = host.regex_aliased();
            }
        }
        host
    }

    /// This host with a regex alias (Vite's `resolve.alias` with a `RegExp` `find`), which may
    /// match any specifier: every Solid identity is unknown (see [`Host::aliased`]).
    pub fn regex_aliased(mut self) -> Host {
        self.redirected = Redirected::ALL;
        self
    }

    /// Whether an import of `specifier` is proven to be Solid 2.0.4's.
    pub fn resolves(self, specifier: &str) -> bool {
        self.solid_resolved
            && Redirected::SPECIFIERS.contains(&specifier)
            && !self.redirected.contains(specifier)
    }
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
    /// Passed to a function this module does not know (or to a primitive whose identity is not
    /// proven, or at a position a spread argument makes unknown).
    Passed,
    /// A method, getter, setter or class body, or read as a member (`f.call`, `f.bind`).
    Member,
    /// The binding holding it is not plain (reassigned, redeclared, a parameter), or it is
    /// assigned to a binding that is not.
    Reassigned,
    /// A JSX attribute's or child's value, or a tag the host does not attest as Solid's.
    Jsx,
    /// Returned, stored, spread, compared, or any other use.
    Other,
    /// The module is opaque: it calls `eval`, holds a `with` statement, or is a sloppy script.
    Eval,
}

/// Whether a function is rendered as a component (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rendered {
    /// A render site is written in this module: a tag, `<Dynamic component>` or
    /// `createComponent`. Syntactic: whether the site's code runs is not proven.
    Written,
    /// Never rendered here: every use is a call (direct, or by a primitive in a non-render
    /// role), and it does not escape. Its parameter is whatever those calls pass, which may
    /// still be a reactive object.
    No,
    /// Never used, not exported.
    Unused,
    /// It escapes, or the module is opaque: something else may render it.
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
    /// A function declaration: it exists, hoisted, from the start of its scope.
    pub hoisted: bool,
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
    /// The site runs whenever `from` runs up to it (see the module documentation).
    pub certain: bool,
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

/// A call whose callee names one of Solid's primitives.
#[derive(Clone, Debug)]
pub struct PrimitiveCall {
    pub primitive: SolidPrimitive,
    /// The host attests the import resolves to Solid 2.0.4 ([`Host::resolves`]) and the
    /// module is not opaque: the callee is that primitive. Otherwise a candidate only.
    pub proven: bool,
    pub span: Span,
    /// The function whose body holds the call.
    pub from: FnId,
    /// The arguments as written (a spread counts as one).
    pub arguments: usize,
    /// The arguments at run time: unknown (`None`) when one is spread.
    pub arity: Option<usize>,
    /// The functions it is given, by argument index, each with [`SolidPrimitive::role`] (only
    /// when proven, and only before any spread argument).
    pub callbacks: Vec<(usize, FnId)>,
    /// `const [getter, setter] = …` (a tuple's first and second element, each a plain binding)
    /// or `const result = …`.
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
    /// A JSX tag (`<F />`). `component` when Solid's compiler renders it as a component (its
    /// first character an ASCII capital, `_` or `$`); otherwise (`<π />`, `<Écran />`) Solid's
    /// compiler emits an element while other JSX transforms may render it.
    Tag { component: bool },
    /// Argument `index` of a call, as written (after a spread, not the run-time position).
    Argument { call: NodeId, index: usize },
    /// The root of a member chain (`s.a`, `s.a.b`, `s[k]`) whose value is only read where it
    /// ends, in a position that runs none of the value's own code: a condition, a discarded
    /// expression, an operand of `===`, `!==`, `!`, `typeof` or `void`, of `==` or `!=` against
    /// `null`. A conversion (arithmetic, a comparison, `==`, a template literal's part, a
    /// computed key, the left of `in`) calls the value's `valueOf`, `toString` or
    /// `@@toPrimitive`, and `instanceof` hands it to the right operand's `@@hasInstance`: those
    /// pass it on ([`UseKind::MemberEscape`]). `write` when the chain is assigned, updated or
    /// deleted at any depth.
    Member { write: bool },
    /// The root of a member chain whose value is passed on: an argument, an initializer, a
    /// return value, an element, a JSX value or tag, anything not listed under
    /// [`UseKind::Member`].
    MemberEscape,
    /// The root of a member call at any depth (`f.call()`, `state.list.push()`), or of the right
    /// operand of `instanceof` (its `@@hasInstance` is called).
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
    /// Each plain alias's immediate target (`const g = f`: `g` → `f`).
    aliases: FxHashMap<SymbolId, SymbolId>,
    /// Each alias's end of chain.
    canonical: FxHashMap<SymbolId, SymbolId>,
    uses: Vec<(SymbolId, Use)>,
    /// Offsets into `uses` by symbol index.
    uses_at: Vec<u32>,
    primitives: FxHashMap<NodeId, PrimitiveCall>,
    callbacks: Vec<(FnId, Role, NodeId)>,
    /// `eval` or `with` (see the module documentation).
    opaque: bool,
    /// From each offset on, up to the next, the innermost function ([`Calls::enclosing`]).
    bounds: Vec<(u32, FnId)>,
}

impl Calls {
    /// The facts of `program`, resolved through `scoping` (built on this tree), `imports`
    /// ([`Imports::find`]) and what the host attests ([`Host`]).
    pub fn find(program: &Program<'_>, scoping: &Scoping, imports: &Imports, host: Host) -> Self {
        let pragma = program.comments.iter().any(|comment| {
            program
                .source_text
                .get(comment.span.start as usize..comment.span.end as usize)
                .is_some_and(|text| text.contains("@jsx"))
        });
        let mut walk = Walk {
            scoping,
            imports,
            script: !program.source_type.is_module(),
            host: Host {
                solid_jsx: host.solid_jsx && !pragma && !host.redirected.contains("@solidjs/web"),
                ..host
            },
            functions: vec![FnInfo {
                kind: FunctionKind::Module,
                node: None,
                span: program.span,
                parent: None,
                escape: None,
                rendered: Rendered::Unused,
                deferred: false,
                hoisted: false,
            }],
            roles: Vec::new(),
            stack: vec![FnId::MODULE],
            flows: Vec::new(),
            flow: Flow::default(),
            pending: FxHashMap::default(),
            classified: vec![false; scoping.references_len()],
            uses: Vec::new(),
            calls: Vec::new(),
            declared: Vec::new(),
            declarators: FxHashMap::default(),
            dynamic_tags: Vec::new(),
            pure: FxHashSet::default(),
            tagged_quasi: None,
            eval: false,
            by_node: FxHashMap::default(),
            bodiless: FxHashSet::default(),
            bodiless_nodes: FxHashSet::default(),
            ends: vec![0],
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

    /// Whether the module calls `eval`, holds a `with` statement or is a sloppy script (see the
    /// module documentation).
    pub fn opaque(&self) -> bool {
        self.opaque
    }

    /// The innermost function (or class body) whose span holds `offset`; the module otherwise.
    /// `O(log n)`.
    pub fn enclosing(&self, offset: u32) -> FnId {
        let after = self.bounds.partition_point(|(at, _)| *at <= offset);
        after
            .checked_sub(1)
            .map_or(FnId::MODULE, |index| self.bounds[index].1)
    }

    pub fn escapes(&self, id: FnId) -> bool {
        self.get(id).escape.is_some()
    }

    pub fn rendered(&self, id: FnId) -> Rendered {
        self.get(id).rendered
    }

    /// The sites that run `id` (see the module documentation), in no promised order; a
    /// function that escapes may also run elsewhere.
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

    /// The function `symbol` holds (a declaration's, or a plain binding's initializer, through
    /// plain aliases).
    pub fn bound(&self, symbol: SymbolId) -> Option<FnId> {
        self.bindings.get(&self.canonical(symbol)).copied()
    }

    /// The binding `symbol` aliases, through every plain `const g = f`; itself otherwise.
    /// Constant time.
    pub fn canonical(&self, symbol: SymbolId) -> SymbolId {
        self.canonical.get(&symbol).copied().unwrap_or(symbol)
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
    /// (`const g = symbol`, `g` plain) counts as allowed when its own uses are. Never closed in
    /// an opaque module (`eval` may use any binding).
    pub fn closed(&self, symbol: SymbolId, mut allow: impl FnMut(&Use) -> bool) -> bool {
        if self.opaque {
            return false;
        }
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

    /// The primitive call at `call` (a `CallExpression`'s node), proven or candidate
    /// ([`PrimitiveCall::proven`]).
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
        if self.opaque {
            let mut reach = vec![Reach::Unknown; count];
            for context in contexts {
                if !self.functions[context.index()].deferred {
                    reach[context.index()] = Reach::Yes;
                }
            }
            return Region { reach };
        }
        let mut reach = vec![Reach::No; count];
        let mut queue: Vec<FnId> = Vec::new();
        // An `async` function or a generator runs its code after an `await` or `yield` later:
        // reached synchronously, it is `Unknown`, and so is what it calls.
        let mut later: Vec<FnId> = Vec::new();
        let mut yes: Vec<FnId> = Vec::new();
        let mut enter = |reach: &mut Vec<Reach>, queue: &mut Vec<FnId>, id: FnId| {
            if self.functions[id.index()].deferred {
                later.push(id);
            } else if reach[id.index()] != Reach::Yes {
                reach[id.index()] = Reach::Yes;
                queue.push(id);
                yes.push(id);
            }
        };
        for context in contexts {
            enter(&mut reach, &mut queue, context);
        }
        while let Some(id) = queue.pop() {
            for site in self.sites_from(id) {
                if site.certain && site.kind.timing() == Timing::Sync {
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
        // Pulled and later sites run their function whenever something reads it or drains the
        // scheduler, which any code may do.
        for site in &self.sites {
            if site.kind.timing() != Timing::Sync {
                seed(&mut reach, &mut queue, site.to);
            }
        }
        // What a reached function may run (uncertain sites included).
        queue.extend(yes);
        while let Some(id) = queue.pop() {
            for site in self.sites_from(id) {
                if reach[site.to.index()] == Reach::No {
                    reach[site.to.index()] = Reach::Unknown;
                    queue.push(site.to);
                }
            }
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
    /// Bound to a binding (a declarator's, a declaration's or its own name).
    Bound(SymbolId),
    /// The callee of a call (an IIFE) or of `new`: run there.
    Callee {
        call: u32,
    },
    /// Argument `index` (as written) of the recorded call `call`.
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
    /// `ns.name` with `ns` a namespace import: the primitive it names, if any, and whether the
    /// host proves the namespace's specifier ([`Host::resolves`]).
    Namespace(Option<SolidPrimitive>, bool),
    Other,
}

struct CallRecord {
    node: NodeId,
    span: Span,
    from: FnId,
    callee: Callee,
    arguments: usize,
    /// The index of the first spread argument.
    spread: Option<usize>,
    /// `new`, or a tagged template: never one of Solid's primitives.
    plain: bool,
    /// Runs whenever its function runs up to it (not `new`).
    certain: bool,
    /// Its first argument is missing or provably not a function ([`not_a_function`]).
    value_first: bool,
}

struct RawUse {
    symbol: SymbolId,
    used: Use,
    /// The recorded call of a [`UseKind::Argument`] or [`UseKind::Call`]; the `<Dynamic>`
    /// candidate tag of a [`UseKind::JsxAttribute`].
    link: Option<u32>,
}

/// `const <pattern> = <call>`: the bindings it declares.
struct Declared {
    call: NodeId,
    first: Option<SymbolId>,
    second: Option<SymbolId>,
    whole: Option<SymbolId>,
}

/// Where a declarator initializes its bindings.
#[derive(Clone, Copy)]
struct Declarator {
    end: u32,
    function: FnId,
    /// It runs whenever its function runs up to it, outside any `switch`.
    certain: bool,
    /// Inside a `try` block: a statement before it may throw and resume after the `try`, where
    /// a `var` it declares is still `undefined` (a `let` or `const` is out of scope there).
    tried: bool,
}

/// The control flow around the walk's position, in its function.
#[derive(Clone, Copy, Default)]
struct Flow {
    /// Inside so many branches, loops, short-circuits, defaults or JSX.
    uncertain: u32,
    /// A `return`, `throw`, `break` or `continue` came earlier.
    jumped: bool,
    /// Inside so many `switch` statements.
    switches: u32,
    /// Inside so many `try` blocks (not their `catch` or `finally`).
    tries: u32,
}

impl Flow {
    fn certain(self) -> bool {
        self.uncertain == 0 && !self.jumped
    }
}

struct Walk<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    /// A script, not a module: its top-level bindings are shared with other scripts.
    script: bool,
    host: Host,
    functions: Vec<FnInfo>,
    /// Each function's pending role, by `FnId` (none for the module and classes).
    roles: Vec<[Option<Pending>; 2]>,
    stack: Vec<FnId>,
    /// The enclosing functions' flows.
    flows: Vec<Flow>,
    flow: Flow,
    /// Function nodes not entered yet, with what their parent knows.
    pending: FxHashMap<NodeId, Pending>,
    /// References already classified by their parent.
    classified: Vec<bool>,
    uses: Vec<RawUse>,
    calls: Vec<CallRecord>,
    declared: Vec<Declared>,
    declarators: FxHashMap<SymbolId, Declarator>,
    /// Tags whose `component` attribute renders (`<Dynamic>` candidates): the tag's symbol.
    dynamic_tags: Vec<SymbolId>,
    /// Member expressions whose value is only read where it ends.
    pure: FxHashSet<NodeId>,
    /// The template of the tagged template being walked.
    tagged_quasi: Option<NodeId>,
    eval: bool,
    by_node: FxHashMap<NodeId, FnId>,
    /// Functions without a body.
    bodiless: FxHashSet<FnId>,
    bodiless_nodes: FxHashSet<NodeId>,
    /// Each function's pre-order end: its descendants are the ids from it up to this, exclusive.
    ends: Vec<u32>,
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

/// Whether `expression`'s value is provably not a function: a literal, a template, an object or
/// array literal, or a unary or binary operation (whose result is a primitive).
fn not_a_function(expression: &Expression<'_>) -> bool {
    matches!(
        strip(expression),
        Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
    )
}

/// Whether a loop's test is absent or a literal that is always truthy: the loop ends only by a
/// jump out of it.
fn endless(test: Option<&Expression<'_>>) -> bool {
    let Some(test) = test else {
        return true;
    };
    match strip(test) {
        Expression::BooleanLiteral(literal) => literal.value,
        Expression::NumericLiteral(literal) => literal.value != 0.0 && !literal.value.is_nan(),
        Expression::StringLiteral(literal) => !literal.value.is_empty(),
        Expression::ObjectExpression(_) | Expression::ArrayExpression(_) => true,
        _ => false,
    }
}

/// The identifier a member chain starts from (`s` of `s.a[k].b`), if any.
fn member_root<'b, 'a>(expression: &'b Expression<'a>) -> Option<&'b IdentifierReference<'a>> {
    let mut expression = strip(expression);
    loop {
        expression = match expression {
            Expression::StaticMemberExpression(member) => strip(&member.object),
            Expression::ComputedMemberExpression(member) => strip(&member.object),
            Expression::PrivateFieldExpression(member) => strip(&member.object),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => strip(&member.object),
                ChainElement::ComputedMemberExpression(member) => strip(&member.object),
                ChainElement::PrivateFieldExpression(member) => strip(&member.object),
                _ => return None,
            },
            Expression::Identifier(identifier) => return Some(identifier),
            _ => return None,
        };
    }
}

impl Walk<'_> {
    fn from(&self) -> FnId {
        *self.stack.last().expect("module")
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

    /// Marks `expression`'s member chains as only read where they end.
    fn mark_pure(&mut self, expression: &Expression<'_>) {
        match strip(expression) {
            Expression::StaticMemberExpression(member) => {
                self.pure.insert(member.node_id());
            }
            Expression::ComputedMemberExpression(member) => {
                self.pure.insert(member.node_id());
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => {
                    self.pure.insert(member.node_id());
                }
                ChainElement::ComputedMemberExpression(member) => {
                    self.pure.insert(member.node_id());
                }
                _ => {}
            },
            Expression::LogicalExpression(logical) => {
                self.mark_pure(&logical.left);
                self.mark_pure(&logical.right);
            }
            Expression::ConditionalExpression(conditional) => {
                self.mark_pure(&conditional.consequent);
                self.mark_pure(&conditional.alternate);
            }
            Expression::SequenceExpression(sequence) => {
                for expression in &sequence.expressions {
                    self.mark_pure(expression);
                }
            }
            _ => {}
        }
    }

    /// Classifies the root of the member chain `node` heads, by where its value ends.
    fn member(&mut self, node: NodeId, object: &Expression<'_>) {
        let Some(root) = member_root(object) else {
            return;
        };
        let write = root.reference_id.get().is_some_and(|reference| {
            self.scoping
                .get_reference(reference)
                .flags()
                .is_member_write_target()
        });
        let kind = if write {
            UseKind::Member { write: true }
        } else if self.pure.contains(&node) {
            UseKind::Member { write: false }
        } else {
            UseKind::MemberEscape
        };
        self.classify_reference(root, kind, None);
    }

    fn uncertain(&mut self, visit: impl FnOnce(&mut Self)) {
        self.flow.uncertain += 1;
        visit(self);
        self.flow.uncertain -= 1;
    }

    fn enter_frame(&mut self, id: FnId) {
        self.stack.push(id);
        self.flows.push(std::mem::take(&mut self.flow));
    }

    fn leave_frame(&mut self) {
        if let Some(id) = self.stack.pop() {
            self.ends[id.index()] = self.functions.len() as u32;
        }
        self.flow = self.flows.pop().unwrap_or_default();
    }

    fn enter_function(
        &mut self,
        node: NodeId,
        span: Span,
        own: Option<Pending>,
        deferred: bool,
        hoisted: bool,
    ) {
        let id = FnId(self.functions.len() as u32);
        self.functions.push(FnInfo {
            kind: FunctionKind::Function,
            node: Some(node),
            span,
            parent: Some(self.from()),
            escape: None,
            rendered: Rendered::Unused,
            deferred,
            hoisted,
        });
        let pending = if self.pending.is_empty() {
            None
        } else {
            self.pending.remove(&node)
        };
        self.roles.resize(id.index(), [None, None]);
        self.roles.push([pending, own]);
        self.ends.push(0);
        self.by_node.insert(node, id);
        self.enter_frame(id);
    }

    fn record_call(
        &mut self,
        node: NodeId,
        span: Span,
        callee: &Expression<'_>,
        arguments: &[Argument<'_>],
        plain: bool,
        certain: bool,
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
                            self.host.resolves(&import.source),
                        ),
                        _ => Callee::Other,
                    },
                    None => {
                        if let Some(root) = member_root(&member.object) {
                            self.classify_reference(root, UseKind::MethodCall, None);
                        }
                        Callee::Other
                    }
                }
            }
            member @ (Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_)) => {
                if let Some(root) = member_root(member) {
                    self.classify_reference(root, UseKind::MethodCall, None);
                }
                Callee::Other
            }
            _ => Callee::Other,
        };
        if let Some(node) = function_node(callee) {
            self.pending.insert(node, Pending::Callee { call: index });
        }
        let spread = arguments
            .iter()
            .position(|argument| matches!(argument, Argument::SpreadElement(_)));
        let value_first = arguments.first().is_none_or(|argument| {
            argument
                .as_expression()
                .is_some_and(|argument| not_a_function(argument))
        });
        self.calls.push(CallRecord {
            node,
            span,
            from: self.from(),
            callee: callee_kind,
            arguments: arguments.len(),
            spread,
            plain,
            certain: certain && self.flow.certain(),
            value_first,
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
        // Any `eval` may be the intrinsic (a parameter or a local can hold it): direct eval.
        if let Expression::Identifier(callee) = strip(&call.callee)
            && callee.name == "eval"
        {
            self.eval = true;
        }
        self.record_call(
            call.node_id(),
            call.span,
            &call.callee,
            &call.arguments,
            false,
            true,
        );
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        // `new` throws on an arrow, a method, an async function or a generator.
        self.record_call(
            new.node_id(),
            new.span,
            &new.callee,
            &new.arguments,
            true,
            false,
        );
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.record_call(tagged.node_id(), tagged.span, &tagged.tag, &[], true, true);
        let outer = self.tagged_quasi.replace(tagged.quasi.node_id());
        walk::walk_tagged_template_expression(self, tagged);
        self.tagged_quasi = outer;
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        // A part is converted to a string: its own `toString` runs (not a read).
        walk::walk_template_literal(self, template);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        self.eval = true;
        walk::walk_with_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let at = Declarator {
            end: declarator.span.end,
            function: self.from(),
            certain: self.flow.certain() && self.flow.switches == 0,
            tried: self.flow.tries > 0,
        };
        for id in declarator.id.get_binding_identifiers() {
            if let Some(symbol) = id.symbol_id.get() {
                self.declarators.insert(symbol, at);
            }
        }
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
        // `+`, `-` and `~` convert their operand (its `valueOf` runs); `delete` writes.
        if matches!(
            unary.operator,
            UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
        ) {
            self.mark_pure(&unary.argument);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        // Only strict equality, and loose equality against `null`, run none of an operand's
        // code; every other operator converts its operands, and `instanceof` calls the right
        // operand's `@@hasInstance` with the left.
        let null =
            |expression: &Expression<'_>| matches!(strip(expression), Expression::NullLiteral(_));
        match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => {
                self.mark_pure(&binary.left);
                self.mark_pure(&binary.right);
            }
            BinaryOperator::Equality | BinaryOperator::Inequality
                if null(&binary.left) || null(&binary.right) =>
            {
                self.mark_pure(&binary.left);
                self.mark_pure(&binary.right);
            }
            BinaryOperator::Instanceof => {
                if self
                    .classify(&binary.right, UseKind::MethodCall, None)
                    .is_none()
                    && let Some(root) = member_root(&binary.right)
                {
                    self.classify_reference(root, UseKind::MethodCall, None);
                }
            }
            _ => {}
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        self.mark_pure(&statement.expression);
        walk::walk_expression_statement(self, statement);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.member(member.node_id(), &member.object);
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        // The key is converted to a property key: its own `toString` runs (not a read).
        self.member(member.node_id(), &member.object);
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_private_field_expression(&mut self, member: &PrivateFieldExpression<'a>) {
        self.member(member.node_id(), &member.object);
        walk::walk_private_field_expression(self, member);
    }

    // ---- Control flow: what makes a site uncertain ------------------------------------------

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.mark_pure(&statement.test);
        self.visit_expression(&statement.test);
        self.uncertain(|walk| {
            walk.visit_statement(&statement.consequent);
            if let Some(alternate) = &statement.alternate {
                walk.visit_statement(alternate);
            }
        });
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.mark_pure(&conditional.test);
        self.visit_expression(&conditional.test);
        self.uncertain(|walk| {
            walk.visit_expression(&conditional.consequent);
            walk.visit_expression(&conditional.alternate);
        });
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        self.visit_expression(&logical.left);
        self.uncertain(|walk| walk.visit_expression(&logical.right));
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if assignment.operator.is_logical() {
            self.uncertain(|walk| walk::walk_assignment_expression(walk, assignment));
        } else {
            walk::walk_assignment_expression(self, assignment);
        }
    }

    fn visit_chain_expression(&mut self, chain: &ChainExpression<'a>) {
        self.uncertain(|walk| walk::walk_chain_expression(walk, chain));
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.mark_pure(&statement.test);
        self.uncertain(|walk| walk::walk_while_statement(walk, statement));
        // Only a jump leaves an endless loop, and any jump makes what follows uncertain.
        if endless(Some(&statement.test)) {
            self.flow.jumped = true;
        }
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.mark_pure(&statement.test);
        self.uncertain(|walk| walk::walk_do_while_statement(walk, statement));
        if endless(Some(&statement.test)) {
            self.flow.jumped = true;
        }
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if let Some(test) = &statement.test {
            self.mark_pure(test);
        }
        self.uncertain(|walk| walk::walk_for_statement(walk, statement));
        if endless(statement.test.as_ref()) {
            self.flow.jumped = true;
        }
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        self.uncertain(|walk| walk::walk_for_in_statement(walk, statement));
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.uncertain(|walk| walk::walk_for_of_statement(walk, statement));
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.mark_pure(&statement.discriminant);
        for case in &statement.cases {
            if let Some(test) = &case.test {
                self.mark_pure(test);
            }
        }
        self.flow.switches += 1;
        self.uncertain(|walk| walk::walk_switch_statement(walk, statement));
        self.flow.switches -= 1;
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        // A statement in the block may throw and resume after it: its declarators may not run.
        self.flow.tries += 1;
        self.visit_block_statement(&statement.block);
        self.flow.tries -= 1;
        if let Some(handler) = &statement.handler {
            self.visit_catch_clause(handler);
        }
        if let Some(finalizer) = &statement.finalizer {
            self.visit_block_statement(finalizer);
        }
    }

    fn visit_catch_clause(&mut self, clause: &CatchClause<'a>) {
        self.uncertain(|walk| walk::walk_catch_clause(walk, clause));
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        self.uncertain(|walk| walk::walk_formal_parameters(walk, parameters));
    }

    fn visit_assignment_pattern(&mut self, pattern: &AssignmentPattern<'a>) {
        self.visit_binding_pattern(&pattern.left);
        self.uncertain(|walk| walk.visit_expression(&pattern.right));
    }

    fn visit_assignment_target_with_default(&mut self, target: &AssignmentTargetWithDefault<'a>) {
        self.uncertain(|walk| walk::walk_assignment_target_with_default(walk, target));
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        target: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.uncertain(|walk| walk::walk_assignment_target_property_identifier(walk, target));
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.uncertain(|walk| walk::walk_jsx_element(walk, element));
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.uncertain(|walk| walk::walk_jsx_fragment(walk, fragment));
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        walk::walk_return_statement(self, statement);
        self.flow.jumped = true;
    }

    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        walk::walk_throw_statement(self, statement);
        self.flow.jumped = true;
    }

    fn visit_break_statement(&mut self, statement: &BreakStatement<'a>) {
        walk::walk_break_statement(self, statement);
        self.flow.jumped = true;
    }

    fn visit_continue_statement(&mut self, statement: &ContinueStatement<'a>) {
        walk::walk_continue_statement(self, statement);
        self.flow.jumped = true;
    }

    // ---- Exports, JSX, functions, classes -----------------------------------------------------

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
                // Solid's compiler (`solid_plan::is_component_tag`) renders a component only
                // for an ASCII capital, `_` or `$` initial; it emits any other tag as an element.
                let component = identifier.name.starts_with(|first: char| {
                    first.is_ascii_uppercase() || first == '_' || first == '$'
                });
                let used = self.classify_reference(identifier, UseKind::Tag { component }, None);
                tag = used.filter(|_| component);
            }
            JSXElementName::MemberExpression(member) => {
                let mut object = &member.object;
                while let JSXMemberExpressionObject::MemberExpression(inner) = object {
                    object = &inner.object;
                }
                if let JSXMemberExpressionObject::IdentifierReference(identifier) = object {
                    self.classify_reference(identifier, UseKind::MemberEscape, None);
                }
            }
            _ => {}
        }
        // `<Dynamic component={X}>` renders X only when nothing else can set `component`: a
        // spread or a second `component` attribute may replace it.
        let components = element
            .attributes
            .iter()
            .filter(|attribute| {
                matches!(attribute, JSXAttributeItem::Attribute(attribute)
                    if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "component"))
            })
            .count();
        let spread = element
            .attributes
            .iter()
            .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)));
        let effective = components == 1 && !spread;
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
                && effective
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
        // inside: either way the name holds this function, when the binding is plain.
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
            function.is_declaration(),
        );
        if function.body.is_none() {
            self.bodiless.insert(self.from());
            self.bodiless_nodes.insert(function.node_id());
        }
        walk::walk_function(self, function, flags);
        self.leave_frame();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter_function(arrow.node_id(), arrow.span, None, arrow.r#async, false);
        walk::walk_arrow_function_expression(self, arrow);
        self.leave_frame();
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
            hoisted: false,
        });
        self.roles.resize(id.index() + 1, [None, None]);
        self.ends.push(0);
        self.enter_frame(id);
        walk::walk_class(self, class);
        self.leave_frame();
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        self.pend(&property.value, Pending::Member);
        walk::walk_object_property(self, property);
    }
}

/// Every alias's end of chain, in one pass with memoization: each symbol is walked once.
fn canonical_table(aliases: &FxHashMap<SymbolId, SymbolId>) -> FxHashMap<SymbolId, SymbolId> {
    let mut table: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
    let mut path: Vec<SymbolId> = Vec::new();
    let mut on_path: FxHashSet<SymbolId> = FxHashSet::default();
    for &start in aliases.keys() {
        if table.contains_key(&start) {
            continue;
        }
        let mut current = start;
        path.push(start);
        on_path.insert(start);
        let end = loop {
            let Some(&next) = aliases.get(&current) else {
                break current;
            };
            if let Some(&known) = table.get(&next) {
                break known;
            }
            // A cycle (`const a = b, b = a`: a TDZ error at run time): stop where it closes.
            if !on_path.insert(next) {
                break current;
            }
            path.push(next);
            current = next;
        };
        for step in path.drain(..) {
            on_path.remove(&step);
            table.insert(step, end);
        }
    }
    table
}

impl Walk<'_> {
    fn finish(mut self) -> Calls {
        let imports = self.imports;
        let host = self.host;
        let sloppy = !self
            .scoping
            .scope_flags(self.scoping.root_scope_id())
            .is_strict_mode();
        let opaque = self.eval || sloppy;
        let proven = |specifier: &str| !opaque && host.resolves(specifier);
        self.roles.resize(self.functions.len(), [None, None]);
        let scoping = self.scoping;
        let declarators = &self.declarators;
        let bodiless_nodes = &self.bodiless_nodes;

        // Plain bindings (see the module documentation).
        let script = self.script;
        let root = scoping.root_scope_id();
        let plain = |symbol: SymbolId| -> bool {
            let flags = scoping.symbol_flags(symbol);
            if script && scoping.symbol_scope_id(symbol) == root && !flags.is_const_variable() {
                return false;
            }
            let declared = if flags.is_function() {
                scoping
                    .scope_flags(scoping.symbol_scope_id(symbol))
                    .is_var()
            } else {
                declarators.contains_key(&symbol)
            };
            declared
                && scoping
                    .symbol_declarations(symbol)
                    .filter(|node| !bodiless_nodes.contains(node))
                    .count()
                    <= 1
                && !scoping
                    .get_resolved_references(symbol)
                    .any(|reference| reference.is_write())
        };

        // Ancestry in constant time: pre-order ids, each function's descendants up to its end,
        // and each function's children in id order (a counting sort).
        let functions_ref = &self.functions;
        self.ends[0] = functions_ref.len() as u32;
        let ends = &self.ends;
        let mut children_at = vec![0u32; functions_ref.len() + 1];
        for function in functions_ref {
            if let Some(parent) = function.parent {
                children_at[parent.index() + 1] += 1;
            }
        }
        for index in 0..functions_ref.len() {
            children_at[index + 1] += children_at[index];
        }
        let mut children = vec![FnId::MODULE; functions_ref.len().saturating_sub(1)];
        let mut fill = children_at.clone();
        for (index, function) in functions_ref.iter().enumerate() {
            if let Some(parent) = function.parent {
                children[fill[parent.index()] as usize] = FnId(index as u32);
                fill[parent.index()] += 1;
            }
        }

        // Whether `symbol` holds its value at `offset` in `from`: a declarator's binding only
        // after the declarator has run, which source order proves when the code is in the
        // declarator's function after it, or in a function expression created after it there.
        let ready = |symbol: SymbolId, from: FnId, offset: u32| -> bool {
            if scoping.symbol_flags(symbol).is_function() {
                return true;
            }
            let Some(at) = declarators.get(&symbol) else {
                return true;
            };
            if !at.certain || offset < at.end {
                return false;
            }
            if at.tried
                && scoping
                    .symbol_flags(symbol)
                    .contains(SymbolFlags::FunctionScopedVariable)
            {
                return false;
            }
            if from == at.function {
                return true;
            }
            if from < at.function || from.0 >= ends[at.function.index()] {
                return false;
            }
            // The child of the declarator's function that holds `from`.
            let own = &children[children_at[at.function.index()] as usize
                ..children_at[at.function.index() + 1] as usize];
            let child = own[own.partition_point(|&child| child <= from) - 1];
            let function = &functions_ref[child.index()];
            !(function.hoisted || function.span.start < at.end)
        };

        // Plain aliases (`const g = f`, `g` plain): `g` stands for `f`, unless `f` is a `var`
        // that may not hold its value yet where `g`'s initializer reads it (`var g = f; var f =
        // H;`: `g` holds `undefined`). A `let` or `const` read too early throws instead.
        let mut aliases = FxHashMap::default();
        for raw in &self.uses {
            if let UseKind::Alias(alias) = raw.used.kind
                && alias != raw.symbol
                && plain(alias)
                && (!scoping
                    .symbol_flags(raw.symbol)
                    .contains(SymbolFlags::FunctionScopedVariable)
                    || ready(raw.symbol, raw.used.from, raw.used.span.start))
            {
                aliases.insert(alias, raw.symbol);
            }
        }
        let canonical_of = canonical_table(&aliases);
        let canonical = |symbol: SymbolId| canonical_of.get(&symbol).copied().unwrap_or(symbol);

        // Primitive calls, by their callee's import.
        // Each with whether its import is proven Solid 2.0.4's.
        let solid = |symbol: SymbolId| -> Option<(SolidPrimitive, bool)> {
            let import = imports.get(symbol)?;
            (!import.is_namespace())
                .then(|| SolidPrimitive::exported(&import.source, &import.imported))
                .flatten()
                .map(|primitive| (primitive, proven(&import.source)))
        };
        let mut primitive_of: Vec<Option<(SolidPrimitive, bool)>> =
            Vec::with_capacity(self.calls.len());
        for record in &self.calls {
            let primitive = match (&record.callee, record.plain) {
                (Callee::Symbol(symbol), false) => solid(canonical(*symbol)),
                (Callee::Namespace(primitive, resolved), false) => {
                    primitive.map(|primitive| (primitive, *resolved && !opaque))
                }
                _ => None,
            };
            primitive_of.push(primitive);
        }
        let mut primitives: FxHashMap<NodeId, PrimitiveCall> = FxHashMap::default();
        for (index, record) in self.calls.iter().enumerate() {
            if let Some((primitive, proven)) = primitive_of[index] {
                primitives.insert(
                    record.node,
                    PrimitiveCall {
                        primitive,
                        proven,
                        span: record.span,
                        from: record.from,
                        arguments: record.arguments,
                        arity: record.spread.is_none().then_some(record.arguments),
                        callbacks: Vec::new(),
                        getter: None,
                        setter: None,
                        result: None,
                    },
                );
            }
        }
        let value_first: FxHashSet<NodeId> = self
            .calls
            .iter()
            .filter(|record| record.value_first)
            .map(|record| record.node)
            .collect();
        let mut setters: FxHashSet<SymbolId> = FxHashSet::default();
        for declared in &self.declared {
            let Some(call) = primitives.get_mut(&declared.call) else {
                continue;
            };
            let plain = |symbol: Option<SymbolId>| symbol.filter(|&symbol| plain(symbol));
            if call.primitive.returns_tuple() {
                call.getter = plain(declared.first);
                call.setter = plain(declared.second);
                if call.proven
                    && call
                        .primitive
                        .setter_runs_now(value_first.contains(&declared.call))
                {
                    setters.extend(call.setter);
                }
            } else {
                call.result = plain(declared.whole);
            }
        }
        // What runs a function given as argument `index` (as written) of recorded call `call`.
        let runner = |call: u32, index: usize| -> Option<Role> {
            let record = &self.calls[call as usize];
            if record.spread.is_some_and(|spread| index >= spread) {
                return None;
            }
            if let Some((primitive, proven)) = primitive_of[call as usize] {
                return proven.then(|| primitive.role(index)).flatten();
            }
            match (&record.callee, record.plain, index) {
                (Callee::Symbol(symbol), false, 0) if setters.contains(&canonical(*symbol)) => {
                    Some(Role::Setter)
                }
                _ => None,
            }
        };
        // Whether the callee of `call` holds its value where the call runs.
        let callee_ready = |record: &CallRecord| match record.callee {
            Callee::Symbol(symbol) => ready(symbol, record.from, record.span.start),
            _ => true,
        };
        let dynamic = |tag: SymbolId| {
            proven("@solidjs/web")
                && imports.get(canonical(tag)).is_some_and(|import| {
                    import.imported == "Dynamic" && import.source == "@solidjs/web"
                })
        };

        // The functions each binding holds.
        let mut functions = self.functions.clone();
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
                        if plain(symbol) {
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
                            certain: record.certain,
                        });
                    }
                    Pending::Argument { call, index } => match runner(call, index) {
                        Some(role) => {
                            let record = &self.calls[call as usize];
                            sites.push(Site {
                                from: record.from,
                                to: id,
                                span: functions[id.index()].span,
                                kind: SiteKind::Callback(role),
                                certain: record.certain && callee_ready(record),
                            });
                            callbacks.push((id, role, record.node, index));
                            if role == Role::Render {
                                functions[id.index()].rendered = Rendered::Written;
                            }
                        }
                        None => escape(&mut functions, id, Escape::Passed),
                    },
                    Pending::Exported => escape(&mut functions, id, Escape::Exported),
                    Pending::Member => escape(&mut functions, id, Escape::Member),
                    Pending::Jsx => escape(&mut functions, id, Escape::Jsx),
                }
            }
        }

        // Every use of a binding that holds a function: a site, or an escape.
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
                        certain: record.certain && ready(raw.symbol, used.from, record.span.start),
                    });
                }
                UseKind::Alias(alias) => {
                    if aliases.get(&alias) != Some(&raw.symbol) {
                        escape(&mut functions, id, Escape::Reassigned);
                    }
                }
                UseKind::Tag { component: true } if host.solid_jsx => {
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: used.span,
                        kind: SiteKind::Callback(Role::Render),
                        certain: false,
                    });
                    functions[id.index()].rendered = Rendered::Written;
                }
                UseKind::Tag { .. } => escape(&mut functions, id, Escape::Jsx),
                UseKind::Argument { call, index } => {
                    let link = raw.link.expect("recorded");
                    match runner(link, index) {
                        Some(role) => {
                            let record = &self.calls[link as usize];
                            sites.push(Site {
                                from: used.from,
                                to: id,
                                span: used.span,
                                kind: SiteKind::Callback(role),
                                certain: record.certain
                                    && callee_ready(record)
                                    && ready(raw.symbol, used.from, record.span.start),
                            });
                            callbacks.push((id, role, call, index));
                            if role == Role::Render {
                                functions[id.index()].rendered = Rendered::Written;
                            }
                        }
                        None => escape(&mut functions, id, Escape::Passed),
                    }
                }
                UseKind::JsxAttribute { dynamic: true }
                    if host.solid_jsx
                        && raw
                            .link
                            .is_some_and(|tag| dynamic(self.dynamic_tags[tag as usize])) =>
                {
                    sites.push(Site {
                        from: used.from,
                        to: id,
                        span: used.span,
                        kind: SiteKind::Callback(Role::Render),
                        certain: false,
                    });
                    functions[id.index()].rendered = Rendered::Written;
                }
                UseKind::JsxAttribute { .. } => escape(&mut functions, id, Escape::Jsx),
                UseKind::Typeof => {}
                UseKind::Write => escape(&mut functions, id, Escape::Reassigned),
                UseKind::Export => escape(&mut functions, id, Escape::Exported),
                UseKind::Member { .. } | UseKind::MemberEscape | UseKind::MethodCall => {
                    escape(&mut functions, id, Escape::Member);
                }
                UseKind::Other => escape(&mut functions, id, Escape::Other),
            }
        }
        if opaque {
            for function in functions.iter_mut().skip(1) {
                function.escape.get_or_insert(Escape::Eval);
            }
        }

        // Rendered: unknown in an opaque module; a render site; else escaping; else called; else
        // unused.
        let mut called = vec![false; functions.len()];
        for site in &sites {
            called[site.to.index()] = true;
        }
        for (index, function) in functions.iter_mut().enumerate() {
            if function.kind != FunctionKind::Function {
                continue;
            }
            if opaque {
                function.rendered = Rendered::Unknown;
                continue;
            }
            if function.rendered == Rendered::Written {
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

        // Sites by target and by source: counting sorts, linear.
        let count = functions.len();
        let mut sites_at = vec![0u32; count + 1];
        for site in &sites {
            sites_at[site.to.index() + 1] += 1;
        }
        for index in 0..count {
            sites_at[index + 1] += sites_at[index];
        }
        let mut fill = sites_at.clone();
        let mut by_target: Vec<Option<Site>> = vec![None; sites.len()];
        for site in sites {
            let slot = &mut fill[site.to.index()];
            by_target[*slot as usize] = Some(site);
            *slot += 1;
        }
        let sites: Vec<Site> = by_target.into_iter().flatten().collect();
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

        // The innermost function from each offset on: a sweep over the spans by start (outer
        // first), popping each function where it ends.
        let mut order: Vec<FnId> = (1..functions.len() as u32).map(FnId).collect();
        order.sort_unstable_by_key(|id| {
            let span = functions[id.index()].span;
            (span.start, std::cmp::Reverse(span.end), *id)
        });
        let mut bounds = vec![(0, FnId::MODULE)];
        let mut open = vec![FnId::MODULE];
        let close = |open: &mut Vec<FnId>, bounds: &mut Vec<(u32, FnId)>, before: u32| {
            while open.len() > 1 {
                let top = functions[open[open.len() - 1].index()].span.end;
                if top > before {
                    break;
                }
                open.pop();
                bounds.push((top, open[open.len() - 1]));
            }
        };
        for id in order {
            let start = functions[id.index()].span.start;
            close(&mut open, &mut bounds, start);
            open.push(id);
            bounds.push((start, id));
        }
        close(&mut open, &mut bounds, u32::MAX);

        Calls {
            functions,
            by_node: self.by_node,
            sites,
            sites_at,
            out,
            out_at,
            bindings,
            aliases,
            canonical: canonical_of,
            uses,
            uses_at,
            primitives,
            callbacks: callbacks
                .into_iter()
                .map(|(function, role, call, _)| (function, role, call))
                .collect(),
            opaque,
            bounds,
        }
    }
}
