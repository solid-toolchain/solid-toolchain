//! `solid/removed-api`, the API part: imports of Solid 1.x APIs that do not link under Solid
//! 2.0.4. The table below is eslint-plugin-solid's list with its migration messages; it decides
//! nothing. The facts do:
//!
//! - **A removed or renamed name** imported from `solid-js` or `@solidjs/web`: reported only
//!   where the import is proven not to link ([`Ask::MissingExport`], the runtime link fact of
//!   `solid/imports`, a gate the project host answers from the installed packages: no file the
//!   module can load for the importer exports the name, under any condition set and from any
//!   copy the workspace holds, and the importer runs as written) **and** the module keeps a
//!   use of the binding that may run in the host's builds ([`CheckCx::import_use`]: a build
//!   that leaves Solid external drops an import it finds unused, guarded by a condition it
//!   folds, or used as a type only, and then nothing fails; sol-pr32 1). A name a module still
//!   exports (`mergeProps` from `@solidjs/web`, the compiler's spread helper) links: silent
//!   (gate-pr32 4).
//! - **A 1.x subpath** (`solid-js/web`, `/store`, `/h`, `/html`, `/universal`): one report per
//!   declaration, at the module (gate2-pr32 3: the module, not its members, is what fails),
//!   only where no installed copy's `exports` names the subpath ([`Ask::MissingModule`], a
//!   gate answered the same way). Every import form (named, default, namespace, side effect),
//!   used or not: a build that drops the names keeps the module's import (`import
//!   "solid-js/web"`), and Vite resolves it before it drops anything.
//! - **TypeScript** ([`CheckCx::type_scope`]): where it checks the file it reports these itself
//!   (TS2305, TS2724, TS2307): reported in a file known unchecked; where coverage is unknown,
//!   only when the type layer answers [`Ask::Checked`] no; never in a checked one.
//! - **The host's resolution is the build's** ([`CheckCx::solid_host`]): a bundler alias the
//!   host forwarded that may touch a Solid specifier (Vite's `"solid-js/web": "@solidjs/web"`,
//!   gate2-pr32 4), and the rule is silent.
//!
//! Without a project host (the compile's `check()`, the Vite plugin) the gates are never
//! answered: nothing is reported. Type-only declarations and specifiers, re-exports
//! (`export … from`), `require` and `import()` are not read; nor are imports in server-only
//! code.
//!
//! The one fix: `equalFn` → `isEqual` (both `a === b`), offered only where `isEqual` from the
//! same module is proven to link ([`Ask::Renamed`]). The import keeps its local name (`isEqual
//! as equalFn`); only the imported name's token is rewritten, so comments stay. Every other
//! replacement behaves differently or is a migration (`createStore`'s setter, `reconcile`'s
//! signature, `render`'s package): reported, no fix (gate-pr32 5).
//!
//! Cost: one pass over the declarations ([`CheckCx::import_declarations`], computed once), a
//! match per specifier; the host answers each (module, name) and each module once per file.

use solid_kernel::{Edit, Suggestion};
use solid_semantic::imports::{Declaration, Import, Named};

use crate::CheckCx;
use crate::types::{Ask, Question, Rename, SolidModule, TypeScope};

