//! Loading the workspace: the open documents' import closure from disk first (on the main
//! thread, before their first diagnostics), and everything else on a background thread that
//! walks and reads the workspace as `solid-check` does and hands the texts over in batches.

use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use solid_project::normalize_path;

/// What the background loader sends.
pub enum Loaded {
    /// Files and their texts (paths normalized).
    Batch(Vec<(String, String)>),
    /// The walk is over: how many files it read, and how long walking and reading took.
    Done { files: usize, elapsed: Duration },
}

/// Files per batch: the main loop loads a batch (in parallel) between two messages, so a large
/// workspace never holds a request for long.
const BATCH: usize = 256;

/// Whether the store holds a file of this name: what `solid-check` checks (`.jsx`, `.tsx`,
/// `.js`, `.ts`, not `.d.ts`).
pub fn checked_file(path: &str) -> bool {
    !path.ends_with(".d.ts")
        && matches!(
            Path::new(path)
                .extension()
                .and_then(|extension| extension.to_str()),
            Some("jsx" | "tsx" | "js" | "ts")
        )
}

pub fn is_tsrx(path: &str) -> bool {
    path.ends_with(".tsrx")
}

/// Whether a path lies in `node_modules` (never loaded).
pub fn in_node_modules(path: &str) -> bool {
    path.split('/').any(|segment| segment == "node_modules")
}

pub fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// How long the loader waits for the go signal (the open documents' first diagnostics) before
/// it starts anyway.
pub const START_DELAY: Duration = Duration::from_millis(300);

/// Walks and reads every checked file under `roots` (`.gitignore`, `.ignore` and hidden files
/// respected, `node_modules` skipped), on every core, then sends them in batches. It starts on
/// `go` (or after [`START_DELAY`]): the walk would otherwise compete for the cores with the
/// open documents' own loads.
pub fn spawn(roots: Vec<String>, go: Receiver<()>, sender: Sender<Loaded>) {
    std::thread::Builder::new()
        .name("solid-lsp-loader".to_owned())
        .spawn(move || {
            let _ = go.recv_timeout(START_DELAY);
            let start = Instant::now();
            let files = walk(&roots);
            let count = files.len();
            let mut files = files.into_iter().peekable();
            while files.peek().is_some() {
                let batch: Vec<_> = files.by_ref().take(BATCH).collect();
                if sender.send(Loaded::Batch(batch)).is_err() {
                    return;
                }
            }
            let _ = sender.send(Loaded::Done {
                files: count,
                elapsed: start.elapsed(),
            });
        })
        .expect("spawn the loader thread");
}

fn walk(roots: &[String]) -> Vec<(String, String)> {
    let Some((first, rest)) = roots.split_first() else {
        return Vec::new();
    };
    let found = std::sync::Mutex::new(Vec::new());
    let mut builder = ignore::WalkBuilder::new(first);
    for root in rest {
        builder.add(root);
    }
    builder
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != "node_modules")
        .build_parallel()
        .run(|| {
            Box::new(|entry| {
                if let Ok(entry) = entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                {
                    let path = normalize_path(&entry.path().to_string_lossy());
                    if checked_file(&path)
                        && let Ok(text) = std::fs::read_to_string(entry.path())
                    {
                        found.lock().expect("not poisoned").push((path, text));
                    }
                }
                ignore::WalkState::Continue
            })
        });
    let mut files = found.into_inner().expect("not poisoned");
    files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    files.dedup_by(|a, b| a.0 == b.0);
    files
}

/// The paths `solid_project::RelativeResolver` would try for `specifier` written in
/// `importer`, in its order: the first that exists on disk is the file to load so the graph can
/// resolve the import. Empty for a bare specifier (a package).
pub fn candidates(importer: &str, specifier: &str) -> Vec<String> {
    let base = if specifier.starts_with("./")
        || specifier.starts_with("../")
        || specifier == "."
        || specifier == ".."
    {
        let directory = importer
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory);
        normalize_path(&format!("{directory}/{specifier}"))
    } else if specifier.starts_with('/') {
        normalize_path(specifier)
    } else {
        return Vec::new();
    };
    let base = base.trim_end_matches('/');
    let mut paths = vec![base.to_owned()];
    for (js, ts) in [
        (".js", [".ts", ".tsx"].as_slice()),
        (".jsx", &[".tsx"]),
        (".mjs", &[".mts"]),
        (".cjs", &[".cts"]),
    ] {
        if let Some(stem) = base.strip_suffix(js) {
            paths.extend(ts.iter().map(|ts| format!("{stem}{ts}")));
        }
    }
    let extensions = [".tsx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs"];
    paths.extend(
        extensions
            .iter()
            .map(|extension| format!("{base}{extension}")),
    );
    paths.extend(
        extensions
            .iter()
            .map(|extension| format!("{base}/index{extension}")),
    );
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_follow_the_resolver() {
        let found = candidates("/p/src/app.tsx", "./ui/button.js");
        assert_eq!(found[0], "/p/src/ui/button.js");
        assert_eq!(found[1], "/p/src/ui/button.ts");
        assert_eq!(found[2], "/p/src/ui/button.tsx");
        assert!(found.contains(&"/p/src/ui/button.js/index.tsx".to_owned()));
        assert_eq!(candidates("/p/src/app.tsx", "../lib")[1], "/p/lib.tsx");
        assert!(candidates("/p/src/app.tsx", "solid-js").is_empty());
        assert!(checked_file("/a.tsx") && !checked_file("/a.d.ts") && !checked_file("/a.css"));
    }
}
