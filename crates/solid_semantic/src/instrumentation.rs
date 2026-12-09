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
    if text.contains("Solid$$") || scoping.root_unresolved_references().contains_key("require") {
        return true;
    }
    let mut walk = Reach {
        scoping,
        namespaces: rustc_hash::FxHashSet::default(),
        member_uses: rustc_hash::FxHashSet::default(),
        found: false,
    };
    // Import declarations first: they are hoisted, and a namespace's member may be read above
    // its declaration.
    for statement in &program.body {
        if let Statement::ImportDeclaration(import) = statement {
            walk.import(import);
        }
    }
    walk.visit_program(program);
    if walk.found {
        return true;
    }
    walk.namespaces.iter().any(|&symbol| {
        scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .any(|reference| !walk.member_uses.contains(reference))
    })
}

struct Reach<'s> {
    scoping: &'s Scoping,
    /// The Solid namespace imports (`import * as S from "solid-js"`).
    namespaces: rustc_hash::FxHashSet<oxc_syntax::symbol::SymbolId>,
    /// The references to them read as `S.name` with `name` inert.
    member_uses: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    found: bool,
}

impl Reach<'_> {
    fn import(&mut self, import: &ImportDeclaration<'_>) {
        let source = import.source.value.display().to_string();
        let source = source.as_str();
        if subpath(source) {
            self.found = true;
            return;
        }
        if !solid_module(source) || import.import_kind.is_type() {
            return;
        }
        for specifier in import.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    if !specifier.import_kind.is_type() && !inert(&specifier.imported.name()) {
                        self.found = true;
                    }
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => self.found = true,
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
            self.found = true;
        } else if solid_module(source) && !export.export_kind.is_type() {
            for specifier in &export.specifiers {
                if !specifier.export_kind.is_type() && !inert(&specifier.local.name()) {
                    self.found = true;
                }
            }
        }
    }

    fn visit_export_all_declaration(&mut self, export: &ExportAllDeclaration<'a>) {
        let source = export.source.value.display().to_string();
        let source = source.as_str();
        if (solid_module(source) || subpath(source)) && !export.export_kind.is_type() {
            self.found = true;
        }
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        self.found = true;
        walk::walk_import_expression(self, import);
    }

    fn visit_ts_import_equals_declaration(&mut self, _: &TSImportEqualsDeclaration<'a>) {
        self.found = true;
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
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
        walk::walk_member_expression(self, member);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_sorted_and_disjoint() {
        assert!(INERT.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(HOOKS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(HOOKS.iter().all(|hook| !inert(hook)));
    }
}
