//! `solid/imports`: a name imported from one of Solid 2's modules (`solid-js`, `@solidjs/web`)
//! that the module written does not export, where eslint-plugin-solid's table (its `v2` maps)
//! places it in the other (eslint-plugin-solid's rule of the same name).
//!
//! The plugin reports by name. Here the table only names the module a name belongs in; the facts
//! decide whether there is anything to report, and the rule reports only what TypeScript accepts
//! and is wrong under Solid 2.0.4 (D12):
//!
//! - **The import is broken** ([`Ask::MissingExport`], a gate the project host answers from the
//!   module summaries, D8): the module written, as the importer resolves it, provably does not
//!   export the name. An ES module importing it fails to link (`render` from `solid-js`, the
//!   plugin's whole `v2` suite). A name the module written re-exports (`@solidjs/web`'s `For`,
//!   `Show`, `untrack`, ... are `solid-js`'s) is the same binding: it works, and is not reported
//!   (gate-pr34 A).
//! - **TypeScript does not check the file** ([`CheckCx::type_scope`]): elsewhere TypeScript
//!   reports a missing export itself (TS2305, TS2724). Unchecked (`// @ts-nocheck`, JavaScript
//!   the coverage fact proves no program checks): asked at once. Unknown: only with the type
//!   layer's [`Ask::Checked`] answering no. Checked: nothing.
//! - **The host's resolution is the build's**: no bundler alias the host forwarded touches a
//!   Solid specifier ([`CheckCx::solid_host`]); one that may, and the rule is silent.
//!
//! Without a project host (the compile's own `check()`, the Vite plugin's `checks`) nothing is
//! reported: the gate is never answered. Type-only specifiers and declarations are left alone
//! (TypeScript checks every file that can write one), and so are default and namespace imports
//! and `export … from`, as the plugin does.
//!
//! The fix (only in a file known unchecked, and only when [`Ask::PreferredExport`] answers yes:
//! the importer's own value import of the preferred module exports the name, so the moved
//! import links to that declaration) moves the specifier as written (`render as r`): a
//! declaration holding only that specifier has its module rewritten; otherwise the specifier
//! leaves its braces ([`fix::remove_specifier`]: comments stay correct, a meaningful one inside
//! refuses) and joins the preferred module's first named import, or a new declaration before
//! this one when that module has none (refused when a comment precedes this declaration: it
//! may apply to the next statement). The original never ran (it does not link), so there is
//! no behaviour to keep but the import's intent.
//!
//! Cost: one pass over the declarations (`CheckCx::import_declarations`, computed once), O(1)
//! per specifier (the table is a match, the target declaration indexed by module); the host
//! answers each (module, name) once per settlement.

use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::imports::{Declaration, Declarations, Import, Named};
use solid_syntax::comments::Meaning;

use crate::fix::{self, PlainComments};
use crate::types::{Ask, Question, TypeScope};
use crate::{Check, CheckCx, Needs};

pub struct Imports;

/// The module eslint-plugin-solid 0.20.1's `v2` table imports a value `name` from: `solid-js`
/// (59 names) or `@solidjs/web` (18). Every one exists there in Solid 2.0.4 (browser and node
/// conditions).
pub fn preferred_source(name: &str) -> Option<&'static str> {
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
        | "NoHydration" => Some(SOLID),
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
        | "httpHeader" => Some(WEB),
        _ => None,
    }
}

const SOLID: &str = "solid-js";
const WEB: &str = "@solidjs/web";

impl Check for Imports {
    fn rule(&self) -> &'static str {
        "solid/imports"
    }

    fn description(&self) -> &'static str {
        "A name imported from `solid-js` or `@solidjs/web` that the module does not export and eslint-plugin-solid places in the other, where TypeScript does not check the file"
    }

    fn needs(&self) -> Needs {
        // The project host settles the export questions from the summaries; only the coverage
        // question of a file it cannot place reaches the type layer.
        Needs::JSX | Needs::TYPES
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The value imports by binding (the fact most rules read already): a name the table
        // places in the other module, or nothing to do. Only then the declarations' table.
        let candidate = cx.imports().iter().any(|(_, import)| {
            matches!(&*import.source, SOLID | WEB)
                && preferred_source(&import.imported)
                    .is_some_and(|preferred| preferred != &*import.source)
        });
        if !candidate {
            return;
        }
        let declarations = cx.import_declarations();
        // The candidates first: the file's coverage (which may cost the host a search of the
        // workspace's configs) is asked only for a finding.
        let candidates: Vec<(&Declaration, &Named, &'static str)> = declarations
            .iter()
            .filter(|declaration| !declaration.type_only)
            .filter(|declaration| matches!(&*declaration.source, SOLID | WEB))
            .flat_map(|declaration| {
                declarations
                    .named(declaration)
                    .iter()
                    .filter_map(move |named| {
                        let preferred = preferred_source(&named.imported)?;
                        // A generated specifier (a lowered TSRX module's) has no text to report at.
                        (preferred != &*declaration.source
                            && !named.type_only
                            && !named.span.is_empty())
                        .then_some((declaration, named, preferred))
                    })
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        let scope = cx.type_scope();
        if scope == TypeScope::Checked || !cx.solid_host().redirected.is_empty() {
            return;
        }
        let checked = match scope {
            TypeScope::Unchecked => None,
            // Asked of the type layer: nothing without one.
            _ => match cx.checked_question() {
                Some(question) => Some(question),
                None => return,
            },
        };
        for (declaration, named, preferred) in candidates {
            let message = format!("Prefer importing {} from \"{preferred}\".", named.imported);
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
            match checked {
                // Reported when TypeScript is proven not to check the file: no fix (the case
                // has one outcome to carry it, the coverage question's no).
                Some(checked) => {
                    cx.ask(vec![checked, missing], None, Some(diagnostic), None);
                }
                None => match move_fix(cx, declarations, declaration, named, preferred) {
                    Some(fix) => {
                        let mut fixed = diagnostic.clone();
                        fixed.suggestions.push(fix);
                        let exported = Question::new(Ask::PreferredExport, named.token);
                        cx.ask(
                            vec![missing, exported],
                            Some(fixed),
                            Some(diagnostic.clone()),
                            Some(diagnostic),
                        );
                    }
                    None => cx.ask(vec![missing], Some(diagnostic), None, None),
                },
            }
        }
    }
}

/// The fix moving `named` from `declaration` to `preferred` (module documentation); `None` when
/// the file has no value import of `preferred` (what the moved import would resolve to is then
/// not the host's to tell) or an edit would not keep the comments correct.
fn move_fix(
    cx: &CheckCx<'_, '_>,
    declarations: &Declarations,
    declaration: &Declaration,
    named: &Named,
    preferred: &str,
) -> Option<Suggestion> {
    let message = format!("Import it from \"{preferred}\"");
    // The importer's own resolution of `preferred` is the one the host answers for.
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
    let mut edits = fix::remove_specifier(
        cx.module,
        specifiers,
        named.index as usize,
        PlainComments::Drop,
    )
    .edits()?;
    let written = cx
        .source()
        .get(named.span.start as usize..named.span.end as usize)?;
    edits.push(match declarations.first_named(preferred) {
        Some(into) => {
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
