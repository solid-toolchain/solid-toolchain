//! Solid 2.0.4's runtime hooks: what a module's own code may install that runs inside Solid's
//! reads, writes, warnings or compute calls (review B2, B3 of lane B, and its re-review).
//!
//! # The hooks
//!
//! Read off the exports of `solid-js` 2.0.4 (`dist/solid.dev.js`, `internal.js`,
//! `attribution.js`, `refresh.dev.js`), `@solidjs/signals` 2.0.4 (`dist/dev.js`, its
//! `attribution` entry) and `@solidjs/web` 2.0.4 (`dist/web.dev.js`). Among them, each of these
//! installs code Solid runs synchronously where the facts assume it runs none:
//!
//! - **a diagnostics listener**: `OBSERVE` (`OBSERVE.diagnostics.subscribe`/`capture`: called
//!   inside a development warning, a store write outside its setter among them, and may throw),
//!   `setConsoleFooter` (its callback formats every warning), `DEV` (`DEV.hooks`: `onRead` runs
//!   at every read), `configureClientErrors`;
//! - **a read or write hook**: `setReadWatch` (every read), `setWriteHook` (every write, before
//!   Solid's owned-scope guard), `setSwapHook`, `setSnapshotCapture`, `verdict`,
//!   `strictReadTracked`;
//! - **a compute bridge**: `enableExternalSource` (every computation's compute runs through the
//!   source's `track`, which may return without calling it), `createReaction`;
//! - **a flag Solid's guards read**: `runRefCallback` (the owned-scope guard stands down),
//!   `setSignalIdentities`, `resetErrorHalt`, `enforceLoadingBoundary`, `sharedConfig`,
//!   `ROOT_ERROR_HOOK`, the hydration and snapshot switches;
//! - **the attribution entries** (`solid-js/attribution`, `@solidjs/signals/attribution`), the
//!   internals (`solid-js/internal`) and the refresh runtime's configuration
//!   (`configureRefresh`).
//!
//! The list is closed by inversion: what counts as inert is [`INERT`], the public primitives,
//! control flow and the compiler's runtime helpers, each read in the dist to install nothing
//! of the above; any other export (one added later included) counts as a hook.
//!
//! # Premises ([`Premise`])
//!
//! A hook matters to a fact only through the premise it breaks, read in Solid 2.0.4's
//! `@solidjs/signals` `dist/dev-shared.js` and `dist/dev.js` and run by the twins
//! (`crates/solid_equiv/tests/instrumentation.rs`, with `runner/dev_server.cjs`'s preludes):
//!
//! - [`Premise::Write`], every compute function runs as written and Solid's owned-scope guard
//!   sees each write (`setSignal`, `storeSetter`): broken by an external source (`wireExternalSource`
//!   replaces the compute with the source's `track`, which may never call it: the twin's write
//!   never runs), a write hook (`setWriteHook`: runs before the guard, and is handed the node), a
//!   flag the guard reads (`runRefCallback`, the internals), and a diagnostics listener that may
//!   throw (`emitDiagnostic` calls every `OBSERVE.diagnostics` listener with no `try`: the
//!   twin's listener error leaves the setter in place of Solid's, and a diagnostic emitted
//!   before the write would leave the compute function there);
//! - [`Premise::Warn`], a development warning runs no code that may throw (a store write outside
//!   its setter warns and completes): broken by a diagnostics listener or a console footer that
//!   may throw (the twin's store write throws the listener's error), by a `console.warn` the
//!   program replaces (the warning calls it: [`pollutes`] names `console`), and by every hook a
//!   proof of completion may meet on its way (an external source's factory runs at each
//!   computation's creation, a write hook at each setter call);
//! - [`Premise::Read`], a read runs no code: broken by a read watch (`setReadWatch` sets
//!   `DEV.hooks.onRead`, which Solid calls at every read) and the development hooks (`DEV`).
//!
//! What no premise depends on: an `OBSERVE.records` listener (`recordsChannel().emit` calls each
//! in a `try` and logs what it throws: the twin's throwing listener changes nothing), and
//! `OBSERVE.ownerPath`, `OBSERVE.isExcluded` (queries). A module that names `OBSERVE` only as
//! `OBSERVE.records.…`, `OBSERVE.ownerPath` or `OBSERVE.isExcluded` breaks none
//! ([`Premises::NONE`]); `setReadWatch` breaks [`Premise::Read`] alone; every other hook, and
//! every route that may reach any (a namespace used dynamically, a whole re-export, a load), all
//! three ([`Premises::ALL`]).
//!
//! What a development server injects is no module of the program's own code: the project host
//! models it (`solid_project::instrumentation`), from these packages' fixed sources.
//!
//! # Reaching one ([`reaches`])
//!
//! A module may reach a hook by its own code where it:
//! - imports, or re-exports (`export { x } from`), a name of a Solid module ([`solid_module`])
//!   that is not [`INERT`], or imports from a Solid subpath that is not one of the three
//!   runtime entries (`solid-js/attribution`, `solid-js/internal`, …: [`subpath`]);
//! - re-exports a Solid module whole (`export * from "solid-js"`, `export * as S`): it is a
//!   facade any importer may reach every export through;
//! - binds a Solid namespace (`import * as S`) used other than as `S.name` for an [`INERT`]
//!   name (a computed member, the object passed on);
//! - loads a module dynamically: `import()`, a global `require`, `import x = require(…)`;
//! - names the record Solid's copies share on the global object (`Solid$$`).
//!
//! What another module installs is not seen here: the project host's
//! [`RenderConfig::uninstrumented`](crate::host::RenderConfig::uninstrumented) attests it.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;

