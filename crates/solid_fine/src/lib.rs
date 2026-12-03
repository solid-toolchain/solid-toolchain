//! Fine-grained (function- and element-level) incremental checks: research PoC
//! (`docs/research/fine-grained-incremental.md`). Nothing here is on a default path.
//!
//! - [`anchors`]: identity across edits (stable keys, content hashes, the firewall hashes).
//! - [`parsed`]: one revision's parse and analysis; [`parsed::scratch`], today's per-file path.
//! - [`db`]: the query graph over `solid_incr`, and [`Doc`], one document's incremental checks.
//! - [`edits`]: the realistic edit generator the equivalence fuzzer and the benchmark share.

// A research PoC: lints that ask for API shape are not the point here.
#![allow(
    clippy::too_many_arguments,
    clippy::len_without_is_empty,
    clippy::type_complexity,
    clippy::should_implement_trait
)]

pub mod anchors;
pub mod db;
pub mod edits;
pub mod parsed;

pub use db::Doc;

#[cfg(test)]
mod tests;

use solid_check::RuleSetting;
use solid_kernel::Severity;

/// The slice of rules the PoC computes per anchor: one per hook kind that reads per-function
/// or per-element facts.
pub fn slice_rules() -> Vec<RuleSetting> {
    [
        "solid/no-destructure",
        "solid/prefer-for",
        "solid/self-closing-comp",
    ]
    .iter()
    .map(|id| RuleSetting::new(solid_check::rule(id).expect("rule"), Severity::Warning))
    .collect()
}

/// The project's default checks with only the slice's rules.
pub fn slice_checks() -> solid_project::Checks {
    solid_project::Checks {
        rules: slice_rules(),
        project_rules: Vec::new(),
        ..solid_project::Checks::default()
    }
}

/// Whether `rule` is one of the slice's.
pub fn in_slice(rule: &str) -> bool {
    matches!(
        rule,
        "solid/no-destructure" | "solid/prefer-for" | "solid/self-closing-comp"
    )
}

/// `checks` with only the slice's rules, at the severities `checks` gives them (a host's own
/// configuration: a rule it turned off stays off).
pub fn slice_of(checks: &solid_project::Checks) -> solid_project::Checks {
    solid_project::Checks {
        rules: checks
            .rules
            .iter()
            .filter(|setting| in_slice(setting.check.rule()))
            .cloned()
            .collect(),
        project_rules: Vec::new(),
        ..checks.clone()
    }
}
