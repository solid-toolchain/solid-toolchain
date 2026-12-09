//! `solid/imports`: a name imported from one of Solid 2's modules (`solid-js`, `@solidjs/web`)
//! that the module written does not export, where eslint-plugin-solid's table (its `v2` maps)
//! places it in the other (eslint-plugin-solid's rule of the same name).
//!
//! The plugin reports by name. Here the table only names the module a name belongs in; the facts
//! decide whether there is anything to report, and the rule reports only what TypeScript accepts
//! and is wrong under Solid 2.0.4 (D12):
//!
//! - **The import does not link** ([`Ask::MissingExport`], a gate the project host answers
//!   from its resolver's runtime link fact): no file the module written can load for the
//!   importer (every installed copy, every `exports` condition set) exports the name, and the
//!   importer is JavaScript that runs as written. A module loader throws a `SyntaxError`, a
//!   bundler fails the build (`render` from `solid-js`, the plugin's whole `v2` suite).
//! - **The module keeps a use of the binding** that may run in the host's builds
//!   ([`CheckCx::import_use`]): a build that leaves Solid external (Vite's server build, a
//!   library build) drops an import it finds unused, guarded by a condition it folds, or
//!   used as a type only, and then nothing fails (sol-pr32 1). A name
//!   the module written re-exports (`@solidjs/web`'s `For`, `Show`, `untrack`, ... are
//!   `solid-js`'s) is the same binding: it works, and is not reported (gate-pr34 A).
//! - **TypeScript does not check the file** ([`CheckCx::type_scope`], known unchecked): elsewhere
//!   TypeScript reports a missing export itself (TS2305, TS2724), or may.
//! - **The host's resolution is the build's**: no bundler alias the host forwarded touches a
//!   Solid specifier ([`CheckCx::solid_host`], `Host::aliased_away`); one that may, and the
//!   rule is silent. A redirect of the project's own resolver (a `paths` pattern, a workspace
//!   package: `Unproven::Resolver`) is the runtime link fact's to read, per specifier and per
//!   name, and it does (`RuntimeUnknown::PathMapping`, `WorkspacePackage`, ...).
//!
//! Without a project host (the compile's own `check()`, the Vite plugin's `checks`) nothing is
//! reported: the gate is never answered. Type-only specifiers and declarations are left alone,
//! and so are default and namespace imports and `export … from`, as the plugin does.
//!
//! The fix (only when [`Ask::ExportedBy`] answers yes for the preferred module: `import { X }`
//! from it, in this file, links) moves the specifier as written (`render as r`): a declaration
//! holding only that specifier has its module rewritten; otherwise the specifier leaves its
//! braces ([`fix::remove_specifier`]) and joins the preferred module's first named import, or a
//! new declaration before this one when that module has none. A move is offered only where no
//! comment can change hands: none inside the declaration the specifier leaves, none inside the
//! one it joins, none before a new declaration (sol-pr34 5). The original never ran (it does not
//! link), so there is no behaviour to keep but the import's intent.
//!
//! Cost: one pass over the declarations (`CheckCx::import_declarations`, computed once), O(1)
//! per specifier (the table is a match, the target declaration indexed by module); the host
//! answers each (module, name) once per settlement.

use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::imports::{Declaration, Declarations, Import, Named};
use solid_syntax::comments::Meaning;

use crate::fix::{self, PlainComments};
use crate::types::{Ask, Question, SolidModule, TypeScope};
use crate::{Check, CheckCx, FixOutput, Needs};

pub struct Imports;

/// The module eslint-plugin-solid 0.20.1's `v2` table imports a value `name` from: `solid-js`
/// (59 names) or `@solidjs/web` (18). Every one exists there in Solid 2.0.4 (browser and node
/// conditions).
pub fn preferred_source(name: &str) -> Option<&'static str> {
    preferred(name).map(SolidModule::as_str)
}

