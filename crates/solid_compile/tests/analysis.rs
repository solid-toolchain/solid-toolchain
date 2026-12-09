//! Facts and plans depend on `AnalysisOptions` alone (ARCHITECTURE.md D2): every output mode,
//! with any printing options, gets the same facts and plans from the same `AnalysisOptions`,
//! through the pipeline `transform_module` runs. That is what lets one analysis serve several
//! compiles of a file. What a mode changes about meaning is a field of `AnalysisOptions`
//! (`TransformOptions::analysis`), and printing options derive equal ones.

use std::path::Path;

use oxc_allocator::Allocator;
use solid_compile::{
    AnalysisOptions, DomOptions, DynamicOptions, Generate, Session, SsrOptions, TransformOptions,
    UniversalOptions, analyze_transform,
};
use solid_kernel::Document;

fn dom() -> DomOptions<'static> {
    DomOptions {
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
    }
}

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

const ELEMENTS: &[&str] = &["div", "span", "p", "a", "li", "ul", "button", "input"];

/// Every mode, and variants that change only how a mode prints.
fn modes(elements: &[String]) -> Vec<(&'static str, Generate<'_>)> {
    vec![
        ("dom", Generate::Dom(dom())),
        (
            "dom/printing",
            Generate::Dom(DomOptions {
                hydratable: true,
                dev: true,
                delegate_events: false,
                omit_quotes: false,
                omit_attribute_spacing: false,
                inline_styles: false,
                omit_last_closing_tag: false,
                validate: false,
                effect_wrapper: Some("createRenderEffect"),
                binding_names: true,
                component_names: true,
                context_to_custom_elements: false,
                ..dom()
            }),
        ),
        ("ssr", Generate::Ssr(ssr())),
        (
            "ssr/printing",
            Generate::Ssr(SsrOptions {
                hydratable: true,
                dev: true,
                hoist_props: false,
                validate: false,
                component_names: true,
                ..ssr()
            }),
        ),
        (
            "universal",
            Generate::Universal(UniversalOptions {
                module_name: "r-custom",
                effect_wrapper: Some("effect"),
                memo_wrapper: Some("memo"),
                wrap_conditionals: true,
            }),
        ),
        (
            "dynamic",
            Generate::Dynamic(DynamicOptions {
                dom: dom(),
                module_name: "r-custom",
                elements,
            }),
        ),
    ]
}

fn options<'o>(generate: Generate<'o>, built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: true,
        generate,
        passes: Default::default(),
    }
}

/// The analysis of `source` under `generate`'s pipeline with `analysis`, as text.
fn analyzed(
    source: &str,
    filename: &str,
    options: &TransformOptions<'_>,
    analysis: &AnalysisOptions<'_>,
) -> Option<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, filename);
    let module = solid_syntax::parse(&allocator, &document).ok()?;
    let mut session = Session::new(&allocator, module, filename, *analysis);
    Some(format!(
        "{:#?}",
        analyze_transform(&mut session, options).map_err(|error| error.message)
    ))
}

/// The JSX inputs beside this crate: the snapshot harness's probes and Solid's Babel-plugin
/// fixtures.
fn inputs() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    let mut visit = vec![
        root.join("crates/solid_diff/probes"),
        root.join("conformance/solid/packages/babel-plugin/test"),
    ];
    while let Some(dir) = visit.pop() {
        for entry in std::fs::read_dir(&dir).expect("readable") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                visit.push(path);
                continue;
            }
            let probe = matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("tsx" | "jsx")
            ) && path.to_string_lossy().contains("probes");
            let fixture = path.file_name().is_some_and(|name| name == "code.js");
            if probe || fixture {
                let filename = if fixture { "input.jsx" } else { "input.tsx" };
                found.push((
                    path.display().to_string(),
                    filename.to_owned(),
                    std::fs::read_to_string(&path).expect("utf-8"),
                ));
            }
        }
    }
    found.sort();
    found
        .into_iter()
        .map(|(path, filename, source)| (format!("{path}\t{filename}"), source))
        .collect()
}

