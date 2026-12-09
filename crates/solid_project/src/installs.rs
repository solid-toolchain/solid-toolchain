//! Whether the project's manifests name something that installs DOM globals on the server: the
//! check on the project's attestation of a DOM-free server
//! (`solid_semantic::host::RenderConfig::server_installs_dom`, `render.serverInstallsDom`),
//! read from the manifests a project root and its ancestors hold, as written (nothing is run).
//!
//! **A deny-list, never a proof of absence** (#291). `Some(true)` overrides the attestation
//! (`Config::with_server_installs`); `Some(false)` attests nothing: a list of DOM shims misses
//! the next one (`browser-env`, `basichtml`, `happy-dom-without-node`), and a hand-written
//! `globalThis.document = …` is in no manifest. Only the project says its server is DOM-free.
//!
//! **Answer.** `Some(false)` when every one of these was read and holds:
//!
//! - the root has a `package.json`, a JSON object, with no `workspaces` field, and no ancestor's
//!   `package.json` has one, and no `pnpm-workspace.yaml` sits at the root or above it (a
//!   workspace's other packages hold dependencies and start commands not read here);
//! - no `package.json` at the root or above it (Node resolves a bare import through every
//!   ancestor's `node_modules`) lists a DOM installer
//!   (`solid_semantic::host::DOM_INSTALLERS`) in `dependencies`, `devDependencies`,
//!   `optionalDependencies` or `peerDependencies`, nor has a script that may preload a module
//!   into the runtime (`--require`, `-r`, `--import`, `--preload`, `--loader`,
//!   `--experimental-loader`, `NODE_OPTIONS`);
//! - no `bunfig.toml` at the root or above it names `preload` (Bun's preloaded modules);
//! - no `.npmrc` at the root or above it sets `node-options`.
//!
//! `Some(true)` when one names an installer or a preload (in a workspace too: what is read
//! counts), `None` otherwise when a manifest is missing, unreadable or in a workspace. A development dependency counts: the development server runs
//! server functions too. What a deployment's own start command or environment adds
//! (`NODE_OPTIONS` set outside the project, a container's entry point) is not read: that stays
//! the host's premise, as the runtime is.

use std::path::Path;

use serde_json::Value;

const DEPENDENCY_FIELDS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
];

/// Command-line options that load a module before the entry point (Node's, Bun's, Deno's).
const PRELOADS: [&str; 8] = [
    "--require",
    "-r ",
    "--import",
    "--preload",
    "--loader",
    "--experimental-loader",
    "NODE_OPTIONS",
    // An env file may set `NODE_OPTIONS` (Node's `--env-file`, `--env-file-if-exists`).
    "--env-file",
];

/// See the module documentation.
pub fn server_installs_dom(root: &Path) -> Option<bool> {
    let mut installs = false;
    // A manifest missing, unreadable or in a workspace: `None`, unless one read installs.
    let mut unread = std::fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|manifest| serde_json::from_str::<Value>(&manifest).ok())
        .is_none_or(|manifest| !manifest.is_object());
    for directory in root.ancestors() {
        unread |= directory.join("pnpm-workspace.yaml").exists();
        let path = directory.join("package.json");
        if path.exists() {
            match std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            {
                Some(package) => {
                    unread |= package.get("workspaces").is_some();
                    installs |= package_installs(&package);
                }
                None => unread = true,
            }
        }
        installs |= file_names(&directory.join("bunfig.toml"), "preload");
        installs |= file_names(&directory.join(".npmrc"), "node-options");
        // Bun loads `.env` itself, and a script may pass it to Node: `NODE_OPTIONS` there may
        // preload a module.
        installs |= file_names(&directory.join(".env"), "NODE_OPTIONS");
    }
    if installs {
        Some(true)
    } else if unread {
        None
    } else {
        Some(false)
    }
}

/// Whether a `package.json` at `root` or above it declares a VS Code extension
/// (`engines.vscode`): its pages are webviews, where Chromium's spell checker is not wired up
/// (microsoft/vscode#214367, closed as not planned), so `spellcheck` changes nothing there. A
/// manifest that cannot be read says nothing.
pub fn vscode_extension(root: &Path) -> bool {
    root.ancestors().any(|directory| {
        std::fs::read_to_string(directory.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|package| {
                package
                    .get("engines")
                    .and_then(Value::as_object)
                    .is_some_and(|engines| engines.contains_key("vscode"))
            })
    })
}

