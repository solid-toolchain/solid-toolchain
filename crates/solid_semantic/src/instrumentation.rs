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
//!   source's `track`, which may return without calling it);
//! - **a flag Solid's guards read**: `runRefCallback` (the owned-scope guard stands down),
//!   `setSignalIdentities`, `resetErrorHalt`, `enforceLoadingBoundary`, `sharedConfig`,
//!   `ROOT_ERROR_HOOK`, the hydration and snapshot switches;
//! - **the attribution entries** (`solid-js/attribution`, `@solidjs/signals/attribution`), the
//!   internals (`solid-js/internal`) and the refresh runtime's configuration
//!   (`configureRefresh`);
//! - **the server-component client** (`@solidjs/web/frames/client`): `installServerComponents`
//!   and `setDeferredHydration` call `setWriteHook`, `setReadWatch` and `setSignalIdentities`
//!   (`frames/dist/client.dev.js`), so they are hooks under their own names.
//!
//! Not hooks, read in the dist (review 7 of lane B, FN-1): `createReaction` (an `effect` under
//! `runWithOwner`: its tracking function is an ordinary effect compute), `useHead` (its swap
//! hook only queues a microtask: `scheduleHeadApply`), `heldRead` (a flag read the compiler
//! emits: `context._flags & REACTIVE_FRAME_READ`), `setTrustedTypesPolicy` (stores the policy
//! template creation calls) and `setContext` (copies `owner._context`).
//!
//! The list is [`HOOKS`], read in the dist; every other export (the public primitives, control
//! flow, the compiler's runtime helpers, the server and hydration APIs, one added later) is an
//! ordinary API (the owner's ruling of 2026-12-10: a premise is refuted only by a hook export
//! statically reached).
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
//!   may throw (the twin's store write throws the listener's error), and by every hook a
//!   proof of completion may meet on its way (an external source's factory runs at each
//!   computation's creation, a write hook at each setter call);
//! - [`Premise::Read`], a read runs no code: broken by a read watch (`setReadWatch` sets
//!   `DEV.hooks.onRead`, which Solid calls at every read) and the development hooks (`DEV`).
//!
//! What no premise depends on: `OBSERVE` read in a test (`if (OBSERVE)`), `OBSERVE.records`
//! handed to a function (`connectCallRecords(OBSERVE.records)`: a records channel, whose
//! listeners follow), a read of an installed development hook (`DEV.hooks.x && DEV.hooks.x(…)`,
//! `DEV.hooks.x?.(…)`: it calls what another module installed, installs nothing), an `OBSERVE.records` listener (`recordsChannel().emit` calls
//! each in a `try` and logs what it throws: the twin's throwing listener changes nothing; the
//! live node it is handed is Solid's internals, which an ordinary listener reads and never
//! edits), `OBSERVE.records.observed`, `OBSERVE.ownerPath` and `OBSERVE.isExcluded` (queries). A
//! module that names `OBSERVE` only so breaks none ([`Premises::NONE`]); `setReadWatch` breaks
//! [`Premise::Read`] alone; every other hook, and every route that may reach any (a namespace
//! used dynamically, a whole re-export, a load of a Solid module), all three
//! ([`Premises::ALL`]).
//!
//! # The ruling of 2026-12-10: ordinary JavaScript
//!
//! The program is ordinary JavaScript: it does not pollute a prototype or replace a built-in
//! (`console.warn` among them), does not build code from strings to reach Solid (`eval`,
//! `Function`, `createRequire`), does not edit Solid's internals or hook objects (the global
//! record `Solid$$`, the attribution hooks under `Symbol.for`, a node a records listener is
//! handed), and loads no Solid hook through a module name it computes. None of it is scanned:
//! a report such code alone would make wrong is not a false positive. What is scanned is what
//! real code writes to install a hook: the imports of Solid's hook exports, read statically.
//!
//! What a development server injects is no module of the program's own code: the project host
//! models it (`solid_project::instrumentation`), from these packages' fixed sources.
//!
//! # Reaching one ([`reaches`])
//!
//! A module may reach a hook by its own code where it:
//! - imports, or re-exports (`export { x } from`), a name of a Solid module ([`solid_module`])
//!   that is one of [`HOOKS`] (from a runtime entry or any subpath: `solid-js/internal`, …), or
//!   imports from an attribution engine's entry ([`hook_entry`]);
//! - re-exports a Solid module whole (`export * from "solid-js"`, `export * as S`): it is a
//!   facade any importer may reach every export through;
//! - binds a Solid namespace (`import * as S`) used other than as `S.name` for a name not in
//!   [`HOOKS`] (a computed member, the object passed on);
//! - loads a Solid module or subpath named by a literal: `import("solid-js")`, a global
//!   `require("solid-js")`, `import x = require("solid-js")`; but `await import("solid-js")`
//!   destructured (`const { a } = …`, `({ a } = …)`) reads its names as named imports, and
//!   bound to a name (`const S = …`) as a namespace import.
//!
//! What another module installs is not seen here: the project host's
//! [`RenderConfig::uninstrumented`](crate::host::RenderConfig::uninstrumented) attests it.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;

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
    pub const WRITE: Premises = Premises(Premises::bit(Premise::Write));
    pub const WARN: Premises = Premises(Premises::bit(Premise::Warn));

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

    /// The premises of both `self` and `other`.
    pub fn and(self, other: Premises) -> Premises {
        Premises(self.0 & other.0)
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
    "enableExternalSource",
    "enableHydration",
    "enableServerComponentHydration",
    "enforceLoadingBoundary",
    "forgetThrownRead",
    "installHostTagging",
    "installHydrationRuntime",
    "installServerComponentHydration",
    "installServerComponents",
    "markSnapshotScope",
    "markTopLevelSnapshotScope",
    "releaseSnapshotScope",
    "resetErrorHalt",
    "runAsSolidCopy",
    "runRefCallback",
    "setConsoleFooter",
    "setDeferredHydration",
    "setReadWatch",
    "setSignalIdentities",
    "setSnapshotCapture",
    "setSwapHook",
    "setWriteHook",
    "sharedConfig",
    "strictReadTracked",
    "trackFillReads",
    "verdict",
    "withHydrationGate",
];

/// The members of Solid 2.0.4's `DEV` that read: the graph getters, `report` (a development
/// warning) and `guideUrl`.
const DEV_READS: &[&str] = &[
    "getChildren",
    "getObservers",
    "getParent",
    "getSignals",
    "getSources",
    "guideUrl",
    "report",
];

/// Whether `name` is one of [`HOOKS`]: the exports a module reaches a hook by (the owner's
/// ruling of 2026-12-10: static reachability of a hook export; every other export, one added
/// later included, is an ordinary API).
pub fn hook(name: &str) -> bool {
    HOOKS.binary_search(&name).is_ok()
}