/// A premise of Solid 2.0.4's runtime a fact reads ([module documentation](self), "Premises").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Premise {
    /// Every compute function runs as written, and the owned-scope guard sees each write.
    Write,
    /// A development warning runs no code that may throw.
    Warn,
    /// A read of a signal or a store runs no code.
    Read,
}

/// A set of [`Premise`]s: the ones a module's hooks may break.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Premises(u8);

impl Premises {
    pub const NONE: Premises = Premises(0);
    pub const ALL: Premises = Premises(0b111);
    pub const READ: Premises = Premises(Premises::bit(Premise::Read));

    const fn bit(premise: Premise) -> u8 {
        match premise {
            Premise::Write => 1,
            Premise::Warn => 2,
            Premise::Read => 4,
        }
    }

    /// Whether `premise` is one of them.
    pub fn breaks(self, premise: Premise) -> bool {
        self.0 & Self::bit(premise) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The premises of `self` and of `other`.
    pub fn with(self, other: Premises) -> Premises {
        Premises(self.0 | other.0)
    }

    /// The bits, for a host's store.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// The set of `bits` ([`Premises::bits`]), `None` where they name no premise.
    pub fn from_bits(bits: u8) -> Option<Premises> {
        (bits & !Self::ALL.0 == 0).then_some(Premises(bits))
    }
}

/// What a hook exported under `name` breaks ([module documentation](self), "Premises"):
/// `setReadWatch` only [`Premise::Read`]; every other hook all three (`OBSERVE`'s own uses are
/// read where it is imported).
pub fn hook_premises(name: &str) -> Premises {
    if name == "setReadWatch" {
        Premises::READ
    } else {
        Premises::ALL
    }
}

/// The Solid 2.0.4 exports known to install no hook ([module documentation](self)): the
/// primitives, control flow, the store and owner helpers, and the runtime helpers Solid's
/// compiler emits (`@solidjs/web`'s `template`, `insert`, …). Sorted.
pub const INERT: &[&str] = &[
    "$PROXY",
    "$TRACK",
    "Dynamic",
    "Errored",
    "For",
    "Hydration",
    "Loading",
    "Match",
    "NoHydration",
    "NotReadyError",
    "Portal",
    "Repeat",
    "Reveal",
    "Show",
    "Switch",
    "TimeoutError",
    "action",
    "addEvent",
    "applyRef",
    "assign",
    "children",
    "className",
    "clientOnly",
    "createComponent",
    "createContext",
    "createDeferred",
    "createEffect",
    "createMemo",
    "createOptimistic",
    "createOptimisticStore",
    "createOwner",
    "createProjection",
    "createRenderEffect",
    "createRoot",
    "createSignal",
    "createStore",
    "createTrackedEffect",
    "createUniqueId",
    "deep",
    "delegateEvents",
    "dynamic",
    "dynamicProperty",
    "effect",
    "escape",
    "flatten",
    "flush",
    "from",
    "getFirstChild",
    "getNextChildId",
    "getNextElement",
    "getNextMarker",
    "getNextMatch",
    "getNextSibling",
    "getObserver",
    "getOwner",
    "getRequestEvent",
    "hydrate",
    "insert",
    "isDev",
    "isDisposed",
    "isEqual",
    "isPending",
    "isServer",
    "isWrappable",
    "latest",
    "lazy",
    "mapArray",
    "markRaw",
    "memo",
    "merge",
    "mergeProps",
    "omit",
    "onCleanup",
    "onSettled",
    "reconcile",
    "ref",
    "refresh",
    "render",
    "renderToStream",
    "renderToString",
    "repeat",
    "resolve",
    "runWithOwner",
    "setAttribute",
    "setAttributeNS",
    "setProperty",
    "setStatefulProperty",
    "setStyleProperty",
    "signalName",
    "snapshot",
    "splitProps",
    "spread",
    "ssr",
    "ssrAttribute",
    "ssrClassName",
    "ssrElement",
    "ssrHydrationKey",
    "ssrStyle",
    "ssrStyleProperty",
    "storeName",
    "style",
    "template",
    "trustedHTML",
    "until",
    "untrack",
    "useContext",
];

/// The hooks named in the [module documentation](self): what a facade may re-export under
/// its own module's name (`import { OBSERVE } from "./facade"`), matched by name from any
/// module by a reader that sees no facade (`solid_check`'s `CheckCx::reaches_instrumentation`).
pub const HOOKS: &[&str] = &[
    "DEV",
    "OBSERVE",
    "ROOT_ERROR_HOOK",
    "checkForeignOwnerless",
    "clearSnapshots",
    "configureClientErrors",
    "configureRefresh",
    "configureServerErrors",
    "createReaction",
    "enableExternalSource",
    "enableHydration",
    "enableServerComponentHydration",
    "enforceLoadingBoundary",
    "forgetThrownRead",
    "heldRead",
    "installHostTagging",
    "installHydrationRuntime",
    "installServerComponentHydration",
    "markSnapshotScope",
    "markTopLevelSnapshotScope",
    "releaseSnapshotScope",
    "resetErrorHalt",
    "runAsSolidCopy",
    "runRefCallback",
    "setConsoleFooter",
    "setContext",
    "setReadWatch",
    "setSignalIdentities",
    "setSnapshotCapture",
    "setSwapHook",
    "setTrustedTypesPolicy",
    "setWriteHook",
    "sharedConfig",
    "strictReadTracked",
    "trackFillReads",
    "useHead",
    "verdict",
    "withHydrationGate",
];

/// Whether `name` is one of [`INERT`].
pub fn inert(name: &str) -> bool {
    INERT.binary_search(&name).is_ok()
}

/// One of Solid's three runtime entries, or a name `crate::imports::is_solid_module` reads as
/// Solid's (`solid-js/web`, `solid-js/store`: no such entry in 2.0.4, so the import fails to
/// link and nothing runs).
pub fn solid_module(source: &str) -> bool {
    crate::imports::is_solid_module(source)
}

/// A subpath of Solid's runtime packages that is none of [`solid_module`]'s: an entry that may
/// install a hook when it loads (`solid-js/attribution`) or exports only internals.
pub fn subpath(source: &str) -> bool {
    !solid_module(source)
        && ["solid-js/", "@solidjs/signals/", "@solidjs/web/"]
            .iter()
            .any(|prefix| source.starts_with(prefix))
}

/// Whether the module's own code may reach one of Solid's hooks ([module
/// documentation](self), "Reaching one"). Linear in the module.
pub fn reaches(program: &Program<'_>, scoping: &Scoping, text: &str) -> bool {
    !reached(program, scoping, text).is_empty()
}

/// The premises the module's own code may break by a hook it reaches ([module
/// documentation](self), "Premises" and "Reaching one"). Linear in the module.
pub fn reached(program: &Program<'_>, scoping: &Scoping, text: &str) -> Premises {
    if text.contains("Solid$$") || scoping.root_unresolved_references().contains_key("require") {
        return Premises::ALL;
    }
    let mut walk = Reach::new(scoping);
    // Import declarations first: they are hoisted, and a namespace's member may be read above
    // its declaration.
    for statement in &program.body {
        if let Statement::ImportDeclaration(import) = statement {
            walk.import(import);
        }
    }
    walk.visit_program(program);
    walk.finish()
}

struct Reach<'s> {
    scoping: &'s Scoping,
    /// The Solid namespace imports (`import * as S from "solid-js"`).
    namespaces: rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
    /// The references to them read as `S.name` with `name` inert.
    member_uses: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    /// The bindings of Solid's `OBSERVE` imported by name.
    observe: rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
    /// The references to them read as `OBSERVE.records…`, `OBSERVE.ownerPath` or
    /// `OBSERVE.isExcluded` ([module documentation](self), "Premises").
    observe_uses: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    found: Premises,
}

