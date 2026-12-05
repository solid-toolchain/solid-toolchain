//! What a live session (`solid-check --watch`, the language server) watches so that what the
//! root's Vite config proves ([`super::compile::root_compile`]) never outlives a change to a
//! file it was read from: [`Inputs::watches`] names the directories to watch, and
//! [`Inputs::moves`] says whether an event there may move the answer (the session then reads
//! the configuration again, which rechecks nothing unless the checks it gives differ).
//!
//! What the answer is read from, and how each is heard:
//!
//! - files beside the root or a directory above it (Vite's and Vitest's configs, a workspace's
//!   markers, a manifest, a repository's `.git`, the manifests' install hooks
//!   [`INSTALL_INPUTS`], the `node_modules` the plugin resolves from): each directory above
//!   the repository is watched alone ([`Inputs::above`]), the others are in it;
//! - the repository's walk ([`super::compile::sole_vite_app`]: configs anywhere, code naming
//!   Vite, ignore files, directories moved in or out): the repository is watched whole, also
//!   where it lies above the root; events in a directory the walk does not enter (gitignored:
//!   a build's output, `target/`) move nothing, nor do events in `node_modules` and `.git`;
//! - the plugin's manifest in a `node_modules` at the root or above it, within the repository
//!   (an install that replaces it, pnpm's link moved to another version);
//! - the root, or a directory above it, moved or removed;
//! - an event the platform dropped ([`Change::Rescan`]): anything may have moved.
//!
//! The walk reads no ignore file above the repository nor any outside it (`.git/info/exclude`,
//! the global one), and refuses a linked config or ignore file
//! ([`super::compile::walk`]), so nothing it reads lies outside what is watched.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::compile::{is_code_name, is_host_input, repository};

/// The files beside the root or above it that say whether the server may run with DOM globals
/// installed (`crate::installs::server_installs_dom`), which the configuration reads too.
pub const INSTALL_INPUTS: [&str; 3] = ["bunfig.toml", ".npmrc", ".env"];

/// The path from a `node_modules` to the plugin's manifest
/// ([`super::compile::read_plugin_installed`]).
const PLUGIN_MANIFEST: [&str; 4] = ["node_modules", "@solidjs", "vite-plugin", "package.json"];

/// Whether `directory` holds a file of a Vite config's name (one `root_compile` may read).
pub fn holds_vite_config(directory: &Path) -> bool {
    super::VITE_CONFIG_NAMES
        .iter()
        .any(|name| directory.join(name).exists())
}

/// The repository `root_compile(root)` walks, where it may come to: a Vite config at the root,
/// which is in no workspace (the cheap refusals first: a monorepo's package, or a project with
/// no Vite config, watches its root alone, and the directories above it, which say when that
/// changes).
fn walked(root: &Path) -> Option<&Path> {
    if !holds_vite_config(root) || super::compile::in_workspace(root) {
        return None;
    }
    repository(root)
}

/// A file's kind (a directory or not), size and time.
type Stamp = (bool, u64, Option<std::time::SystemTime>);

/// What an event did to its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    /// Removed; `folder` when the event says it was a directory.
    Removed {
        folder: bool,
    },
    /// Renamed to or from (the path may or may not exist now).
    Renamed,
    /// Written, or anything else that leaves it where it was.
    Written,
    /// The platform dropped events under the path: anything there may have changed.
    Rescan,
}

/// What a live session watches for the root's Vite config (see the module documentation).
#[derive(Debug)]
pub struct Inputs {
    root: PathBuf,
    /// The repository the walk reads ([`repository`]); the root when there is none, or the root
    /// has no Vite config or is a workspace's (nothing is proven then; what moves that is at the
    /// root or above it).
    area: PathBuf,
    walked: bool,
    /// Directories the walk does not enter, and directories it does, as found; forgotten when
    /// an ignore file changes.
    hidden: HashSet<PathBuf>,
    seen: HashSet<PathBuf>,
}

impl Inputs {
    /// The inputs of what `root_compile(root)` answers, `root` taken by its real path (the
    /// events carry real paths).
    pub fn new(root: &Path) -> Inputs {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
        let walked = walked(&root).map(Path::to_owned);
        Inputs {
            walked: walked.is_some(),
            area: walked.unwrap_or_else(|| root.clone()),
            root,
            hidden: HashSet::new(),
            seen: HashSet::new(),
        }
    }

    /// The root, by its real path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The directory to watch whole: the repository (the root when nothing can be proven).
    pub fn whole(&self) -> &Path {
        &self.area
    }

    /// The directories above it, each to watch alone. They hold what the whole machine
    /// writes below them (FSEvents watches a directory with all it holds, and filters the
    /// rest away in the process), so the platform may drop their events under load: watched
    /// apart (a stream of their own), what they hold is compared again then
    /// ([`Inputs::stamp_above`]), not the project.
    pub fn above(&self) -> Vec<PathBuf> {
        self.area.ancestors().skip(1).map(Path::to_owned).collect()
    }

