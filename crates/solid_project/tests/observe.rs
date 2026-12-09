//! The store's record of a file taken from a compile's own session (`Project::observer`,
//! `solid_compile::transform_observed`: the Vite dev server parses a module once for its
//! compile and its project store, ARCHITECTURE.md D10). Over every JSX input of the
//! repository and the fetched corpus, under the option sets a Vite dev server compiles with:
//!
//! - the compile prints and reports exactly what it does without the observer;
//! - where the observer recorded the file, the store holds what its own load computes
//!   (imports, summary, single-file diagnostics, cross-module uses, the cross-module
//!   diagnostics after the dirty walk);
//! - it declines only where the store's analysis would differ (a bare JSX attribute value,
//!   which the analysis normalizes first).

use solid_compile::{
    Bundler, DomOptions, Generate, Passes, RefreshPass, SourceNamesPass, SsrOptions,
    TransformOptions,
};
use solid_project::{Checks, Project, ProjectRule, ProjectRuleSetting, RelativeResolver};

/// The store a dev server keeps: no single-file rule (the compile runs those), the
/// cross-module rule.
fn dev_checks() -> Checks {
    Checks {
        rules: Vec::new(),
        project_rules: vec![ProjectRuleSetting {
            rule: ProjectRule::NoAccessorAsProp,
            severity: solid_compile::Severity::Warning,
        }],
        ..Checks::default()
    }
}

fn dom<'o>(dev: bool) -> Generate<'o> {
    Generate::Dom(DomOptions {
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
        dev,
        delegate_events: true,
        delegated_events: &[],
        memo_wrapper: Some("memo"),
        binding_names: dev,
        location_base: None,
        component_names: dev,
    })
}

/// The plugin's option sets: the client in dev (names, lazy, refresh: the passes before the
/// JSX transform), the server in dev (names and lazy), the server without names (lazy beside
/// the JSX pass: the observer reads the tree before the normalization), and the client with
/// the plugin's `checks` on (the compile's own rules on the same session).
fn variants<'o>(
    path: &'o str,
    built_ins: &'o [String],
) -> Vec<(&'static str, TransformOptions<'o>, bool)> {
    let refresh = RefreshPass {
        bundler: Bundler::Vite,
        fix_render: true,
        granular: true,
        import_source: Some("solid-js/refresh"),
        root: None,
    };
    let names = SourceNamesPass {
        locations: true,
        root: Some("/"),
    };
    let base = |generate, passes| TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some(path),
        require_import_source: None,
        tsrx: false,
        source_map: true,
        static_marker: "@static",
        built_ins,
        lower_show: false,
        generate,
        passes,
    };
    let ssr = |dev| {
        Generate::Ssr(SsrOptions {
            module_name: "@solidjs/web",
            hydratable: false,
            validate: true,
            wrap_conditionals: true,
            memo_wrapper: Some("memo"),
            component_names: dev,
            location_base: None,
            hoist_props: true,
            dev,
        })
    };
    vec![
        (
            "client dev",
            base(
                dom(true),
                Passes {
                    source_names: Some(names),
                    lazy: true,
                    refresh: Some(refresh),
                },
            ),
            false,
        ),
        (
            "server dev",
            base(
                ssr(true),
                Passes {
                    source_names: Some(names),
                    lazy: true,
                    refresh: None,
                },
            ),
            false,
        ),
        (
            "server, lazy only",
            base(
                ssr(false),
                Passes {
                    source_names: None,
                    lazy: true,
                    refresh: None,
                },
            ),
            false,
        ),
        (
            "client dev with checks",
            base(
                dom(true),
                Passes {
                    source_names: None,
                    lazy: true,
                    refresh: Some(refresh),
                },
            ),
            true,
        ),
    ]
}

