//! #426: the refresh pass's `location`s are relative to the given `root`, never to the process's
//! working directory, through `transformRefresh` and through `transform`'s `passes.refresh`
//! (which takes `transform`'s `root`, as `sourceNames.locations` does). Without a root they stay
//! relative to the working directory, as in the Babel plugin.
//!
//! One test, run from two working directories in turn: the working directory is the process's.

use solid_compile::{
    Bundler, DomOptions, Generate, Passes, RefreshOptions, RefreshPass, SourceNamesPass,
    TransformOptions, transform, transform_refresh,
};

const SOURCE: &str = "import { createSignal } from \"solid-js\";\nexport function App() {\n  const [n] = createSignal(0);\n  return <div>{n()}</div>;\n}\n";
const FILENAME: &str = "/project/src/App.tsx";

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
        dev: true,
        delegate_events: true,
        delegated_events: &[],
        memo_wrapper: Some("memo"),
        binding_names: false,
        location_base: None,
        component_names: false,
    }
}

fn standalone(root: Option<&str>) -> String {
    let options = RefreshOptions {
        filename: Some(FILENAME),
        root,
        bundler: Bundler::Vite,
        fix_render: true,
        granular: true,
        import_source: None,
        source_map: false,
    };
    transform_refresh(SOURCE, &options).expect("refreshes").code
}

fn passes(root: Option<&str>) -> String {
    let built_ins = solid_compile::default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        filename: Some(FILENAME),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@once",
        built_ins: &built_ins,
        lower_show: true,
        generate: Generate::Dom(dom()),
        passes: Passes {
            source_names: Some(SourceNamesPass {
                locations: true,
                root,
            }),
            refresh: Some(RefreshPass {
                bundler: Bundler::Vite,
                fix_render: true,
                granular: true,
                import_source: None,
                root,
            }),
            ..Passes::default()
        },
        server_directive: Some("use server"),
    };
    transform(SOURCE, &options).expect("compiles").code
}

/// The `location` strings in `code`.
fn locations(code: &str) -> Vec<&str> {
    code.match_indices("location: \"")
        .map(|(at, prefix)| {
            let rest = &code[at + prefix.len()..];
            &rest[..rest.find('"').expect("closed")]
        })
        .collect()
}

#[test]
fn refresh_locations_follow_the_root_not_the_working_directory() {
    let scratch = std::env::temp_dir().join(format!("solid-refresh-root-{}", std::process::id()));
    let deeper = scratch.join("a").join("b");
    std::fs::create_dir_all(&deeper).expect("scratch directories");
    let mut runs = Vec::new();
    for cwd in [&scratch, &deeper] {
        std::env::set_current_dir(cwd).expect("chdir");
        runs.push((
            standalone(Some("/project")),
            passes(Some("/project")),
            standalone(None),
        ));
    }
    let _ = std::fs::remove_dir_all(&scratch);
    let (standalone_b, passes_b, default_b) = runs.pop().expect("two runs");
    let (standalone_a, passes_a, default_a) = runs.pop().expect("two runs");
    // With a root: the same output from either directory, the location relative to the root.
    assert_eq!(standalone_a, standalone_b);
    assert_eq!(passes_a, passes_b);
    assert_eq!(
        locations(&standalone_a),
        ["src/App.tsx:2:7"],
        "{standalone_a}"
    );
    assert_eq!(locations(&passes_a), ["src/App.tsx:2:7"], "{passes_a}");
    // `sourceNames.locations` in the same call agree with it.
    assert!(passes_a.contains("loc: \"src/App.tsx:3:"), "{passes_a}");
    // Without one: the working directory, as documented (the Babel plugin's default).
    assert_ne!(default_a, default_b);
    assert!(
        locations(&default_a)[0].ends_with("/project/src/App.tsx:2:7"),
        "{default_a}"
    );
}