    /// What the directories above the repository hold that [`Inputs::moves`] hears (its
    /// files beside the root or above it: configs, markers, manifests, a `.git`), stamped:
    /// a change of kind, size or time, an entry added or removed, changes it.
    pub fn stamp_above(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for directory in self.above() {
            directory.hash(&mut hasher);
            let Ok(entries) = std::fs::read_dir(&directory) else {
                "unread".hash(&mut hasher);
                continue;
            };
            let mut found: Vec<(String, Option<Stamp>)> = entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().into_string().ok()?;
                    (is_host_input(&name)
                        || INSTALL_INPUTS.contains(&name.as_str())
                        || name == ".git")
                        .then(|| {
                            let meta = std::fs::metadata(entry.path()).ok();
                            (
                                name,
                                meta.map(|meta| (meta.is_dir(), meta.len(), meta.modified().ok())),
                            )
                        })
                })
                .collect();
            found.sort();
            found.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Whether the repository read differs from the one these inputs were made for: the
    /// session makes them again, and watches what they name.
    pub fn stale(&self) -> bool {
        walked(&self.root).unwrap_or(&self.root) != self.area
    }

    /// Whether `change` at `path` (a real path) may move what `root_compile` answers for the
    /// root (see the module documentation).
    pub fn moves(&mut self, path: &Path, change: Change) -> bool {
        if change == Change::Rescan {
            self.hidden.clear();
            self.seen.clear();
            return true;
        }
        let exists = std::fs::symlink_metadata(path).is_ok();
        let moved = change != Change::Written;
        let gone =
            matches!(change, Change::Removed { .. }) || (change == Change::Renamed && !exists);
        // The root, or a directory above it, moved or removed.
        if moved && self.root.starts_with(path) {
            return true;
        }
        let (Some(name), Some(parent)) = (
            path.file_name().and_then(|name| name.to_str()),
            path.parent(),
        ) else {
            return false;
        };
        // Beside the root or above it.
        if self.root.starts_with(parent) {
            if is_host_input(name)
                || INSTALL_INPUTS.contains(&name)
                || (moved && matches!(name, ".git" | "node_modules"))
            {
                return true;
            }
            if !parent.starts_with(&self.area) {
                return false;
            }
        }
        let parts: Vec<&std::ffi::OsStr> = path.components().map(|part| part.as_os_str()).collect();
        if let Some(at) = parts.iter().position(|part| *part == "node_modules") {
            // The plugin's manifest, in a `node_modules` at the root or above it within the
            // repository, or a manifest of its name under one (pnpm's `.pnpm/<id>/...`, which
            // the link there names).
            let base: PathBuf = path.components().take(at).collect();
            let rest = &parts[at..];
            let manifest = PLUGIN_MANIFEST.map(std::ffi::OsStr::new);
            return self.root.starts_with(&base)
                && base.starts_with(&self.area)
                && (manifest.starts_with(rest) || rest.ends_with(&manifest));
        }
        if parts.contains(&std::ffi::OsStr::new(".git")) || !path.starts_with(&self.area) {
            return false;
        }
        let directory = !gone && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
        if self.hidden(path, directory) {
            return false;
        }
        if is_host_input(name) {
            if matches!(name, ".gitignore" | ".ignore") {
                self.hidden.clear();
                self.seen.clear();
            }
            return true;
        }
        if gone {
            // A directory removed or renamed from (a backend may not say which it was).
            return matches!(change, Change::Removed { folder: true })
                || Path::new(name).extension().is_none();
        }
        if directory {
            return moved;
        }
        is_code_name(name) && super::compile::code_names_vite(path)
    }

    /// Whether the walk enters no directory down to `path` (`path` itself too, when it is a
    /// `directory`): a directory it does not enter, or one inside it.
    fn hidden(&mut self, path: &Path, directory: bool) -> bool {
        if !self.walked {
            return false;
        }
        let last = if directory { Some(path) } else { path.parent() };
        let Some(last) = last.filter(|last| last.starts_with(&self.area)) else {
            return false;
        };
        let chain: Vec<&Path> = last
            .ancestors()
            .take_while(|directory| *directory != self.area)
            .collect();
        for &directory in chain.iter().rev() {
            if self.hidden.contains(directory) {
                return true;
            }
            if self.seen.contains(directory) {
                continue;
            }
            // Down this chain only: each directory the walk enters is listed once.
            let target = last.to_owned();
            let mut entered = HashSet::new();
            let mut walk = super::compile::walk(&self.area);
            walk.max_depth(Some(chain.len()))
                .filter_entry(move |entry| {
                    entry.file_name() != "node_modules"
                        && entry.file_name() != ".git"
                        && target.starts_with(entry.path())
                });
            for entry in walk.build().flatten() {
                entered.insert(entry.into_path());
            }
            for &directory in chain.iter().rev() {
                if entered.contains(directory) {
                    self.seen.insert(directory.to_owned());
                } else {
                    // Gone since: nothing to keep.
                    if directory.is_dir() {
                        self.hidden.insert(directory.to_owned());
                        return true;
                    }
                    return false;
                }
            }
            return false;
        }
        false
    }
}
