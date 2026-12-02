//! `solid/removed-api`, the API part: Solid 1.x APIs removed or renamed in Solid 2
//! (eslint-plugin-solid's list, checked against Solid 2.0.4's exports).
//!
//! - An import of a name from one of Solid's modules that Solid 2.0.4 no longer exports there:
//!   renamed (`equalFn` → `isEqual`, `getListener` → `getObserver`: fixed, the same functions),
//!   replaced by something that behaves differently (`batch` → `flush`, `onMount` →
//!   `onSettled`, `mergeProps` → `merge`, `unwrap` → `snapshot`: the message names the
//!   difference, no fix: the replacement depends on what the code meant), or removed with
//!   guidance (`createResource`, `Suspense`, `Index`, ...).
//! - An import from a module Solid 2 no longer has: `solid-js/web`, `solid-js/h`,
//!   `solid-js/html`, `solid-js/universal` (now `@solidjs/*` packages: fixed), and
//!   `solid-js/store` (its exports are `solid-js`'s: fixed when every name imported moved).
//! - `<Ctx.Provider>` on a context from Solid's `createContext`: the context is the provider
//!   (fixed to `<Ctx>`).
//! - `mergeProps` imported from `@solidjs/web`: still exported there, as the compiler's spread
//!   helper (`merge` itself, marked internal); TypeScript accepts it, so it is reported in
//!   every file, with a fix to `import { merge as mergeProps } from "solid-js"` when it is the
//!   declaration's only name.
//!
//! TypeScript (D12): under Solid 2.0.4's types every other case is TypeScript's error in a file
//! it checks (TS2305: no exported member; TS2307: no such module; TS2339: no `Provider`), so it
//! is reported only where TypeScript does not check the file: JavaScript under `// @ts-nocheck`
//! or without `checkJs` (asked of the project host: `Ask::Unchecked`, a gate), never in a
//! TypeScript dialect. Type-only imports are TypeScript's alone.
//!
//! The compiler's part of the rule (the removed 1.x JSX forms: `classList`, `attr:`, `use:`...)
//! is the compiler's diagnostic under the same id, in its own module.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use rustc_hash::FxHashSet;
use solid_kernel::{Edit, Span, Suggestion};

use crate::CheckCx;
use crate::types::{Ask, Question};

/// Mechanical renames: the same function under a new name (`isEqual` is `===`, as `equalFn`
/// was; `getObserver` returns the running computation, as `getListener` did).
const RENAMED: [(&str, &str); 2] = [("equalFn", "isEqual"), ("getListener", "getObserver")];

/// Replaced by an API that behaves differently: the replacement and the difference.
const RENAMED_CHANGED: [(&str, &str, &str); 4] = [
    (
        "batch",
        "flush",
        "`flush(fn)` runs `fn` and then drains synchronously; it throws in dev inside an action body and warns inside effect callbacks",
    ),
    (
        "onMount",
        "onSettled",
        "`onSettled` runs after the tree settles, and its return value is treated as a cleanup, so a callback that returns a non-function value is an error in dev",
    ),
    (
        "mergeProps",
        "merge",
        "an explicit `undefined` in a later source now overrides an earlier value instead of falling through",
    ),
    (
        "unwrap",
        "snapshot",
        "`snapshot` returns a copy, not the live underlying object, so identity checks and later store writes are not reflected",
    ),
];

