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
///
/// A Babel configuration (review 7 B9: a `.babelrc`, a `babel.config.*`, a manifest's `babel`
/// key, at or above the root or in any directory the walk enters, git-ignored or not: review 8
/// B5) leaves the compiler of the modules below it
/// unknown (a plugin may rewrite the JSX before Solid's transform, `{}` included): its
/// directory and every package below it are such packages too, and one at or above the root
/// makes every package one.
pub fn jsx_packages(root: &Path) -> Vec<(String, bool)> {
    let babel_name = |name: &std::ffi::OsStr| {
        name.to_str()
            .is_some_and(|name| name.starts_with(".babelrc") || name.starts_with("babel.config."))
    };
    let babel_in = |directory: &Path| {
        std::fs::read_dir(directory).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| babel_name(&entry.file_name()))
        })
    };
    let mut directories: Vec<std::path::PathBuf> = root
        .ancestors()
        .filter(|directory| directory.join("package.json").is_file())
        .map(Path::to_path_buf)
        .collect();
    // Above the root: every module below.
    let mut babel_everywhere = root.ancestors().skip(1).any(babel_in);
    let mut babel: Vec<std::path::PathBuf> = Vec::new();
    for entry in ignore::WalkBuilder::new(root)
        .require_git(false)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        solid_kernel::work::tick();
        // Babel reads its configuration whatever `.gitignore` says (review 8 B5): a directory
        // the walk enters is read for one, not only the files the walk yields.
        let in_directory =
            entry.file_type().is_some_and(|kind| kind.is_dir()) && babel_in(entry.path());
        let found = if in_directory {
            Some(entry.path())
        } else if babel_name(entry.file_name()) {
            entry.path().parent()
        } else {
            None
        };
        if let Some(directory) = found {
            if directory == root {
                babel_everywhere = true;
            } else {
                babel.push(directory.to_path_buf());
            }
        }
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
            let package = std::fs::read_to_string(directory.join("package.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let babel_key = package
                .as_ref()
                .is_some_and(|package| package.get("babel").is_some());
            if babel_key {
                if directory.starts_with(root) && directory != root {
                    babel.push(directory.clone());
                } else {
                    babel_everywhere = true;
                }
            }
            let elsewhere = package.is_some_and(|package| other_jsx_runtime(&package));
            Some((
                directory.to_str()?.trim_end_matches('/').to_owned(),
                elsewhere,
            ))
        })
        .collect();
    for directory in &babel {
        if let Some(directory) = directory.to_str() {
            packages.push((directory.trim_end_matches('/').to_owned(), true));
        }
    }
    packages.sort_unstable();
    // A Babel directory (`true`) wins over its manifest's own entry.
    packages.dedup_by(|later, kept| {
        let same = later.0 == kept.0;
        if same {
            kept.1 |= later.1;
        }
        same
    });
    for (package, elsewhere) in &mut packages {
        let path = Path::new(package.as_str());
        if babel_everywhere || babel.iter().any(|directory| path.starts_with(directory)) {
            *elsewhere = true;
        }
    }
    // Every module under the root, Babel above it or at it: the root's own entry (a module
    // with no nearer package finds it).
    if babel_everywhere && let Some(root) = root.to_str() {
        let root = root.trim_end_matches('/').to_owned();
        if let Err(at) = packages.binary_search_by(|(package, _)| package.cmp(&root)) {
            packages.insert(at, (root, true));
        }
    }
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

/// Other frameworks' component files, whose scripts [`program_scan`] does not read.
const FOREIGN_COMPONENTS: [&str; 4] = ["vue", "svelte", "astro", "mdx"];

/// Whether a relative `specifier` of a module in `directory` names a file under `root` that
/// [`program_scan`] reads (as written, with a source extension, or a directory's `index`),
/// outside its [`UNSCANNED`] directories. A query (`?raw`) is read as its file.
fn resolves_inside(root: &Path, directory: &Path, specifier: &str) -> bool {
    landing(directory, specifier)
        .is_some_and(|candidate| read_under(root, &candidate) && read_as_landed(&candidate))
}

/// Assets an import loads as no code (a stylesheet, data, a raster image, a font): the scan
/// reads what they are. Not an `.svg`, which a plugin may turn into a component (its markup,
/// handlers and scripts included).
const INERT_ASSETS: [&str; 17] = [
    "css", "scss", "sass", "less", "styl", "pcss", "json", "png", "jpg", "jpeg", "gif", "webp",
    "avif", "ico", "woff", "woff2", "ttf",
];

