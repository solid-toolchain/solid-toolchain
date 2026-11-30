//! Times building the token table for every TSX/JSX/JS/TS file of the fetched corpus
//! (`packages/compiler/corpus/.cache`), against a plain parse of the same files, best of 5:
//! `cargo run --release -p solid_syntax --example tokens_corpus`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxc_allocator::Allocator;
use oxc_span::SourceType;
use solid_syntax::tokens::{EntryKind, Tokens};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            if !name.starts_with('.') && !matches!(name.as_str(), "node_modules" | "dist" | "build")
            {
                walk(&path, out);
            }
        } else if path.extension().is_some_and(|extension| {
            ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"]
                .contains(&extension.to_string_lossy().as_ref())
        }) {
            out.push(path);
        }
    }
}

fn best_of_5(mut run: impl FnMut()) -> Duration {
    (0..5)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .min()
        .unwrap()
}

fn main() {
    let corpus =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/compiler/corpus/.cache");
    let mut files = Vec::new();
    walk(&corpus, &mut files);
    files.sort();
    let inputs: Vec<(String, SourceType)> = files
        .iter()
        .filter_map(|path| {
            let source = fs::read_to_string(path).ok()?;
            let source_type = SourceType::from_path(path).ok()?;
            let allocator = Allocator::default();
            solid_syntax::parse_source(&allocator, &source, source_type).ok()?;
            Some((source, source_type))
        })
        .collect();
    let bytes: usize = inputs.iter().map(|(source, _)| source.len()).sum();
    let mut entries = 0;
    let mut table_bytes = 0;
    for (source, source_type) in &inputs {
        let tokens = Tokens::lex(source, *source_type).expect("lossless");
        entries += tokens.len();
        table_bytes += tokens.len() * (size_of::<u32>() + size_of::<EntryKind>());
    }
    let parse = best_of_5(|| {
        for (source, source_type) in &inputs {
            let allocator = Allocator::default();
            std::hint::black_box(solid_syntax::parse_source(&allocator, source, *source_type).ok());
        }
    });
    let table = best_of_5(|| {
        for (source, source_type) in &inputs {
            std::hint::black_box(Tokens::lex(source, *source_type).ok());
        }
    });
    println!(
        "{} files, {:.1} MB source; {entries} entries, {:.1} MB table ({:.2} bytes of table per source byte)",
        inputs.len(),
        bytes as f64 / 1e6,
        table_bytes as f64 / 1e6,
        table_bytes as f64 / bytes as f64
    );
    println!(
        "parse: {:.1} ms; table (a parse with tokens + layout): {:.1} ms ({:.2}x a parse)",
        parse.as_secs_f64() * 1e3,
        table.as_secs_f64() * 1e3,
        table.as_secs_f64() / parse.as_secs_f64()
    );
}