impl<'s> Reach<'s> {
    fn new(scoping: &'s Scoping) -> Self {
        Reach {
            scoping,
            namespaces: rustc_hash::FxHashSet::default(),
            member_uses: rustc_hash::FxHashSet::default(),
            observe: rustc_hash::FxHashSet::default(),
            observe_uses: rustc_hash::FxHashSet::default(),
            found: Premises::NONE,
        }
    }

    fn found(&mut self, premises: Premises) {
        self.found = self.found.with(premises);
    }

    /// What the walk found, with the namespaces and `OBSERVE` bindings used otherwise.
    fn finish(&self) -> Premises {
        let escapes =
            |symbols: &rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
             uses: &rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>| {
                symbols.iter().any(|&symbol| {
                    self.scoping
                        .get_resolved_reference_ids(symbol)
                        .iter()
                        .any(|reference| !uses.contains(reference))
                })
            };
        if escapes(&self.namespaces, &self.member_uses)
            || escapes(&self.observe, &self.observe_uses)
        {
            Premises::ALL
        } else {
            self.found
        }
    }
}

impl Reach<'_> {
    fn import(&mut self, import: &ImportDeclaration<'_>) {
        let source = import.source.value.display().to_string();
        let source = source.as_str();
        if subpath(source) {
            self.found(Premises::ALL);
            return;
        }
        if !solid_module(source) || import.import_kind.is_type() {
            return;
        }
        for specifier in import.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    let name = specifier.imported.name();
                    if specifier.import_kind.is_type() || inert(&name) {
                    } else if name == "OBSERVE"
                        && let Some(symbol) = specifier.local.symbol_id.get()
                    {
                        self.observe.insert(symbol);
                    } else {
                        self.found(hook_premises(&name));
                    }
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => self.found(Premises::ALL),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                    if let Some(symbol) = namespace.local.symbol_id.get() {
                        self.namespaces.insert(symbol);
                    }
                }
            }
        }
    }
}

impl<'a> Visit<'a> for Reach<'_> {
    fn visit_import_declaration(&mut self, _: &ImportDeclaration<'a>) {}

    fn visit_export_from_declaration(&mut self, export: &ExportFromDeclaration<'a>) {
        let source = export.source.value.display().to_string();
        let source = source.as_str();
        if subpath(source) {
            self.found(Premises::ALL);
        } else if solid_module(source) && !export.export_kind.is_type() {
            for specifier in &export.specifiers {
                if !specifier.export_kind.is_type() && !inert(&specifier.local.name()) {
                    // A facade: its importers may use the hook any way.
                    self.found(Premises::ALL);
                }
            }
        }
    }

    fn visit_export_all_declaration(&mut self, export: &ExportAllDeclaration<'a>) {
        let source = export.source.value.display().to_string();
        let source = source.as_str();
        if (solid_module(source) || subpath(source)) && !export.export_kind.is_type() {
            self.found(Premises::ALL);
        }
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        self.found(Premises::ALL);
        walk::walk_import_expression(self, import);
    }

    fn visit_ts_import_equals_declaration(&mut self, _: &TSImportEqualsDeclaration<'a>) {
        self.found(Premises::ALL);
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        self.visit_member_expression_only(member);
        walk::walk_member_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.visit_call_only(call);
        walk::walk_call_expression(self, call);
    }
}