/// Whether the scan reads a file an import lands on as what the import loads: a source module
/// ([`SOURCES`]) or an inert asset ([`INERT_ASSETS`]). An extensionless file, or one of
/// another kind, may be loaded as code the scan never reads (review 8 lead: `import
/// "./writer"` on a file named `writer`).
fn read_as_landed(file: &Path) -> bool {
    file.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| {
            SOURCES.contains(&extension.as_str()) || INERT_ASSETS.contains(&extension.as_str())
        })
}

/// The file a relative import lands on: the first candidate that is a file, the one a
/// bundler loads.
fn landing(directory: &Path, specifier: &str) -> Option<std::path::PathBuf> {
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
    candidates.into_iter().find(|candidate| candidate.is_file())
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
/// under it but in [`UNSCANNED`] directories (ignore files are not followed), each source
/// module's flags (`scan_source`), and what each HTML page writes around a mount point
/// (`page_marks`). A file larger than 2 MiB or that cannot be read is unknown: every flag.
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
    // A root that is no directory read whole (missing, a file, unreadable): nothing is known of
    // the program (review 7 B4).
    if !std::fs::metadata(root).is_ok_and(|meta| meta.is_dir()) {
        return program::ProgramScan::unknown(&scan.root);
    }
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
    {
        solid_kernel::work::tick();
        // A part of the tree the walk could not read: anything may be there (review 7 B4).
        let Ok(entry) = entry else {
            scan.page_marks |= program::flags::UNREAD;
            continue;
        };
        // A link the walk does not follow: what it names is not read (review lane-a B1, B2).
        if entry.path_is_symlink() {
            match frame(entry.path()) {
                Some(path) => scan.modules.push((path.into(), program::flags::UNREAD)),
                None => scan.page_marks |= program::flags::UNREAD,
            }
            continue;
        }
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let read = || read_scanned(path);
        let directory = path.parent().unwrap_or(root);
        if SOURCES.contains(&extension.as_str()) {
            let (flags, names, imports) = match read() {
                Some(text) => {
                    let scanned = scan_file(root, path, &text);
                    (scanned.0, scanned.2, Some(scanned.3))
                }
                None => (program::flags::UNREAD, Vec::new(), None),
            };
            match frame(path) {
                Some(path) => {
                    if let Some(imports) = imports {
                        scan.imports.push((path.clone().into(), imports));
                    }
                    if !names.is_empty() {
                        scan.module_names.push((
                            path.clone().into(),
                            names.into_iter().map(Into::into).collect(),
                        ));
                    }
                    scan.modules.push((path.into(), flags));
                }
                // A module no host can name: its flags count for every module.
                None => {
                    scan.page_marks |= flags;
                    scan.page_names.extend(names.into_iter().map(Into::into));
                }
            }
        } else if extension == "html" || extension == "htm" {
            match read() {
                Some(text) => {
                    // A script the page loads: a local module the walk reads, whose flags
                    // count as a module's.
                    let script = |target: &str| {
                        if target.contains("//") || target.contains(':') {
                            return false;
                        }
                        let target = target.split(['?', '#']).next().unwrap_or(target);
                        let resolved = match target.strip_prefix('/') {
                            Some(absolute) => {
                                [root.join("public").join(absolute), root.join(absolute)]
                                    .into_iter()
                                    .find(|candidate| candidate.is_file())
                            }
                            None => {
                                Some(directory.join(target)).filter(|candidate| candidate.is_file())
                            }
                        };
                        resolved.is_some_and(|resolved| {
                            read_under(root, &resolved)
                                && resolved
                                    .extension()
                                    .and_then(|extension| extension.to_str())
                                    .is_some_and(|extension| {
                                        SOURCES.contains(&extension.to_ascii_lowercase().as_str())
                                    })
                        })
                    };
                    let (marks, ids, names) = program::page_marks(&text, &script);
                    scan.page_marks |= marks;
                    scan.page_ids.extend(ids);
                    scan.page_names.extend(names);
                }
                None => scan.page_marks |= program::flags::UNREAD,
            }
        } else if FOREIGN_COMPONENTS.contains(&extension.as_str()) {
            // Another framework's component: its script is not read, and it may write a mark.
            scan.page_marks |=
                program::flags::SPELLCHECK | program::flags::HIDES | program::flags::DOM;
        }
    }
    scan.modules.sort_unstable();
    scan.imports.sort_unstable();
    scan.module_names.sort_unstable();
    scan.page_ids.sort_unstable();
    scan.page_ids.dedup();
    scan.page_names.sort_unstable();
    scan.page_names.dedup();
    scan
}