fn preferred(name: &str) -> Option<SolidModule> {
    match name {
        "createSignal"
        | "createMemo"
        | "createDeferred"
        | "createStore"
        | "createEffect"
        | "createRenderEffect"
        | "createTrackedEffect"
        | "createProjection"
        | "createOptimistic"
        | "createOptimisticStore"
        | "createReaction"
        | "createRoot"
        | "createOwner"
        | "createContext"
        | "useContext"
        | "children"
        | "lazy"
        | "createUniqueId"
        | "createErrorBoundary"
        | "createLoadingBoundary"
        | "createRevealOrder"
        | "onCleanup"
        | "onSettled"
        | "onFlush"
        | "untrack"
        | "until"
        | "from"
        | "flush"
        | "merge"
        | "omit"
        | "mapArray"
        | "repeat"
        | "getOwner"
        | "getObserver"
        | "runWithOwner"
        | "isEqual"
        | "isPending"
        | "latest"
        | "action"
        | "reconcile"
        | "snapshot"
        | "resolve"
        | "refresh"
        | "flatten"
        | "deep"
        | "affects"
        | "dynamicComponent"
        | "isHydrating"
        | "DEV"
        | "For"
        | "Repeat"
        | "Show"
        | "Switch"
        | "Match"
        | "Errored"
        | "Loading"
        | "Reveal"
        | "Hydration"
        | "NoHydration" => Some(SolidModule::Solid),
        "Portal"
        | "Dynamic"
        | "render"
        | "hydrate"
        | "isServer"
        | "renderToString"
        | "renderToStream"
        | "generateHydrationScript"
        | "HydrationScript"
        | "dynamic"
        | "clientOnly"
        | "useHead"
        | "getRequestEvent"
        | "redirect"
        | "reload"
        | "respond"
        | "httpStatus"
        | "httpHeader" => Some(SolidModule::Web),
        _ => None,
    }
}

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta = crate::RuleMeta::new(&Imports, crate::Presets::all(1));

impl Check for Imports {
    /// Reported only where the import does not link: the module does not load as written
    /// (the fix-offer gate, #232 part A).
    fn fix_output(&self) -> FixOutput {
        FixOutput::NotLoaded
    }