impl Reach<'_> {
    /// [`Reach`]'s reading of one call, its children left to the caller: `OBSERVE.records
    /// .subscribe(…)`, `OBSERVE.records.observed(…)`, `OBSERVE.ownerPath(…)` and
    /// `OBSERVE.isExcluded(…)` break no premise (a records listener runs in Solid's `try`).
    fn visit_call_only(&mut self, call: &CallExpression<'_>) {
        let Some(member) = call.callee.without_parentheses().as_member_expression() else {
            return;
        };
        let Some(name) = member.static_property_name() else {
            return;
        };
        let object = match (name.as_str(), member.object().without_parentheses()) {
            (Some("ownerPath" | "isExcluded"), object) => object,
            (Some("subscribe" | "observed"), Expression::StaticMemberExpression(records))
                if records.property.name == "records" =>
            {
                records.object.without_parentheses()
            }
            _ => return,
        };
        if let Expression::Identifier(object) = object
            && let Some(reference) = object.reference_id.get()
            && self
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_some_and(|symbol| self.observe.contains(&symbol))
        {
            self.observe_uses.insert(reference);
        }
    }

    /// [`Reach`]'s reading of one member expression, its children left to the caller.
    fn visit_member_expression_only(&mut self, member: &MemberExpression<'_>) {
        if let Expression::Identifier(object) = member.object()
            && let Some(reference) = object.reference_id.get()
            && self
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_some_and(|symbol| self.namespaces.contains(&symbol))
            && member
                .static_property_name()
                .and_then(|name| name.as_str())
                .is_some_and(inert)
        {
            self.member_uses.insert(reference);
        }
    }
}

/// What one module of a program does with Solid's hooks and with other modules, for a host's
/// proof over the whole program ([`RenderConfig::uninstrumented`](crate::host::RenderConfig::uninstrumented):
/// `solid_project::instrumentation`). The hook rules are [`reaches`]'s; what [`reaches`] counts
/// as a route because it cannot see the module loaded (`import()`, `require`) is here an edge
/// of the program when its specifier is a literal, which the host follows and reads in turn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routes {
    /// The premises a hook the module's own code may reach breaks: [`reached`]'s rules for
    /// imports, re-exports, namespaces and `Solid$$`, and a load of a Solid module or subpath
    /// whole (`import("solid-js")`, `require("solid-js")`, `import S = require("solid-js")`: the
    /// module object escapes, [`Premises::ALL`]).
    pub hook: Premises,
    /// The module loads code the host cannot follow, and what (the first found): `import(x)` or
    /// `require(x)` with a specifier that is no literal, `require` itself passed on or read
    /// (`require.context`, `require.resolve`), `import.meta.glob`, `import.meta.webpackContext`,
    /// `createRequire`, `module.require`, `eval` or `Function` with code that is no literal or
    /// that names a load.
    pub dynamic: Option<String>,
    /// The specifiers the module loads at run time, in source order: imports and re-exports
    /// not erased as types, `import("x")`, `require("x")`, `import x = require("x")`.
    pub loads: Vec<String>,
    /// The module may change a built-in Solid's runtime reads, and how (the first found): a
    /// built-in prototype ([`pollutes`]), or a global or a static of a built-in replaced.
    pub pollutes: Option<String>,
}

/// [`Routes`] of a module. Linear in the module.
pub fn routes(program: &Program<'_>, scoping: &Scoping, text: &str) -> Routes {
    let mut walk = Reach::new(scoping);
    if text.contains("Solid$$") {
        walk.found(Premises::ALL);
    }
    let mut loads = Loads {
        scoping,
        loads: Vec::new(),
        dynamic: None,
        hook: false,
        handled: rustc_hash::FxHashSet::default(),
    };
    if text.contains("createRequire") {
        loads.dynamic("createRequire");
    }
    for statement in &program.body {
        if let Statement::ImportDeclaration(import) = statement {
            walk.import(import);
            if !import.import_kind.is_type() {
                loads.loads.push(import.source.value.display().to_string());
            }
        }
    }
    routes_walk(&mut walk, &mut loads, program);
    let mut hook = walk.finish();
    if loads.hook {
        hook = Premises::ALL;
    }
    // A global `require`, `eval` or `Function` read other than as handled (passed on, a
    // member read, an alias).
    for (name, what) in [
        ("require", "require used other than as require(\"literal\")"),
        ("eval", "eval"),
        ("Function", "Function"),
    ] {
        if let Some(references) = scoping.root_unresolved_references().get(name)
            && references
                .iter()
                .any(|reference| !loads.handled.contains(reference))
        {
            loads.dynamic(what);
        }
    }
    Routes {
        hook,
        dynamic: loads.dynamic,
        loads: loads.loads,
        pollutes: pollutes(program, scoping),
    }
}