/// A source module's flags as [`program_scan`] keeps them ([`program::scan_module`] in its
/// path's dialect), with [`flags::OUTSIDE`] and [`flags::BUILD`] where a relative import lands
/// on no file the scan reads ([`resolves_inside`]: it may branch on the build, review lane-a
/// B1), and that import; and the names its code writes ([`program::ModuleScan::names`]). Where a relative or absolute one lands on no file the scan reads (project code, an ignored output, nothing yet: review 8 B6), [`flags::OUTSIDE_DOM`] too
/// (kept apart from the module's own [`flags::DOM`]: review 5 B3).
///
/// [`flags::OUTSIDE_DOM`]: solid_semantic::program::flags::OUTSIDE_DOM
/// [`program::ModuleScan::names`]: solid_semantic::program::ModuleScan::names
///
/// [`program::scan_module`]: solid_semantic::program::scan_module
/// [`flags::OUTSIDE`]: solid_semantic::program::flags::OUTSIDE
/// [`flags::BUILD`]: solid_semantic::program::flags::BUILD
fn scan_file(root: &Path, path: &Path, text: &str) -> (u8, Option<String>, Vec<String>, u64) {
    use solid_semantic::program;
    let directory = path.parent().unwrap_or(root);
    let source_type =
        oxc_span::SourceType::from_path(path).unwrap_or_else(|_| oxc_span::SourceType::tsx());
    let scanned = program::scan_module(text, source_type);
    let imports = program::imports_hash(&scanned.specifiers);
    // Every import, not the first outside only (review 7 B4: an empty package module first,
    // then a page writer): a path (relative, or absolute, which Vite reads against the root
    // and then the file system) landing on no file the scan reads, or a project alias
    // (`~/`, `@/`, `#…`) or a `file:` URL, which the scan does not resolve.
    let reaches = program::flags::DOM | program::flags::OUTSIDE_DOM;
    let mut outside = None;
    let mut dom = 0;
    for specifier in &scanned.specifiers {
        let relative = specifier.starts_with("./")
            || specifier.starts_with("../")
            || specifier == "."
            || specifier == "..";
        let lands_outside = if specifier.starts_with("~/")
            || specifier.starts_with("@/")
            || specifier.starts_with('#')
            || specifier.starts_with("file:")
        {
            dom = reaches;
            true
        } else if relative {
            // Landing on no file the scan reads, it may reach the DOM: a file there (project
            // code, an ignored build output), or one created there later (review 8 B6: an
            // optional `import("./dist/x.js")` whose file a build writes after the scan).
            let inside = resolves_inside(root, directory, specifier);
            if !inside {
                dom = reaches;
            }
            !inside
        } else if let Some(rest) = specifier.strip_prefix('/') {
            // `/x`: the root's `x` where it is a file, else the file system's `/x`.
            let inside = landing(root, rest).is_some_and(|candidate| {
                read_under(root, &candidate) && read_as_landed(&candidate)
            });
            if !inside {
                dom = reaches;
            }
            !inside
        } else {
            false
        };
        if lands_outside && outside.is_none() {
            outside = Some(specifier.clone());
        }
    }
    match outside {
        Some(outside) => {
            // What it loads is not read: it may branch on the build, and may write a mark;
            // project code there may reach the DOM too.
            (
                scanned.flags
                    | program::flags::OUTSIDE
                    | program::flags::BUILD
                    | program::flags::SPELLCHECK
                    | program::flags::HIDES
                    | dom,
                Some(outside),
                scanned.names,
                imports,
            )
        }
        None => (scanned.flags, None, scanned.names, imports),
    }
}

/// The text [`program_scan`] reads of a file: `None` over 2 MiB or unreadable (every flag).
fn read_scanned(path: &Path) -> Option<String> {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.len() <= 2 << 20)
        .then(|| std::fs::read_to_string(path).ok())
        .flatten()
}