/// Whether `name` is no hook ([`hook`]).
pub fn inert(name: &str) -> bool {
    !hook(name)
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

/// An entry of Solid's runtime packages that installs a hook as it loads, or whose every export
/// is one: the attribution engines (`solid-js/attribution`, `@solidjs/signals/attribution`).
/// Every other subpath ([`subpath`]: `solid-js/internal`, `solid-js/jsx-runtime`,
/// `@solidjs/web/storage`, …) is read by the names imported from it ([`HOOKS`]).
pub fn hook_entry(source: &str) -> bool {
    ["solid-js/attribution", "@solidjs/signals/attribution"]
        .iter()
        .any(|entry| source == *entry || source.starts_with(&format!("{entry}/")))
}

/// Whether the module's own code may reach one of Solid's hooks ([module
/// documentation](self), "Reaching one"). Linear in the module.
pub fn reaches(program: &Program<'_>, scoping: &Scoping, text: &str) -> bool {
    !reached(program, scoping, text).is_empty()
}

/// The premises the module's own code may break by a hook it reaches ([module
/// documentation](self), "Premises" and "Reaching one"). Linear in the module.
pub fn reached(program: &Program<'_>, scoping: &Scoping, text: &str) -> Premises {
    let _ = text;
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

/// The premises the module's own code certainly breaks, before any other code of the module
/// runs, by a hook whose installed behaviour changes what a fact reads (review 11 of lane B,
/// B6): [`leading_install`], where it is the module's only route to a hook ([`reached`]: no
/// later call removes or replaces it). What withdraws a report stands on this alone; a
/// positive installation shape anywhere else (a dead branch, an uncalled function, a queued
/// callback, a statement after the write) withdraws nothing.
pub fn installed(program: &Program<'_>, scoping: &Scoping) -> Premises {
    let Some((leading, routes)) = leading_shape(program, scoping) else {
        return Premises::NONE;
    };
    let mut walk = Reach::new(scoping);
    for statement in &program.body {
        if let Statement::ImportDeclaration(import) = statement {
            walk.import(import);
        }
    }
    walk.visit_program(program);
    if walk.routes != routes || walk.finish() != leading {
        return Premises::NONE;
    }
    leading
}

/// Review 11 of lane B, B6: the premises the install the module runs first breaks, where it
/// provably executes before every other code of the module and changes the outcome:
/// - every module the module requests (`import`, `export … from`, hoisted wherever written)
///   is one of Solid's runtime entries ([`solid_module`]): no project code runs while it loads;
/// - its body is import declarations, then, first of all else, an expression statement that is
///   the install call;
/// - the call is the one shape whose behaviour is read in Solid 2.0.4's dist and run in the
///   review's Chromium controls: `enableExternalSource({ factory: () => ({ track: () => …, …
///   }) })`, a bridge whose `track` takes no parameter and the factory none, so the compute
///   function of a *computation* it is handed is never called (no write in a compute runs).
///   It wraps computations alone (`setupComputedNode` → `wireExternalSource`): a component's
///   body, a root's callback run as written, and a consumer withdraws only a compute's report
///   with it (review 12 of lane B, R12-1). A listener (`OBSERVE.diagnostics.subscribe`), even
///   one that throws, changes nothing proven (review 12, R12-2: the write still throws, with
///   the listener's error); a `track` that may call the compute, or any other hook, neither;
/// - the hook binding is imported by name from Solid and referenced by that call alone.
pub fn leading_install(program: &Program<'_>, scoping: &Scoping) -> Premises {
    leading_shape(program, scoping).map_or(Premises::NONE, |(premises, _)| premises)
}

/// [`leading_install`], with the routes [`Reach`] counts for the module where the install is
/// its only one (the hook's import and its call for `enableExternalSource`). The installer imports no Solid namespace, no default,
/// no `DEV` or `sharedConfig`, re-exports nothing, and binds one hook: anything else may reach
/// another.
fn leading_shape(program: &Program<'_>, scoping: &Scoping) -> Option<(Premises, u32)> {
    let mut hooks = 0;
    let mut names: rustc_hash::FxHashMap<oxc_syntax::symbol::SymbolId, String> =
        rustc_hash::FxHashMap::default();
    for statement in &program.body {
        let source = match statement {
            Statement::ImportDeclaration(import) => {
                if import.import_kind.is_type() {
                    continue;
                }
                let source = import.source.value.display().to_string();
                for specifier in import.specifiers.iter().flatten() {
                    let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier else {
                        return None;
                    };
                    if specifier.import_kind.is_type() {
                        continue;
                    }
                    let name = specifier.imported.name().to_string();
                    if hook(&name) {
                        if matches!(name.as_str(), "DEV" | "sharedConfig") {
                            return None;
                        }
                        hooks += 1;
                    }
                    if let Some(symbol) = specifier.local.symbol_id.get() {
                        names.insert(symbol, name);
                    }
                }
                source
            }
            Statement::ExportFromDeclaration(_) | Statement::ExportAllDeclaration(_) => {
                return None;
            }
            _ => continue,
        };
        if !solid_module(&source) {
            return None;
        }
    }
    if hooks != 1 {
        return None;
    }
    let Some(Statement::ExpressionStatement(statement)) = program
        .body
        .iter()
        .find(|statement| !matches!(statement, Statement::ImportDeclaration(_)))
    else {
        return None;
    };
    let Expression::CallExpression(call) = &statement.expression else {
        return None;
    };
    // The binding imported by name, referenced by this call alone.
    let only = |expression: &Expression<'_>, name: &str| {
        let Expression::Identifier(identifier) = expression else {
            return false;
        };
        identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| {
                names.get(&symbol).is_some_and(|imported| imported == name)
                    && scoping.get_resolved_reference_ids(symbol).len() == 1
            })
    };
    let [argument] = call.arguments.as_slice() else {
        return None;
    };
    let argument = argument.as_expression()?;
    if only(&call.callee, "enableExternalSource") {
        let skips = object_property(argument, "factory")
            .and_then(returned_object)
            .and_then(|object| object_property(object, "track"))
            .is_some_and(|track| {
                matches!(track, Expression::ArrowFunctionExpression(arrow)
                    if arrow.params.items.is_empty() && arrow.params.rest.is_none())
            });
        return skips.then(|| (hook_premises("enableExternalSource"), 2));
    }
    // Review 12 of lane B, R12-2: a diagnostics listener that throws installs nothing.
    // `emitDiagnostic` calls it synchronously before the guard's own `throw`: its error only
    // replaces Solid's message, and the write is still refused at the same point (Chromium:
    // `caught: subscriber saw REACTIVE_WRITE_IN_OWNED_SCOPE`, the signal unchanged).
    None
}

/// The value of `object`'s one property `key`, where `object` is an object literal of plain
/// properties under static names (no spread, method, accessor or computed key that may name
/// it) and `key` is written once.
fn object_property<'e, 'a>(object: &'e Expression<'a>, key: &str) -> Option<&'e Expression<'a>> {
    let Expression::ObjectExpression(object) = object.without_parentheses() else {
        return None;
    };
    let mut found = None;
    // A computed key (`["track"]`, `[k]`) may name anything: no answer.
    let static_name = |key: &'e PropertyKey<'a>| match key {
        PropertyKey::StaticIdentifier(identifier) => Some(identifier.name.as_str()),
        PropertyKey::StaticStringLiteral(literal) => literal.value.as_str(),
        PropertyKey::StaticNumericLiteral(_) | PropertyKey::StaticBigIntLiteral(_) => Some(""),
        _ => None,
    };
    for property in &object.properties {
        match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                if static_name(&property.key)? == key {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(property.value.without_parentheses());
                }
            }
            // A method or an accessor under another static name (`dispose() {}`).
            ObjectPropertyKind::MethodProperty(method) => {
                if static_name(&method.key)? == key {
                    return None;
                }
            }
            ObjectPropertyKind::SpreadProperty(_) => return None,
        }
    }
    found
}

/// The object literal an arrow function of no parameter returns at once (`() => ({ … })`).
fn returned_object<'e, 'a>(function: &'e Expression<'a>) -> Option<&'e Expression<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = function else {
        return None;
    };
    if !arrow.params.items.is_empty() || arrow.params.rest.is_some() {
        return None;
    }
    let expression = match &arrow.body {
        ArrowFunctionBody::FunctionBody(body) => match body.statements.as_slice() {
            [Statement::ReturnStatement(statement)] => statement.argument.as_ref()?,
            _ => return None,
        },
        body => body.as_expression()?,
    };
    matches!(
        expression.without_parentheses(),
        Expression::ObjectExpression(_)
    )
    .then(|| expression.without_parentheses())
}

/// Review 11 of lane B, B6: the first module the module requests (`import`, `export … from`, in
/// source order, types left out) that is not one of Solid's runtime entries or subpaths: the
/// project module whose evaluation comes first, before the module's own code.
///
/// Review 12 of lane B, R12-3: in a TypeScript module the compile may erase a request
/// (Vite's transform, `verbatimModuleSyntax` off by default, drops an import whose bindings are
/// used as types alone, and an import of type specifiers alone). A request counts only where it
/// is kept whatever the configuration ([`typescript_kept`]): a bare `import "x"`, an import one
/// of whose bindings has a value reference, an `export * from`. One erased under every
/// configuration (`import type`, `export type … from`) is skipped. Any other (a binding never
/// used as a value, which `verbatimModuleSyntax` or `preserveValueImports` keeps; `import {}
/// from`; `export { x } from`, which a whole-program compile may drop): the module evaluated
/// first is unknown, `None`.
pub fn first_request(program: &Program<'_>, scoping: &Scoping) -> Option<String> {
    let typescript = program.source_type.is_typescript();
    let excluded = if typescript {
        let mut uses = TypeOnlyUses::default();
        uses.visit_program(program);
        uses.references
    } else {
        rustc_hash::FxHashSet::default()
    };
    for statement in &program.body {
        let (source, kept) = match statement {
            Statement::ImportDeclaration(import) => (
                import.source.value.display().to_string(),
                if typescript {
                    typescript_kept(import, scoping, &excluded)
                } else {
                    Some(!import.import_kind.is_type())
                },
            ),
            Statement::ExportFromDeclaration(export) => (
                export.source.value.display().to_string(),
                if export.export_kind.is_type() {
                    Some(false)
                } else if typescript {
                    None
                } else {
                    Some(true)
                },
            ),
            Statement::ExportAllDeclaration(export) => (
                export.source.value.display().to_string(),
                Some(!export.export_kind.is_type()),
            ),
            _ => continue,
        };
        if solid_module(&source) || subpath(&source) {
            // Solid's runtime runs no project code, kept or erased.
            continue;
        }
        match kept {
            Some(true) => return Some(source),
            Some(false) => continue,
            None => return None,
        }
    }
    None
}