    fn rule(&self) -> &'static str {
        "solid/imports"
    }

    fn description(&self) -> &'static str {
        "A name imported from `solid-js` or `@solidjs/web` that the module does not export and eslint-plugin-solid places in the other, in JavaScript that TypeScript does not check"
    }

    /// Review 3 F1: imports of `solid-js` and `@solidjs/web` names: a link fact.
    fn premise_outside_jsx(&self) -> bool {
        true
    }

    fn needs(&self) -> Needs {
        // The project host settles the questions from its resolver's runtime link fact; none
        // reaches the type layer.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The value imports by binding (the fact most rules read already): a name the table
        // places in the other module, or nothing to do. Only then the declarations' table.
        let candidate = cx.imports().iter().any(|(_, import)| {
            SolidModule::of(&import.source).is_some_and(|written| {
                preferred(&import.imported).is_some_and(|preferred| preferred != written)
            })
        });
        if !candidate {
            return;
        }
        // Known checked, or maybe, by the module alone (its dialect or pragma): silent below
        // (TypeScript reports the missing export), whatever the retention says. Asked before
        // it: the retention walks the module and asks the mode reachability.
        if cx
            .file_type_scope()
            .is_some_and(|scope| scope != TypeScope::Unchecked)
        {
            return;
        }
        let declarations = cx.import_declarations();
        // The candidates first: the file's coverage (which may cost the host a search of the
        // workspace's configs) is asked only for a finding.
        let shared: &CheckCx<'_, '_> = cx;
        let candidates: Vec<(&Declaration, &Named, SolidModule)> = declarations
            .iter()
            .filter(|declaration| !declaration.type_only)
            .filter_map(|declaration| Some((declaration, SolidModule::of(&declaration.source)?)))
            .flat_map(|(declaration, written)| {
                declarations
                    .named(declaration)
                    .iter()
                    .filter_map(move |named| {
                        let preferred = preferred(&named.imported)?;
                        // A generated specifier (a lowered TSRX module's) has no text to report at.
                        // One the module keeps no running use of is dropped by a build that
                        // leaves Solid external: nothing fails.
                        (preferred != written
                            && !named.type_only
                            && !named.span.is_empty()
                            && named
                                .local
                                .is_some_and(|local| shared.import_use(local).is_ok()))
                        .then_some((declaration, named, preferred))
                    })
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        // Known unchecked only: where TypeScript checks, or may, the missing export is its to
        // report.
        if cx.type_scope() != TypeScope::Unchecked || cx.solid_host().aliased_away() {
            return;
        }
        for (declaration, named, preferred) in candidates {
            let message = format!(
                "Prefer importing {} from \"{}\".",
                named.imported,
                preferred.as_str()
            );
            let diagnostic = cx.diagnostic(named.span, message, Vec::new());
            cx.imported_token(
                named.token,
                &Import {
                    source: declaration.source.clone(),
                    imported: named.imported.to_string(),
                    kind: declaration.kind,
                },
            );
            let missing = Question::new(Ask::MissingExport, named.token);
            match move_fix(cx, declarations, declaration, named, preferred.as_str()) {
                Some(fix) => {
                    let mut fixed = diagnostic.clone();
                    fixed.suggestions.push(fix);
                    let exported = Question::new(Ask::ExportedBy(preferred), named.token);
                    cx.ask(
                        vec![missing, exported],
                        Some(fixed),
                        Some(diagnostic.clone()),
                        Some(diagnostic),
                    );
                }
                None => cx.ask(vec![missing], Some(diagnostic), None, None),
            }
        }
    }
}

/// The fix moving `named` from `declaration` to `preferred` (module documentation); `None` when
/// the file has no value import of `preferred` (the move would add a module to the file's
/// imports: #72) or a comment stands where the edits could change what it is read with.
fn move_fix(
    cx: &CheckCx<'_, '_>,
    declarations: &Declarations,
    declaration: &Declaration,
    named: &Named,
    preferred: &str,
) -> Option<Suggestion> {
    let message = format!("Import it from \"{preferred}\"");
    declarations.first(preferred)?;
    let literal = declaration.source_span;
    if literal.size() < 2 {
        return None;
    }
    if declaration.specifiers == 1 {
        // `import { X } from "m"` → `import { X } from "p"`: comments, attributes and quotes
        // stay.
        let inner = Span::new(literal.start + 1, literal.end - 1);
        return Some(Suggestion::new(message, vec![Edit::new(inner, preferred)]));
    }
    let oxc_ast::ast::Statement::ImportDeclaration(node) =
        cx.module.program.body.get(declaration.statement as usize)?
    else {
        return None;
    };
    let specifiers = node.specifiers.as_deref()?;
    // A comment inside the declaration may be about the specifier that leaves or about the one
    // beside it, and the comma that goes with the specifier may stand on either side of it
    // (sol-pr34 5): nothing is cut around one.
    if cx.comment_meaning(declaration.span) != Meaning::None {
        return None;
    }
    let mut edits = fix::remove_specifier(
        cx.module,
        specifiers,
        named.index as usize,
        PlainComments::Refuse,
    )
    .edits()?;
    let written = cx
        .source()
        .get(named.span.start as usize..named.span.end as usize)?;
    edits.push(match declarations.first_named(preferred) {
        Some(into) => {
            // A comment there may follow the last specifier (`{ Portal // only this⏎}`): the
            // name written before it would become the moved one.
            if cx.comment_meaning(into.span) != Meaning::None {
                return None;
            }
            let last = declarations.named(into).last()?.span.end;
            Edit::new(Span::empty(last), format!(", {written}"))
        }
        None => {
            // A new declaration before this one: only where no comment precedes it (one that
            // applies to the next statement would apply to the new one).
            let previous = declaration
                .statement
                .checked_sub(1)
                .and_then(|index| cx.module.program.body.get(index as usize))
                .map_or(0, |statement| oxc_span::GetSpan::span(statement).end);
            if cx.comment_meaning(Span::new(previous, declaration.span.start)) != Meaning::None {
                return None;
            }
            let quote = cx
                .source()
                .get(literal.start as usize..=literal.start as usize)?;
            Edit::new(
                Span::empty(declaration.span.start),
                format!("import {{ {written} }} from {quote}{preferred}{quote};\n"),
            )
        }
    });
    edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
    Some(Suggestion::new(message, edits))
}