/// What the plugin says of a 1.x name.
#[derive(Clone, Copy)]
enum Entry {
    /// Renamed to the same function: fixed.
    Same(Rename),
    /// Renamed, and the new name behaves differently: the difference.
    Renamed(&'static str, &'static str),
    /// Removed: the guidance.
    Removed(&'static str),
}

/// eslint-plugin-solid 0.20.1's 1.x names (`createDeferred` and `from` are still exported).
fn entry(name: &str) -> Option<Entry> {
    use Entry::{Removed, Renamed, Same};
    Some(match name {
        "equalFn" => Same(Rename::IsEqual),
        "getListener" => Renamed(
            "getObserver",
            "it returns `null` wherever 2.0 does not track (an effect's apply phase too), where `getListener` gave the running computation",
        ),
        "batch" => Renamed(
            "flush",
            "`flush(fn)` runs `fn` and then drains synchronously; it throws in dev inside an action body and warns inside effect callbacks",
        ),
        "onMount" => Renamed(
            "onSettled",
            "`onSettled` runs after the tree settles, and its return value is treated as a cleanup, so a callback that returns a non-function value is an error in dev",
        ),
        "mergeProps" => Renamed(
            "merge",
            "an explicit `undefined` in a later source now overrides an earlier value instead of falling through",
        ),
        "unwrap" => Renamed(
            "snapshot",
            "`snapshot` returns a copy, not the live underlying object, so identity checks and later store writes are not reflected",
        ),
        "createResource" => Removed(
            "Async derivation is built into Solid 2.0 computations. Use an async `createMemo(async () => ...)` and read it where needed",
        ),
        "createComputed" => Removed(
            "Use `createMemo` for derived values or the two-argument `createEffect(compute, effect)` for side effects",
        ),
        "createSelector" => Removed("Use `createProjection` to derive per-key reactive state"),
        "on" => Removed(
            "Explicit dependencies are built in: use the two-argument `createEffect(compute, effect)` form, where `compute` reads the dependencies",
        ),
        "onError" | "catchError" => Removed(
            "Use `<Errored>` for error UI, or the `error` option of `createEffect(compute, { effect, error })` to handle errors programmatically",
        ),
        "resetErrorBoundaries" => {
            Removed("Error boundaries heal automatically in Solid 2.0 when their sources update")
        }
        "startTransition" | "useTransition" => Removed(
            "Transitions are built in. Read pending state with `isPending(...)` and previous values with `latest(...)`",
        ),
        "observable" => Removed(
            "To consume an Observable or async iterable, adapt it with `from`; to publish a signal, push values out from a `createEffect`",
        ),
        "indexArray" => Removed("Use `mapArray`, which handles index-mode mapping in Solid 2.0"),
        "enableScheduling" => {
            Removed("Scheduling is built into Solid 2.0; there is nothing to enable")
        }
        "createDynamic" => Removed(
            "Use the `dynamic(source)` factory from \"@solidjs/web\", which returns a stable component: `const View = dynamic(() => tag())`, then render `<View {...props} />`",
        ),
        "pipeToWritable" => Removed(
            "Use `renderToStream(fn).pipeTo(writable)`, or its `readable` stream for a `Response` body",
        ),
        "pipeToNodeWritable" => Removed("Use `renderToStream(fn).pipe(writable)`"),
        "splitProps" => Removed(
            "Use `omit` from \"solid-js\" to exclude props, and pass the original props object along",
        ),
        "renderToStringAsync" => Removed(
            "`renderToString` awaits async content in Solid 2.0; use it (or `renderToStream`) instead",
        ),
        "createMutable" | "modifyMutable" => {
            Removed("Use `createStore`; store setters mutate directly in Solid 2.0")
        }
        "produce" => Removed(
            "Store setters receive a mutable draft by default in Solid 2.0; mutate directly in the setter",
        ),
        "Index" => {
            Removed("Use `<For keyed={false}>`, which passes item accessors like `<Index>` did")
        }
        "ErrorBoundary" => Removed("Use `<Errored>` to render a fallback when a child throws"),
        "Suspense" => Removed("Use `<Loading>` to render a fallback while content is pending"),
        "SuspenseList" => Removed(
            "Use `<Reveal>` to coordinate the reveal order of sibling `<Loading>` boundaries",
        ),
        _ => return None,
    })
}

/// The 1.x subpath modules (the plugin's) and what became of each.
fn moved(source: &str) -> Option<&'static str> {
    Some(match source {
        "solid-js/web" => "is now the \"@solidjs/web\" package in Solid 2.0",
        "solid-js/h" => "is now the \"@solidjs/h\" package in Solid 2.0",
        "solid-js/html" => "is now the \"@solidjs/html\" package in Solid 2.0",
        "solid-js/universal" => "is now the \"@solidjs/universal\" package in Solid 2.0",
        "solid-js/store" => {
            "no longer exists in Solid 2.0: its exports are \"solid-js\"'s, where `createStore`'s setter takes a single function that mutates a draft and `reconcile` is `reconcile(value, key)`"
        }
        _ => return None,
    })
}

enum Candidate<'d> {
    Module(&'d Declaration, &'static str),
    Name(&'d Declaration, &'d Named, Entry),
}

/// The trigger, over the module's import statements as written: one that may make a candidate
/// (a 1.x subpath, or a 1.x name imported from a Solid module). A superset of the candidates
/// below, so the declarations' table is built only for a module that may have one.
fn may_have_candidate(program: &oxc_ast::ast::Program<'_>) -> bool {
    use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
    program.body.iter().any(|statement| {
        solid_kernel::work::tick();
        let Statement::ImportDeclaration(declaration) = statement else {
            return false;
        };
        // A specifier with a lone surrogate is no Solid module.
        let Some(source) = declaration.source.value.as_str() else {
            return false;
        };
        moved(source).is_some()
            || (SolidModule::of(source).is_some()
                && declaration.specifiers.iter().flatten().any(|specifier| {
                    matches!(specifier, ImportDeclarationSpecifier::ImportSpecifier(specifier)
                        if entry(&specifier.imported.name()).is_some())
                }))
    })
}

