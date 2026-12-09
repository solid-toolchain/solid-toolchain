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

/// The rules of the stylesheets under `root` (walked as [`jsx_packages`] walks it) that keep a
/// press from starting a drag ([`solid_semantic::styles::DragStyles`]): `.css`, `.pcss`,
/// `.postcss`, `.scss` and `.less` files of at most 2 MiB. A file that cannot be read adds
/// nothing.
pub fn drag_styles(root: &Path) -> solid_semantic::styles::DragStyles {
    let mut styles = solid_semantic::styles::DragStyles::default();
    for entry in ignore::WalkBuilder::new(root)
        .require_git(false)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        solid_kernel::work::tick();
        let path = entry.path();
        let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
            continue;
        };
        let line_comments = match extension {
            "css" | "pcss" | "postcss" => false,
            "scss" | "less" => true,
            _ => continue,
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file())
            || entry.metadata().map_or(true, |meta| meta.len() > 2 << 20)
        {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            styles.add_stylesheet(&text, line_comments);
        }
    }
    styles.finish();
    styles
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