/// Whether a TypeScript module's `import` is kept by the compile (review 12 of lane B, R12-3):
/// `Some(false)` where every configuration erases it (`import type`), `Some(true)` where every
/// one keeps it (no specifier list: `import "x"`; a binding with a value reference other than
/// in `excluded`), `None` otherwise.
fn typescript_kept(
    import: &ImportDeclaration<'_>,
    scoping: &Scoping,
    excluded: &rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
) -> Option<bool> {
    if import.import_kind.is_type() {
        return Some(false);
    }
    let Some(specifiers) = &import.specifiers else {
        return Some(true);
    };
    let valued = specifiers.iter().any(|specifier| {
        if let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier
            && specifier.import_kind.is_type()
        {
            return false;
        }
        specifier.local().symbol_id.get().is_some_and(|symbol| {
            scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .any(|&reference| {
                    !excluded.contains(&reference) && {
                        let flags = scoping.get_reference(reference).flags();
                        flags.is_value() && !flags.is_type() && !flags.is_value_as_type()
                    }
                })
        })
    });
    valued.then_some(true)
}

/// The references a TypeScript compile may drop with the binding they name, though read as
/// values (review 12 of lane B, R12-3): a local `export { x }` and `export default x` (dropped
/// where `x` is a type), `export = x`, and an `import y = x` (dropped where `y` is used as a
/// type alone).
#[derive(Default)]
struct TypeOnlyUses {
    references: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    depth: u32,
}

impl<'a> Visit<'a> for TypeOnlyUses {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.depth > 0
            && let Some(reference) = identifier.reference_id.get()
        {
            self.references.insert(reference);
        }
    }

    fn visit_export_named_declaration(&mut self, export: &ExportNamedDeclaration<'a>) {
        for specifier in &export.specifiers {
            if let ModuleExportName::IdentifierReference(identifier) = &specifier.local
                && let Some(reference) = identifier.reference_id.get()
            {
                self.references.insert(reference);
            }
        }
        walk::walk_export_named_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        let bare = matches!(
            export
                .declaration
                .as_expression()
                .map(Expression::without_parentheses),
            Some(Expression::Identifier(_))
        );
        self.depth += u32::from(bare);
        walk::walk_export_default_declaration(self, export);
        self.depth -= u32::from(bare);
    }

    fn visit_ts_export_assignment(&mut self, export: &TSExportAssignment<'a>) {
        self.depth += 1;
        walk::walk_ts_export_assignment(self, export);
        self.depth -= 1;
    }

    fn visit_ts_import_equals_declaration(&mut self, import: &TSImportEqualsDeclaration<'a>) {
        self.depth += 1;
        walk::walk_ts_import_equals_declaration(self, import);
        self.depth -= 1;
    }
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
    /// The bindings of Solid's `DEV` (`true`) and `sharedConfig` (`false`) imported by name:
    /// read, they install nothing ([`Reach::guarded_use`]).
    guarded: rustc_hash::FxHashMap<oxc_syntax::symbol::SymbolId, bool>,
    /// The references to them that only read.
    guarded_uses: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    /// The `import()` of a Solid module whose awaited module object is destructured or bound
    /// to a name, read as its names (by the expression's start).
    bound_loads: rustc_hash::FxHashSet<u32>,
    /// The bindings an `export` declaration declares (`export const { OBSERVE: t } = …`,
    /// `export const S = await import(…)`): a tracked one among them escapes with no
    /// reference of its own (review 9 of lane B, 4).
    exported: rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
    /// The bindings of Solid's hooks imported by name (but `OBSERVE`, `DEV`, `sharedConfig`):
    /// the premises each breaks where it is called ([`Reach::installed`]).
    hook_bindings: rustc_hash::FxHashMap<oxc_syntax::symbol::SymbolId, Premises>,
    found: Premises,
    /// Review 10 of lane B, B5: the premises a positive installation shape breaks: a hook
    /// imported from Solid called (`enableExternalSource(…)`, `S.setWriteHook(…)`), a
    /// diagnostics listener subscribed (`OBSERVE.diagnostics.subscribe(…)`, `capture`), a
    /// write through `DEV` or `sharedConfig`, an attribution entry loaded by a static import or
    /// re-export. Always within [`Reach::found`]: a route that may reach a hook (an escape, a
    /// facade, a load) is only that.
    installed: Premises,
    /// Review 11 of lane B, B6: how many routes the walk found ([`Reach::found`]'s calls).
    routes: u32,
}

impl<'s> Reach<'s> {
    fn new(scoping: &'s Scoping) -> Self {
        Reach {
            scoping,
            namespaces: rustc_hash::FxHashSet::default(),
            member_uses: rustc_hash::FxHashSet::default(),
            observe: rustc_hash::FxHashSet::default(),
            observe_uses: rustc_hash::FxHashSet::default(),
            guarded: rustc_hash::FxHashMap::default(),
            guarded_uses: rustc_hash::FxHashSet::default(),
            bound_loads: rustc_hash::FxHashSet::default(),
            exported: rustc_hash::FxHashSet::default(),
            hook_bindings: rustc_hash::FxHashMap::default(),
            found: Premises::NONE,
            installed: Premises::NONE,
            routes: 0,
        }
    }

    fn found(&mut self, premises: Premises) {
        self.routes += 1;
        self.found = self.found.with(premises);
    }

    /// A positive installation shape breaking `premises` ([`Reach::installed`]).
    fn install(&mut self, premises: Premises) {
        self.found(premises);
        self.installed = self.installed.with(premises);
    }

