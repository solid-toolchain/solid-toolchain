//! What the tools' extras cost on every `.tsrx` input of the repository that lowers (best of 5,
//! 50 iterations each): the compile's `lower_module`, the tools' `lower_module_with_origin`
//! (the same tree plus the origin table), and the `.tsrx` token table (`tokens::lex`).
//!
//! `cargo run --release -p solid_tsrx --example tools_cost`

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use oxc_allocator::Allocator;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && !matches!(name.as_str(), "node_modules" | "target") {
                walk(&path, out);
            }
        } else if name.ends_with(".tsrx") {
            out.push(path);
        }
    }
}

fn best(iterations: usize, mut run: impl FnMut()) -> Duration {
    (0..5)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..iterations {
                run();
            }
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn main() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    for dir in ["crates", "conformance", "packages"] {
        walk(&repo.join(dir), &mut paths);
    }
    let sources = paths
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .filter(|source| {
            solid_tsrx::lower_module(
                &Allocator::default(),
                source,
                None,
                solid_tsrx::DEFAULT_MODULE_NAME,
            )
            .is_ok()
        })
        .collect::<Vec<_>>();
    let bytes = sources.iter().map(String::len).sum::<usize>();
    let iterations = 50;
    let lower = best(iterations, || {
        for source in &sources {
            let allocator = Allocator::default();
            std::hint::black_box(
                solid_tsrx::lower_module(&allocator, source, None, solid_tsrx::DEFAULT_MODULE_NAME)
                    .is_ok(),
            );
        }
    });
    let origin = best(iterations, || {
        for source in &sources {
            let allocator = Allocator::default();
            std::hint::black_box(
                solid_tsrx::lower_module_with_origin(
                    &allocator,
                    source,
                    None,
                    solid_tsrx::DEFAULT_MODULE_NAME,
                )
                .is_ok(),
            );
        }
    });
    let tokens = best(iterations, || {
        for source in &sources {
            std::hint::black_box(solid_tsrx::tokens::lex(source).is_ok());
        }
    });
    let per = |duration: Duration| duration.as_secs_f64() * 1e3 / iterations as f64;
    println!(
        "{} files, {bytes} bytes; per pass over all of them: lower_module {:.3} ms, \
         lower_module_with_origin {:.3} ms (+{:.1}%), tokens::lex {:.3} ms ({:.1}% of lower_module)",
        sources.len(),
        per(lower),
        per(origin),
        (per(origin) / per(lower) - 1.0) * 100.0,
        per(tokens),
        per(tokens) / per(lower) * 100.0,
    );
}
