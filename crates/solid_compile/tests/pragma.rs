//! Review 4 B3: a compile with `requireImportSource` set checks only the modules whose pragma
//! names that source, and compiles them with Solid's transform: their JSX is Solid's whatever
//! the pragma names (`RenderConfig::pragma_ignored` known `true`). The golden
//! `latest-loading-born-row-5073.spec.tsx` with `/** @jsxImportSource solid-js */` and
//! `requireImportSource: "solid-js"` (napi probe `t5.cjs`; `@solidjs/babel-plugin` 2.0.3
//! compiles it too): `<Page wrap={wrap} />` passes a constant per render, so
//! `solid/components-return-once` is silent, as with the option unset.

use solid_compile::check::{CheckOptions, RuleSetting, check};
use solid_compile::{DomOptions, Generate, Severity, TransformOptions};

const RULE: &str = "solid/components-return-once";

fn options(require_import_source: Option<&str>) -> TransformOptions<'_> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("/x/Page.tsx"),
        require_import_source,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &[],
        lower_show: true,
        generate: Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable: false,
            context_to_custom_elements: true,
            omit_quotes: true,
            omit_attribute_spacing: true,
            inline_styles: true,
            omit_nested_closing_tags: false,
            omit_last_closing_tag: true,
            validate: true,
            wrap_conditionals: true,
            effect_wrapper: Some("effect"),
            dev: false,
            delegate_events: true,
            delegated_events: &[],
            memo_wrapper: Some("memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        }),
        passes: Default::default(),
    }
}

fn reports(source: &str, require_import_source: Option<&str>) -> usize {
    let transform = options(require_import_source);
    let rules = [RuleSetting::new(
        solid_compile::check::rule(RULE).expect("the rule"),
        Severity::Warning,
    )];
    check(source, &CheckOptions::new(&transform, &rules))
        .unwrap_or_else(|error| panic!("{}", error.message))
        .into_iter()
        .filter(|diagnostic| diagnostic.code == RULE)
        .count()
}

#[test]
fn a_required_import_source_leaves_the_module_solid_s() {
    let golden = include_str!(
        "../../../conformance/solid/packages/web/test/latest-loading-born-row-5073.spec.tsx"
    );
    let (_, body) = golden
        .split_once("*/\n")
        .expect("the golden's leading comment");
    for pragma in ["solid-js", "@solidjs/web"] {
        let source = format!("/** @jsxImportSource {pragma} */\n{body}");
        for required in [None, Some(pragma)] {
            assert_eq!(reports(&source, required), 0, "{pragma} {required:?}");
        }
    }
    // The golden as written: Solid's runtime under the next transform's reading too.
    assert_eq!(reports(golden, None), 0);
}
