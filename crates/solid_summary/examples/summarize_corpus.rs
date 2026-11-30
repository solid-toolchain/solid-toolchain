//! Times `summarize` per module over the fetched corpus (`node packages/compiler/scripts/corpus.mjs
//! fetch` fills `packages/compiler/corpus/.cache`), against the parse alone and D4's `analyze`:
//! `cargo run --release -p solid_summary --example summarize_corpus [dir]`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxc_allocator::Allocator;
use solid_summary::{ExportKind, summarize};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "node_modules") {
                continue;
            }
            collect(&path, out);
        } else if let Some(name) = path.to_str()
            && [".tsx", ".jsx", ".ts", ".js"]
                .iter()
                .any(|ext| name.ends_with(ext))
            && !name.ends_with(".d.ts")
        {
            out.push(path);
        }
    }
}

fn best_of_3(mut run: impl FnMut()) -> Duration {
    (0..3)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .min()
        .unwrap()
}

fn main() {
    let dir = std::env::args().nth(1).map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/compiler/corpus/.cache"),
        PathBuf::from,
    );
    let mut paths = Vec::new();
    collect(&dir, &mut paths);
    let files: Vec<(String, String)> = paths
        .iter()
        .filter_map(|path| {
            Some((
                path.to_str()?.to_owned(),
                std::fs::read_to_string(path).ok()?,
            ))
        })
        .collect();
    let bytes: usize = files.iter().map(|(_, source)| source.len()).sum();
    println!(
        "{} modules, {} KB, from {}",
        files.len(),
        bytes / 1024,
        dir.display()
    );

    let mut times: Vec<Duration> = Vec::with_capacity(files.len());
    let mut errors = 0;
    let mut kinds = [0usize; ExportKind::ALL.len()];
    let (mut exports, mut reexports, mut stars) = (0, 0, 0);
    for (path, source) in &files {
        if let Some(filter) = std::env::var_os("DUMP")
            && path.contains(filter.to_str().unwrap_or_default())
        {
            match summarize(source, path) {
                Ok(summary) => println!("{path}\n{}", summary.encode()),
                Err(error) => println!("{path}: {error:?}"),
            }
        }
        match summarize(source, path) {
            Ok(summary) => {
                for export in summary.exports() {
                    match export.binding {
                        solid_summary::Binding::Local(kind) => {
                            exports += 1;
                            kinds[ExportKind::ALL.iter().position(|k| *k == kind).unwrap()] += 1;
                        }
                        _ => reexports += 1,
                    }
                }
                stars += summary.stars().len();
            }
            Err(_) => errors += 1,
        }
        times.push(best_of_3(|| {
            let _ = summarize(source, path);
        }));
    }
    let total: Duration = times.iter().sum();
    times.sort_unstable();
    let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
    println!(
        "summarize: {total:.1?} total, {:.1?} mean, median {:.1?}, p90 {:.1?}, p99 {:.1?}, max {:.1?}; {errors} errors",
        total / files.len() as u32,
        at(0.5),
        at(0.9),
        at(0.99),
        at(1.0),
    );
    println!("{exports} local exports, {reexports} re-exports, {stars} stars");
    for (kind, count) in ExportKind::ALL.iter().zip(kinds) {
        println!("  {:16} {count}", kind.as_str());
    }

    let mut allocator = Allocator::default();
    let parse = best_of_3(|| {
        for (path, source) in &files {
            if let Ok(source_type) = solid_syntax::source_type(path) {
                let text = allocator.alloc_str(source);
                let _ = solid_syntax::parse_source(&allocator, text, source_type);
            }
            allocator.reset();
        }
    });
    println!(
        "parse alone: {parse:.1?} total, {:.1?} mean",
        parse / files.len() as u32
    );
    let encoded: usize = files
        .iter()
        .filter_map(|(path, source)| summarize(source, path).ok())
        .map(|summary| summary.encode().len())
        .sum();
    println!(
        "encoded summaries: {} KB ({:.1}% of the sources)",
        encoded / 1024,
        encoded as f64 * 100.0 / bytes as f64
    );
}
