//! #86: an alias entry the host can still ask its resolver about (`Alias::OpaqueSolidAsk`, the
//! Vite plugin's entry for another plugin's `resolveId` hook) reads as keeping Solid's packages
//! in place, in one check run, and the compile says whether a check whose outcome rests on that
//! reported something (`Output::identity_read`): the host asks its resolver only for such a
//! module, and compiles it again with the entry opaque when the answer is no. Those checks'
//! errors fail the compile through no path (no pass stage, no emit); every other check's
//! errors fail it as without the entry.

use solid_compile::check::RuleSetting;
use solid_compile::host::{Alias, Known, RenderConfig};
use solid_compile::{
    Bundler, Generate, Output, Passes, RefreshPass, Severity, SourceNamesPass, SsrOptions,
    TransformOptions,
};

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

/// The pass stages a compile can run before the JSX transform: none, `lazy`, the dev
/// server's `sourceNames`, and `refresh` (the client's), each on its own and all together.
fn stages() -> Vec<(&'static str, Passes<'static>)> {
    let names = || {
        Some(SourceNamesPass {
            locations: true,
            root: None,
        })
    };
    let refresh = || {
        Some(RefreshPass {
            bundler: Bundler::Vite,
            fix_render: true,
            granular: true,
            import_source: None,
            root: None,
        })
    };
    vec![
        ("none", Passes::default()),
        (
            "lazy",
            Passes {
                lazy: true,
                ..Default::default()
            },
        ),
        (
            "sourceNames",
            Passes {
                source_names: names(),
                ..Default::default()
            },
        ),
        (
            "refresh",
            Passes {
                refresh: refresh(),
                ..Default::default()
            },
        ),
        (
            "all",
            Passes {
                source_names: names(),
                lazy: true,
                refresh: refresh(),
            },
        ),
    ]
}

fn compile(
    source: &str,
    aliases: Known<Vec<Alias>>,
    rules: &[(&str, Severity)],
    passes: Passes<'_>,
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
        passes,
    };
    let rules: Vec<RuleSetting> = rules
        .iter()
        .map(|(rule, severity)| {
            RuleSetting::new(
                solid_compile::check::rule(rule).expect("the rule"),
                *severity,
            )
        })
        .collect();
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
fn an_askable_entry_reads_kept_and_says_a_report_rests_on_it() {
    for (stage, passes) in stages() {
        let run =
            |aliases| compile(RESTATED, aliases, &[(RULE, Severity::Warning)], passes).unwrap();
        // No bundler: the premise stands, nothing to ask.
        let premise = run(Known::Unknown);
        assert_eq!(codes(&premise), [RULE], "{stage}");
        assert!(!premise.identity_read);
        // An entry the host cannot ask about: silent.
        let opaque = run(Known::Known(vec![Alias::Opaque]));
        assert!(opaque.diagnostics.is_empty(), "{stage}");
        assert!(!opaque.identity_read);
        // One it can: reported, on the condition the host checks.
        let ask = run(Known::Known(vec![Alias::OpaqueSolidAsk]));
        assert_eq!(codes(&ask), [RULE], "{stage}");
        assert!(ask.identity_read, "{stage}");
        // Another reason holds the identity unproven: silent, nothing to ask.
        let aliased = run(Known::Known(vec![
            Alias::Text {
                find: "solid-js".into(),
                replacement: "/shim".into(),
            },
            Alias::OpaqueSolidAsk,
        ]));
        assert!(aliased.diagnostics.is_empty(), "{stage}");
        assert!(!aliased.identity_read);
    }
}

/// opus-pr120 B1: with a pass stage before the transform (the dev server's `sourceNames` and
/// `refresh`), the identity-resting error failed the stage before the host could ask.
#[test]
fn an_error_that_rests_on_it_fails_nothing_on_any_path() {
    for (stage, passes) in stages() {
        let ask = compile(
            RESTATED,
            Known::Known(vec![Alias::OpaqueSolidAsk]),
            &[(RULE, Severity::Error)],
            passes,
        )
        .unwrap_or_else(|error| panic!("{stage}: {}", error.message));
        assert!(ask.identity_read, "{stage}");
        assert_eq!(ask.diagnostics[0].severity, Severity::Error, "{stage}");
        assert!(!ask.code.is_empty(), "{stage}");
        // Without an entry to ask about, the same error fails the compile as before.
        assert!(
            compile(RESTATED, Known::Unknown, &[(RULE, Severity::Error)], passes).is_err(),
            "{stage}"
        );
    }
}

/// opus-pr120 follow-up 5: only the rules whose outcome rests on the identity are exempt. An
/// error of a rule that reads none of it fails the compile with the entry, as without it.
#[test]
fn an_unrelated_error_still_fails() {
    const OTHER: &str = "solid/no-react-specific-props";
    let source = "// @ts-nocheck\nimport { createMemo } from \"solid-js\";\nexport const m = createMemo(() => 1, { lazy: false });\nexport const a = <div className=\"x\" />;\n";
    for (stage, passes) in stages() {
        let Err(error) = compile(
            source,
            Known::Known(vec![Alias::OpaqueSolidAsk]),
            &[(RULE, Severity::Warning), (OTHER, Severity::Error)],
            passes,
        ) else {
            panic!("{stage}: the unrelated error did not fail the compile");
        };
        assert_eq!(error.code, OTHER, "{stage}");
    }
}