fn every_mode_gets_the_same_analysis_from_the_same_options(key_index: usize) {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    let modes: Vec<(&str, TransformOptions<'_>)> = modes(&elements)
        .into_iter()
        .map(|(name, generate)| (name, options(generate, &built_ins)))
        .collect();
    let keys: Vec<AnalysisOptions<'_>> = modes
        .iter()
        .map(|(_, options)| options.analysis())
        .collect();
    assert_eq!(keys.len(), KEYS, "one test per mode's key");
    let key = &keys[key_index];
    let inputs = inputs();
    assert!(inputs.len() > 350, "{} inputs", inputs.len());
    let mut compared = 0;
    for (name, source) in &inputs {
        let (path, filename) = name.split_once('\t').expect("tab");
        let mut first: Option<(&str, String)> = None;
        for (mode, options) in &modes {
            let Some(analysis) = analyzed(source, filename, options, key) else {
                break;
            };
            match &first {
                None => first = Some((mode, analysis)),
                Some((first_mode, expected)) => {
                    compared += 1;
                    assert!(
                        *expected == analysis,
                        "{path}: {first_mode} and {mode} analyze differently under {key:?}"
                    );
                }
            }
        }
    }
    // Over every key, as one test asserted before the split: more than 10,000 comparisons.
    assert!(compared * KEYS > 10_000, "{compared} comparisons");
}

/// The modes' keys: one test each (they are independent), so the runner spreads them.
const KEYS: usize = 6;

#[test]
fn every_mode_gets_the_same_analysis_under_the_dom_key() {
    every_mode_gets_the_same_analysis_from_the_same_options(0);
}

#[test]
fn every_mode_gets_the_same_analysis_under_the_dom_printing_key() {
    every_mode_gets_the_same_analysis_from_the_same_options(1);
}

#[test]
fn every_mode_gets_the_same_analysis_under_the_ssr_key() {
    every_mode_gets_the_same_analysis_from_the_same_options(2);
}

#[test]
fn every_mode_gets_the_same_analysis_under_the_ssr_printing_key() {
    every_mode_gets_the_same_analysis_from_the_same_options(3);
}

#[test]
fn every_mode_gets_the_same_analysis_under_the_universal_key() {
    every_mode_gets_the_same_analysis_from_the_same_options(4);
}

#[test]
fn every_mode_gets_the_same_analysis_under_the_dynamic_key() {
    every_mode_gets_the_same_analysis_from_the_same_options(5);
}

/// Printing options derive the same key; what a mode changes about meaning is a field.
#[test]
fn printing_options_do_not_change_the_analysis_key() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    let modes: Vec<(&str, TransformOptions<'_>)> = modes(&elements)
        .into_iter()
        .map(|(name, generate)| (name, options(generate, &built_ins)))
        .collect();
    let keys: Vec<(&str, AnalysisOptions<'_>)> = modes
        .iter()
        .map(|(name, options)| (*name, options.analysis()))
        .collect();
    let key = |name: &str| keys.iter().find(|(mode, _)| *mode == name).unwrap().1;
    assert_eq!(key("dom"), key("dom/printing"));
    assert_eq!(key("ssr"), key("ssr/printing"));
    // The client and the server read a module the same way: one key (D3's cache shares it).
    assert_eq!(key("ssr"), key("dom"));
    assert_eq!(key("ssr/printing"), key("dom/printing"));
    assert!(key("universal").universal && key("universal").dom_elements.is_none());
    assert_eq!(
        key("dynamic").dom_elements.map(<[String]>::len),
        Some(ELEMENTS.len())
    );
}

/// The client and SSR compiles of a module, each under its own mode's key, get equal facts and
/// plans: one analysis serves both (ARCHITECTURE.md D3).
#[test]
fn client_and_server_share_their_analysis() {
    let built_ins = solid_compile::default_built_ins();
    let elements: Vec<String> = ELEMENTS.iter().map(|tag| (*tag).to_owned()).collect();
    let modes: Vec<(&str, TransformOptions<'_>)> = modes(&elements)
        .into_iter()
        .filter(|(name, _)| name.starts_with("dom") || name.starts_with("ssr"))
        .map(|(name, generate)| (name, options(generate, &built_ins)))
        .collect();
    let mut compared = 0;
    for (name, source) in &inputs() {
        let (path, filename) = name.split_once('\t').expect("tab");
        let mut first: Option<(&str, String)> = None;
        for (mode, options) in &modes {
            let Some(analysis) = analyzed(source, filename, options, &options.analysis()) else {
                break;
            };
            match &first {
                None => first = Some((mode, analysis)),
                Some((first_mode, expected)) => {
                    compared += 1;
                    assert!(
                        *expected == analysis,
                        "{path}: {first_mode} and {mode} analyze differently under their own keys"
                    );
                }
            }
        }
    }
    assert!(compared > 1_000, "{compared} comparisons");
}
