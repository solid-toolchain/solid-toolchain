//! Loading the workspace: the open documents' import closure from disk first (on the main
//! thread, before their first diagnostics), and everything else on a background thread that
//! walks and reads the workspace as `solid-check` does (a file unchanged since its text was
//! last read is not read: `DiskCache::contents`) and hands the files over in batches.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use solid_cache::DiskCache;
use solid_project::{Contents, normalize_path};

/// What the background loader sends.
pub enum Loaded {
    /// Files and their contents (paths normalized).
    Batch(Vec<(String, Contents)>),
    /// The walk is over: how many files it read, and how long walking and reading took.
    Done { files: usize, elapsed: Duration },
}

/// Files per batch: the main loop loads a batch (in parallel) between two messages, so a large
/// workspace never holds a request for long.
const BATCH: usize = 256;

/// Whether the store holds a file of this name: what `solid-check` checks (`.jsx`, `.tsx`,
/// `.js`, `.ts`, not `.d.ts`; `.tsrx` with the `tsrx` feature).
pub fn checked_file(path: &str) -> bool {
    !path.ends_with(".d.ts")
        && Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension, "jsx" | "tsx" | "js" | "ts")
                    || (cfg!(feature = "tsrx") && extension == "tsrx")
            })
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
pub fn spawn(
    roots: Vec<String>,
    cache: Option<Arc<DiskCache>>,
    go: Receiver<()>,
    sender: Sender<Loaded>,
) {
    std::thread::Builder::new()
        .name("solid-lsp-loader".to_owned())
        .spawn(move || {
            let _ = go.recv_timeout(START_DELAY);
            // For tests and measurements: a background load this much slower (a project whose
            // load takes longer than its open documents' type batch).
            if let Some(delay) = std::env::var("SOLID_LSP_BACKGROUND_DELAY_MS")
                .ok()
                .and_then(|delay| delay.parse().ok())
            {
                std::thread::sleep(Duration::from_millis(delay));
            }
            let start = Instant::now();
            let files = walk(&roots, cache.as_deref());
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

fn walk(roots: &[String], cache: Option<&DiskCache>) -> Vec<(String, Contents)> {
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
                    if checked_file(&path) {
                        let contents = match cache {
                            Some(cache) => cache.contents(&path),
                            None => std::fs::read_to_string(entry.path()).map(Contents::Text),
                        };
                        if let Ok(contents) = contents {
                            found.lock().expect("not poisoned").push((path, contents));
                        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_files() {
        assert!(checked_file("/a.tsx") && !checked_file("/a.d.ts") && !checked_file("/a.css"));
        assert_eq!(checked_file("/a.tsrx"), cfg!(feature = "tsrx"));
        assert!(in_node_modules("/p/node_modules/a/b.js") && !in_node_modules("/p/src/a.ts"));
    }
}