/// The packages another JSX runtime owns, for [`crate::store::Checks::jsx_packages`]: every
/// directory holding a `package.json` under `root` (walked as the command line walks it:
/// `.gitignore` respected, hidden directories read, `node_modules` and `.git` skipped) or at
/// and above it, sorted, each with whether its manifest names React's or Preact's runtime
/// (`react`, `react-dom`, `preact`, in any dependency field) and no package of Solid's
/// (any name holding `solid`): a module it
/// owns is compiled by that runtime's transform (`@vitejs/plugin-react`, Preact's preset),
/// which prints `aria-checked={true}` as `"true"`, not by Solid's. A manifest that cannot be
/// read is no such package.
pub fn jsx_packages(root: &Path) -> Vec<(String, bool)> {
    let mut directories: Vec<std::path::PathBuf> = root
        .ancestors()
        .filter(|directory| directory.join("package.json").is_file())
        .map(Path::to_path_buf)
        .collect();
    for entry in ignore::WalkBuilder::new(root)
        .require_git(false)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        solid_kernel::work::tick();
        if entry.file_name() == "package.json"
            && entry.file_type().is_some_and(|kind| kind.is_file())
            && let Some(directory) = entry.path().parent()
            && directory != root
        {
            directories.push(directory.to_path_buf());
        }
    }
    let mut packages: Vec<(String, bool)> = directories
        .into_iter()
        .filter_map(|directory| {
            let elsewhere = std::fs::read_to_string(directory.join("package.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .is_some_and(|package| other_jsx_runtime(&package));
            Some((
                directory.to_str()?.trim_end_matches('/').to_owned(),
                elsewhere,
            ))
        })
        .collect();
    packages.sort_unstable();
    packages.dedup_by(|a, b| a.0 == b.0);
    packages
}

/// The directories the program scan never enters: dependencies and Vite's cache of them
/// (`.vite`, a `cacheDir` under the root: copies of packages, which the importing module's
/// specifier is judged by), the repository, and the build outputs a project writes (`dist`,
/// `.output`, ...), which copy its own sources.
const UNSCANNED: [&str; 10] = [
    "node_modules",
    ".vite",
    ".git",
    "dist",
    "build",
    ".output",
    ".vinxi",
    ".solid",
    "coverage",
    ".turbo",
];

/// The source modules the program scan reads ([`solid_semantic::program::scan_source`]).
const SOURCES: [&str; 9] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "tsrx"];