/// The built-in constructors whose prototype or statics Solid's runtime reads (a thenable's
/// `then`, an iterator, `Object.defineProperty`, `Promise.resolve`, `queueMicrotask`, …),
/// with the global object's names and the scheduling functions it calls, and `console`: Solid's
/// development warnings (a store written outside its setter, a write in an owned scope) call
/// `console.warn`/`console.error`, so a module replacing one with a function that throws stops
/// the run at the first warning (the Warn premise) or before a later write (the Write premise).
const BUILTINS: &[&str] = &[
    "Array",
    "AsyncFunction",
    "BigInt",
    "Boolean",
    "Error",
    "Function",
    "JSON",
    "Map",
    "MessageChannel",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "Reflect",
    "Set",
    "String",
    "Symbol",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "console",
    "queueMicrotask",
    "requestAnimationFrame",
    "setTimeout",
    "structuredClone",
];

/// The global object's names.
const GLOBAL_OBJECTS: &[&str] = &["globalThis", "window", "self", "global"];

/// Whether the module may change a built-in Solid's runtime reads (review 3 of lane B, B2 and
/// B3: an inherited `then` getter runs in Solid's thenable probe; an inherited `ownedWrite`
/// lifts its guard), and how. Read syntactically, conservatively:
///
/// - a `.prototype` of anything but a function or class the module declares, used other than
///   as the object of a member read that is not written (`Array.prototype.slice.call(x)`) or
///   as an operand of an equality: written (`Object.prototype.then = f`), deleted, aliased
///   (`const p = Object.prototype`), passed (`Object.defineProperty(Object.prototype, …)`);
/// - `__proto__` read or written as a member, `setPrototypeOf` named at all, and a
///   `getPrototypeOf(x)` call other than as an operand of an equality (or of another one);
/// - a write to a static of a built-in ([`BUILTINS`]: `Promise.resolve = f`), a computed member
///   of one, one of them passed or aliased other than called, constructed, compared or tested
///   (`instanceof`, `typeof`);
/// - the global object ([`GLOBAL_OBJECTS`]) used other than as the object of a member read or a
///   write to a name that is not a built-in's (`window.onerror = f`), or a built-in's global
///   name assigned (`queueMicrotask = f`).
pub fn pollutes(program: &Program<'_>, scoping: &Scoping) -> Option<String> {
    let mut walk = Pollution {
        scoping,
        safe: rustc_hash::FxHashSet::default(),
        targets: rustc_hash::FxHashSet::default(),
        found: None,
    };
    walk.visit_program(program);
    walk.found
}

struct Pollution<'s> {
    scoping: &'s Scoping,
    /// Spans of expressions read only (a prototype member read through, compared).
    safe: rustc_hash::FxHashSet<oxc_span::Span>,
    /// Spans of member expressions written, deleted or updated.
    targets: rustc_hash::FxHashSet<oxc_span::Span>,
    found: Option<String>,
}

impl Pollution<'_> {
    fn found(&mut self, what: &str) {
        self.found.get_or_insert_with(|| what.to_owned());
    }

    /// The global `name` this identifier reads (no binding of the module's), if one.
    fn global<'n>(&self, identifier: &'n IdentifierReference<'_>) -> Option<&'n str> {
        let reference = identifier.reference_id.get()?;
        self.scoping
            .get_reference(reference)
            .symbol_id()
            .is_none()
            .then_some(identifier.name.as_str())
    }

    /// Whether `identifier` names a function or class the module declares.
    fn declared(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| {
                let flags = self.scoping.symbol_flags(symbol);
                (flags.is_function() || flags.is_class()) && !flags.is_import()
            })
    }

    fn builtin(&self, expression: &Expression<'_>) -> bool {
        matches!(expression.without_parentheses(), Expression::Identifier(identifier)
            if self.global(identifier).is_some_and(|name| BUILTINS.contains(&name)))
    }

    fn global_object(&self, expression: &Expression<'_>) -> bool {
        matches!(expression.without_parentheses(), Expression::Identifier(identifier)
            if self.global(identifier).is_some_and(|name| GLOBAL_OBJECTS.contains(&name)))
    }

    /// Marks an operand of an equality, or a read through, as read only.
    fn read_only(&mut self, expression: &Expression<'_>) {
        let expression = expression.without_parentheses();
        self.safe.insert(expression.span());
        if let Expression::CallExpression(call) = expression
            && Self::prototype_query(&call.callee)
        {
            for argument in &call.arguments {
                if let Some(argument) = argument.as_expression() {
                    self.read_only(argument);
                }
            }
        }
    }

    /// `Object.getPrototypeOf`, `Reflect.getPrototypeOf`.
    fn prototype_query(callee: &Expression<'_>) -> bool {
        callee
            .without_parentheses()
            .as_member_expression()
            .and_then(MemberExpression::static_property_name)
            .is_some_and(|name| name == "getPrototypeOf")
    }

    /// Every member a (destructuring) target writes.
    fn destructured(&mut self, target: &AssignmentTarget<'_>) {
        struct Targets<'p, 's>(&'p mut Pollution<'s>);
        impl<'a> Visit<'a> for Targets<'_, '_> {
            fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
                self.0.target(target);
            }
        }
        Targets(self).visit_assignment_target(target);
    }

    fn target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let Some(member) = target.as_member_expression() {
            self.targets.insert(member.span());
        }
    }
}

