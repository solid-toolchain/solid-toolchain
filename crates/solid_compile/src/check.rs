//! Checks as an entry point (ARCHITECTURE.md D6): [`check`] runs the JSX transform's analysis
//! and the selected rules ([`solid_check`]) on one `Session`, with no pass and no emit; and
//! [`crate::transform_with_checks`] runs them inside a compile, on the transform's own analysis.

use oxc_allocator::Allocator;
pub use solid_check::{Check, NEEDS, RULES, RuleSetting, recommended, rule};
use solid_kernel::Diagnostic;
use solid_passes::Jsx;

use crate::facts::{attribute_value_candidate, tsrx_session};
use crate::{Session, TransformOptions};

/// What [`check`] runs, and with which options.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct CheckOptions<'t, 'o> {
    /// The options the module is compiled with: the analysis reads what its facts and plans
    /// depend on (as [`crate::analyze`] does), never a printing option; `passes` are ignored
    /// (the rules read the module as written).
    pub transform: &'t TransformOptions<'o>,
    /// The rules to run, each with its severity.
    pub rules: &'t [RuleSetting],
}

impl<'t, 'o> CheckOptions<'t, 'o> {
    pub fn new(transform: &'t TransformOptions<'o>, rules: &'t [RuleSetting]) -> Self {
        Self { transform, rules }
    }
}

/// Analyzes `source` as the JSX transform would (parse, facts, render plans: no pass, no emit,
/// no print) and runs `options.rules` on it. Returns the analysis's own warnings, then the
/// rules' diagnostics in source order. A module that does not parse, or that the analysis
/// refuses, is the compile error `transform` reports; a module `requireImportSource` skips has
/// no diagnostics; a TSRX module gets its analysis's diagnostics only (rules read TSX).
pub fn check(source: &str, options: &CheckOptions<'_, '_>) -> Result<Vec<Diagnostic>, Diagnostic> {
    let transform = options.transform;
    let allocator = Allocator::default();
    let path = transform.filename.unwrap_or("");
    let mut session = if transform.tsrx {
        tsrx_session(&allocator, source, transform)?
    } else {
        let source_type = solid_syntax::source_type(path)?;
        Session::parse(&allocator, source, path, source_type, transform.analysis())?
    };
    if transform
        .require_import_source
        .is_some_and(|required| !session.module().has_jsx_import_source(required))
    {
        return Ok(Vec::new());
    }
    // As the transform prepares the module: `a=<b />` means `a={<b />}`.
    if attribute_value_candidate(session.source()) {
        let allocator = session.allocator();
        solid_syntax::normalize_jsx_attribute_values(allocator, &mut session.module_mut().program);
    }
    debug_assert!(Jsx::NEEDS.contains(NEEDS));
    session.analyze_jsx(Jsx::NEEDS)?;
    session.run_checks(options.rules);
    Ok(session.diagnostics().iter().cloned().collect())
}