/// Files whose styles the scan does not evaluate: a preprocessor's, another framework's
/// component (its own `<style>`), a style tool's configuration (PostCSS, Tailwind, UnoCSS,
/// Windi, Panda, Twind: they generate CSS the scan never sees).
fn unread_style(name: &str, extension: &str) -> bool {
    matches!(
        extension,
        "scss"
            | "sass"
            | "less"
            | "styl"
            | "stylus"
            | "pcss"
            | "postcss"
            | "vue"
            | "svelte"
            | "astro"
            | "mdx"
    ) || name.starts_with(".postcssrc")
        || [
            "postcss.config.",
            "tailwind.config.",
            "uno.config.",
            "unocss.config.",
            "windi.config.",
            "panda.config.",
            "twind.config.",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Whether a relative `specifier` of a module in `directory` names a file under `root` that
/// [`program_scan`] reads (as written, with a source extension, or a directory's `index`),
/// outside its [`UNSCANNED`] directories. A query (`?raw`) is read as its file.
fn resolves_inside(root: &Path, directory: &Path, specifier: &str) -> bool {
    let specifier = specifier.split(['?', '#']).next().unwrap_or(specifier);
    let base = directory.join(specifier);
    let mut candidates = vec![base.clone()];
    for extension in SOURCES {
        candidates.push(base.with_extension(extension));
        let mut appended = base.clone().into_os_string();
        appended.push(".");
        appended.push(extension);
        candidates.push(appended.into());
        candidates.push(base.join(format!("index.{extension}")));
    }
    // The first candidate that is a file is the one a bundler loads.
    candidates
        .into_iter()
        .find(|candidate| candidate.is_file())
        .is_some_and(|candidate| read_under(root, &candidate))
}

/// Whether `file` is one [`program_scan`]'s walk reads: under `root` once `.` and `..` are
/// resolved, in no [`UNSCANNED`] directory, and reached through no symbolic link (the walk
/// follows none: a link's target, inside or outside the root, is not read; review lane-a B1,
/// B2).
fn read_under(root: &Path, file: &Path) -> bool {
    let normal = |path: &Path| {
        std::path::absolute(path)
            .ok()
            .and_then(|path| path.to_str().map(crate::normalize_path))
    };
    let (Some(root_normal), Some(file_normal)) = (normal(root), normal(file)) else {
        return false;
    };
    let Some(rest) = file_normal.strip_prefix(&root_normal) else {
        return false;
    };
    if !rest.starts_with('/') || rest.split('/').any(|part| UNSCANNED.contains(&part)) {
        return false;
    }
    // No link on the way: the canonical path is the normal one under the canonical root.
    let canonical = |path: &Path| {
        std::fs::canonicalize(path)
            .ok()
            .and_then(|path| path.to_str().map(crate::normalize_path))
    };
    match (canonical(root), canonical(Path::new(&file_normal))) {
        (Some(root), Some(file)) => file.strip_prefix(&root) == Some(rest),
        _ => false,
    }
}

/// What the program under `root` says beyond each module ([`ProgramScan`]): every file
/// under it but in [`UNSCANNED`] directories (ignore files are not followed: a generated
/// stylesheet the build imports must be read too), each source module's flags
/// (`scan_source`), each plain stylesheet's and HTML page's declarations, the style tools'
/// configurations and the manifests' `postcss` field. A file larger than 2 MiB or that cannot
/// be read is unknown.
///
/// [`ProgramScan`]: solid_semantic::program::ProgramScan
pub fn program_scan(root: &Path) -> solid_semantic::program::ProgramScan {
    use solid_semantic::program;
    // Paths in the store's frame (absolute, normalized), so a host finds the module it checks.
    let frame = |path: &Path| {
        std::path::absolute(path)
            .ok()
            .and_then(|path| path.to_str().map(crate::normalize_path))
    };
    let mut scan = program::ProgramScan::bare(&frame(root).unwrap_or_default());
    let unknown = |why: String, scan: &mut program::ProgramScan| {
        scan.styles_unknown.get_or_insert(why);
    };
    for entry in ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .hidden(false)
        .filter_entry(|entry| {
            !entry
                .file_name()
                .to_str()
                .is_some_and(|name| UNSCANNED.contains(&name))
        })
        .build()
        .flatten()
    {
        solid_kernel::work::tick();
        // A link the walk does not follow: what it names is not read (review lane-a B1, B2).
        if entry.path_is_symlink() {
            unknown(
                format!(
                    "{}: a link the scan does not follow",
                    entry.path().display()
                ),
                &mut scan,
            );
            if let Some(path) = frame(entry.path()) {
                scan.modules
                    .push((path.into(), program::flags::STYLE | program::flags::BUILD));
            }
            continue;
        }
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_str().unwrap_or_default();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let display = path.display();
        if unread_style(name, &extension) {
            unknown(
                format!("{display}: styles the scan does not evaluate"),
                &mut scan,
            );
            continue;
        }
        let read = || {
            (entry.metadata().is_ok_and(|meta| meta.len() <= 2 << 20))
                .then(|| std::fs::read_to_string(path).ok())
                .flatten()
        };
        // A file a stylesheet or a page loads: local, read by the walk, of one of `kinds`.
        let local = |target: &str, from: &Path, kinds: &[&str]| -> bool {
            if target.contains("//") || target.contains(':') {
                return false;
            }
            let target = target.split(['?', '#']).next().unwrap_or(target);
            let resolved = match target.strip_prefix('/') {
                Some(absolute) => [root.join("public").join(absolute), root.join(absolute)]
                    .into_iter()
                    .find(|candidate| candidate.is_file()),
                None => Some(from.join(target)).filter(|candidate| candidate.is_file()),
            };
            resolved.is_some_and(|resolved| {
                read_under(root, &resolved)
                    && resolved
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| {
                            kinds.contains(&extension.to_ascii_lowercase().as_str())
                        })
            })
        };
        let directory = path.parent().unwrap_or(root);
        if program::IMAGES.contains(&extension.as_str()) {
            // Only an image whose bytes decode to one with area (review lane-a B3).
            let loads = (entry.metadata().is_ok_and(|meta| meta.len() <= 2 << 20))
                .then(|| std::fs::read(path).ok())
                .flatten()
                .is_some_and(|bytes| solid_semantic::image::size(&bytes).is_some());
            if loads && let Some(path) = frame(path) {
                scan.images.push(path.into());
            }
        } else if SOURCES.contains(&extension.as_str()) {
            let (flags, names) = match read() {
                Some(text) => {
                    // A Vite configuration that moves the URLs an absolute path names.
                    if name.starts_with("vite.config.")
                        && ["base", "root", "publicdir"]
                            .iter()
                            .any(|key| text.to_ascii_lowercase().contains(key))
                    {
                        scan.urls_unknown
                            .get_or_insert(format!("{display}: may move the page's URLs"));
                    }
                    let (flags, names, outside) = scan_file(root, path, &text);
                    if let Some(outside) = outside {
                        unknown(format!("{display}: `{outside}` is not read"), &mut scan);
                    }
                    (flags, names)
                }
                None => (
                    program::flags::STYLE | program::flags::BUILD,
                    program::Names::OPEN,
                ),
            };
            if let Some(path) = frame(path) {
                scan.modules.push((path.clone().into(), flags));
                scan.names.push((path.into(), names));
            } else {
                unknown(format!("{display}: a path the scan cannot name"), &mut scan);
            }
        } else if extension == "css" {
            match read() {
                Some(text) => {
                    match program::stylesheet_rules(&text, &|target| {
                        local(target, directory, &["css"])
                    }) {
                        Err(why) => unknown(format!("{display}: {why}"), &mut scan),
                        Ok(rules) => scan.rules.extend(rules.into_iter().map(|mut rule| {
                            rule.why = format!("{display}: {}", rule.why);
                            rule
                        })),
                    }
                }
                None => unknown(format!("{display}: not read"), &mut scan),
            }
        } else if extension == "html" || extension == "htm" {
            match read() {
                Some(text) => {
                    match program::page_styles(
                        &text,
                        &|target| local(target, directory, &["css"]),
                        &|target| local(target, directory, &SOURCES),
                    ) {
                        Err(why) => unknown(format!("{display}: {why}"), &mut scan),
                        Ok((rules, names)) => {
                            scan.rules.extend(rules.into_iter().map(|mut rule| {
                                rule.why = format!("{display}: {}", rule.why);
                                rule
                            }));
                            match frame(path) {
                                Some(path) => scan.names.push((path.into(), names)),
                                None => unknown(
                                    format!("{display}: a path the scan cannot name"),
                                    &mut scan,
                                ),
                            }
                        }
                    }
                }
                None => unknown(format!("{display}: not read"), &mut scan),
            }
        } else if name == "package.json"
            && read()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .is_none_or(|package| package.get("postcss").is_some())
        {
            unknown(format!("{display}: a PostCSS configuration"), &mut scan);
        }
    }
    scan.modules.sort_unstable();
    scan.names.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    scan.images.sort_unstable();
    scan
}

/// A source module's flags and class and id names as [`program_scan`] keeps them
/// ([`program::scan_module`] in its path's dialect), with [`flags::OUTSIDE`] and
/// [`flags::BUILD`] where a relative import lands on no file the scan reads
/// ([`resolves_inside`]: it may branch on the build, review lane-a B1), and that import.
///
/// [`program::scan_module`]: solid_semantic::program::scan_module
/// [`flags::OUTSIDE`]: solid_semantic::program::flags::OUTSIDE
/// [`flags::BUILD`]: solid_semantic::program::flags::BUILD
fn scan_file(
    root: &Path,
    path: &Path,
    text: &str,
) -> (u8, solid_semantic::program::Names, Option<String>) {
    use solid_semantic::program;
    let directory = path.parent().unwrap_or(root);
    let source_type =
        oxc_span::SourceType::from_path(path).unwrap_or_else(|_| oxc_span::SourceType::tsx());
    let scanned = program::scan_module(text, source_type);
    let outside = scanned.specifiers.into_iter().find(|specifier| {
        (specifier.starts_with("./") || specifier.starts_with("../"))
            && !resolves_inside(root, directory, specifier)
    });
    match outside {
        Some(outside) => (
            scanned.flags | program::flags::OUTSIDE | program::flags::BUILD,
            scanned.names,
            Some(outside),
        ),
        None => (scanned.flags, scanned.names, None),
    }
}

/// Whether a file event at `path` may move what [`program_scan`] read of the program under
/// `root` (`scan`: the scan the host holds, `None` where it holds none). A source module
/// written in place moves it only where its flags, its class and id names or its relative
/// imports' landing do (its
/// new text read here: `None` when it is gone; a relative import that landed outside and now
/// lands inside moves it too: [`flags::OUTSIDE`]); a module created or removed, a stylesheet,
/// an HTML page, an image, a style tool's file or a `package.json` always may. Any other path
/// created or removed may too where it may change where a relative import lands (review
/// lane-a (c)): a directory (moved in or out, it may hold anything the scan reads), a path
/// removed (it may have been one, or the file an import landed on), a file created where a
/// module's import that landed outside now lands. A path under [`UNSCANNED`] directories or
/// outside the root never does.
///
/// [`flags::OUTSIDE`]: solid_semantic::program::flags::OUTSIDE
pub fn program_moved(
    scan: Option<&solid_semantic::program::ProgramScan>,
    root: &Path,
    path: &Path,
    created_or_removed: bool,
) -> bool {
    use solid_semantic::program;
    let Ok(rest) = path.strip_prefix(root) else {
        return false;
    };
    if rest.components().any(|part| {
        part.as_os_str()
            .to_str()
            .is_some_and(|part| UNSCANNED.contains(&part))
    }) {
        return false;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !SOURCES.contains(&extension.as_str()) {
        if unread_style(name, &extension)
            || matches!(extension.as_str(), "css" | "html" | "htm")
            || program::IMAGES.contains(&extension.as_str())
            || name == "package.json"
        {
            return true;
        }
        if !created_or_removed {
            return false;
        }
        let Some(scan) = scan else {
            return true;
        };
        // Gone: a directory (its modules, stylesheets, pages) or a file an import landed on.
        // A directory: moved in, it may hold anything the scan reads.
        if !path.is_file() {
            return true;
        }
        // A file created: it may be where a module's import that landed outside now lands.
        return scan
            .modules
            .iter()
            .filter(|(_, flags)| flags & program::flags::OUTSIDE != 0)
            .any(|(module, _)| {
                let module = Path::new(&**module);
                std::fs::read_to_string(module)
                    .map_or(true, |text| scan_file(root, module, &text).2.is_none())
            });
    }
    if created_or_removed {
        return true;
    }
    let Some(scan) = scan else {
        return true;
    };
    let Some(framed) = std::path::absolute(path)
        .ok()
        .and_then(|path| path.to_str().map(crate::normalize_path))
    else {
        return true;
    };
    let Some(&(_, before)) = scan.modules.iter().find(|(module, _)| **module == *framed) else {
        return true;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return true;
    };
    // An import landing outside leaves the picture unknown (the reason names it: read again);
    // one that landed outside (`OUTSIDE` kept) and now lands inside makes it known again.
    let (flags, names, outside) = scan_file(root, path, &text);
    outside.is_some()
        || flags != before
        || scan
            .names
            .iter()
            .find(|(module, _)| **module == *framed)
            .is_none_or(|(_, kept)| *kept != names)
}

/// Whether a manifest names React's or Preact's runtime and no package of Solid's
/// ([`jsx_packages`]).
fn other_jsx_runtime(package: &Value) -> bool {
    let names = || {
        DEPENDENCY_FIELDS.iter().flat_map(|field| {
            package
                .get(field)
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|dependencies| dependencies.keys())
        })
    };
    // Any name holding `solid` (`solid-js`, `@solidjs/web`, `vite-plugin-solid`, a
    // `@solid-primitives/` package) may bring Solid's transform: not such a package.
    names().any(|name| matches!(name.as_str(), "react" | "react-dom" | "preact"))
        && !names().any(|name| name.contains("solid"))
}

/// Whether a `package.json` lists a DOM installer or has a script that may preload a module.
fn package_installs(package: &Value) -> bool {
    let installer = DEPENDENCY_FIELDS.iter().any(|field| {
        package
            .get(field)
            .and_then(Value::as_object)
            .is_some_and(|dependencies| {
                dependencies
                    .keys()
                    .any(|name| solid_semantic::host::dom_installer(name))
            })
    });
    let preload = package
        .get("scripts")
        .and_then(Value::as_object)
        .is_some_and(|scripts| {
            scripts.values().any(|script| {
                script
                    .as_str()
                    .is_none_or(|script| PRELOADS.iter().any(|option| script.contains(option)))
            })
        });
    installer || preload
}

/// Whether the file at `path` exists and its text names `name` (unreadable: as if it did).
fn file_names(path: &Path, name: &str) -> bool {
    path.exists() && std::fs::read_to_string(path).map_or(true, |text| text.contains(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch directory, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn project(files: &[(&str, &str)]) -> Scratch {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "solid-project-installs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        for (path, text) in files {
            let path = directory.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Scratch(directory)
    }

    #[test]
    fn reads_the_manifests() {
        let plain = r#"{ "dependencies": { "solid-js": "2.0.4" }, "scripts": { "dev": "vite" } }"#;
        let none = project(&[("app/package.json", plain)]);
        assert_eq!(server_installs_dom(&none.path().join("app")), Some(false));
        for (path, text) in [
            (
                "app/package.json",
                r#"{ "devDependencies": { "global-jsdom": "1" } }"#,
            ),
            (
                "app/package.json",
                r#"{ "dependencies": { "@happy-dom/global-registrator": "1" } }"#,
            ),
            (
                "app/package.json",
                r#"{ "scripts": { "start": "node --import ./dom.js server.js" } }"#,
            ),
            (
                "app/package.json",
                r#"{ "scripts": { "start": "node -r ./dom.js server.js" } }"#,
            ),
            ("app/bunfig.toml", "preload = [\"./dom.ts\"]"),
            ("app/.npmrc", "node-options=--require ./dom.js"),
            // An env file may set `NODE_OPTIONS`: Node's `--env-file`, and Bun's own `.env`.
            (
                "app/package.json",
                r#"{ "scripts": { "start": "node --env-file=.env dist/server.js" } }"#,
            ),
            ("app/.env", "NODE_OPTIONS=--import ./dom-shim.js"),
            // Above the root: Node resolves through every ancestor's `node_modules`.
            ("package.json", r#"{ "dependencies": { "linkedom": "1" } }"#),
        ] {
            let files = [("app/package.json", plain), (path, text)];
            let files = if path == "app/package.json" {
                &files[1..]
            } else {
                &files[..]
            };
            let installs = project(files);
            assert_eq!(
                server_installs_dom(&installs.path().join("app")),
                Some(true),
                "{path}: {text}"
            );
        }
        // In a workspace, what is read still counts: an installer listed overrides an
        // attestation.
        let workspace = project(&[
            ("pnpm-workspace.yaml", ""),
            (
                "app/package.json",
                r#"{ "devDependencies": { "jsdom": "26" } }"#,
            ),
        ]);
        assert_eq!(
            server_installs_dom(&workspace.path().join("app")),
            Some(true)
        );
        for files in [
            &[][..],
            &[("app/package.json", "not json")][..],
            &[("app/package.json", r#"{ "workspaces": ["a"] }"#)][..],
            &[("app/package.json", plain), ("pnpm-workspace.yaml", "")][..],
            &[
                ("app/package.json", plain),
                ("package.json", r#"{ "workspaces": ["app"] }"#),
            ][..],
        ] {
            let unknown = project(files);
            std::fs::create_dir_all(unknown.path().join("app")).unwrap();
            assert_eq!(
                server_installs_dom(&unknown.path().join("app")),
                None,
                "{files:?}"
            );
        }
    }

    /// A DOM-free server is the project's word (#291): `render.serverInstallsDom: false`
    /// attests it, a listed DOM installer overrides it, and the manifests alone attest nothing.
    #[test]
    fn the_attestation_and_its_check() {
        use crate::config::Config;
        use solid_semantic::host::Known;
        let installs = |manifest: &str, config: &str| {
            let dir = project(&[("app/package.json", manifest)]);
            let mut config = Config::parse(config, Path::new("solid-check.json")).unwrap();
            config.with_server_installs(&dir.path().join("app"));
            config.checks().render.server_installs_dom
        };
        let plain = r#"{ "dependencies": { "solid-js": "2.0.4" } }"#;
        let jsdom = r#"{ "devDependencies": { "jsdom": "26" } }"#;
        let attested = r#"{ "render": { "serverInstallsDom": false } }"#;
        assert_eq!(installs(plain, attested), Known::Known(false));
        assert_eq!(installs(plain, "{}"), Known::Unknown);
        assert_eq!(installs(jsdom, attested), Known::Known(true));
        assert_eq!(installs(jsdom, "{}"), Known::Known(true));
        // A shim the deny-list does not name: the attestation stands, as the project's word.
        let shim = r#"{ "dependencies": { "browser-env": "3" } }"#;
        assert_eq!(installs(shim, "{}"), Known::Unknown);
    }
}
