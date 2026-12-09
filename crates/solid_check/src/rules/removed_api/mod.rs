//! `solid/removed-api`: Solid 1.x APIs and forms removed in Solid 2 (eslint-plugin-solid's rule
//! of the same name, MIT), reported only where they fail under Solid 2.0.4 and TypeScript does
//! not report them first (D12). One rule id, in two parts, each deciding from facts only:
//!
//! - [`api`]: an import of a 1.x name from `solid-js` or `@solidjs/web` that no installed copy
//!   exports (the runtime link fact `solid/imports` reads: [`crate::types::Ask::MissingExport`]),
//!   and an import from a 1.x subpath (`solid-js/web`, `/store`, `/h`, `/html`, `/universal`)
//!   that no installed copy's `exports` names ([`crate::types::Ask::MissingModule`]). The
//!   plugin's table gives only the migration message; the facts decide whether there is
//!   anything to report. Only fix: `isEqual as equalFn`, where `isEqual` is proven to link
//!   ([`crate::types::Ask::Renamed`]).
//! - [`jsx`]: the removed 1.x JSX attribute forms (`classList`, `on:`, `oncapture:`, `attr:`,
//!   `bool:`, `use:`) where the build's web backend refuses them: the compiler's own verdict
//!   (`solid_plan::effective::Verdict::RemovedAttribute`, every one, not only the first) in
//!   the output mode the host says it builds ([`crate::CheckCx::host_modes`]), renamed to this
//!   rule's id. A compile reports its own error ([`crate::CheckCx::host_compiles`]): one owner
//!   per problem.
//! - [`provider`]: `<Theme.Provider>` where `Theme` is Solid's `createContext` result, which
//!   has no `Provider` in Solid 2 (creating the element throws).
//!
//! The three report disjoint spans (import specifiers and module literals; attributes; tag
//! names).

mod api;
mod jsx;
mod provider;

use oxc_ast::ast::JSXElement;
use solid_semantic::Needs;

use crate::{Check, CheckCx, FixOutput, Visits};

pub struct RemovedApi;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&RemovedApi, crate::Presets::v2(2, 2));

impl Check for RemovedApi {
    /// Its fixes rename an import that does not link: the module does not load as written
    /// (the fix-offer gate, #232 part A).
    fn fix_output(&self) -> FixOutput {
        FixOutput::NotLoaded
    }

    fn rule(&self) -> &'static str {
        "solid/removed-api"
    }

    fn description(&self) -> &'static str {
        "Solid 1.x APIs and forms that fail under Solid 2: imports of removed names and modules, the 1.x attribute forms the configured web compile refuses (`classList`, `on:`, `oncapture:`, `attr:`, `bool:`, `use:`), and a context's `.Provider`"
    }

    /// Review 3 F1: imports of removed names fail to link whoever compiles the JSX (its JSX forms are skipped there).
    fn premise_outside_jsx(&self) -> bool {
        true
    }

    fn needs(&self) -> Needs {
        // The project host settles the import questions from its resolver's runtime link fact;
        // the coverage and TS2322 questions go to the type layer.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        api::run(cx);
        // A context's `.Provider` and the 1.x attribute forms are Solid's JSX: not where
        // another runtime compiles it.
        if !cx.jsx_elsewhere() {
            provider::run(cx);
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        if !cx.jsx_elsewhere() {
            jsx::element(cx, element);
        }
    }
}
