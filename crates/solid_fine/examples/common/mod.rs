//! Shared by the examples: collecting corpus files.

use std::path::{Path, PathBuf};

/// The `.tsx`/`.jsx` files under `roots` (directories walked, files taken), sorted, skipping
/// `node_modules` and declaration files.
pub fn collect(roots: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "node_modules" || name.starts_with('.') && name.len() > 1 && name != ".cache"
            {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&path) {
                for entry in entries.flatten() {
                    stack.push(entry.path());
                }
            }
        } else if is_source(&path) {
            out.push(path);
        }
    }
    out.sort();
    out
}

fn is_source(path: &Path) -> bool {
    let name = path.to_string_lossy();
    (name.ends_with(".tsx") || name.ends_with(".jsx")) && !name.ends_with(".d.tsx")
}

pub fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

pub fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if a.starts_with("--") {
            skip = !matches!(a.as_str(), "--facts" | "--verbose" | "--untracked");
            continue;
        }
        out.push(a.clone());
    }
    out
}
