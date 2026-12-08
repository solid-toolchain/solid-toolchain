//! The inputs: real-world corpus files, every fixture, and this repository's own Solid 2 code.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{compiler_dir, conformance_dir, package_dir, read, repo_dir};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// `.tsx` / `.jsx`.
    Jsx,
    /// `.tsrx`.
    Tsrx,
    /// `.ts` / `.js` that a non-JSX pass may still touch.
    Script,
}

#[derive(Clone, Debug)]
pub struct Input {
    /// Where the file lives, for reports.
    pub path: PathBuf,
    /// The name the compilers are given; decides the parser dialect.
    pub filename: String,
    pub source: String,
    pub kind: InputKind,
}

impl InputKind {
    /// The kind a file name gives: `.tsrx` is TSRX, any other name ending in `x` JSX, the rest
    /// scripts.
    pub fn of(filename: &str) -> Self {
        if filename.ends_with(".tsrx") {
            InputKind::Tsrx
        } else if filename.ends_with('x') {
            InputKind::Jsx
        } else {
            InputKind::Script
        }
    }
}

impl Input {
    pub fn mentions(&self, text: &str) -> bool {
        self.source.contains(text)
    }

    /// The path relative to the repository root, `/`-separated: the input's key in a
    /// snapshot, the same in every checkout. A path outside the repository stays as it is.
    pub fn key(&self) -> String {
        let path = self.path.strip_prefix(repo_dir()).unwrap_or(&self.path);
        path.components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Whether the input comes from the fetched corpus (third-party code, not committed).
    pub fn in_corpus(&self) -> bool {
        self.key().starts_with(CORPUS_PREFIX)
    }
}

/// Where the fetched corpus lives, as a snapshot key prefix.
pub const CORPUS_PREFIX: &str = "packages/compiler/corpus/.cache/";

/// Every input the harness knows about. Missing sources (an unfetched corpus) are skipped.
/// A script (`.ts`, `.js`, `.mts`, `.mjs`) of the conformance checkout or the corpus is one only
/// where a pass may touch it (it mentions `use server`, `solid-js` or `lazy(`).
pub fn discover() -> Vec<Input> {
    discover_with(Scripts::Passes)
}

/// The inputs the lint rules check (`tests/checks.rs`, the delta gate): [`discover`]'s, with
/// every script of the conformance checkout and the corpus, whatever it mentions, `.cts` and
/// `.cjs` too (a declaration file, `.d.ts`/`.d.mts`/`.d.cts`, never). A rule's report on a
/// server function, a store or a hook in a plain module counts as much as one in a component.
pub fn discover_checked() -> Vec<Input> {
    discover_with(Scripts::All)
}

/// Which scripts of the conformance checkout and the corpus are inputs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scripts {
    /// Those a compile pass may touch.
    Passes,
    /// Every one.
    All,
}

/// Whether `name` is a declaration file (`.d.ts`, `.d.mts`, `.d.cts`).
pub fn is_declaration(name: &str) -> bool {
    name.ends_with(".d.ts") || name.ends_with(".d.mts") || name.ends_with(".d.cts")
}

/// The script extensions the lint rules check: `.ts`, `.js`, `.mts`, `.mjs`, `.cts`, `.cjs`.
pub const SCRIPT_EXTENSIONS: [&str; 6] = ["ts", "js", "mts", "mjs", "cts", "cjs"];

fn discover_with(scripts: Scripts) -> Vec<Input> {
    let compiler = compiler_dir();
    let package = package_dir();
    let upstream = conformance_dir();
    let mut inputs = Vec::new();
    babel_fixtures(&upstream.join("packages/babel-plugin/test"), &mut inputs);
    probes(&compiler.join("crates/solid_diff/probes"), &mut inputs);
    for pass in ["lazy", "refresh", "directives"] {
        pass_fixtures(
            &package.join("__tests__").join(pass).join("fixtures"),
            &mut inputs,
        );
    }
    let mut roots = vec![
        upstream.join("packages/web/test"),
        upstream.join("examples"),
    ];
    if let Ok(entries) = fs::read_dir(package.join("corpus/.cache")) {
        let mut checkouts: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.join(".corpus-complete").exists())
            .collect();
        checkouts.sort();
        roots.extend(checkouts);
    }
    for root in roots {
        let mut files = Vec::new();
        walk(&root, &mut files);
        files.sort();
        for path in files {
            if let Some(input) = source_file(&root, &path, scripts) {
                inputs.push(input);
            }
        }
    }
    inputs
}