    /// What the walk found, with the namespaces and `OBSERVE` bindings used otherwise.
    fn finish(&self) -> Premises {
        let escapes =
            |symbols: &rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
             uses: &rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>| {
                symbols.iter().any(|&symbol| {
                    // Exported where it is declared: any importer may use it any way.
                    if self.exported.contains(&symbol) {
                        return true;
                    }
                    // A type-only reference (`S.JSX.Element`) is erased: no use.
                    self.scoping
                        .get_resolved_reference_ids(symbol)
                        .iter()
                        .any(|reference| {
                            self.scoping.get_reference(*reference).is_value()
                                && !uses.contains(reference)
                        })
                })
            };
        let guarded: rustc_hash::FxHashSet<_> = self.guarded.keys().copied().collect();
        if escapes(&self.namespaces, &self.member_uses)
            || escapes(&self.observe, &self.observe_uses)
            || escapes(&guarded, &self.guarded_uses)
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
        if import.import_kind.is_type() {
            return;
        }
        if hook_entry(source) {
            // Loaded statically: it installs as it loads.
            self.install(Premises::ALL);
            return;
        }
        if !solid_module(source) && !subpath(source) {
            return;
        }
        for specifier in import.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    if !specifier.import_kind.is_type() {
                        self.named(&specifier.imported.name(), specifier.local.symbol_id.get());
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

impl Reach<'_> {
    /// `export const …`/`export let …`: the bindings it declares ([`Reach::exported`]).
    fn exported_declaration(&mut self, export: &ExportDeclaration<'_>) {
        fn bindings(
            pattern: &BindingPattern<'_>,
            out: &mut rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
        ) {
            match pattern {
                BindingPattern::BindingIdentifier(id) => out.extend(id.symbol_id.get()),
                BindingPattern::ObjectPattern(object) => {
                    for property in &object.properties {
                        bindings(&property.value, out);
                    }
                    if let Some(rest) = &object.rest {
                        bindings(&rest.argument, out);
                    }
                }
                BindingPattern::ArrayPattern(array) => {
                    for element in &array.elements {
                        if let Some(element) = element.as_binding_pattern() {
                            bindings(element, out);
                        }
                    }
                    if let Some(rest) = &array.rest {
                        bindings(&rest.argument, out);
                    }
                }
                BindingPattern::AssignmentPattern(assignment) => bindings(&assignment.left, out),
            }
        }
        if let Declaration::VariableDeclaration(variables) = &export.declaration {
            for declarator in &variables.declarations {
                bindings(&declarator.id, &mut self.exported);
            }
        }
    }

    /// An import of Solid's export `name`, bound to `local` (`None`: no binding the walk
    /// follows, so `OBSERVE`, `DEV` and `sharedConfig` are used any way).
    fn named(&mut self, name: &str, local: Option<oxc_syntax::symbol::SymbolId>) {
        if !hook(name) {
        } else if name == "OBSERVE"
            && let Some(symbol) = local
        {
            self.observe.insert(symbol);
        } else if (name == "DEV" || name == "sharedConfig")
            && let Some(symbol) = local
        {
            self.guarded.insert(symbol, name == "DEV");
        } else {
            self.found(hook_premises(name));
            if let Some(symbol) = local
                && !matches!(name, "OBSERVE" | "DEV" | "sharedConfig")
            {
                self.hook_bindings.insert(symbol, hook_premises(name));
            }
        }
    }

    /// `const { a, b: c } = await import("solid-js")` and `const S = await import("solid-js")`
    /// (review 8 of lane B: a test loads Solid so after `vi.resetModules()`): the names
    /// destructured read as named imports, a name bound as a namespace import. A rest, a
    /// computed key or a default (`= …`) leaves the module object escaping whole.
    fn bound_load(&mut self, pattern: &BindingPattern<'_>, init: &Expression<'_>) {
        let Some(load) = awaited_solid_load(init) else {
            return;
        };
        match pattern {
            BindingPattern::BindingIdentifier(id) => {
                if let Some(symbol) = id.symbol_id.get() {
                    self.namespaces.insert(symbol);
                    self.bound_loads.insert(load);
                }
            }
            BindingPattern::ObjectPattern(object) if object.rest.is_none() => {
                let mut names = Vec::new();
                for property in &object.properties {
                    let Some(name) = property
                        .key
                        .static_name()
                        .and_then(|name| name.as_str().map(str::to_owned))
                    else {
                        return;
                    };
                    let local = match &property.value {
                        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                        BindingPattern::ObjectPattern(_) | BindingPattern::ArrayPattern(_) => None,
                        BindingPattern::AssignmentPattern(_) => return,
                    };
                    names.push((name, local));
                }
                for (name, local) in names {
                    self.named(&name, local);
                }
                self.bound_loads.insert(load);
            }
            _ => {}
        }
    }

    /// `({ a, b } = await import("solid-js"))`: the names read (assigned to targets the walk
    /// does not follow).
    fn assigned_load(&mut self, target: &AssignmentTarget<'_>, value: &Expression<'_>) {
        let Some(load) = awaited_solid_load(value) else {
            return;
        };
        let AssignmentTarget::ObjectAssignmentTarget(object) = target else {
            return;
        };
        if object.rest.is_some() {
            return;
        }
        let mut names = Vec::new();
        for property in &object.properties {
            match property {
                AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(property)
                    if property.init.is_none() =>
                {
                    names.push(property.binding.name.to_string());
                }
                AssignmentTargetProperty::AssignmentTargetPropertyProperty(property) => {
                    let Some(name) = property
                        .name
                        .static_name()
                        .and_then(|name| name.as_str().map(str::to_owned))
                    else {
                        return;
                    };
                    names.push(name);
                }
                _ => return,
            }
        }
        for name in names {
            self.named(&name, None);
        }
        self.bound_loads.insert(load);
    }
}

/// The start of `import("<Solid module>")` when `expression` is that load awaited, with no
/// options.
fn awaited_solid_load(expression: &Expression<'_>) -> Option<u32> {
    let Expression::AwaitExpression(awaited) = expression.without_parentheses() else {
        return None;
    };
    let Expression::ImportExpression(import) = awaited.argument.without_parentheses() else {
        return None;
    };
    if import.options.is_some() || import.phase.is_some() {
        return None;
    }
    let source = literal(&import.source)?;
    (solid_module(&source) || subpath(&source)).then_some(import.span.start)
}

impl<'a> Visit<'a> for Reach<'_> {
    fn visit_import_declaration(&mut self, _: &ImportDeclaration<'a>) {}

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        self.exported_declaration(export);
        walk::walk_export_declaration(self, export);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some(init) = &declarator.init {
            self.bound_load(&declarator.id, init);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if assignment.operator == AssignmentOperator::Assign {
            self.assigned_load(&assignment.left, &assignment.right);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_export_from_declaration(&mut self, export: &ExportFromDeclaration<'a>) {
        let source = export.source.value.display().to_string();
        let source = source.as_str();
        if export.export_kind.is_type() {
        } else if hook_entry(source) {
            self.install(Premises::ALL);
        } else if solid_module(source) || subpath(source) {
            for specifier in &export.specifiers {
                if !specifier.export_kind.is_type() && hook(&specifier.local.name()) {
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
        // The module object of a Solid module or subpath escapes whole, unless its names are
        // read ([`Reach::bound_load`]).
        if !self.bound_loads.contains(&import.span.start)
            && literal(&import.source)
                .is_some_and(|source| solid_module(&source) || subpath(&source))
        {
            self.found(Premises::ALL);
        }
        walk::walk_import_expression(self, import);
    }

    fn visit_ts_import_equals_declaration(&mut self, import: &TSImportEqualsDeclaration<'a>) {
        if let TSModuleReference::ExternalModuleReference(reference) = &import.module_reference {
            let source = reference.expression.value.display().to_string();
            if solid_module(&source) || subpath(&source) {
                self.found(Premises::ALL);
            }
        }
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        self.visit_member_expression_only(member);
        walk::walk_member_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.visit_call_only(call);
        walk::walk_call_expression(self, call);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        self.visit_expression_only(expression);
        walk::walk_expression(self, expression);
    }

    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        self.visit_jsx_member_expression_only(member);
        walk::walk_jsx_member_expression(self, member);
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        self.visit_statement_only(statement);
        walk::walk_statement(self, statement);
    }
}

impl Reach<'_> {
    /// [`Reach`]'s reading of one call, its children left to the caller: `OBSERVE.records
    /// .subscribe(…)`, `OBSERVE.records.observed(…)`, `OBSERVE.ownerPath(…)` and
    /// `OBSERVE.isExcluded(…)` break no premise (a records listener is called in a `try`; what
    /// an ordinary one does with the records it is handed changes nothing of Solid's: the
    /// owner's ruling of 2026-12-10 assumes no program edits Solid's nodes). A global
    /// `require` of a Solid module or subpath reaches every export.
    fn visit_call_only(&mut self, call: &CallExpression<'_>) {
        self.installation(call);
        if let Expression::Identifier(callee) = call.callee.without_parentheses()
            && callee.name == "require"
            && callee.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
            && call.arguments.iter().any(|argument| {
                argument
                    .as_expression()
                    .and_then(literal)
                    .is_some_and(|source| solid_module(&source) || subpath(&source))
            })
        {
            self.found(Premises::ALL);
        }
        // `connectCallRecords(OBSERVE.records)`: the records channel handed on, its listeners
        // break no premise (review 7 of lane B, FN-1).
        for argument in &call.arguments {
            if let Some(Expression::StaticMemberExpression(records)) = argument
                .as_expression()
                .map(Expression::without_parentheses)
                && records.property.name == "records"
                && let Some(reference) = self.observe_reference(&records.object)
            {
                self.observe_uses.insert(reference);
            }
        }
        let Some(member) = call.callee.without_parentheses().as_member_expression() else {
            return;
        };
        let Some(name) = member.static_property_name() else {
            return;
        };
        let object = match (name.as_str(), member.object().without_parentheses()) {
            (Some("ownerPath" | "isExcluded"), object) => object,
            (Some("observed" | "subscribe"), Expression::StaticMemberExpression(records))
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

    /// Review 10 of lane B, B5: a call that installs a hook ([`Reach::installed`]): a hook
    /// binding imported from Solid called by name or as a namespace's member, or
    /// `OBSERVE.diagnostics.subscribe(…)`/`capture(…)` (through a namespace's `OBSERVE` too).
    fn installation(&mut self, call: &CallExpression<'_>) {
        let symbol_of = |expression: &Expression<'_>| {
            let Expression::Identifier(identifier) = expression.without_parentheses() else {
                return None;
            };
            self.scoping
                .get_reference(identifier.reference_id.get()?)
                .symbol_id()
        };
        let callee = call.callee.without_parentheses();
        if let Some(symbol) = symbol_of(callee)
            && let Some(&premises) = self.hook_bindings.get(&symbol)
        {
            self.install(premises);
            return;
        }
        let Expression::StaticMemberExpression(member) = callee else {
            return;
        };
        // `S.enableExternalSource(…)`.
        if hook(&member.property.name)
            && !matches!(
                member.property.name.as_str(),
                "OBSERVE" | "DEV" | "sharedConfig"
            )
            && self.namespace_reference(&member.object)
        {
            self.install(hook_premises(&member.property.name));
            return;
        }
        // `OBSERVE.diagnostics.subscribe(…)`, `S.OBSERVE.diagnostics.capture(…)`.
        if matches!(member.property.name.as_str(), "subscribe" | "capture")
            && let Expression::StaticMemberExpression(diagnostics) =
                member.object.without_parentheses()
            && diagnostics.property.name == "diagnostics"
        {
            let observe = match diagnostics.object.without_parentheses() {
                Expression::StaticMemberExpression(observe) => {
                    observe.property.name == "OBSERVE" && self.namespace_reference(&observe.object)
                }
                object => symbol_of(object).is_some_and(|symbol| self.observe.contains(&symbol)),
            };
            if observe {
                self.install(Premises::ALL);
            }
        }
    }

    /// The `DEV` (`true`) or `sharedConfig` (`false`) binding `expression` reads, with its
    /// reference.
    fn guarded_reference(
        &self,
        expression: &Expression<'_>,
    ) -> Option<(oxc_syntax::reference::ReferenceId, bool)> {
        let Expression::Identifier(identifier) = expression.without_parentheses() else {
            return None;
        };
        let reference = identifier.reference_id.get()?;
        let symbol = self.scoping.get_reference(reference).symbol_id()?;
        self.guarded.get(&symbol).map(|&dev| (reference, dev))
    }

    /// Whether `expression` reads a Solid namespace binding (`import * as S`).
    fn namespace_reference(&self, expression: &Expression<'_>) -> bool {
        let Expression::Identifier(identifier) = expression.without_parentheses() else {
            return false;
        };
        identifier.reference_id.get().is_some_and(|reference| {
            self.scoping
                .get_reference(reference)
                .symbol_id()
                .is_some_and(|symbol| self.namespaces.contains(&symbol))
        })
    }

    /// A reference to `DEV`, `sharedConfig` or `OBSERVE` in a test (`if (DEV)`, `!DEV`,
    /// `DEV ? … : …`, `typeof DEV`), or as an operand of a logical expression in a test or
    /// whose value is discarded (`if (DEV && x)`, `DEV && DEV.report(…);`): a read. A logical
    /// expression whose value is used (`const o = OBSERVE ?? null`) may hand the hook on: no
    /// test (review 9 of lane B, 5), but for `&&`'s left operand
    /// ([`Reach::visit_expression_only`]).
    fn guarded_test(&mut self, expression: &Expression<'_>) {
        match expression.without_parentheses() {
            Expression::LogicalExpression(logical) => {
                self.guarded_test(&logical.left);
                self.guarded_test(&logical.right);
                return;
            }
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof
                ) =>
            {
                self.guarded_test(&unary.argument);
                return;
            }
            _ => {}
        }
        if let Some((reference, _)) = self.guarded_reference(expression) {
            self.guarded_uses.insert(reference);
        }
        // `if (OBSERVE)`: a read (review 7 of lane B, FN-1).
        if let Some(reference) = self.observe_reference(expression) {
            self.observe_uses.insert(reference);
        }
    }

    /// The reference of an `OBSERVE` binding `expression` reads.
    fn observe_reference(
        &self,
        expression: &Expression<'_>,
    ) -> Option<oxc_syntax::reference::ReferenceId> {
        let Expression::Identifier(identifier) = expression.without_parentheses() else {
            return None;
        };
        let reference = identifier.reference_id.get()?;
        let symbol = self.scoping.get_reference(reference).symbol_id()?;
        self.observe.contains(&symbol).then_some(reference)
    }

    /// A write through `DEV` or `sharedConfig` (`sharedConfig.context = …`, `DEV.hooks.x++`,
    /// `delete …`): the flags and hooks Solid reads ([module documentation](self)): every
    /// premise.
    fn guarded_write(&mut self, target: Option<&MemberExpression<'_>>) {
        let mut object = match target {
            Some(member) => member.object(),
            None => return,
        };
        loop {
            match object.without_parentheses() {
                // `S.sharedConfig.context = …` through a Solid namespace.
                Expression::StaticMemberExpression(member)
                    if member.property.name == "sharedConfig"
                        && self.namespace_reference(&member.object) =>
                {
                    self.install(Premises::ALL);
                    return;
                }
                Expression::StaticMemberExpression(member) => object = &member.object,
                Expression::ComputedMemberExpression(member) => object = &member.object,
                other => {
                    if self.guarded_reference(other).is_some() {
                        self.install(Premises::ALL);
                    }
                    return;
                }
            }
        }
    }

    /// [`Reach`]'s reading of one expression's test positions and write targets, its children
    /// left to the caller.
    fn visit_expression_only(&mut self, expression: &Expression<'_>) {
        match expression {
            // `X && y` used as a value hands `X` on only when it is falsy (no hook object): a
            // test of `X`. `X || y`, `X ?? y` hand a truthy `X` on, and every right operand is
            // the value: neither a test (review 9 of lane B, 5).
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                self.guarded_test(&logical.left);
            }
            Expression::ConditionalExpression(conditional) => self.guarded_test(&conditional.test),
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::LogicalNot | UnaryOperator::Typeof => {
                    self.guarded_test(&unary.argument);
                }
                UnaryOperator::Delete => {
                    self.guarded_write(unary.argument.without_parentheses().as_member_expression());
                }
                _ => {}
            },
            Expression::AssignmentExpression(assignment) => {
                self.guarded_write(assignment.left.as_member_expression());
            }
            Expression::UpdateExpression(update) => {
                self.guarded_write(update.argument.as_member_expression());
            }
            _ => {}
        }
    }

    /// [`Reach`]'s reading of one statement's test, its children left to the caller.
    fn visit_statement_only(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::IfStatement(branch) => self.guarded_test(&branch.test),
            Statement::WhileStatement(loop_) => self.guarded_test(&loop_.test),
            Statement::DoWhileStatement(loop_) => self.guarded_test(&loop_.test),
            Statement::ForStatement(loop_) => {
                if let Some(test) = &loop_.test {
                    self.guarded_test(test);
                }
            }
            // A value discarded: `DEV && DEV.report(…);` tests `DEV`.
            Statement::ExpressionStatement(statement) => {
                if matches!(
                    statement.expression.without_parentheses(),
                    Expression::LogicalExpression(_)
                ) {
                    self.guarded_test(&statement.expression);
                }
            }
            _ => {}
        }
    }

    /// A JSX tag `<S.Show>` of a Solid namespace: a member use when the name is no hook.
    fn visit_jsx_member_expression_only(&mut self, member: &JSXMemberExpression<'_>) {
        if let JSXMemberExpressionObject::IdentifierReference(object) = &member.object
            && let Some(reference) = object.reference_id.get()
            && self
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_some_and(|symbol| self.namespaces.contains(&symbol))
            && !hook(&member.property.name)
        {
            self.member_uses.insert(reference);
        }
    }

    /// [`Reach`]'s reading of one member expression, its children left to the caller.
    fn visit_member_expression_only(&mut self, member: &MemberExpression<'_>) {
        // `DEV`'s graph getters, its report and guide URL, and any read of `sharedConfig`:
        // reads (Solid 2.0.4's `DEV` is `{ hooks, getChildren, getSignals, getParent,
        // getSources, getObservers, setSignal, report, guideUrl }`; `hooks` and `setSignal`
        // install or write, a write through either is [`Reach::guarded_write`]'s).
        // `DEV.hooks.x`, read: the hook another module installed (called, or tested before a
        // call); a write through it is [`Reach::guarded_write`]'s (review 7 of lane B, FN-1).
        if let MemberExpression::StaticMemberExpression(_) = member
            && let Expression::StaticMemberExpression(hooks) = member.object().without_parentheses()
            && hooks.property.name == "hooks"
            && let Some((reference, true)) = self.guarded_reference(&hooks.object)
        {
            self.guarded_uses.insert(reference);
        }
        if let Some((reference, dev)) = self.guarded_reference(member.object()) {
            let read = !dev
                || member
                    .static_property_name()
                    .and_then(|name| name.as_str())
                    .is_some_and(|name| DEV_READS.contains(&name));
            if read {
                self.guarded_uses.insert(reference);
            }
        }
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
                // `S.sharedConfig` read as the named import is ([`Reach::guarded_write`]
                // finds a write through it).
                .is_some_and(|name| !hook(name) || name == "sharedConfig")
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
    /// The premises a hook the module's own code installs breaks ([`installed`]'s rules, review
    /// 10 of lane B, B5, and review 11, B6: the module's leading install, its only route): within
    /// [`Routes::hook`].
    pub installs: Premises,
    /// The first project module the module requests ([`first_request`], review 11 of lane B,
    /// B6): what a host follows to find the module evaluated first.
    pub first: Option<String>,
    /// Review 12 of lane B, R12-4: the module's text names a way to start another realm
    /// ([`REALM_TOKENS`]: a `Worker`, a `SharedWorker`, a service worker, a worklet's
    /// `addModule`, `importScripts`, an `import.meta.url` a worker URL is built from, an
    /// `iframe`, Vitest's in-source tests), which may run a module of the program without what
    /// the page installed first. Read in the text, comments and strings included: a false hit
    /// only withholds a withdrawal.
    pub realm: bool,
    /// The specifiers the module loads at run time, in source order: imports and re-exports
    /// not erased as types, `import("x")`, `require("x")`, `import x = require("x")`; and
    /// [`COMPUTED_LOAD`] for each load no literal names (`import(x)`, `import.meta.glob(…)`,
    /// `require(x)`), which a host following the program cannot follow.
    pub loads: Vec<String>,
}

/// The load [`Routes::loads`] lists for a module no literal names (review 9 of lane B, 6: a
/// host proving a program's modules whole needs to know it may load more).
pub const COMPUTED_LOAD: &str = "\0computed";

/// What [`Routes::realm`] looks for in a module's text (review 12 of lane B, R12-4).
pub const REALM_TOKENS: &[&str] = &[
    "Worker",
    "worker",
    "Worklet",
    "worklet",
    "addModule",
    "importScripts",
    "import.meta.url",
    "iframe",
    "IFrame",
    "IFRAME",
    "srcdoc",
    "srcDoc",
    "import.meta.vitest",
];

/// [`Routes`] of a module. Linear in the module.
pub fn routes(program: &Program<'_>, scoping: &Scoping, text: &str) -> Routes {
    let mut walk = Reach::new(scoping);
    let mut loads = Loads {
        scoping,
        loads: Vec::new(),
        hook: false,
    };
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
    let installs = match leading_shape(program, scoping) {
        Some((leading, routes)) if !loads.hook && walk.routes == routes && hook == leading => {
            leading
        }
        _ => Premises::NONE,
    };
    Routes {
        hook,
        installs,
        first: first_request(program, scoping),
        realm: REALM_TOKENS.iter().any(|token| text.contains(token)),
        loads: loads.loads,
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

        fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
            self.walk.exported_declaration(export);
            walk::walk_export_declaration(self, export);
        }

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
            // A specifier no literal names: an ordinary program loads none of Solid's hook
            // entries so (the owner's ruling of 2026-12-10).
            if let Some(specifier) = literal(&import.source) {
                if self.walk.bound_loads.contains(&import.span.start) {
                    // Its names read ([`Reach::bound_load`]): a load, its object no escape.
                    self.loads.loads.push(specifier);
                } else {
                    self.loads.load(specifier);
                }
            } else {
                self.loads.loads.push(COMPUTED_LOAD.to_owned());
            }
            walk::walk_import_expression(self, import);
        }

        fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
            if let Some(init) = &declarator.init {
                self.walk.bound_load(&declarator.id, init);
            }
            walk::walk_variable_declarator(self, declarator);
        }

        fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
            if assignment.operator == AssignmentOperator::Assign {
                self.walk.assigned_load(&assignment.left, &assignment.right);
            }
            walk::walk_assignment_expression(self, assignment);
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

        fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
            self.walk.visit_member_expression_only(member);
            walk::walk_member_expression(self, member);
        }

