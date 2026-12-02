//! The host's analysis cache (`solidjs_compiler::cache`, ARCHITECTURE.md D3): bounded by entries
//! and estimated bytes, least recently used out first, and safe to share between threads that
//! compile the same and different files at once, without changing any output.

use std::path::Path;

use solid_compile::{
    AnalysisCache, DomOptions, Generate, Output, Passes, SsrOptions, TransformOptions, transform,
    transform_with,
};
use solidjs_compiler::cache::{AnalysisLru, CacheStats};

fn dom() -> DomOptions<'static> {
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

fn options<'o>(filename: &'o str, server: bool, built_ins: &'o [String]) -> TransformOptions<'o> {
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
        generate: if server {
            Generate::Ssr(ssr())
        } else {
            Generate::Dom(dom())
        },
        passes: Passes {
            lazy: true,
            ..Passes::default()
        },
    }
}

/// Code and map, or the error's message.
fn printed(output: Result<Output, solid_compile::Diagnostic>) -> (String, Option<String>) {
    match output {
        Ok(output) => (output.code, output.map),
        Err(error) => (error.message, None),
    }
}

fn compile(cache: &AnalysisLru, filename: &str, source: &str, server: bool) {
    let built_ins = solid_compile::default_built_ins();
    let options = options(filename, server, &built_ins);
    assert_eq!(
        printed(transform_with(
            source,
            &options,
            Some(cache as &dyn AnalysisCache)
        )),
        printed(transform(source, &options)),
        "{filename}"
    );
}

const A: &str = "export const A = (props) => <div class={props.a}>{props.children}</div>;";
const B: &str = "export const B = () => <ul><li>one</li><li>{count()}</li></ul>;";
const C: &str = "export const C = (props) => <Show when={props.on}><p>on</p></Show>;";

fn counts(stats: CacheStats) -> (u64, u64, u64, usize) {
    (stats.hits, stats.misses, stats.evictions, stats.entries)
}

#[test]
fn the_least_recently_used_analysis_goes_first() {
    let cache = AnalysisLru::new(2, usize::MAX);
    compile(&cache, "a.jsx", A, false);
    compile(&cache, "b.jsx", B, false);
    // A is used again, so B is the least recently used when C arrives.
    compile(&cache, "a.jsx", A, true);
    compile(&cache, "c.jsx", C, false);
    assert_eq!(counts(cache.stats()), (1, 3, 1, 2));
    compile(&cache, "a.jsx", A, false);
    compile(&cache, "c.jsx", C, true);
    compile(&cache, "b.jsx", B, true);
    // A and C hit; B was evicted, misses, and evicts A (C was used after it).
    assert_eq!(counts(cache.stats()), (3, 4, 2, 2));
    compile(&cache, "c.jsx", C, false);
    compile(&cache, "a.jsx", A, false);
    assert_eq!(counts(cache.stats()), (4, 5, 3, 2));
}

#[test]
fn the_size_bound_holds() {
    let probe = AnalysisLru::new(16, usize::MAX);
    compile(&probe, "a.jsx", A, false);
    let one = probe.stats().bytes;
    assert!(one > A.len(), "{one} bytes for {} of source", A.len());
    // Room for one analysis of this size, not two.
    let cache = AnalysisLru::new(16, one * 3 / 2);
    compile(&cache, "a.jsx", A, false);
    compile(&cache, "b.jsx", B, false);
    let stats = cache.stats();
    assert_eq!((stats.entries, stats.evictions), (1, 1));
    assert!(stats.bytes <= one * 3 / 2);
    // An analysis larger than the whole bound is not kept.
    let small = AnalysisLru::new(16, one / 2);
    compile(&small, "a.jsx", A, false);
    compile(&small, "a.jsx", A, true);
    assert_eq!(counts(small.stats()), (0, 2, 0, 0));
    assert_eq!(small.stats().bytes, 0);
}

#[test]
fn clear_empties_the_cache() {
    let cache = AnalysisLru::new(16, usize::MAX);
    compile(&cache, "a.jsx", A, false);
    compile(&cache, "a.jsx", A, true);
    assert_eq!(counts(cache.stats()), (1, 1, 0, 1));
    cache.clear();
    assert_eq!(cache.stats(), CacheStats::default());
    compile(&cache, "a.jsx", A, true);
    assert_eq!(counts(cache.stats()), (0, 1, 0, 1));
}

/// Solid's DOM fixtures, as `(file name, source)`.
fn fixtures() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/solid/packages/babel-plugin/test/__dom_fixtures__");
    let mut found: Vec<(String, String)> = std::fs::read_dir(&root)
        .expect("the fixtures")
        .filter_map(|entry| {
            let path = entry.ok()?.path().join("code.js");
            let source = std::fs::read_to_string(&path).ok()?;
            Some((format!("{}.jsx", path.display()), source))
        })
        .collect();
    found.sort();
    assert!(found.len() > 15, "{} fixtures", found.len());
    found
}

/// Many threads compile the same files (client and server, in different orders) and files of
/// their own, through one cache small enough to evict while they run: every output is the
/// uncached one.
#[test]
fn threads_share_one_cache() {
    let fixtures = fixtures();
    let built_ins = solid_compile::default_built_ins();
    let expected: Vec<[(String, Option<String>); 2]> = fixtures
        .iter()
        .map(|(filename, source)| {
            [false, true]
                .map(|server| printed(transform(source, &options(filename, server, &built_ins))))
        })
        .collect();
    let cache = AnalysisLru::new(fixtures.len() / 2, usize::MAX);
    std::thread::scope(|scope| {
        for thread in 0..16 {
            let (fixtures, expected, cache, built_ins) = (&fixtures, &expected, &cache, &built_ins);
            scope.spawn(move || {
                for round in 0..3 {
                    for (index, (filename, source)) in fixtures.iter().enumerate() {
                        // Odd threads start each file on the server.
                        for side in [0, 1] {
                            let server = (side + thread + round) % 2 == 1;
                            let options = options(filename, server, built_ins);
                            assert_eq!(
                                printed(transform_with(source, &options, Some(cache))),
                                expected[index][usize::from(server)],
                                "{filename}"
                            );
                        }
                        // A file of this thread's own.
                        let own = format!("{filename}.{thread}.jsx");
                        let options = options(&own, round % 2 == 0, built_ins);
                        let output = printed(transform_with(source, &options, Some(cache)));
                        assert_eq!(output, printed(transform(source, &options)), "{own}");
                    }
                }
            });
        }
    });
    let stats = cache.stats();
    assert!(stats.hits > 0 && stats.evictions > 0, "{stats:?}");
    assert!(stats.entries <= fixtures.len() / 2, "{stats:?}");
}
