//! The project store over real modules (D10): loading every corpus module (or the files under a
//! directory) into a `Project` with summaries only and with checks, one thread and every core,
//! against the separate entry points the store replaces (the graph's scan, `summarize`, the
//! compiler's `analyze` and `check`, each parsing the file itself):
//! `cargo run --release -p solid_project --example store_bench [dir]`
//! (default: `packages/compiler/corpus/.cache`, fetched by `corpus.mjs fetch`).

use std::time::{Duration, Instant};

use solid_compile::{AnalyzeOptions, CheckOptions};
use solid_project::solid_summary::summarize;
use solid_project::{Checks, Project, RelativeResolver, scan_imports};

fn collect(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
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
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push((path.to_string_lossy().into_owned(), text));
        }
    }
}

fn best(runs: usize, mut f: impl FnMut()) -> Duration {
    (0..runs)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .min()
        .unwrap()
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packages/compiler/corpus/.cache"
        )
        .to_owned()
    });
    let mut files = Vec::new();
    collect(std::path::Path::new(&dir), &mut files);
    let bytes: usize = files.iter().map(|(_, text)| text.len()).sum();
    println!(
        "{} modules, {:.1} MB",
        files.len(),
        bytes as f64 / 1_000_000.0
    );
    let checks = Checks::default();
    let runs = 3;

    // The separate entry points, one thread: what a host without the store runs per file.
    let allocator = oxc_allocator::Allocator::default();
    let scan_summarize = best(runs, || {
        for (path, text) in &files {
            let _ = scan_imports(&allocator, path, text);
            let _ = summarize(text, path);
        }
    });
    let separate = best(runs, || {
        for (path, text) in &files {
            let _ = scan_imports(&allocator, path, text);
            let _ = summarize(text, path);
            let transform = checks.transform(path);
            let _ =
                solid_compile::analyze(text, &AnalyzeOptions::new(&transform).with_refresh(true));
            let _ = solid_compile::check(text, &CheckOptions::new(&transform, &checks.rules));
        }
    });

    let load = |with_checks: bool| {
        let mut project = if with_checks {
            Project::with_checks(RelativeResolver::default(), checks.clone())
        } else {
            Project::new(RelativeResolver::default())
        };
        project.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        project
    };
    // SAFETY: single-threaded here; the variable is read by the store's loader only.
    unsafe { std::env::set_var("SOLID_PROJECT_THREADS", "1") };
    let summaries_one = best(runs, || drop(load(false)));
    let checks_one = best(runs, || drop(load(true)));
    unsafe { std::env::remove_var("SOLID_PROJECT_THREADS") };
    let summaries_all = best(runs, || drop(load(false)));
    let checks_all = best(runs, || drop(load(true)));

    println!("one thread:");
    println!(
        "  scan + summarize, separately (3 parses a JSX module)      {:8.1} ms",
        ms(scan_summarize)
    );
    println!(
        "  Project::new + update_many (1 parse)                      {:8.1} ms",
        ms(summaries_one)
    );
    println!(
        "  scan + summarize + analyze + check, separately (5 parses) {:8.1} ms",
        ms(separate)
    );
    println!(
        "  Project::with_checks + update_many (1 parse)              {:8.1} ms",
        ms(checks_one)
    );
    println!(
        "every core ({}):",
        std::thread::available_parallelism().map_or(1, |n| n.get())
    );
    println!(
        "  Project::new + update_many                                {:8.1} ms",
        ms(summaries_all)
    );
    println!(
        "  Project::with_checks + update_many                        {:8.1} ms",
        ms(checks_all)
    );

    let project = load(true);
    let (mut local, mut cross) = (0, 0);
    for file in project.graph().files() {
        local += project.local_diagnostics(file).len();
        cross += project.cross_diagnostics(file).len();
    }
    println!("diagnostics: {local} single-file, {cross} cross-module");
}