/// Removed, with the plugin's guidance. `createDeferred` and `from` are still exported.
const REMOVED: [(&str, &str); 24] = [
    (
        "createResource",
        "Async derivation is built into Solid 2.0 computations. Use an async `createMemo(async () => ...)` and read it where needed",
    ),
    (
        "createComputed",
        "Use `createMemo` for derived values or the two-argument `createEffect(compute, effect)` for side effects",
    ),
    (
        "createSelector",
        "Use `createProjection` to derive per-key reactive state",
    ),
    (
        "on",
        "Explicit dependencies are built in: use the two-argument `createEffect(compute, effect)` form, where `compute` reads the dependencies",
    ),
    (
        "onError",
        "Use `<Errored>` for error UI, or the `error` option of `createEffect(compute, { effect, error })` to handle errors programmatically",
    ),
    (
        "catchError",
        "Use `<Errored>` for error UI, or the `error` option of `createEffect(compute, { effect, error })` to handle errors programmatically",
    ),
    (
        "resetErrorBoundaries",
        "Error boundaries heal automatically in Solid 2.0 when their sources update",
    ),
    (
        "startTransition",
        "Transitions are built in. Read pending state with `isPending(...)` and previous values with `latest(...)`",
    ),
    (
        "useTransition",
        "Transitions are built in. Read pending state with `isPending(...)` and previous values with `latest(...)`",
    ),
    (
        "observable",
        "To consume an Observable or async iterable, adapt it with `from`; to publish a signal, push values out from a `createEffect`",
    ),
    (
        "indexArray",
        "Use `mapArray`, which handles index-mode mapping in Solid 2.0",
    ),
    (
        "enableScheduling",
        "Scheduling is built into Solid 2.0; there is nothing to enable",
    ),
    (
        "createDynamic",
        "Use the `dynamic(source)` factory from \"@solidjs/web\", which returns a stable component: `const View = dynamic(() => tag())`, then render `<View {...props} />`",
    ),
    (
        "pipeToWritable",
        "Use `renderToStream(fn).pipeTo(writable)`, or its `readable` stream for a `Response` body",
    ),
    (
        "pipeToNodeWritable",
        "Use `renderToStream(fn).pipe(writable)`",
    ),
    (
        "splitProps",
        "Use `omit` from \"solid-js\" to exclude props, and pass the original props object along",
    ),
    (
        "renderToStringAsync",
        "`renderToString` awaits async content in Solid 2.0; use it (or `renderToStream`) instead",
    ),
    (
        "createMutable",
        "Use `createStore`; store setters mutate directly in Solid 2.0",
    ),
    (
        "modifyMutable",
        "Use `createStore`; store setters mutate directly in Solid 2.0",
    ),
    (
        "produce",
        "Store setters receive a mutable draft by default in Solid 2.0; mutate directly in the setter",
    ),
    (
        "Index",
        "Use `<For keyed={false}>`, which passes item accessors like `<Index>` did",
    ),
    (
        "ErrorBoundary",
        "Use `<Errored>` to render a fallback when a child throws",
    ),
    (
        "Suspense",
        "Use `<Loading>` to render a fallback while content is pending",
    ),
    (
        "SuspenseList",
        "Use `<Reveal>` to coordinate the reveal order of sibling `<Loading>` boundaries",
    ),
];

/// Exports that moved from `solid-js/store` into `solid-js`; the two whose shape changed.
const STORE_MOVED: [&str; 4] = ["createStore", "reconcile", "Store", "StoreNode"];
const STORE_CHANGED: [(&str, &str); 2] = [
    (
        "createStore",
        "The setter now takes a single function that mutates a draft (`setStore(s => { s.user.name = v })`); 1.x path and object-merge setter calls no longer work",
    ),
    (
        "reconcile",
        "Its signature is now `reconcile(value, key)`; the 1.x options object is gone",
    ),
];

/// 1.x subpath modules that are packages of their own in Solid 2 (each published at 2.x).
const MOVED_MODULES: [(&str, &str); 4] = [
    ("solid-js/web", "@solidjs/web"),
    ("solid-js/h", "@solidjs/h"),
    ("solid-js/html", "@solidjs/html"),
    ("solid-js/universal", "@solidjs/universal"),
];

/// The modules the rule reads imports from (the plugin's): Solid 1.x's and `@solidjs/web`.
fn solid_source(source: &str) -> bool {
    matches!(
        source,
        "solid-js"
            | "solid-js/web"
            | "solid-js/store"
            | "solid-js/h"
            | "solid-js/html"
            | "solid-js/universal"
            | "@solidjs/web"
    )
}