impl<'a> Visit<'a> for Pollution<'_> {
    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.target(target);
            if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target
                && self
                    .global(identifier)
                    .is_some_and(|name| BUILTINS.contains(&name) || GLOBAL_OBJECTS.contains(&name))
            {
                self.found("a built-in's global name assigned");
            }
        } else {
            self.destructured(&assignment.left);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        if let Some(target) = statement.left.as_assignment_target() {
            self.destructured(target);
        }
        walk::walk_for_in_statement(self, statement);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if let Some(target) = statement.left.as_assignment_target() {
            self.destructured(target);
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.target(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        match unary.operator {
            oxc_syntax::operator::UnaryOperator::Delete => {
                if let Some(member) = unary.argument.without_parentheses().as_member_expression() {
                    self.targets.insert(member.span());
                }
            }
            oxc_syntax::operator::UnaryOperator::Typeof => {
                self.safe
                    .insert(unary.argument.without_parentheses().span());
            }
            _ => {}
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        use oxc_syntax::operator::BinaryOperator;
        if binary.operator.is_equality() {
            self.read_only(&binary.left);
            self.read_only(&binary.right);
        } else if binary.operator == BinaryOperator::Instanceof {
            self.safe.insert(binary.right.without_parentheses().span());
        }
        walk::walk_binary_expression(self, binary);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if Self::prototype_query(&call.callee) && !self.safe.contains(&call.span) {
            self.found("getPrototypeOf(…) used other than in a comparison");
        }
        // A built-in called (`Object.keys(x)`, `String(x)`): its callee is read.
        self.safe.insert(call.callee.without_parentheses().span());
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.safe.insert(new.callee.without_parentheses().span());
        walk::walk_new_expression(self, new);
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        let written = self.targets.contains(&member.span());
        let name: Option<String> = member
            .static_property_name()
            .and_then(|name| name.as_str().map(str::to_owned));
        if name.as_deref() == Some("__proto__") {
            self.found("__proto__ read or written");
        }
        if name.as_deref() == Some("setPrototypeOf") {
            self.found("setPrototypeOf");
        }
        let object = member.object().without_parentheses();
        // A read through its object: the object is read only (`Array.prototype.slice`).
        // A write through the global object to a name no built-in has (`window.onerror = f`):
        // the global object is read only.
        if !written
            || (self.global_object(object)
                && name
                    .as_deref()
                    .is_some_and(|name| !BUILTINS.contains(&name)))
        {
            self.safe.insert(object.span());
        }
        if self.builtin(object) {
            if written {
                self.found("a static of a built-in written");
            } else if name.is_none() {
                self.found("a computed member of a built-in");
            }
        }
        if self.global_object(object)
            && (name.is_none()
                || (written && name.as_deref().is_some_and(|name| BUILTINS.contains(&name))))
        {
            self.found("a built-in replaced on the global object");
        }
        if name.as_deref() == Some("prototype")
            && !self.safe.contains(&member.span())
            && !matches!(object, Expression::Identifier(identifier) if self.declared(identifier))
        {
            self.found("a prototype written, deleted, aliased or passed");
        }
        walk::walk_member_expression(self, member);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(name) = self.global(identifier)
            && (BUILTINS.contains(&name) || GLOBAL_OBJECTS.contains(&name))
            && !self.safe.contains(&identifier.span)
            && !["Boolean", "String", "Number", "BigInt"].contains(&name)
        {
            self.found("a built-in or the global object passed or aliased");
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        // An identifier target was read in `visit_assignment_expression`.
        if let Some(member) = target.as_member_expression() {
            self.visit_member_expression(member);
        } else if !matches!(
            target,
            SimpleAssignmentTarget::AssignmentTargetIdentifier(_)
        ) {
            walk::walk_simple_assignment_target(self, target);
        }
    }
}

/// Visits `program` with [`Reach`]'s visitor and [`Loads`]' at once.
fn routes_walk<'a>(walk: &mut Reach<'_>, loads: &mut Loads<'_>, program: &Program<'a>) {
    struct Both<'w, 'r, 'l> {
        walk: &'w mut Reach<'r>,
        loads: &'w mut Loads<'l>,
    }
    impl<'a> Visit<'a> for Both<'_, '_, '_> {
        fn visit_import_declaration(&mut self, _: &ImportDeclaration<'a>) {}

        fn visit_export_from_declaration(&mut self, export: &ExportFromDeclaration<'a>) {
            self.walk.visit_export_from_declaration(export);
            if !export.export_kind.is_type() {
                self.loads
                    .loads
                    .push(export.source.value.display().to_string());
            }
        }

        fn visit_export_all_declaration(&mut self, export: &ExportAllDeclaration<'a>) {
            self.walk.visit_export_all_declaration(export);
            if !export.export_kind.is_type() {
                self.loads
                    .loads
                    .push(export.source.value.display().to_string());
            }
        }

        fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
            match literal(&import.source) {
                Some(specifier) => self.loads.load(specifier),
                None => self.loads.dynamic("import() of no literal"),
            }
            walk::walk_import_expression(self, import);
        }

        fn visit_ts_import_equals_declaration(&mut self, import: &TSImportEqualsDeclaration<'a>) {
            if let TSModuleReference::ExternalModuleReference(reference) = &import.module_reference
                && !import.import_kind.is_type()
            {
                self.loads
                    .load(reference.expression.value.display().to_string());
            }
        }

        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            self.loads.call(&call.callee, &call.arguments);
            self.walk.visit_call_only(call);
            walk::walk_call_expression(self, call);
        }

        fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
            self.loads.call(&new.callee, &new.arguments);
            walk::walk_new_expression(self, new);
        }

        fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
            if let Expression::ImportMeta(_) = member.object()
                && member
                    .static_property_name()
                    .is_none_or(|name| name == "glob" || name == "webpackContext")
            {
                self.loads.dynamic("import.meta.glob");
            }
            if let Expression::Identifier(object) = member.object()
                && object.name == "module"
                && member
                    .static_property_name()
                    .is_none_or(|name| name == "require")
                && self.loads.global(object)
            {
                self.loads.dynamic("module.require");
            }
            if let Expression::Identifier(object) = member.object()
                && object.name == "Function"
                && member
                    .static_property_name()
                    .is_some_and(|name| name == "prototype")
                && let Some(reference) = object.reference_id.get()
            {
                // `Function.prototype`: no code compiled.
                self.loads.handled.insert(reference);
            }
            self.walk.visit_member_expression_only(member);
            walk::walk_member_expression(self, member);
        }

        fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
            // `x instanceof Function`: no code compiled.
            if binary.operator == oxc_syntax::operator::BinaryOperator::Instanceof
                && let Expression::Identifier(right) = &binary.right
                && right.name == "Function"
                && let Some(reference) = right.reference_id.get()
            {
                self.loads.handled.insert(reference);
            }
            walk::walk_binary_expression(self, binary);
        }
    }
    let mut both = Both { walk, loads };
    both.visit_program(program);
}