#[test]
fn a_compile_records_what_the_store_loads() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut inputs = Vec::new();
    for dir in [
        "crates/solid_diff/probes",
        "conformance",
        "packages/compiler/__tests__",
        "packages/compiler/corpus/.cache",
    ] {
        collect(&std::path::Path::new(root).join(dir), &mut inputs);
    }
    assert!(inputs.len() > 500, "{} inputs", inputs.len());
    let files: Vec<(String, String)> = inputs
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            Some((path.to_string_lossy().into_owned(), text))
        })
        .collect();
    let checks = dev_checks();
    // The store's own loads, one project for all of them.
    let mut loaded = Project::with_checks(RelativeResolver::default(), checks.clone());
    loaded.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let rules = solid_compile::check::recommended();
    let built_ins = solid_compile::default_built_ins();
    let mut observed = 0;
    let mut declined = 0;
    let mut failed = 0;
    for variant in 0..4 {
        let mut fed = Project::with_checks(RelativeResolver::default(), checks.clone());
        let mut batch = Vec::new();
        for (path, text) in &files {
            let (name, options, with_checks) = variants(path, &built_ins).swap_remove(variant);
            let compile_rules = if with_checks { rules.as_slice() } else { &[] };
            let plain = solid_compile::transform_with_checks(text, &options, None, compile_rules);
            let mut observer = fed.observer(path).expect("a project with checks");
            let with = solid_compile::transform_observed(
                text,
                &options,
                None,
                compile_rules,
                Some(&mut observer),
            );
            match (&plain, &with) {
                (Ok(plain), Ok(with)) => {
                    assert_eq!(plain.code, with.code, "{name}: {path}");
                    assert_eq!(plain.map, with.map, "{name}: {path}");
                    assert_eq!(plain.diagnostics, with.diagnostics, "{name}: {path}");
                }
                (Err(plain), Err(with)) => assert_eq!(plain, with, "{name}: {path}"),
                _ => panic!(
                    "{name}: {path}: {:?} against {:?}",
                    plain.as_ref().err(),
                    with.as_ref().err()
                ),
            }
            if plain.is_err() {
                failed += 1;
            }
            if observer.observed() {
                observed += 1;
            } else if solid_syntax::source_type(path).is_ok() && plain.is_ok() {
                declined += 1;
                // Only a tree the analysis normalizes first is left to the store's load.
                let allocator = oxc_allocator::Allocator::default();
                let parsed =
                    solid_syntax::parse(&allocator, &solid_kernel::Document::new(text, path))
                        .expect("it compiled");
                assert!(
                    solid_syntax::has_bare_jsx_attribute_values(&parsed.program),
                    "{name}: {path}: declined"
                );
            }
            batch.push((path.clone(), observer));
        }
        for ((path, observer), (_, text)) in batch.into_iter().zip(&files) {
            let _ = fed.update_observed(observer, text);
            let _ = path;
        }
        for (path, _) in &files {
            let path = solid_project::normalize_path(path);
            let (a, b) = (
                loaded.graph().file(&path).expect("loaded"),
                fed.graph().file(&path).expect("fed"),
            );
            let name = variants("", &built_ins)[variant].0;
            assert_eq!(loaded.summary(a), fed.summary(b), "{name}: {path}");
            assert_eq!(
                loaded.summary_error(a),
                fed.summary_error(b),
                "{name}: {path}"
            );
            assert_eq!(
                loaded.local_diagnostics(a),
                fed.local_diagnostics(b),
                "{name}: {path}"
            );
            assert_eq!(
                loaded.cross_diagnostics(a),
                fed.cross_diagnostics(b),
                "{name}: {path}"
            );
            assert_eq!(loaded.uses(a), fed.uses(b), "{name}: {path}");
            let imports = |p: &Project<RelativeResolver>, file| {
                p.graph()
                    .imports(file)
                    .map(|(record, target)| {
                        (
                            record.clone(),
                            match target {
                                solid_project::Target::File(file) => {
                                    p.graph().path(file).map(str::to_owned)
                                }
                                _ => None,
                            },
                        )
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(imports(&loaded, a), imports(&fed, b), "{name}: {path}");
        }
    }
    eprintln!(
        "{} inputs x 4 option sets: {observed} recorded by the compile, {declined} declined (bare attribute values), {failed} compile errors",
        files.len()
    );
    assert!(
        observed > declined * 20,
        "{observed} recorded, {declined} declined"
    );
}

fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "node_modules") {
                continue;
            }
            collect(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ["jsx", "tsx", "js", "ts"].iter().any(|e| ext == *e))
            && !path.to_string_lossy().ends_with(".d.ts")
        {
            out.push(path);
        }
    }
}
