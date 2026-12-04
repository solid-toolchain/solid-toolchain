//! #86: an alias entry the host can still ask its resolver about (`Alias::OpaqueSolidAsk`, the
//! Vite plugin's entry for another plugin's `resolveId` hook) reads as keeping Solid's packages
//! in place, in one check run, and the compile says whether its checks read that
//! (`Output::identity_read`): the host asks its resolver only for such a module, and compiles
//! it again with the entry opaque when the answer is no. A check's error there does not fail
//! the compile.

use solid_compile::check::RuleSetting;
use solid_compile::host::{Alias, Known, RenderConfig};
use solid_compile::{Generate, Output, Passes, Severity, SsrOptions, TransformOptions};

const RULE: &str = "solid/no-restated-default-options";
const RESTATED: &str = "// @ts-nocheck\nimport { createMemo } from \"solid-js\";\nexport const m = createMemo(() => 1, { lazy: false });\n";

fn ssr() -> SsrOptions<'static> {
    SsrOptions {
        module_name: "@solidjs/web",
        hydratable: false,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev: false,
    }
}

fn compile(
    source: &str,
    aliases: Known<Vec<Alias>>,
    severity: Severity,
    lazy: bool,
) -> Result<Output, solid_compile::Diagnostic> {
    let built_ins = solid_compile::default_built_ins();
    let render = RenderConfig {
        aliases,
        ..RenderConfig::UNKNOWN
    };
    let options = TransformOptions {
        host: solid_semantic::host::Host {
            render: &render,
            ..Default::default()
        },
        server_directive: Some("use server"),
        filename: Some("input.jsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
        generate: Generate::Ssr(ssr()),
        // With a pass before the transform, the checks run on the session (`prepare`).
        passes: Passes {
            lazy,
            ..Default::default()
        },
    };
    let rules = [RuleSetting::new(
        solid_compile::check::rule(RULE).expect("the rule"),
        severity,
    )];
    solid_compile::transform_with_checks(source, &options, None, &rules)
}

fn codes(output: &Output) -> Vec<&str> {
    output
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn an_askable_entry_reads_kept_and_says_it_was_read() {
    for lazy in [false, true] {
        let run = |aliases| compile(RESTATED, aliases, Severity::Warning, lazy).unwrap();
        // No bundler: the premise stands, nothing to ask.
        let premise = run(Known::Unknown);
        assert_eq!(codes(&premise), [RULE]);
        assert!(!premise.identity_read);
        // An entry the host cannot ask about: silent.
        let opaque = run(Known::Known(vec![Alias::Opaque]));
        assert!(opaque.diagnostics.is_empty());
        assert!(!opaque.identity_read);
        // One it can: reported, on the condition the host checks.
        let ask = run(Known::Known(vec![Alias::OpaqueSolidAsk]));
        assert_eq!(codes(&ask), [RULE], "{lazy}");
        assert!(ask.identity_read);
        // Another reason holds the identity unproven: silent, nothing to ask.
        let aliased = run(Known::Known(vec![
            Alias::Text {
                find: "solid-js".into(),
                replacement: "/shim".into(),
            },
            Alias::OpaqueSolidAsk,
        ]));
        assert!(aliased.diagnostics.is_empty());
        assert!(!aliased.identity_read);
    }
}

#[test]
fn an_error_that_reads_it_fails_nothing() {
    let ask = compile(
        RESTATED,
        Known::Known(vec![Alias::OpaqueSolidAsk]),
        Severity::Error,
        false,
    )
    .expect("the host decides");
    assert!(ask.identity_read);
    assert_eq!(ask.diagnostics[0].severity, Severity::Error);
    // Without an entry to ask about, the error fails the compile as before.
    assert!(compile(RESTATED, Known::Unknown, Severity::Error, false).is_err());
}