/// The module loads [`routes`] collects.
struct Loads<'s> {
    scoping: &'s Scoping,
    loads: Vec<String>,
    dynamic: Option<String>,
    hook: bool,
    /// The references to a global `require`, `eval` or `Function` read as a load or a literal
    /// compile [`routes`] follows.
    handled: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
}

impl Loads<'_> {
    fn dynamic(&mut self, what: &str) {
        self.dynamic.get_or_insert_with(|| what.to_owned());
    }

    fn load(&mut self, specifier: String) {
        // The module object escapes whole: any of its exports may be reached.
        if solid_module(&specifier) || subpath(&specifier) {
            self.hook = true;
        }
        self.loads.push(specifier);
    }

    /// Whether `identifier` reads the global of its name (no binding of the module's).
    fn global(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .is_some_and(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
    }

    /// A call of a global `require` (a load), `eval` or `Function` (code compiled at run time).
    fn call(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        let Expression::Identifier(callee) = callee.without_parentheses() else {
            return;
        };
        if !self.global(callee) {
            return;
        }
        let Some(reference) = callee.reference_id.get() else {
            return;
        };
        match callee.name.as_str() {
            "require" => {
                self.handled.insert(reference);
                match arguments {
                    [argument] if !argument.is_spread() => {
                        match argument.as_expression().and_then(literal) {
                            Some(specifier) => self.load(specifier),
                            None => self.dynamic("require() of no literal"),
                        }
                    }
                    _ => self.dynamic("require() of no literal"),
                }
            }
            "eval" | "Function" => {
                self.handled.insert(reference);
                let literal_code = arguments.iter().all(|argument| {
                    argument
                        .as_expression()
                        .and_then(literal)
                        .is_some_and(|code| {
                            !["import", "require", "Solid"]
                                .iter()
                                .any(|word| code.contains(word))
                        })
                });
                if !literal_code {
                    self.dynamic("eval or Function of code that is no literal");
                }
            }
            _ => {}
        }
    }
}

