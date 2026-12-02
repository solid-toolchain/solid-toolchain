//! `solid/removed-api`: Solid 1.x APIs and forms removed in Solid 2 (eslint-plugin-solid's rule
//! of the same name).
//!
//! One rule id, two parts, each in a module of its own so either can land and change alone:
//! the API part ([`api`]: imports of removed or renamed APIs and modules, `<Ctx.Provider>`) and
//! the compiler's part (the removed 1.x JSX forms, the compiler's own diagnostics under this
//! id). This module only registers the rule and dispatches to the parts.

mod api;
mod exports;

use solid_semantic::Needs;

use crate::{Check, CheckCx};

pub struct RemovedApi;

impl Check for RemovedApi {
    fn rule(&self) -> &'static str {
        "solid/removed-api"
    }

    fn description(&self) -> &'static str {
        "Solid 1.x APIs removed or renamed in Solid 2 (imports, modules, `<Ctx.Provider>`)"
    }

    fn needs(&self) -> Needs {
        // `Ask::Unchecked` only (the API part): the project host answers it.
        Needs::JSX | Needs::TYPES
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // removed-api (API part):begin
        api::imports(cx);
        api::providers(cx);
        // removed-api (API part):end
    }
}
