//! Fuzz findings that are fixed: each probe has every property of `solid_fuzz::properties`,
//! which the gate's iterations need not reach. The probe's leading comment goes first: the span
//! property skips a module with comments.
#![cfg(feature = "harness")]

use solid_diff::inputs::{Input, InputKind};
use solid_fuzz::{check, gate_tasks};

/// The `solid/module-declaration-position` probes also hold under the span property: with the
/// spans scrambled, the fixes' token lookups fail and the error comes without a fix, never a
/// panic.
const PROBES: &[&str] = &[
    "dom-export-in-block-spans.tsx",
    "dom-labeled-import.tsx",
    "ssr-import-in-function-hoist-props.tsx",
    "ssr-export-in-function.tsx",
    // #55: two `__proto__` props once emitted two `__proto__: value` entries in one object
    // literal (the `valid` property).
    "dom-props-proto.tsx",
];

#[test]
fn fixed_findings_violate_no_property() {
    let tasks = gate_tasks();
    for name in PROBES {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../solid_diff/probes")
            .join(name);
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let source: String = source
            .lines()
            .skip_while(|line| line.starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let input = Input {
            kind: InputKind::of(name),
            filename: (*name).to_owned(),
            path,
            source,
        };
        let outcome = check(&input, &tasks);
        assert!(
            outcome.as_ref().is_ok_and(Vec::is_empty),
            "{name}: {outcome:?}"
        );
    }
}