/// `__<suite>_fixtures__/<case>/code.{js,jsx,tsx,tsrx}`, named `<case>.<ext>` as the test suites do.
fn babel_fixtures(dir: &Path, out: &mut Vec<Input>) {
    let Ok(suites) = fs::read_dir(dir) else {
        return;
    };
    let mut suites: Vec<_> = suites.filter_map(Result::ok).map(|e| e.path()).collect();
    suites.sort();
    for suite in suites.into_iter().filter(|p| p.is_dir()) {
        let Ok(cases) = fs::read_dir(&suite) else {
            continue;
        };
        let mut cases: Vec<_> = cases.filter_map(Result::ok).map(|e| e.path()).collect();
        cases.sort();
        for case in cases {
            for (file, kind, extension) in [
                ("code.js", InputKind::Jsx, "jsx"),
                ("code.jsx", InputKind::Jsx, "jsx"),
                ("code.tsx", InputKind::Jsx, "tsx"),
                ("code.tsrx", InputKind::Tsrx, "tsrx"),
            ] {
                let path = case.join(file);
                let Some(source) = read(&path) else { continue };
                let name = case.file_name().unwrap().to_string_lossy();
                out.push(Input {
                    filename: format!("{name}.{extension}"),
                    path,
                    source,
                    kind,
                });
            }
        }
    }
}

/// Hand-written inputs that reach the branches real code rarely does.
fn probes(dir: &Path, out: &mut Vec<Input>) {
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    for path in files {
        let Some(source) = read(&path) else { continue };
        let filename = path.file_name().unwrap().to_string_lossy().into_owned();
        let kind = InputKind::of(&filename);
        out.push(Input {
            filename,
            path,
            source,
            kind,
        });
    }
}

/// `__tests__/<pass>/fixtures/<case>/code.<ext>`, named `<case>.<ext>`.
fn pass_fixtures(dir: &Path, out: &mut Vec<Input>) {
    let Ok(cases) = fs::read_dir(dir) else { return };
    let mut cases: Vec<_> = cases.filter_map(Result::ok).map(|e| e.path()).collect();
    cases.sort();
    for case in cases.into_iter().filter(|p| p.is_dir()) {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        for extension in ["jsx", "tsx", "js", "ts"] {
            let path = case.join(format!("code.{extension}"));
            let Some(source) = read(&path) else { continue };
            let kind = if extension.ends_with('x') {
                InputKind::Jsx
            } else {
                InputKind::Script
            };
            out.push(Input {
                filename: format!("{name}.{extension}"),
                path,
                source,
                kind,
            });
        }
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            if walks_directory(&name) {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// Whether discovery descends into a directory with this name.
pub fn walks_directory(name: &str) -> bool {
    !(name.starts_with('.')
        || matches!(name, "node_modules" | "dist" | "build" | "coverage")
        || (name.starts_with("__") && name.ends_with("_fixtures__")))
}

fn source_file(root: &Path, path: &Path, scripts: Scripts) -> Option<Input> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if is_declaration(&name) {
        return None;
    }
    let kind = match path.extension()?.to_str()? {
        "tsx" | "jsx" => InputKind::Jsx,
        "tsrx" => InputKind::Tsrx,
        "ts" | "js" | "mts" | "mjs" => InputKind::Script,
        "cts" | "cjs" if scripts == Scripts::All => InputKind::Script,
        _ => return None,
    };
    let source = read(path)?;
    // For the passes, plain scripts only matter where they read them.
    if kind == InputKind::Script
        && scripts == Scripts::Passes
        && !(source.contains("use server")
            || source.contains("solid-js")
            || source.contains("lazy("))
    {
        return None;
    }
    let filename = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    Some(Input {
        path: path.to_path_buf(),
        filename,
        source,
        kind,
    })
}
