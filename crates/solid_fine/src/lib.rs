//! Fine-grained (function- and element-level) incremental checks: research PoC
//! (`docs/research/fine-grained-incremental.md`). Nothing here is on a default path.
//!
//! - [`anchors`]: identity across edits (stable keys, content hashes, the firewall hashes).
//! - [`parsed`]: one revision's parse and analysis; [`parsed::scratch`], today's per-file path.
//! - [`db`]: the query graph over `solid_incr`, and [`Doc`], one document's incremental checks.
//! - [`edits`]: the realistic edit generator the equivalence fuzzer and the benchmark share.

pub mod anchors;
pub mod db;
pub mod edits;
pub mod parsed;

pub use db::Doc;

use solid_check::RuleSetting;
use solid_kernel::Severity;

/// The slice of rules the PoC computes per anchor: one per hook kind that reads per-function
/// or per-element facts.
pub fn slice_rules() -> Vec<RuleSetting> {
    ["solid/no-destructure", "solid/prefer-for", "solid/self-closing-comp"]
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