pub(super) fn run(cx: &mut CheckCx<'_, '_>) {
    if !may_have_candidate(&cx.module.program) {
        return;
    }
    let declarations = cx.import_declarations();
    let mut candidates = Vec::new();
    for declaration in declarations.iter() {
        solid_kernel::work::tick();
        if declaration.type_only {
            continue;
        }
        if let Some(moved) = moved(&declaration.source) {
            // A generated declaration (a lowered TSRX module's) has no text to report at.
            if !declaration.source_span.is_empty() {
                candidates.push(Candidate::Module(declaration, moved));
            }
            continue;
        }
        if SolidModule::of(&declaration.source).is_none() {
            continue;
        }
        for named in declarations.named(declaration) {
            if named.type_only || named.span.is_empty() {
                continue;
            }
            if let Some(entry) = entry(&named.imported) {
                candidates.push(Candidate::Name(declaration, named, entry));
            }
        }
    }
    if candidates.is_empty() {
        return;
    }
    // Checked by TypeScript by the module alone (its dialect or pragma): TypeScript reports
    // both forms, silent below whatever the retention says. Asked before it: the retention
    // walks the module (and asks the mode reachability), the module's pragma is already known.
    if cx.file_type_scope() == Some(TypeScope::Checked) {
        return;
    }
    // A name fails only where a build keeps its import: one the module keeps no running use of
    // is dropped by a build that leaves Solid external (the module's own facts, asked before
    // the host's).
    candidates.retain(|candidate| match candidate {
        Candidate::Module(..) => true,
        Candidate::Name(_, named, _) => named
            .local
            .is_some_and(|local| cx.import_use(local).is_ok()),
    });
    if candidates.is_empty() {
        return;
    }
    // Asked only for a candidate: the file's coverage may cost the host a search of the
    // workspace's configs.
    let scope = cx.type_scope();
    if scope == TypeScope::Checked || !cx.solid_host().redirected.is_empty() {
        return;
    }
    let checked = match scope {
        TypeScope::Unchecked => None,
        _ => match cx.checked_question() {
            Some(question) => Some(question),
            None => return,
        },
    };
    for candidate in candidates {
        match candidate {
            Candidate::Module(declaration, moved) => {
                let span = declaration.source_span;
                let message = format!("The \"{}\" module {moved}.", declaration.source);
                let diagnostic = cx.diagnostic(span, message, Vec::new());
                cx.imported_token(
                    span,
                    &Import {
                        source: declaration.source.clone(),
                        imported: String::new(),
                        kind: declaration.kind,
                    },
                );
                ask(
                    cx,
                    Question::new(Ask::MissingModule, span),
                    checked,
                    diagnostic,
                    None,
                );
            }
            Candidate::Name(declaration, named, entry) => {
                let imported = &*named.imported;
                let (message, rename) = match entry {
                    Entry::Same(rename) => (
                        format!(
                            "'{imported}' was renamed to '{}' in Solid 2.0.",
                            rename.as_str()
                        ),
                        Some(rename),
                    ),
                    Entry::Renamed(replacement, difference) => (
                        format!(
                            "'{imported}' was replaced by '{replacement}' in Solid 2.0, which behaves differently: {difference}. Check each call site before renaming."
                        ),
                        None,
                    ),
                    Entry::Removed(guidance) => (
                        format!("'{imported}' was removed in Solid 2.0. {guidance}."),
                        None,
                    ),
                };
                let diagnostic = cx.diagnostic(named.span, message, Vec::new());
                cx.imported_token(
                    named.token,
                    &Import {
                        source: declaration.source.clone(),
                        imported: imported.to_owned(),
                        kind: declaration.kind,
                    },
                );
                let fix = rename.map(|rename| (rename, fix(named, rename)));
                ask(
                    cx,
                    Question::new(Ask::MissingExport, named.token),
                    checked,
                    diagnostic,
                    fix,
                );
            }
        }
    }
}

/// The case behind the gate `missing`: where the file is known unchecked (`checked` is
/// `None`), reported, with `fix` when [`Ask::Renamed`] proves its name links; where coverage
/// is unknown, reported only when the type layer answers `checked` no, and with no fix (one
/// case holds one outcome per answer set).
fn ask(
    cx: &mut CheckCx<'_, '_>,
    missing: Question,
    checked: Option<Question>,
    diagnostic: solid_kernel::Diagnostic,
    fix: Option<(Rename, Suggestion)>,
) {
    match (checked, fix) {
        (Some(checked), _) => cx.ask(vec![missing, checked], None, Some(diagnostic), None),
        (None, Some((rename, fix))) => {
            let mut fixed = diagnostic.clone();
            fixed.suggestions.push(fix);
            let renamed = Question::new(Ask::Renamed(rename), missing.span);
            cx.ask(
                vec![missing, renamed],
                Some(fixed),
                Some(diagnostic.clone()),
                Some(diagnostic),
            );
        }
        (None, None) => cx.ask(vec![missing], Some(diagnostic), None, None),
    }
}

/// `equalFn` → `isEqual as equalFn` (the local name kept), or `equalFn as eq` → `isEqual as
/// eq`: the imported name's token alone is rewritten.
fn fix(named: &Named, rename: Rename) -> Suggestion {
    let to = rename.as_str();
    // Written without `as`: the token is the whole specifier, and the local name is the 1.x
    // name.
    let replacement = if named.span == named.token {
        format!("{to} as {}", named.imported)
    } else {
        to.to_owned()
    };
    Suggestion::new(
        format!("Rename '{}' to '{to}'", named.imported),
        vec![Edit::new(named.token, replacement)],
    )
}