/// What becomes of a case TypeScript rejects in a file it checks (every case but one).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Typing {
    Report,
    Skip,
    Gate,
}

/// What the file's own text says of TypeScript's check: its last `@ts-check`/`@ts-nocheck`
/// pragma as TypeScript reads it (`solid_semantic::pragmas`), else its dialect; JavaScript with
/// no pragma is checked exactly when the project's `checkJs` is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FileCheck {
    Checked,
    Unchecked,
    CheckJs,
}

fn file_check(program: &Program<'_>) -> FileCheck {
    match solid_semantic::pragmas::ts_check(program) {
        Some(true) => FileCheck::Checked,
        Some(false) => FileCheck::Unchecked,
        None if program.source_type.is_typescript() => FileCheck::Checked,
        None => FileCheck::CheckJs,
    }
}

struct File {
    check: Option<FileCheck>,
}

impl File {
    fn typing(&mut self, cx: &CheckCx<'_, '_>, accepted: bool) -> Typing {
        if accepted {
            return Typing::Report;
        }
        match *self
            .check
            .get_or_insert_with(|| file_check(&cx.module.program))
        {
            FileCheck::Unchecked => Typing::Report,
            FileCheck::Checked => Typing::Skip,
            FileCheck::CheckJs => Typing::Gate,
        }
    }
}

fn report(
    cx: &mut CheckCx<'_, '_>,
    typing: Typing,
    span: Span,
    message: String,
    suggestions: Vec<Suggestion>,
) {
    match typing {
        Typing::Report => cx.report(span, message, suggestions),
        Typing::Skip => {}
        Typing::Gate => {
            let diagnostic = cx.diagnostic(span, message, suggestions);
            cx.ask(
                vec![Question::new(Ask::Unchecked, span)],
                Some(diagnostic),
                None,
                None,
            );
        }
    }
}

/// Whether every value name `declaration` imports exists in the package `to` (Solid 2's,
/// [`super::exports`]), or is a name the rule reports itself.
fn moved_names_resolve(to: &str, declaration: &ImportDeclaration<'_>) -> bool {
    let Some(specifiers) = &declaration.specifiers else {
        return true;
    };
    specifiers.iter().all(|specifier| match specifier {
        ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
            matches!(to, "@solidjs/h" | "@solidjs/html")
        }
        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => true,
        ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
            let name = specifier.imported.name();
            let name = name.as_str();
            specifier.import_kind.is_type()
                || REMOVED.iter().any(|(removed, _)| *removed == name)
                || RENAMED.iter().any(|(renamed, _)| *renamed == name)
                || RENAMED_CHANGED
                    .iter()
                    .any(|(renamed, _, _)| *renamed == name)
                || match to {
                    "@solidjs/web" => super::exports::WEB.binary_search(&name).is_ok(),
                    "@solidjs/universal" => super::exports::UNIVERSAL.binary_search(&name).is_ok(),
                    _ => false,
                }
        }
    })
}

/// The text inside a string literal's quotes.
fn inner(span: Span) -> Span {
    Span::new(span.start + 1, span.end - 1)
}