/// Whether a file event at `path` may move what [`program_scan`] read of the program under
/// `root` (`scan`: the scan the host holds, `None` where it holds none). A source module
/// written in place moves it only where its flags or its relative imports' landing do (its
/// new text read here: `None` when it is gone; a relative import that landed outside and now
/// lands inside moves it too: [`flags::OUTSIDE`]); a module created or removed, or an HTML
/// page, always may. Any other path created or removed may too where it may change where a
/// relative import lands (review lane-a (c)): a directory (moved in or out, it may hold
/// anything the scan reads), a path removed (it may have been one, or the file an import
/// landed on), a file created where a module's import that landed outside now lands. A path
/// under [`UNSCANNED`] directories or outside the root never does.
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
    // A Babel configuration: it moves which packages another compiler may own
    // ([`jsx_packages`], read with the scan; review 7 B9).
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(".babelrc") || name.starts_with("babel.config."))
    {
        return true;
    }
    // A link at the path or on the way to it: the scan reads none and the reads below would
    // follow it (review 7 B12: a module replaced by a link to a file outside).
    let mut on_the_way = root.to_path_buf();
    for part in rest.components() {
        on_the_way.push(part);
        if std::fs::symlink_metadata(&on_the_way).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return true;
        }
    }
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !SOURCES.contains(&extension.as_str()) {
        if matches!(extension.as_str(), "html" | "htm")
            || FOREIGN_COMPONENTS.contains(&extension.as_str())
        {
            return true;
        }
        if !created_or_removed {
            return false;
        }
        let Some(scan) = scan else {
            return true;
        };
        // Gone: a directory (its modules, pages) or a file an import landed on. A directory:
        // moved in, it may hold anything the scan reads.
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
                    .map_or(true, |text| scan_file(root, module, &text).1.is_none())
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
    // Read as the scan reads it: a file over its size limit, or unreadable, is unknown
    // (review 6 B11: one crossing the limit moves the scan).
    let Some(text) = read_scanned(path) else {
        return before != program::flags::UNREAD;
    };
    // An import landing outside: read again; one that landed outside (`OUTSIDE` kept) and now
    // lands inside changes the flags too.
    let (flags, outside, names, imports) = scan_file(root, path, &text);
    // The specifiers it loads moved: a host's live text is trusted against them (review 7 B4).
    let imports_before = scan
        .imports
        .iter()
        .find(|(module, _)| **module == *framed)
        .map(|(_, imports)| *imports);
    if imports_before != Some(imports) {
        return true;
    }
    let names_before = scan
        .module_names
        .iter()
        .find(|(module, _)| **module == *framed)
        .map_or(&[][..], |(_, names)| &names[..]);
    outside.is_some()
        || flags != before
        || names.len() != names_before.len()
        || names
            .iter()
            .zip(names_before)
            .any(|(name, before)| **name != **before)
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

    /// Review 4 B1: an import landing outside the root on project code may reach the DOM; one
    /// landing in `node_modules`, or on nothing (a file renamed away), loads no such code.
    #[test]
    fn an_import_landing_on_no_file_the_scan_reads_may_reach_the_dom() {
        use solid_semantic::program::flags;
        let scratch = project(&[
            ("shared/dom.js", "export const a = 1;\n"),
            ("app/node_modules/x/index.js", "export const b = 1;\n"),
            ("app/src/a.js", "import './x.js';\n"),
            ("app/src/x.js", "export const x = 1;\n"),
        ]);
        let root = scratch.path().join("app");
        let module = root.join("src/a.js");
        let flags_of = |text: &str| scan_file(&root, &module, text).0;
        let outside = flags_of("import { a } from '../../shared/dom.js';\n");
        assert_ne!(outside & flags::OUTSIDE, 0);
        assert_ne!(outside & flags::DOM, 0);
        // A package's file by path: its code may query the page (review 8 lead).
        let package = flags_of("import { b } from '../node_modules/x/index.js';\n");
        assert_ne!(package & flags::OUTSIDE, 0);
        assert_ne!(package & flags::DOM, 0);
        // No file yet: a build may write one there (review 8 B6).
        let missing = flags_of("import { c } from './gone';\n");
        assert_ne!(missing & flags::OUTSIDE, 0);
        assert_ne!(missing & flags::DOM, 0);
        // A file the scan does not read as a module (no extension): loaded as code.
        std::fs::write(root.join("src/writer"), "document.title = 1;\n").unwrap();
        let extensionless = flags_of("import './writer';\n");
        assert_ne!(extensionless & flags::OUTSIDE, 0);
        assert_ne!(extensionless & flags::DOM, 0);
        // A source module the scan reads: inside.
        let inside = flags_of("import './x.js';\n");
        assert_eq!(inside & flags::OUTSIDE, 0);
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
