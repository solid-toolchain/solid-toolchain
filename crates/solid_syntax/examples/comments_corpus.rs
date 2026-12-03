//! Times building the comment table (`solid_syntax::comments`) for every TSX/JSX/JS/TS file of
//! the fetched corpus (`packages/compiler/corpus/.cache`), against a plain parse and against the
//! two file-wide scans it replaced on the compile path (`requireImportSource`'s pragma test and
//! the refresh pass's file pragma), and with every comment classified, best of 5:
//! `cargo run --release -p solid_syntax --example comments_corpus`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oxc_allocator::Allocator;
use oxc_span::SourceType;
use solid_syntax::comments::CommentTable;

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
    let allocator = Allocator::default();
    let modules: Vec<solid_syntax::Module<'_>> = files
        .iter()
        .filter_map(|path| {
            let source = allocator.alloc_str(&fs::read_to_string(path).ok()?);
            let source_type = SourceType::from_path(path).ok()?;
            solid_syntax::parse_source(&allocator, source, source_type).ok()
        })
        .collect();
    let bytes: usize = modules.iter().map(|module| module.source().len()).sum();
    let comments: usize = modules.iter().map(|module| module.comments().len()).sum();
    let parse = best_of_5(|| {
        for module in &modules {
            let allocator = Allocator::default();
            std::hint::black_box(
                solid_syntax::parse_source(&allocator, module.source(), module.source_type).ok(),
            );
        }
    });
    let table = best_of_5(|| {
        for module in &modules {
            std::hint::black_box(CommentTable::of(module.comments(), module.source()));
        }
    });
    let classified = best_of_5(|| {
        for module in &modules {
            let table = CommentTable::of(module.comments(), module.source());
            std::hint::black_box(table.with(module.source()).kinds());
        }
    });
    // What main did per module on the same path: one scan for the import source, one for the
    // refresh mode.
    let scans = best_of_5(|| {
        for module in &modules {
            let source = module.source();
            std::hint::black_box(module.comments().iter().any(|comment| {
                let text = comment.content_span().source_text(source);
                let mut pieces = text.split("@jsxImportSource");
                pieces.next();
                matches!((pieces.next(), pieces.next()), (Some(rest), None) if rest.trim() == "@solidjs/web")
            }));
            std::hint::black_box(module.comments().iter().find(|comment| {
                matches!(
                    comment.content_span().source_text(source).trim(),
                    "@refresh skip" | "@refresh reload"
                )
            }));
        }
    });
    println!(
        "{} files, {:.1} MB source, {comments} comments",
        modules.len(),
        bytes as f64 / 1e6
    );
    println!(
        "parse: {:.1} ms; comment table: {:.2} ms ({:.2}% of a parse); main's two scans: {:.2} ms; table with every comment classified (a check's first meaning query): {:.2} ms",
        parse.as_secs_f64() * 1e3,
        table.as_secs_f64() * 1e3,
        table.as_secs_f64() / parse.as_secs_f64() * 100.0,
        scans.as_secs_f64() * 1e3,
        classified.as_secs_f64() * 1e3,
    );
}