/// A string literal's value, or a template literal's with no substitution.
fn literal(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses() {
        Expression::StringLiteral(string) => Some(string.value.display().to_string()),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked.as_ref())
            .map(|cooked| cooked.display().to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(code: &str) -> Routes {
        let allocator = oxc_allocator::Allocator::default();
        let module = solid_syntax::parse_source(
            &allocator,
            allocator.alloc_str(code),
            oxc_span::SourceType::tsx(),
        )
        .expect("parses");
        let scoping = oxc_semantic::SemanticBuilder::new()
            .build(&module.program)
            .semantic
            .into_scoping();
        routes(&module.program, &scoping, code)
    }

    #[test]
    fn routes_follow_literal_loads_and_flag_the_rest() {
        let clean = read(
            r#"import { createSignal } from "solid-js";
            import "./side";
            export * from "./facade";
            export { x } from "pkg";
            import type { T } from "./types";
            const lazy = () => import("./Page");
            const cjs = require("./cjs");
            import eq = require("./eq");
            Object.prototype.hasOwnProperty.call({}, "a");
            Array.prototype.slice.call([]);
            if (Object.getPrototypeOf(cjs) === Object.prototype) {}
            const f = Function("return this");
            typeof window !== "undefined" && window.addEventListener("x", () => {});
            [1].map(String).filter(Boolean);
            x instanceof Array;
            function Foo() {}
            Foo.prototype.bar = 1;
            class Bar {}
            Bar.prototype.baz = 2;"#,
        );
        assert_eq!(
            clean,
            Routes {
                hook: Premises::NONE,
                dynamic: None,
                loads: [
                    "solid-js", "./side", "./facade", "pkg", "./Page", "./cjs", "./eq"
                ]
                .map(str::to_owned)
                .to_vec(),
                pollutes: None,
            }
        );
        for (code, hook) in [
            (r#"import { setReadWatch } from "solid-js";"#, true),
            (
                r#"import { OBSERVE } from "@solidjs/web"; OBSERVE.diagnostics.subscribe(f);"#,
                true,
            ),
            (r#"import { OBSERVE } from "@solidjs/web";"#, false),
            (r#"export * from "solid-js";"#, true),
            (
                r#"export { enableExternalSource } from "@solidjs/signals";"#,
                true,
            ),
            (r#"import * as S from "solid-js"; S.DEV;"#, true),
            (
                r#"import * as S from "solid-js"; S.createSignal(0);"#,
                false,
            ),
            (r#"import * as S from "solid-js"; use(S);"#, true),
            (r#"import "solid-js/attribution";"#, true),
            (r#"const S = await import("solid-js");"#, true),
            (r#"const S = require("solid-js");"#, true),
            (r#"import S = require("solid-js");"#, true),
            (r#"globalThis.Solid$$;"#, true),
        ] {
            assert_eq!(!read(code).hook.is_empty(), hook, "{code}");
        }
        for (code, dynamic) in [
            ("import(name);", "import() of no literal"),
            ("require(name);", "require() of no literal"),
            (
                "require.context('./x');",
                "require used other than as require(\"literal\")",
            ),
            (
                "const r = require;",
                "require used other than as require(\"literal\")",
            ),
            ("import.meta.glob('./*.ts');", "import.meta.glob"),
            ("import { createRequire } from 'module';", "createRequire"),
            ("module.require('x');", "module.require"),
            ("eval(code);", "eval or Function of code that is no literal"),
            (
                "new Function('return import(\"x\")');",
                "eval or Function of code that is no literal",
            ),
            ("const e = eval;", "eval"),
        ] {
            assert_eq!(read(code).dynamic.as_deref(), Some(dynamic), "{code}");
        }
        // A local `require` is no load.
        assert_eq!(
            read("const require = (x) => x; require(name);").dynamic,
            None
        );
    }

    #[test]
    fn built_ins_changed_by_any_spelling() {
        for code in [
            "Object.prototype.then = () => {};",
            "Object.defineProperty(Object.prototype, 'then', { get() {} });",
            "Object.defineProperty(Object.prototype, 'ownedWrite', { value: true });",
            "const p = Object.prototype; p.then = 1;",
            "delete Object.prototype.then;",
            "Object.prototype['then'] = 1;",
            "(Object.prototype as any).then = 1;",
            "Object['prototype'].x = 1;",
            "({}).__proto__.then = 1;",
            "Object.setPrototypeOf(o, p);",
            "Object.getPrototypeOf({}).then = 1;",
            "({}).constructor.prototype.then = 1;",
            "Array.prototype.at = function () {};",
            "Promise.prototype.then = function () {};",
            "Function.prototype.call = function () {};",
            "Promise.resolve = () => 1;",
            "console.warn = () => { throw 1; };",
            "console['error'] = f;",
            "globalThis.console = c;",
            "Object.assign(console, { warn: f });",
            "globalThis.queueMicrotask = (f) => f();",
            "window.Promise = P;",
            "queueMicrotask = (f) => f();",
            "Object.assign(globalThis, x);",
            "const g = globalThis;",
            "globalThis[name] = 1;",
            "Object[key] = 1;",
            "[Object.prototype.then] = [1];",
            "for (Object.prototype.then of [1]) {}",
            "Object.prototype.then++;",
            "import { x } from './x'; x.prototype.then = 1;",
            "Reflect.setPrototypeOf(o, p);",
            "const O = Object; O.prototype.then = 1;",
        ] {
            assert!(read(code).pollutes.is_some(), "{code}");
        }
        for code in [
            "console.warn('x'); console.error(e); console.log(console.table);",
            "const log = console.log; log(1);",
            "Array.prototype.slice.call(arguments);",
            "if (x instanceof Promise) Promise.resolve(x).then(f);",
            "window.onerror = f;",
        ] {
            assert_eq!(read(code).pollutes, None, "{code}");
        }
    }

    #[test]
    fn hooks_break_their_premises() {
        for (code, premises) in [
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe("rerun", f); OBSERVE.ownerPath(o); OBSERVE.isExcluded(o);"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE as O } from "solid-js"; O.records.observed("create");"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.emit = f;"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; const r = OBSERVE.records; r.subscribe("x", f);"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.diagnostics.subscribe(f);"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; const o = OBSERVE; o.records;"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE["diagnostics"];"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records = x;"#,
                Premises::ALL,
            ),
            (
                r#"import { setReadWatch } from "solid-js"; setReadWatch(f);"#,
                Premises::READ,
            ),
            (
                r#"import { enableExternalSource } from "solid-js";"#,
                Premises::ALL,
            ),
            (r#"import { setWriteHook } from "solid-js";"#, Premises::ALL),
            (r#"export { OBSERVE } from "solid-js";"#, Premises::ALL),
            (
                r#"import * as S from "solid-js"; S.OBSERVE.records;"#,
                Premises::ALL,
            ),
        ] {
            assert_eq!(read(code).hook, premises, "{code}");
        }
        assert!(Premises::READ.breaks(Premise::Read) && !Premises::READ.breaks(Premise::Write));
        assert_eq!(
            Premises::from_bits(Premises::ALL.bits()),
            Some(Premises::ALL)
        );
        assert_eq!(Premises::from_bits(8), None);
    }

    #[test]
    fn the_lists_are_sorted_and_disjoint() {
        assert!(INERT.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(HOOKS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(HOOKS.iter().all(|hook| !inert(hook)));
    }
}