/// The module's imports from Solid's modules (see the module documentation).
pub(super) fn imports(cx: &mut CheckCx<'_, '_>) {
    let mut file = File { check: None };
    let program = &cx.module.program;
    for statement in &program.body {
        let Statement::ImportDeclaration(declaration) = statement else {
            continue;
        };
        if declaration.import_kind.is_type() {
            continue;
        }
        let Some(source) = declaration.source.value.as_str() else {
            continue;
        };
        if !solid_source(source) {
            continue;
        }
        if let Some((_, to)) = MOVED_MODULES.iter().find(|(from, _)| *from == source) {
            let message = if source == "solid-js/web" {
                "The \"solid-js/web\" module is now the \"@solidjs/web\" package in Solid 2.0."
                    .to_owned()
            } else {
                format!("The \"{source}\" module is now the \"{to}\" package in Solid 2.0.")
            };
            // Only when every name imported is there (or reported on its own): the moved
            // import then resolves.
            let fix = moved_names_resolve(to, declaration).then(|| {
                Suggestion::new(
                    format!("Import from \"{to}\""),
                    vec![Edit::new(inner(declaration.source.span), *to)],
                )
            });
            let typing = file.typing(cx, false);
            report(
                cx,
                typing,
                declaration.source.span,
                message,
                fix.into_iter().collect(),
            );
        }
        let Some(specifiers) = &declaration.specifiers else {
            continue;
        };
        let store_fix = source == "solid-js/store"
            && specifiers.iter().all(|specifier| match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    specifier.import_kind.is_type()
                        || STORE_MOVED.contains(&specifier.imported.name().as_str())
                }
                _ => false,
            });
        for specifier in specifiers {
            let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier else {
                continue;
            };
            if specifier.import_kind.is_type() {
                continue;
            }
            let imported = specifier.imported.name();
            let imported = imported.as_str();
            let local = specifier.local.name.as_str();
            if source == "@solidjs/web" && imported == "mergeProps" {
                // Exported, as the compiler's spread helper: `merge` itself.
                let (_, replacement, _) = RENAMED_CHANGED[2];
                let fix = (specifiers.len() == 1).then(|| {
                    Suggestion::new(
                        "Import `merge` from \"solid-js\" (the same function)",
                        vec![
                            Edit::new(specifier.span, format!("{replacement} as {local}")),
                            Edit::new(inner(declaration.source.span), "solid-js"),
                        ],
                    )
                });
                let message = format!(
                    "'mergeProps' from \"@solidjs/web\" is the compiler's spread helper in Solid 2.0 (`{replacement}` itself, marked internal); import '{replacement}' from \"solid-js\". 1.x code using it: an explicit `undefined` in a later source now overrides an earlier value."
                );
                report(
                    cx,
                    Typing::Report,
                    specifier.span,
                    message,
                    fix.into_iter().collect(),
                );
                continue;
            }
            if let Some((_, replacement)) = RENAMED.iter().find(|(name, _)| *name == imported) {
                let fix = (source == "solid-js").then(|| {
                    Suggestion::new(
                        format!("Rename '{imported}' to '{replacement}'"),
                        vec![Edit::new(
                            specifier.span,
                            format!("{replacement} as {local}"),
                        )],
                    )
                });
                let typing = file.typing(cx, false);
                report(
                    cx,
                    typing,
                    specifier.span,
                    format!("'{imported}' was renamed to '{replacement}' in Solid 2.0."),
                    fix.into_iter().collect(),
                );
                continue;
            }
            if let Some((_, replacement, difference)) = RENAMED_CHANGED
                .iter()
                .find(|(name, _, _)| *name == imported)
            {
                let typing = file.typing(cx, false);
                report(
                    cx,
                    typing,
                    specifier.span,
                    format!(
                        "'{imported}' was replaced by '{replacement}' in Solid 2.0, which behaves differently: {difference}. Check each call site before renaming."
                    ),
                    Vec::new(),
                );
                continue;
            }
            if let Some((_, guidance)) = REMOVED.iter().find(|(name, _)| *name == imported) {
                let typing = file.typing(cx, false);
                report(
                    cx,
                    typing,
                    specifier.span,
                    format!("'{imported}' was removed in Solid 2.0. {guidance}."),
                    Vec::new(),
                );
                continue;
            }
            if source == "solid-js/store" && STORE_MOVED.contains(&imported) {
                let message = match STORE_CHANGED.iter().find(|(name, _)| *name == imported) {
                    Some((_, guidance)) => format!(
                        "The \"solid-js/store\" module no longer exists in Solid 2.0; '{imported}' is exported from \"solid-js\". {guidance}."
                    ),
                    None => format!(
                        "The \"solid-js/store\" module no longer exists in Solid 2.0; '{imported}' is exported from \"solid-js\"."
                    ),
                };
                let fix = store_fix.then(|| {
                    Suggestion::new(
                        "Import from \"solid-js\"",
                        vec![Edit::new(inner(declaration.source.span), "solid-js")],
                    )
                });
                let typing = file.typing(cx, false);
                report(
                    cx,
                    typing,
                    specifier.span,
                    message,
                    fix.into_iter().collect(),
                );
            }
        }
    }
}

