//! Module resolution, pluggable: the graph asks a [`Resolver`] for each specifier and records
//! every path the resolver looked at, so a file appearing or disappearing re-resolves exactly
//! the imports whose answer it can change.

use std::cell::RefCell;

use rustc_hash::FxHashMap;

use crate::FileId;

/// What a specifier names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// A file of the project, by its normalized path.
    File(String),
    /// Outside the project (a package, a `node:` builtin, a virtual module): no edge, never
    /// re-resolved when files change.
    External,
    /// Looks like a project file but none matches yet: re-resolved when a file it probed
    /// appears.
    Unresolved,
    /// Not worked out yet: the resolver can tell, cheaply, that the specifier names no project
    /// file (a package installed under `node_modules`), and resolves it only when a question
    /// needs the answer ([`Resolver::resolve_now`], through
    /// [`ModuleGraph::resolve_deferred`](crate::ModuleGraph::resolve_deferred)). The import is
    /// [`Target::Unresolved`](crate::Target::Unresolved) until then, listed by
    /// [`ModuleGraph::deferred`](crate::ModuleGraph::deferred); its probes are watched as any
    /// answer's, so what could make it a project file re-resolves it.
    Deferred,
}

/// The project's files as a resolver sees them. Every path asked is recorded: the graph
/// re-resolves an import when one of the paths its resolution asked about is added or removed.
pub struct Lookup<'g> {
    files: &'g FxHashMap<String, FileId>,
    probed: RefCell<Vec<String>>,
}

impl<'g> Lookup<'g> {
    pub(crate) fn new(files: &'g FxHashMap<String, FileId>) -> Self {
        Self {
            files,
            probed: RefCell::new(Vec::new()),
        }
    }

    /// Whether the project has a file at `path` (normalized, as [`normalize_path`] spells it).
    pub fn exists(&self, path: &str) -> bool {
        self.probed.borrow_mut().push(path.to_owned());
        self.files.contains_key(path)
    }

    pub(crate) fn watch(&self, path: String) {
        self.probed.borrow_mut().push(path);
    }

    pub(crate) fn into_probed(self) -> Vec<String> {
        self.probed.into_inner()
    }
}

/// Resolves a specifier written in `importer` (a normalized path). A resolver must ask about
/// files only through `files.exists`: the graph's invalidation is exact only for what it saw.
pub trait Resolver {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution;

    /// The paths' existence or contents may have changed: a file added to or removed from the
    /// project, or a path [`ModuleGraph::invalidate`](crate::ModuleGraph::invalidate) names (a
    /// `package.json`, a `tsconfig.json`). Called before the imports that asked about them are
    /// resolved again; a resolver that caches what it read from disk drops it here. Nothing by
    /// default.
    fn invalidate(&self, paths: &[&str]) {
        let _ = paths;
    }

    /// Everything the resolver read from disk may have changed (a config created or deleted,
    /// packages installed): [`ModuleGraph::resolve_all`](crate::ModuleGraph::resolve_all)
    /// calls it before resolving every import again. Nothing by default.
    fn invalidate_all(&self) {}

    /// The (importer, specifier) pairs a batch is about to resolve (a project load's): a
    /// resolver may work them out ahead, in parallel, so the calls that follow hit its cache.
    /// Answers must not change by it. Nothing by default.
    fn prepare(&self, requests: &[(&str, &str)]) {
        let _ = requests;
    }

    /// The answer for an import [`Resolver::resolve`] answered [`Resolution::Deferred`], worked
    /// out now; never `Deferred`. [`Resolver::resolve`] by default (a resolver that never
    /// defers needs nothing else).
    fn resolve_now(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self.resolve(importer, specifier, files)
    }
}

impl<F> Resolver for F
where
    F: Fn(&str, &str, &Lookup<'_>) -> Resolution,
{
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self(importer, specifier, files)
    }
}

/// Relative and absolute specifiers (`./a`, `../b/c.js`, `/src/d`) against the project's
/// files, trying the path as written, then each extension, then `index` with each extension.
/// A `.js`/`.jsx`/`.mjs`/`.cjs` specifier also tries its TypeScript sibling (`./a.js` finds
/// `a.ts`, as TypeScript resolves it). Everything else (bare specifiers, `node:`, URLs,
/// virtual `\0` ids) is [`Resolution::External`]. No `node_modules`, `package.json`
/// `exports` or `tsconfig` `paths`: those belong to a resolver the host plugs in.
#[derive(Clone, Debug)]
pub struct RelativeResolver {
    pub extensions: Vec<String>,
}

impl Default for RelativeResolver {
    fn default() -> Self {
        Self {
            extensions: [
                ".tsx", ".tsrx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

impl Resolver for RelativeResolver {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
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
            return Resolution::External;
        };
        let base = base.trim_end_matches('/');
        if files.exists(base) {
            return Resolution::File(base.to_owned());
        }
        for (js, ts) in [
            (".js", [".ts", ".tsx"].as_slice()),
            (".jsx", &[".tsx"]),
            (".mjs", &[".mts"]),
            (".cjs", &[".cts"]),
        ] {
            if let Some(stem) = base.strip_suffix(js) {
                for ts in ts {
                    let candidate = format!("{stem}{ts}");
                    if files.exists(&candidate) {
                        return Resolution::File(candidate);
                    }
                }
            }
        }
        for extension in &self.extensions {
            let candidate = format!("{base}{extension}");
            if files.exists(&candidate) {
                return Resolution::File(candidate);
            }
        }
        for extension in &self.extensions {
            let candidate = format!("{base}/index{extension}");
            if files.exists(&candidate) {
                return Resolution::File(candidate);
            }
        }
        Resolution::Unresolved
    }
}

/// `\` becomes `/`, `.` segments and empty segments go, `..` removes the segment before it
/// (kept at the start of a relative path). A leading `/` and a Windows drive stay.
pub fn normalize_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let absolute = path.starts_with('/');
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => match segments.last() {
                Some(&last) if last != ".." => {
                    segments.pop();
                }
                _ if absolute => {}
                _ => segments.push(".."),
            },
            segment => segments.push(segment),
        }
    }
    let joined = segments.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_path;

    #[test]
    fn normalizes() {
        assert_eq!(normalize_path("/a/./b/../c"), "/a/c");
        assert_eq!(normalize_path("a\\b\\..\\c"), "a/c");
        assert_eq!(normalize_path("../a/../../b"), "../../b");
        assert_eq!(normalize_path("/../a"), "/a");
        assert_eq!(normalize_path("C:\\src\\x.ts"), "C:/src/x.ts");
        assert_eq!(normalize_path("a//b/"), "a/b");
    }
}
