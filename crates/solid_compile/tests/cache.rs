//! A host's analysis cache is invisible to output (ARCHITECTURE.md D3): a compile that takes
//! its facts and plans from a cache prints exactly what one that analyzes prints, in either
//! order of the client and SSR compiles, and the ids analysis writes into the tree line up with
//! a fresh parse of the same source.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use oxc_allocator::Allocator;
use solid_compile::{
    AnalysisCache, AnalysisKey, CachedAnalysis, DomOptions, Generate, Output, Passes, RefreshPass,
    Session, SourceNamesPass, SsrOptions, TransformOptions, transform, transform_with,
};
use solid_kernel::{Diagnostic, Document};
use solid_semantic::Stamps;

/// An unbounded cache that counts its hits.
#[derive(Default)]
struct Map {
    entries: Mutex<HashMap<u64, Arc<CachedAnalysis>>>,
    hits: AtomicUsize,
}

impl AnalysisCache for Map {
    fn get(&self, key: &AnalysisKey<'_>) -> Option<Arc<CachedAnalysis>> {
        let hit = self
            .entries
            .lock()
            .unwrap()
            .get(&key.hash())
            .filter(|analysis| key.matches(analysis))
            .cloned();
        if hit.is_some() {
            self.hits.fetch_add(1, Ordering::Relaxed);
        }
        hit
    }

    fn insert(&self, analysis: Arc<CachedAnalysis>) {
        self.entries
            .lock()
            .unwrap()
            .insert(analysis.hash(), analysis);
    }
}

fn dom(dev: bool) -> DomOptions<'static> {
    DomOptions {
        module_name: "@solidjs/web",
        hydratable: true,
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
        binding_names: false,
        location_base: None,
        component_names: dev,
    }
}

fn ssr() -> SsrOptions<'static> {
    SsrOptions {
        module_name: "@solidjs/web",
        hydratable: true,
        validate: true,
        wrap_conditionals: true,
        memo_wrapper: Some("memo"),
        component_names: false,
        location_base: None,
        hoist_props: true,
        dev: false,
    }
}

fn options<'o>(
    filename: &'o str,
    generate: Generate<'o>,
    passes: Passes<'o>,
    built_ins: &'o [String],
) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some(filename),
        require_import_source: None,
        tsrx: false,
        source_map: true,
        static_marker: "@static",
        built_ins,
        lower_show: true,
        generate,
        passes,
    }
}

/// What the Vite plugin passes: `lazy` alone in builds; naming and lazy on the server in dev,
/// with refresh on the client.
fn build() -> Passes<'static> {
    Passes {
        lazy: true,
        ..Passes::default()
    }
}

fn dev_server() -> Passes<'static> {
    Passes {
        source_names: Some(SourceNamesPass {
            locations: true,
            root: Some("/"),
        }),
        lazy: true,
        refresh: None,
    }
}

fn dev_client() -> Passes<'static> {
    Passes {
        refresh: Some(RefreshPass {
            bundler: solid_compile::Bundler::Vite,
            fix_render: true,
            granular: false,
            import_source: Some("solid-js/refresh"),
            root: None,
        }),
        ..dev_server()
    }
}

/// The JSX inputs beside this crate: the snapshot harness's probes and Solid's Babel-plugin
/// fixtures, each with the file name it compiles under.
fn inputs() -> Vec<(String, String, String)> {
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
                // A path per input, so inputs never share a cache entry by name.
                let filename =
                    format!("{}.{}", path.display(), if fixture { "jsx" } else { "tsx" });
                found.push((
                    path.display().to_string(),
                    filename,
                    std::fs::read_to_string(&path).expect("utf-8"),
                ));
            }
        }
    }
    found.sort();
    assert!(found.len() > 350, "{} inputs", found.len());
    found
}

fn same(
    path: &str,
    what: &str,
    cached: &Result<Output, Diagnostic>,
    fresh: &Result<Output, Diagnostic>,
) {
    match (cached, fresh) {
        (Ok(cached), Ok(fresh)) => {
            assert!(cached.code == fresh.code, "{path} ({what}): code differs");
            assert!(cached.map == fresh.map, "{path} ({what}): map differs");
            assert_eq!(cached.diagnostics, fresh.diagnostics, "{path} ({what})");
        }
        (Err(cached), Err(fresh)) => assert_eq!(cached, fresh, "{path} ({what})"),
        _ => panic!("{path} ({what}): one compile failed and the other did not"),
    }
}

/// A compile of a module: its name, output mode and passes.
type Compile = (
    &'static str,
    fn() -> Generate<'static>,
    fn() -> Passes<'static>,
);

