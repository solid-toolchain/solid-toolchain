//! Every `.tsrx` input in the repository (probes, the conformance fixtures, the mapper's and the
//! Vite plugin's fixtures) and in the fetched corpus when present.

use std::fs;
use std::path::{Path, PathBuf};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        // `fs::metadata` follows the corpus symlink.
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            let corpus = name == ".cache" && dir.ends_with("corpus");
            if (corpus || !name.starts_with('.'))
                && !matches!(name.as_str(), "node_modules" | "dist" | "build" | "target")
            {
                walk(&path, out);
            }
        } else if name.ends_with(".tsrx") {
            out.push(path);
        }
    }
}

/// `(path relative to the repository, source)` of every `.tsrx` input, sorted.
pub fn inputs() -> Vec<(String, String)> {
    let repo = repo();
    let mut paths = Vec::new();
    for dir in ["crates", "conformance", "packages"] {
        walk(&repo.join(dir), &mut paths);
    }
    paths.sort();
    paths.dedup();
    let inputs = paths
        .into_iter()
        .filter_map(|path| {
            let source = fs::read_to_string(&path).ok()?;
            let name = path
                .strip_prefix(&repo)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            Some((name, source))
        })
        .collect::<Vec<_>>();
    assert!(inputs.len() >= 90, "{} .tsrx inputs found", inputs.len());
    inputs
}
