//! On-disk fixtures: each test writes a small repository into its own temporary directory.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct Fixture {
    pub root: PathBuf,
}

impl Fixture {
    /// Writes `files` (`path`, `text`) under a fresh directory; a text starting with `@link `
    /// makes `path` a symlink to the rest (relative to the link's directory).
    pub fn new(files: &[(&str, &str)]) -> Fixture {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let unique = format!(
            "solid-resolve-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(unique);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let fixture = Fixture {
            root: std::fs::canonicalize(&root).unwrap(),
        };
        for (path, text) in files {
            fixture.write(path, text);
        }
        fixture
    }

    pub fn path(&self, relative: &str) -> String {
        self.root
            .join(relative)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if let Some(target) = text.strip_prefix("@link ") {
            let _ = std::fs::remove_file(&path);
            link(Path::new(target), &path);
        } else {
            std::fs::write(&path, text).unwrap();
        }
    }

    pub fn remove(&self, relative: &str) {
        std::fs::remove_file(self.root.join(relative)).unwrap();
    }

    /// The project's source files (not `node_modules`, not configs): `.ts`/`.tsx`/`.js`/`.jsx`
    /// outside `node_modules`, `dist` excluded, as a host's walk would read them.
    pub fn sources(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        walk(&self.root, &mut found);
        found.sort();
        found
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn walk(directory: &Path, found: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type().unwrap();
        if kind.is_symlink() || name == "node_modules" || name == "dist" {
            continue;
        }
        if kind.is_dir() {
            walk(&path, found);
        } else if [".ts", ".tsx", ".js", ".jsx"]
            .iter()
            .any(|extension| name.ends_with(extension))
            && !name.ends_with(".d.ts")
        {
            found.push((
                path.to_string_lossy().replace('\\', "/"),
                std::fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[cfg(unix)]
fn link(target: &Path, path: &Path) {
    std::os::unix::fs::symlink(target, path).unwrap();
}

#[cfg(windows)]
fn link(target: &Path, path: &Path) {
    let absolute = path.parent().unwrap().join(target);
    std::os::windows::fs::symlink_dir(absolute, path).unwrap();
}