/// Compiles every input in `order` through one cache per input, and compares each compile with
/// the same compile without a cache. Returns the cache hits.
fn compare(order: &[Compile]) -> usize {
    let built_ins = solid_compile::default_built_ins();
    let mut hits = 0;
    for (path, filename, source) in &inputs() {
        let cache = Map::default();
        for (what, generate, passes) in order {
            let options = options(filename, generate(), passes(), &built_ins);
            let cached = transform_with(source, &options, Some(&cache));
            same(path, what, &cached, &transform(source, &options));
        }
        hits += cache.hits.load(Ordering::Relaxed);
    }
    hits
}

#[test]
fn client_then_server_prints_the_same_hit_or_miss() {
    let hits = compare(&[
        ("dom build", || Generate::Dom(dom(false)), build),
        ("ssr build", || Generate::Ssr(ssr()), build),
        // The same text again (a rebuild, an editor): a hit for both.
        ("dom build again", || Generate::Dom(dom(false)), build),
        ("ssr build again", || Generate::Ssr(ssr()), build),
    ]);
    assert!(hits > 3 * 350, "{hits} hits");
}

#[test]
fn server_then_client_prints_the_same_hit_or_miss() {
    let hits = compare(&[
        ("ssr build", || Generate::Ssr(ssr()), build),
        ("dom build", || Generate::Dom(dom(false)), build),
        ("dom dev", || Generate::Dom(dom(true)), dev_client),
        ("ssr dev", || Generate::Ssr(ssr()), dev_server),
        ("dom dev again", || Generate::Dom(dom(true)), dev_client),
        ("ssr dev again", || Generate::Ssr(ssr()), dev_server),
    ]);
    assert!(hits > 3 * 350, "{hits} hits");
}

#[test]
fn a_new_version_of_a_file_is_analyzed_again() {
    let built_ins = solid_compile::default_built_ins();
    let cache = Map::default();
    let first = "export const a = <div>{props.a}</div>;";
    let second = "export const a = <span title={props.b}>{props.a}</span>;";
    for source in [first, second, first] {
        let options = options("a.jsx", Generate::Dom(dom(false)), build(), &built_ins);
        same(
            "a.jsx",
            "version",
            &transform_with(source, &options, Some(&cache)),
            &transform(source, &options),
        );
    }
    // One entry per file and inputs: each version replaced the one before.
    assert_eq!(cache.hits.load(Ordering::Relaxed), 0);
    assert_eq!(cache.entries.lock().unwrap().len(), 1);
}

/// Semantic analysis numbers nodes the same way on every parse of a source, and the recorded
/// ids, written into a fresh parse, are what analyzing that parse would have written.
#[test]
fn recorded_ids_line_up_with_a_fresh_parse() {
    let built_ins = solid_compile::default_built_ins();
    let mut stamped = 0;
    for (path, filename, source) in &inputs() {
        let options = options(filename, Generate::Dom(dom(false)), build(), &built_ins);
        let parse = |allocator| {
            let module = solid_syntax::parse(allocator, &Document::new(source, filename)).ok()?;
            let mut session = Session::new(allocator, module, filename, options.analysis());
            solid_syntax::normalize_jsx_attribute_values(
                allocator,
                &mut session.module_mut().program,
            );
            Some(session)
        };
        let (first, second, third) = (
            Allocator::default(),
            Allocator::default(),
            Allocator::default(),
        );
        let Some(mut analyzed) = parse(&first) else {
            continue;
        };
        if analyzed.analyze_jsx(solid_passes::Jsx::NEEDS).is_err() {
            continue;
        }
        let recorded = Stamps::record(&analyzed.module().program, source.len() / 5);
        let mut again = parse(&second).expect("parsed once");
        again
            .analyze_jsx(solid_passes::Jsx::NEEDS)
            .expect("analyzed once");
        assert_eq!(
            recorded,
            Stamps::record(&again.module().program, 0),
            "{path}: two analyses number the tree differently"
        );
        let fresh = parse(&third).expect("parsed once");
        assert!(
            recorded.apply(&fresh.module().program),
            "{path}: the record does not fit a fresh parse"
        );
        assert_eq!(
            recorded,
            Stamps::record(&fresh.module().program, 0),
            "{path}: the stamped parse differs from the analyzed one"
        );
        stamped += 1;
    }
    assert!(stamped > 350, "{stamped} inputs stamped");
}

/// A record does not fit a tree of another shape.
#[test]
fn a_record_does_not_fit_another_tree() {
    let allocator = Allocator::default();
    let tree = |source: &'static str| {
        let module = solid_syntax::parse(&allocator, &Document::new(source, "a.jsx")).unwrap();
        let mut session = Session::new(&allocator, module, "a.jsx", Default::default());
        session.scoping();
        session
    };
    let small = tree("const a = 1;");
    let large = tree("const a = 1; function b(c) { return c + a; }");
    let recorded = Stamps::record(&large.module().program, 0);
    assert!(!recorded.apply(&small.module().program));
    assert!(!Stamps::record(&small.module().program, 0).apply(&large.module().program));
}