        fn visit_expression(&mut self, expression: &Expression<'a>) {
            self.walk.visit_expression_only(expression);
            walk::walk_expression(self, expression);
        }

        fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
            self.walk.visit_jsx_member_expression_only(member);
            walk::walk_jsx_member_expression(self, member);
        }

        fn visit_statement(&mut self, statement: &Statement<'a>) {
            self.walk.visit_statement_only(statement);
            walk::walk_statement(self, statement);
        }
    }
    let mut both = Both { walk, loads };
    both.visit_program(program);
}

/// The module loads [`routes`] collects.
struct Loads<'s> {
    scoping: &'s Scoping,
    loads: Vec<String>,
    hook: bool,
}

impl Loads<'_> {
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

    /// A call of a global `require` with a literal: a load; with anything else, or
    /// `import.meta.glob(…)`: a load no literal names ([`COMPUTED_LOAD`]).
    fn call(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        if let Expression::Identifier(callee) = callee.without_parentheses()
            && callee.name == "require"
            && self.global(callee)
        {
            match arguments {
                [argument] => match argument.as_expression().and_then(literal) {
                    Some(specifier) => self.load(specifier),
                    None => self.loads.push(COMPUTED_LOAD.to_owned()),
                },
                _ => self.loads.push(COMPUTED_LOAD.to_owned()),
            }
        }
        if let Expression::StaticMemberExpression(member) = callee.without_parentheses()
            && matches!(
                member.object.without_parentheses(),
                Expression::ImportMeta(_)
            )
            && member.property.name.starts_with("glob")
        {
            self.loads.push(COMPUTED_LOAD.to_owned());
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

    /// [`read`]'s routes, `code` parsed as `source_type`.
    fn read_as(code: &str, source_type: oxc_span::SourceType) -> Routes {
        let allocator = oxc_allocator::Allocator::default();
        let module = solid_syntax::parse_source(&allocator, allocator.alloc_str(code), source_type)
            .expect("parses");
        let scoping = oxc_semantic::SemanticBuilder::new()
            .build(&module.program)
            .semantic
            .into_scoping();
        routes(&module.program, &scoping, code)
    }

    /// Review 12 of lane B, R12-3: in a TypeScript module a request is the first one evaluated
    /// only where every compile keeps it; `import type` is skipped; anything a configuration
    /// decides (`verbatimModuleSyntax`) leaves the first unknown. In JavaScript every non-type
    /// request is kept.
    #[test]
    fn first_request_counts_only_kept_typescript_imports_review12() {
        let ts = oxc_span::SourceType::tsx();
        let js = oxc_span::SourceType::jsx();
        let cases: &[(&str, oxc_span::SourceType, Option<&str>)] = &[
            // Kept by every compile.
            (r#"import "./a";"#, ts, Some("./a")),
            (
                r#"import { x } from "./a"; console.log(x);"#,
                ts,
                Some("./a"),
            ),
            (r#"import X from "./a"; const e = <X />;"#, ts, Some("./a")),
            (r#"import * as N from "./a"; N.f();"#, ts, Some("./a")),
            (r#"export * from "./a";"#, ts, Some("./a")),
            (
                r#"import { x } from "./a"; const y = x as number;"#,
                ts,
                Some("./a"),
            ),
            // Erased by every compile: skipped.
            (
                r#"import type { T } from "./t"; import "./a";"#,
                ts,
                Some("./a"),
            ),
            (
                r#"export type { T } from "./t"; import "./a";"#,
                ts,
                Some("./a"),
            ),
            (
                r#"import { createSignal } from "solid-js"; import "./a";"#,
                ts,
                Some("./a"),
            ),
            // Erased by default, kept under `verbatimModuleSyntax`: unknown.
            (
                r#"import { T } from "./t"; import "./a"; let v: T;"#,
                ts,
                None,
            ),
            (r#"import { T } from "./t"; import "./a";"#, ts, None),
            (r#"import { type T } from "./t"; import "./a";"#, ts, None),
            (r#"import {} from "./t"; import "./a";"#, ts, None),
            (
                r#"import { x } from "./t"; type U = typeof x; import "./a";"#,
                ts,
                None,
            ),
            (
                r#"import { x } from "./t"; export { x }; import "./a";"#,
                ts,
                None,
            ),
            (
                r#"import { x } from "./t"; export default x; import "./a";"#,
                ts,
                None,
            ),
            (
                r#"import { x } from "./t"; import y = x; import "./a";"#,
                ts,
                None,
            ),
            (
                r#"import { I } from "./t"; class C implements I {} import "./a";"#,
                ts,
                None,
            ),
            (r#"export { x } from "./t"; import "./a";"#, ts, None),
            // JavaScript: nothing is erased.
            (r#"import { x } from "./t"; import "./a";"#, js, Some("./t")),
            (r#"export { x } from "./t";"#, js, Some("./t")),
        ];
        for (code, source_type, first) in cases {
            assert_eq!(
                read_as(code, *source_type).first.as_deref(),
                *first,
                "{code}"
            );
        }
    }

    /// Review 12 of lane B, R12-4: a module naming a way to start another realm.
    #[test]
    fn realm_tokens_review12() {
        for (code, realm) in [
            (
                "new Worker(new URL('./w.js', import.meta.url), { type: 'module' });",
                true,
            ),
            ("new SharedWorker('/w.js');", true),
            ("navigator.serviceWorker.register('/sw.js');", true),
            ("CSS.paintWorklet.addModule('/p.js');", true),
            ("importScripts('/x.js');", true),
            ("const u = new URL('./x', import.meta.url);", true),
            (
                "document.body.append(document.createElement('iframe'));",
                true,
            ),
            ("if (import.meta.vitest) {}", true),
            ("import W from './w.js?worker';", true),
            ("requestAnimationFrame(() => {});", false),
            ("import { createSignal } from 'solid-js';", false),
        ] {
            assert_eq!(read(code).realm, realm, "{code}");
        }
    }

    /// Review 10 of lane B, B5, and review 11, B6: a premise is installed only by the module's
    /// leading install (every module it requests Solid's, the install its first statement past
    /// the imports, its binding used by that call alone, the module's only route) of a shape
    /// whose behaviour changes the outcome: a bridge whose `track` never calls the compute
    /// (review 12, R12-2: a throwing diagnostics listener is none). Every other shape, or one placed
    /// where it may not run first, breaks the premise as "may" and installs nothing.
    #[test]
    fn installed_only_from_an_installation_shape_review10() {
        const BRIDGE: &str =
            "enableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });";
        let bridge = |before: &str, after: &str| {
            format!(r#"import {{ enableExternalSource }} from "solid-js"; {before}{BRIDGE}{after}"#)
        };
        let cases: Vec<(String, Premises)> = vec![
            // Installed: first, and changing the outcome.
            (bridge("", ""), Premises::ALL),
            (
                r#"import { createMemo, enableExternalSource } from "solid-js"; enableExternalSource({ factory: () => { return { "track": () => 0 }; } }); createMemo(() => 1);"#.to_owned(),
                Premises::ALL,
            ),
            // Review 12, R12-2: a throwing listener only replaces Solid's error.
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.diagnostics.subscribe(function () { throw new Error("stop"); });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.diagnostics.subscribe(() => { throw 1; });"#.to_owned(),
                Premises::NONE,
            ),
            // Review 11, B6: not first, not run, removed or replaced.
            (bridge("console.log(1); ", ""), Premises::NONE),
            (
                format!(r#"import {{ enableExternalSource }} from "solid-js"; if (false) {{ {BRIDGE} }}"#),
                Premises::NONE,
            ),
            (
                format!(r#"import {{ enableExternalSource }} from "solid-js"; export function install() {{ {BRIDGE} }}"#),
                Premises::NONE,
            ),
            (
                format!(r#"import {{ enableExternalSource }} from "solid-js"; queueMicrotask(() => {{ {BRIDGE} }});"#),
                Premises::NONE,
            ),
            (bridge("", " enableExternalSource();"), Premises::NONE),
            (
                format!(r#"import "./first.js"; {}"#, bridge("", "")),
                Premises::NONE,
            ),
            (
                format!(r#"{} import "./later.js";"#, bridge("", "")),
                Premises::NONE,
            ),
            (
                format!(r#"{} export {{ x }} from "./x.js";"#, bridge("", "")),
                Premises::NONE,
            ),
            (
                bridge("", r#" import { setWriteHook } from "solid-js"; setWriteHook(() => {});"#),
                Premises::NONE,
            ),
            // Review 11, B6: installed, but its behaviour changes nothing proven.
            (
                r#"import { enableExternalSource } from "solid-js"; enableExternalSource({ factory: () => ({ track: (fn) => fn() }) });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { enableExternalSource } from "solid-js"; enableExternalSource({ factory: (fn) => ({ track: () => fn() }) });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { enableExternalSource } from "solid-js"; enableExternalSource({ factory: () => ({ track: () => 7, track: (fn) => fn() }) });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { enableExternalSource } from "solid-js"; enableExternalSource({ factory: () => ({ ["track"]: () => 7 }) });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { enableExternalSource } from "solid-js"; enableExternalSource({ factory: () => ({ get track() { return () => 7; } }) });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { enableExternalSource } from "solid-js"; enableExternalSource({});"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.diagnostics.subscribe(() => {});"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.diagnostics.subscribe(() => { if (x) throw 1; });"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { setReadWatch as w } from "solid-js"; w(() => {});"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import * as S from "solid-js"; S.setWriteHook(() => {});"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE as O } from "solid-js"; O.diagnostics.capture(() => {});"#.to_owned(),
                Premises::NONE,
            ),
            (
                r#"import { DEV } from "solid-js"; DEV.hooks.onRead = () => {};"#.to_owned(),
                Premises::NONE,
            ),
            (r#"import "solid-js/attribution";"#.to_owned(), Premises::NONE),
            // May reach, installs nothing: `main`'s answer.
            (r#"import { enableExternalSource } from "solid-js"; void enableExternalSource;"#.to_owned(),
                Premises::NONE,
            ),
            (r#"import { enableExternalSource } from "solid-js";"#.to_owned(),
                Premises::NONE,
            ),
            (r#"import * as Solid from "solid-js"; console.log(typeof Solid);"#.to_owned(),
                Premises::NONE,
            ),
            (r#"import { OBSERVE } from "solid-js"; export const hooks = { OBSERVE };"#.to_owned(),
                Premises::NONE,
            ),
            (r#"if (false) import("solid-js");"#.to_owned(), Premises::NONE),
            (r#"import("solid-js/attribution");"#.to_owned(), Premises::NONE),
            (r#"export { setWriteHook } from "solid-js";"#.to_owned(),
                Premises::NONE,
            ),
            (r#"export * from "solid-js";"#.to_owned(), Premises::NONE),
            (r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe(() => {});"#.to_owned(),
                Premises::NONE,
            ),
            (r#"import { setWriteHook } from "./facade"; setWriteHook(() => {});"#.to_owned(),
                Premises::NONE,
            ),
            (r#"const enableExternalSource = (x) => x; enableExternalSource({});"#.to_owned(),
                Premises::NONE,
            ),
        ];
        for (code, installs) in cases {
            let code = code.as_str();
            let routes = read(code);
            assert_eq!(routes.installs, installs, "{code}");
            assert_eq!(
                routes.hook.and(installs),
                installs,
                "installed within the routes: {code}"
            );
        }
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
                installs: Premises::NONE,
                first: Some("./side".to_owned()),
                realm: false,
                loads: [
                    "solid-js", "./side", "./facade", "pkg", "./Page", "./cjs", "./eq"
                ]
                .map(str::to_owned)
                .to_vec(),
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
            (r#"const S = await import("solid-js"); use(S);"#, true),
            (r#"const p = import("solid-js");"#, true),
            (r#"await import("solid-js");"#, true),
            (r#"const S = await import("solid-js", { with: {} });"#, true),
            // Review 8 of lane B: a test's `await import()`, its names read (synkopa
            // `store.test.ts`, landscape2, varro, codeimage, boltz-web-app).
            (r#"const S = await import("solid-js");"#, false),
            (
                r#"const S = await import("solid-js"); S.createSignal(0);"#,
                false,
            ),
            (r#"const S = await import("solid-js"); S.DEV;"#, true),
            (
                r#"const S = await import("solid-js"); S["createSignal"];"#,
                false,
            ),
            (r#"const S = await import("solid-js"); S[name];"#, true),
            (r#"let S = await import("solid-js"); S = other;"#, true),
            (
                r#"const { createSignal, createRoot: root } = await import("solid-js");"#,
                false,
            ),
            (
                r#"const { renderToString } = await import("@solidjs/web");"#,
                false,
            ),
            (
                r#"const { setReadWatch } = await import("solid-js");"#,
                true,
            ),
            (
                r#"const { enableExternalSource: e } = await import("@solidjs/signals");"#,
                true,
            ),
            (r#"const { ...rest } = await import("solid-js");"#, true),
            (r#"const { [k]: v } = await import("solid-js");"#, true),
            (
                r#"const { createSignal = f } = await import("solid-js");"#,
                true,
            ),
            (
                r#"const { DEV } = await import("solid-js"); if (DEV) f();"#,
                false,
            ),
            (
                r#"const { DEV } = await import("solid-js"); use(DEV);"#,
                true,
            ),
            (
                r#"const { DEV: { hooks } } = await import("solid-js");"#,
                true,
            ),
            (
                r#"const { OBSERVE } = await import("solid-js"); OBSERVE.diagnostics.subscribe(f);"#,
                true,
            ),
            (
                r#"let a, b; ({ createEffect: a, createRoot: b } = await import("solid-js"));"#,
                false,
            ),
            (
                r#"let a; ({ createEffect: a, snapshot } = await import("solid-js"));"#,
                false,
            ),
            (
                r#"let o; ({ OBSERVE: o } = await import("solid-js"));"#,
                true,
            ),
            (r#"let r; ({ ...r } = await import("solid-js"));"#, true),
            (r#"[a] = await import("solid-js");"#, true),
            (r#"const S = require("solid-js");"#, true),
            (r#"import S = require("solid-js");"#, true),
            // A load no literal names: an ordinary program loads none of Solid's hooks so.
            (
                "import(name); require(name); import.meta.glob('./*.ts');",
                false,
            ),
        ] {
            assert_eq!(!read(code).hook.is_empty(), hook, "{code}");
        }
    }

    #[test]
    fn hooks_break_their_premises() {
        for (code, premises) in [
            // `DEV` and `sharedConfig` read (the ruling of 2026-12-10: what the corpus writes),
            // and written or handed on.
            (
                r#"import { DEV, sharedConfig } from "solid-js"; if (DEV) DEV.report(e); const n = DEV && DEV.getChildren(o); if (!sharedConfig.context) x(); const id = sharedConfig.getNextContextId(); typeof DEV;"#,
                Premises::NONE,
            ),
            (
                r#"import { sharedConfig } from "solid-js/internal"; export const h = () => sharedConfig.hydrating ? 1 : 2;"#,
                Premises::NONE,
            ),
            (
                r#"import { DEV } from "solid-js"; DEV.hooks.onRead = f;"#,
                Premises::ALL,
            ),
            (
                r#"import { DEV } from "solid-js"; DEV.setSignal(s, 1);"#,
                Premises::ALL,
            ),
            (
                r#"import { DEV } from "solid-js"; install(DEV);"#,
                Premises::ALL,
            ),
            (
                r#"import { sharedConfig } from "solid-js"; sharedConfig.context = c;"#,
                Premises::ALL,
            ),
            (
                r#"import { sharedConfig } from "solid-js"; sharedConfig.registry.x = 1;"#,
                Premises::ALL,
            ),
            (
                r#"import { sharedConfig } from "solid-js"; const { context } = sharedConfig;"#,
                Premises::ALL,
            ),
            (
                r#"import * as Solid from "solid-js"; if (Solid.sharedConfig.context) Solid.createSignal(0);"#,
                Premises::NONE,
            ),
            (
                r#"import * as Solid from "solid-js"; Solid.sharedConfig.context = c;"#,
                Premises::ALL,
            ),
            (
                r#"import * as Solid from "solid-js"; export const C = (p: { c: Solid.JSX.Element }): Solid.JSX.Element => <Solid.Show when={p.c}><Solid.Switch /></Solid.Show>;"#,
                Premises::NONE,
            ),
            // Ordinary APIs and subpaths, read by name; the attribution entries whole.
            (
                r#"import { HydrationScript, getRequestEvent, RequestContext } from "@solidjs/web"; import { storePath } from "@solidjs/signals"; import { jsx } from "solid-js/jsx-runtime"; import { createOwner, createErrorBoundary } from "solid-js/internal"; import { getServerFunctionMeta } from "@solidjs/web/server-functions";"#,
                Premises::NONE,
            ),
            (
                r#"import { enableServerComponentHydration } from "solid-js/internal";"#,
                Premises::ALL,
            ),
            (
                r#"import { attribution } from "solid-js/attribution";"#,
                Premises::ALL,
            ),
            (
                r#"export { setWriteHook } from "solid-js/internal";"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe("rerun", () => { throw new Error("x"); }); OBSERVE.ownerPath(o); OBSERVE.isExcluded(o);"#,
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
            // A records listener as one is written: it reads what it is handed.
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe("create", (e) => log(e));"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe("create", listener);"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe("create", (_e, _n) => { count++; });"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; OBSERVE.records.subscribe("create", () => count++);"#,
                Premises::NONE,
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

    /// Review 9 of lane B, 4 and 5: the invariant of the scan. A binding of Solid's `OBSERVE`,
    /// `DEV` or `sharedConfig`, or a Solid namespace, in every form a module may obtain it (a
    /// static import, an awaited `import()` destructured or bound), stays contained only where
    /// every reference is a direct test or a read the allow-list names; every other shape it
    /// may reach the hook through escapes ([`Premises::ALL`]), as `main` would have no proof.
    #[test]
    fn unrecognised_shapes_escape_review9() {
        let forms = [
            (r#"import { OBSERVE } from "solid-js";"#, "OBSERVE"),
            (
                r#"const { OBSERVE } = await import("solid-js");"#,
                "OBSERVE",
            ),
            (r#"const { OBSERVE: X } = await import("solid-js");"#, "X"),
            (r#"import { DEV } from "solid-js";"#, "DEV"),
            (r#"const { DEV } = await import("solid-js");"#, "DEV"),
            (
                r#"import { sharedConfig } from "solid-js";"#,
                "sharedConfig",
            ),
        ];
        let escapes = [
            "const o = {X} ?? null; o.x;",
            "const o = {X} || null; o.x;",
            "const o = cond && {X}; o.x;",
            "const o = cond ? {X} : null;",
            "let o; o = {X};",
            "f({X});",
            "export default {X};",
            "export {{ {X} }};",
            "function g() {{ return {X}; }}",
            "const a = [...{X}];",
            "const a = {{ ...{X} }};",
            "const a = [{X}];",
            "window.hook = {X};",
            "({X} ?? null)?.diagnostics.subscribe(f);",
            "({X} || {{}}).diagnostics;",
        ];
        for (import, name) in forms {
            for shape in escapes {
                let code = format!(
                    "{import}
{}",
                    shape.replace("{X}", name)
                );
                // `{{`/`}}` in a shape are its literal braces.
                let code = code.replace("{{", "{").replace("}}", "}");
                assert_eq!(read(&code).hook, Premises::ALL, "{code}");
            }
        }
        // Exported where it is obtained: any importer may use it.
        for code in [
            r#"export const { OBSERVE: telemetry } = await import("solid-js");"#,
            r#"export const { OBSERVE } = await import("solid-js");"#,
            r#"export const solid = await import("solid-js");"#,
            r#"export const { DEV } = await import("solid-js");"#,
            r#"export let { sharedConfig: s } = await import("solid-js");"#,
        ] {
            assert_eq!(read(code).hook, Premises::ALL, "{code}");
        }
        // Contained: direct tests, the discarded value of a logical expression, `&&`'s left
        // operand, and the reads the allow-list names.
        for (import, name) in forms {
            for shape in [
                "if ({X}) log();",
                "while (!{X}) break;",
                "for (; {X} && x; ) break;",
                "typeof {X};",
                "const t = typeof {X};",
                "const b = !{X};",
                "{X} && log();",
                "{X} ?? log();",
                "if ({X} ?? x) log();",
                "const n = {X} && 1;",
                "const v = {X} ? 1 : 2;",
            ] {
                let code = format!(
                    "{import}
{}",
                    shape.replace("{X}", name)
                );
                assert_eq!(read(&code).hook, Premises::NONE, "{code}");
            }
        }
    }

    #[test]
    fn the_hook_list_is_sorted() {
        assert!(HOOKS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(HOOKS.iter().all(|name| hook(name) && !inert(name)));
        // Ordinary APIs the corpus imports: never a hook (the ruling of 2026-12-10).
        for name in [
            "HydrationScript",
            "getRequestEvent",
            "RequestContext",
            "storePath",
            "isHydrating",
            "createSignal",
            // Review 7 of lane B, FN-1: read in the 2.0.4 dist, they install nothing.
            "useHead",
            "createReaction",
            "heldRead",
            "setTrustedTypesPolicy",
            "setContext",
        ] {
            assert!(inert(name), "{name}");
        }
        // `@solidjs/web/frames/client`'s installers call `setWriteHook`/`setReadWatch`.
        for name in ["installServerComponents", "setDeferredHydration"] {
            assert!(hook(name), "{name}");
        }
    }

    /// Review 7 of lane B, FN-1: the review's twins (`tw/h-usehead`, `h-reaction`, `h-heldlib`,
    /// `h-observe-if`, `h-setctx`), `@solidjs/start-devtools` 1.0.1's `if (OBSERVE)
    /// connectCallRecords(OBSERVE.records)` and `@solid-primitives/mutable`'s call of an installed
    /// `DEV.hooks` member: none installs a hook.
    #[test]
    fn review7_reads_install_nothing() {
        for (code, premises) in [
            (
                r#"import { useHead } from "@solidjs/web"; export function App() { useHead({ tag: "title", props: {}, children: "Home" }); }"#,
                Premises::NONE,
            ),
            (
                r#"import { createReaction } from "solid-js"; const track = createReaction(() => log()); track(() => n());"#,
                Premises::NONE,
            ),
            // Solid's compiled output of `<input value={v()} checked={c()} />`.
            (
                r#"import { heldRead, template, effect, setProperty } from "@solidjs/web"; effect(() => { const held = heldRead(); setProperty(el, "value", v(), held); });"#,
                Premises::NONE,
            ),
            (
                r#"import { heldRead } from "solid-js/internal"; heldRead();"#,
                Premises::NONE,
            ),
            (
                r#"import { setTrustedTypesPolicy } from "@solidjs/web"; if (window.trustedTypes) setTrustedTypesPolicy(trustedTypes.createPolicy("app", { createHTML: (s) => s }));"#,
                Premises::NONE,
            ),
            (
                r#"import { setContext, createContext } from "solid-js"; const K = createContext(1); setContext(K, 2);"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; if (OBSERVE) OBSERVE.records.subscribe("create", (e) => console.log(e.kind));"#,
                Premises::NONE,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; if (OBSERVE) connectCallRecords(OBSERVE.records); const on = OBSERVE ? 1 : 0; typeof OBSERVE; !OBSERVE;"#,
                Premises::NONE,
            ),
            (
                r#"import { DEV } from "solid-js"; if (DEV) DEV.hooks.onStoreNodeUpdate && DEV.hooks.onStoreNodeUpdate(s, k, v, p);"#,
                Premises::NONE,
            ),
            (
                r#"import { DEV } from "solid-js"; DEV?.hooks.onOwner?.(o);"#,
                Premises::NONE,
            ),
            // Still a hook: written, the hooks object or `OBSERVE` handed on, the diagnostics
            // channel past a test.
            (
                r#"import { DEV } from "solid-js"; DEV.hooks.onRead = f;"#,
                Premises::ALL,
            ),
            (
                r#"import { DEV } from "solid-js"; if (DEV) DEV.hooks.onRead && (DEV.hooks.onRead = f);"#,
                Premises::ALL,
            ),
            (
                r#"import { DEV } from "solid-js"; const h = DEV.hooks; h.onRead = f;"#,
                Premises::ALL,
            ),
            (
                r#"import { DEV } from "solid-js"; Object.assign(DEV.hooks, { onRead: f });"#,
                Premises::ALL,
            ),
            (
                r#"import { DEV } from "solid-js"; DEV.hooks["onRead"] = f;"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; if (OBSERVE) OBSERVE.diagnostics.subscribe(f);"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; connect(OBSERVE);"#,
                Premises::ALL,
            ),
            (
                r#"import { OBSERVE } from "solid-js"; connect(OBSERVE.diagnostics);"#,
                Premises::ALL,
            ),
            (
                r#"import { installServerComponents } from "@solidjs/web/frames/client"; installServerComponents();"#,
                Premises::ALL,
            ),
            (
                r#"import { setDeferredHydration } from "@solidjs/web/frames/client"; setDeferredHydration(true);"#,
                Premises::ALL,
            ),
        ] {
            assert_eq!(read(code).hook, premises, "{code}");
        }
    }
}