/// `<Ctx.Provider>` on a context from Solid's `createContext` (see the module documentation).
pub(super) fn providers(cx: &mut CheckCx<'_, '_>) {
    // Cheap first: the text has a `.Provider` tag.
    if !cx.source().contains(".Provider") {
        return;
    }
    let contexts = contexts(cx);
    if contexts.is_empty() {
        return;
    }
    let mut found = Vec::new();
    let mut visit = Providers {
        cx,
        contexts: &contexts,
        found: &mut found,
    };
    visit.visit_program(&cx.module.program);
    let mut file = File { check: None };
    for (span, name, edits) in found {
        let typing = file.typing(cx, false);
        report(
            cx,
            typing,
            span,
            format!(
                "Context objects have no `.Provider` in Solid 2.0; the context is the provider component: `<{name} value={{...}}>`."
            ),
            vec![Suggestion::new(format!("Render `<{name}>`"), edits)],
        );
    }
}

/// The `const`s holding Solid's `createContext(...)`.
fn contexts(cx: &CheckCx<'_, '_>) -> FxHashSet<SymbolId> {
    struct Find<'c, 'a, 's> {
        cx: &'c CheckCx<'s, 'a>,
        found: FxHashSet<SymbolId>,
    }
    impl<'a> Visit<'a> for Find<'_, '_, '_> {
        fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
            if declaration.kind == VariableDeclarationKind::Const {
                for declarator in &declaration.declarations {
                    if let BindingPattern::BindingIdentifier(id) = &declarator.id
                        && let Some(Expression::CallExpression(call)) =
                            declarator.init.as_ref().map(crate::rules::unwrap_ts)
                        && let Expression::Identifier(callee) =
                            crate::rules::unwrap_ts(&call.callee)
                        && let Some(reference) = callee.reference_id.get()
                        && let Some(symbol) =
                            self.cx.facts.scoping.get_reference(reference).symbol_id()
                        && self.cx.imports().is_solid(symbol, "createContext")
                        && let Some(local) = id.symbol_id.get()
                    {
                        self.found.insert(local);
                    }
                }
            }
            walk::walk_variable_declaration(self, declaration);
        }
    }
    if !cx.imports().imports_solid(&["createContext"]) {
        return FxHashSet::default();
    }
    let mut find = Find {
        cx,
        found: FxHashSet::default(),
    };
    find.visit_program(&cx.module.program);
    find.found
}

struct Providers<'r, 'c, 'a> {
    cx: &'r CheckCx<'c, 'a>,
    contexts: &'r FxHashSet<SymbolId>,
    found: &'r mut Vec<(Span, String, Vec<Edit>)>,
}

impl<'a> Visit<'a> for Providers<'_, '_, '_> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let JSXElementName::MemberExpression(member) = &element.opening_element.name
            && member.property.name == "Provider"
            && let JSXMemberExpressionObject::IdentifierReference(object) = &member.object
            && let Some(reference) = object.reference_id.get()
            && let Some(symbol) = self.cx.facts.scoping.get_reference(reference).symbol_id()
            && self.contexts.contains(&symbol)
        {
            let name = object.name.as_str();
            let mut edits = vec![Edit::new(member.span, name)];
            if let Some(closing) = &element.closing_element {
                edits.push(Edit::new(closing.name.span(), name));
            }
            self.found.push((member.span, name.to_owned(), edits));
        }
        walk::walk_jsx_element(self, element);
    }
}
