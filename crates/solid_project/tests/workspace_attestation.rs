//! What the Vite configs of a workspace attest, package by package
//! (`builds::compile::workspace_compiles`, `Config::with_vite`, `Checks::render_of`): an app
//! package's own config attests its own modules where every config of the repository agrees;
//! a library package, the workspace's root and a test runner's module stay unknown.

use std::path::{Path, PathBuf};

use solid_project::builds::compile::{names_solid_compiler, owning_package, workspace_compiles};
use solid_project::config::Config;
use solid_semantic::host::{Known, OutputMode, RenderConfig};

const SOLID: &str = "import solid from '@solidjs/vite-plugin';\n";

fn solid_config(options: &str) -> String {
    format!("{SOLID}export default {{ plugins: [solid({options})] }};\n")
}

fn plugin(version: &str) -> String {
    format!(r#"{{ "name": "@solidjs/vite-plugin", "version": "{version}" }}"#)
}

struct Fixture {
    base: PathBuf,
}

impl Fixture {
    fn new(test: &str) -> Fixture {
        let base = std::env::temp_dir().join(format!(
            "solid-workspace-attestation-{test}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        Fixture { base }
    }

    fn project(&self, name: &str, files: &[(&str, String)]) -> PathBuf {
        let dir = self.base.join(name);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// A pnpm workspace: `apps/web` (an app, its own config) and `packages/ui` (a library), the
/// plugin hoisted at the root.
fn pnpm(extra: &[(&str, String)]) -> Vec<(&'static str, String)> {
    let mut files: Vec<(&'static str, String)> = vec![
        (".git/HEAD", "ref: refs/heads/main\n".into()),
        (
            "pnpm-workspace.yaml",
            "packages: ['apps/*', 'packages/*']\n".into(),
        ),
        (
            "package.json",
            r#"{ "name": "root", "private": true }"#.into(),
        ),
        (
            "node_modules/@solidjs/vite-plugin/package.json",
            plugin("3.0.1"),
        ),
        (
            "apps/web/package.json",
            r#"{ "name": "web", "scripts": { "build": "vite build" } }"#.into(),
        ),
        ("apps/web/vite.config.ts", solid_config("{ ssr: true }")),
        (
            "apps/web/src/a.tsx",
            "export const A = () => <li />;\n".into(),
        ),
        (
            "packages/ui/package.json",
            r#"{ "name": "ui", "exports": "./src/index.tsx" }"#.into(),
        ),
        (
            "packages/ui/src/index.tsx",
            "export const B = () => <li />;\n".into(),
        ),
    ];
    for (path, text) in extra {
        let path: &'static str = Box::leak(path.to_string().into_boxed_str());
        match files.iter_mut().find(|(at, _)| *at == path) {
            Some(file) => file.1 = text.clone(),
            None => files.push((path, text.clone())),
        }
    }
    files
}

fn render_of(root: &Path, path: &str) -> RenderConfig {
    let mut config = Config::default();
    config.with_vite(root);
    config
        .checks()
        .render_of(&format!("{}/{path}", root.display()))
        .clone()
}

#[test]
fn an_app_s_own_config_attests_its_own_modules() {
    let fixture = Fixture::new("own");
    let root = fixture.project("pnpm", &pnpm(&[]));
    let workspace = workspace_compiles(&root).expect("the app's config");
    assert_eq!(workspace.apps.len(), 1);
    let web = render_of(&root, "apps/web/src/a.tsx");
    assert_eq!(web.hydratable, Known::Known(true));
    assert_eq!(web.server_render, Known::Known(true));
    assert_eq!(web.generate, Known::Known(OutputMode::Web));
    assert_eq!(web.static_marker, Known::Known("@static".to_owned()));
    assert_eq!(web.effect_wrapper, Known::Known(true));
    // A library package, the workspace's root, a test module and a dependency: nothing.
    for path in [
        "packages/ui/src/index.tsx",
        "scripts/x.ts",
        "apps/web/src/a.test.tsx",
        "apps/web/node_modules/x/index.jsx",
    ] {
        assert_eq!(render_of(&root, path), RenderConfig::UNKNOWN, "{path}");
    }
    // The same answer from a root inside the app, or inside the library.
    assert_eq!(
        render_of(&root.join("apps/web"), "src/a.tsx").hydratable,
        Known::Known(true)
    );
    assert_eq!(
        render_of(&root.join("packages/ui"), "src/index.tsx"),
        RenderConfig::UNKNOWN
    );
    // The analysis's marker and built-ins are the attested ones.
    let mut config = Config::default();
    config.with_vite(&root);
    assert_eq!(config.checks().static_marker, "@static");
}

#[test]
fn pnpm_links_yarn_and_npm_hoisting() {
    let fixture = Fixture::new("installs");
    // pnpm: the app's `node_modules` links into the store; nothing at the root.
    let pnpm_root = fixture.project(
        "pnpm-store",
        &pnpm(&[(
            "node_modules/.pnpm/@solidjs+vite-plugin@3.0.1/node_modules/@solidjs/vite-plugin/package.json",
            plugin("3.0.1"),
        )])
        .into_iter()
        .filter(|(path, _)| *path != "node_modules/@solidjs/vite-plugin/package.json")
        .collect::<Vec<_>>(),
    );
    std::fs::create_dir_all(pnpm_root.join("apps/web/node_modules/@solidjs")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        pnpm_root.join(
            "node_modules/.pnpm/@solidjs+vite-plugin@3.0.1/node_modules/@solidjs/vite-plugin",
        ),
        pnpm_root.join("apps/web/node_modules/@solidjs/vite-plugin"),
    )
    .unwrap();
    #[cfg(unix)]
    assert!(workspace_compiles(&pnpm_root).is_some());
    // The link's target at another version: what Node loads is what counts.
    let other = fixture.project(
        "pnpm-other",
        &pnpm(&[(
            "node_modules/.pnpm/@solidjs+vite-plugin@3.1.0/node_modules/@solidjs/vite-plugin/package.json",
            plugin("3.1.0"),
        )]),
    );
    std::fs::create_dir_all(other.join("apps/web/node_modules/@solidjs")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            other.join(
                "node_modules/.pnpm/@solidjs+vite-plugin@3.1.0/node_modules/@solidjs/vite-plugin",
            ),
            other.join("apps/web/node_modules/@solidjs/vite-plugin"),
        )
        .unwrap();
        // The app's own link wins over the hoisted 3.0.1.
        assert_eq!(workspace_compiles(&other), None);
    }
    // yarn and npm: `workspaces` in the root manifest, the plugin hoisted.
    for (name, manifest) in [
        (
            "yarn",
            r#"{ "private": true, "workspaces": ["apps/*", "packages/*"] }"#,
        ),
        ("npm", r#"{ "workspaces": { "packages": ["apps/*"] } }"#),
    ] {
        let files: Vec<(&str, String)> = pnpm(&[("package.json", manifest.into())])
            .into_iter()
            .filter(|(path, _)| *path != "pnpm-workspace.yaml")
            .collect();
        let root = fixture.project(name, &files);
        assert_eq!(
            render_of(&root, "apps/web/src/a.tsx").hydratable,
            Known::Known(true),
            "{name}"
        );
    }
    // turbo and nx mark a workspace too.
    for marker in ["turbo.json", "nx.json"] {
        let files: Vec<(&str, String)> = pnpm(&[(marker, "{}".into())])
            .into_iter()
            .filter(|(path, _)| *path != "pnpm-workspace.yaml")
            .collect();
        let root = fixture.project(&format!("marker-{marker}"), &files);
        assert!(workspace_compiles(&root).is_some(), "{marker}");
    }
}

#[test]
fn every_config_agrees_or_the_field_is_unknown() {
    let fixture = Fixture::new("agree");
    // Two apps alike: both attested.
    let alike = fixture.project(
        "alike",
        &pnpm(&[
            ("apps/admin/package.json", r#"{ "name": "admin" }"#.into()),
            ("apps/admin/vite.config.js", solid_config("{ ssr: true }")),
            (
                "apps/admin/src/b.jsx",
                "export const B = () => <li />;\n".into(),
            ),
        ]),
    );
    for path in ["apps/web/src/a.tsx", "apps/admin/src/b.jsx"] {
        assert_eq!(
            render_of(&alike, path).hydratable,
            Known::Known(true),
            "{path}"
        );
    }
    // A library both consume, the apps with other markers (and one not server-rendered): the
    // marker and hydration unknown in both apps; what they agree on stays.
    let markers = fixture.project(
        "markers",
        &pnpm(&[
            ("apps/admin/package.json", r#"{ "name": "admin" }"#.into()),
            (
                "apps/admin/vite.config.js",
                solid_config("{ solid: { staticMarker: '@once' } }"),
            ),
            ("apps/web/vite.config.ts", solid_config("")),
        ]),
    );
    for path in ["apps/web/src/a.tsx", "apps/admin/src/b.jsx"] {
        let render = render_of(&markers, path);
        assert_eq!(render.static_marker, Known::Unknown, "{path}");
        assert_eq!(render.hydratable, Known::Known(false), "{path}");
        assert_eq!(render.effect_wrapper, Known::Known(true), "{path}");
    }
    assert_eq!(
        render_of(&markers, "packages/ui/src/index.tsx"),
        RenderConfig::UNKNOWN
    );
    let mut config = Config::default();
    config.with_vite(&markers);
    assert_eq!(
        config.checks().static_marker,
        "@static",
        "the compiler's, unattested"
    );
    let ssr = fixture.project(
        "ssr",
        &pnpm(&[
            ("apps/admin/package.json", r#"{ "name": "admin" }"#.into()),
            ("apps/admin/vite.config.js", solid_config("")),
        ]),
    );
    let web = render_of(&ssr, "apps/web/src/a.tsx");
    assert_eq!(
        (web.hydratable, web.server_render),
        (Known::Unknown, Known::Unknown)
    );
    // A config naming an optimizer flag beside one that does not: never `true`.
    let drops = fixture.project(
        "drops",
        &pnpm(&[
            ("apps/admin/package.json", r#"{ "name": "admin" }"#.into()),
            (
                "apps/admin/vite.config.js",
                format!(
                    "{SOLID}export default {{ plugins: [solid({{ ssr: true }})], build: {{ minify: 'oxc' }} }};\n// pure_getters\n"
                ),
            ),
        ]),
    );
    assert_eq!(
        render_of(&drops, "apps/web/src/a.tsx").property_reads_kept,
        Known::Known(false)
    );
    // A config in a directory that is no package (a dev playground) is read for agreement,
    // and its modules belong to the package above it.
    let playground = fixture.project(
        "playground",
        &pnpm(&[("apps/web/dev/vite.config.ts", solid_config("{ ssr: true }"))]),
    );
    assert_eq!(
        render_of(&playground, "apps/web/dev/index.tsx").hydratable,
        Known::Known(true)
    );
    let playground_other = fixture.project(
        "playground-other",
        &pnpm(&[("apps/web/dev/vite.config.ts", solid_config(""))]),
    );
    assert_eq!(
        render_of(&playground_other, "apps/web/src/a.tsx").hydratable,
        Known::Unknown
    );
}

#[test]
fn root_configs_and_test_runners() {
    let fixture = Fixture::new("root");
    // Vitest's own files at the root (or in the app) compile test modules only.
    for (name, file, text) in [
        (
            "vitest",
            "vitest.config.ts",
            format!("{SOLID}export default {{ test: {{ projects: ['apps/*'] }} }};\n"),
        ),
        (
            "vitest-workspace",
            "vitest.workspace.ts",
            "export default ['apps/*'];\n".into(),
        ),
        (
            "app-vitest",
            "apps/web/vitest.config.ts",
            solid_config("{ solid: { staticMarker: '@x' } }"),
        ),
    ] {
        let root = fixture.project(name, &pnpm(&[(file, text)]));
        assert_eq!(
            render_of(&root, "apps/web/src/a.tsx").hydratable,
            Known::Known(true),
            "{name}"
        );
        assert_eq!(
            render_of(&root, "apps/web/src/a.test.tsx"),
            RenderConfig::UNKNOWN,
            "{name}"
        );
    }
    // A root `vite.config` that is Vitest's alone (`test` its one key): no package's, no
    // competitor.
    let test_only = fixture.project(
        "test-only",
        &pnpm(&[(
            "vite.config.ts",
            "export default { test: { projects: ['apps/*'] } };\n".into(),
        )]),
    );
    assert_eq!(
        render_of(&test_only, "apps/web/src/a.tsx").hydratable,
        Known::Known(true)
    );
    assert_eq!(render_of(&test_only, "src/x.tsx"), RenderConfig::UNKNOWN);
    // The workspace root's own Solid config: it never attests a package, nor its own modules;
    // it agrees here, so the app keeps its own.
    let root_app = fixture.project(
        "root-app",
        &pnpm(&[("vite.config.ts", solid_config("{ ssr: true }"))]),
    );
    assert_eq!(render_of(&root_app, "src/x.tsx"), RenderConfig::UNKNOWN);
    assert_eq!(
        render_of(&root_app, "packages/ui/src/index.tsx"),
        RenderConfig::UNKNOWN
    );
    assert_eq!(
        render_of(&root_app, "apps/web/src/a.tsx").hydratable,
        Known::Known(true)
    );
    // One that disagrees, or is not read (a `test` with plugins it may not compile as read).
    let root_other = fixture.project("root-other", &pnpm(&[("vite.config.ts", solid_config(""))]));
    assert_eq!(
        render_of(&root_other, "apps/web/src/a.tsx").hydratable,
        Known::Unknown
    );
    let root_unread = fixture.project(
        "root-unread",
        &pnpm(&[(
            "vite.config.ts",
            "import react from '@vitejs/plugin-react';\nexport default { plugins: [react()], test: {} };\n".into(),
        )]),
    );
    assert_eq!(workspace_compiles(&root_unread), None);
}

#[test]
fn nothing_proven() {
    let fixture = Fixture::new("none");
    let other_version = plugin("3.1.0");
    for (name, files) in [
        // Two configs in the app: which one a command reads is not read.
        ("two-configs", pnpm(&[("apps/web/vite.config.prod.ts", solid_config("{ ssr: true }"))])),
        ("two-defaults", pnpm(&[("apps/web/vite.config.js", solid_config("{ ssr: true }"))])),
        // A config's name but for case (a case-insensitive file system serves it to Vite): the
        // code naming the plugin refuses.
        (
            "case",
            pnpm(&[
                ("apps/admin/package.json", "{}".into()),
                ("apps/admin/Vite.config.ts", solid_config("{ ssr: true }")),
            ]),
        ),
        // Another app whose config is not read (a plugin of its own, a function config).
        (
            "unread-app",
            pnpm(&[
                ("apps/docs/package.json", "{}".into()),
                (
                    "apps/docs/vite.config.ts",
                    format!("{SOLID}import base from 'solidbase';\nexport default {{ plugins: [base(), solid()] }};\n"),
                ),
            ]),
        ),
        (
            "function-config",
            pnpm(&[(
                "apps/web/vite.config.ts",
                format!("{SOLID}export default () => ({{ plugins: [solid()] }});\n"),
            )]),
        ),
        // A script running Vite with another config, root or mode, in any package.
        (
            "script-mode",
            pnpm(&[(
                "packages/ui/package.json",
                r#"{ "scripts": { "e2e": "vite --mode test" } }"#.into(),
            )]),
        ),
        (
            "script-root",
            pnpm(&[(
                "package.json",
                r#"{ "scripts": { "dev": "vite serve apps/web" } }"#.into(),
            )]),
        ),
        // Another compiler of Solid's: a library's bundler, Babel, a programmatic build.
        (
            "tsdown",
            pnpm(&[(
                "packages/ui/tsdown.config.ts",
                "import solid from 'unplugin-solid/rolldown';\nexport default { plugins: [solid()] };\n".into(),
            )]),
        ),
        ("babelrc", pnpm(&[("packages/ui/.babelrc", r#"{ "presets": ["solid"] }"#.into())])),
        (
            "programmatic",
            pnpm(&[(
                "scripts/build.mjs",
                "import { build } from 'vite';\nawait build({});\n".into(),
            )]),
        ),
        // Babel's preset by its short name, in a config written as code, a manifest, or a
        // bundler's loader; Astro's Solid integration.
        (
            "babel-config-js",
            pnpm(&[("babel.config.js", "module.exports = { presets: ['solid'] };\n".into())]),
        ),
        (
            "manifest-babel",
            pnpm(&[(
                "apps/web/package.json",
                r#"{ "babel": { "presets": [["solid", { "generate": "ssr" }]] } }"#.into(),
            )]),
        ),
        (
            "babel-loader",
            pnpm(&[(
                "apps/legacy/webpack.config.js",
                "module.exports = { module: { rules: [{ use: { loader: 'babel-loader', options: { presets: ['solid'] } } }] } };\n".into(),
            )]),
        ),
        (
            "astro",
            pnpm(&[(
                "apps/site/astro.config.mjs",
                "import solid from '@astrojs/solid-js';\nexport default { integrations: [solid()] };\n".into(),
            )]),
        ),
        // The plugin not installed where Node resolves it from the app: missing, another
        // version, a sibling's only, or only in the lockfile.
        (
            "missing",
            pnpm(&[]).into_iter().filter(|(path, _)| !path.starts_with("node_modules")).collect(),
        ),
        ("other-version", pnpm(&[("node_modules/@solidjs/vite-plugin/package.json", other_version.clone())])),
        (
            "sibling-only",
            pnpm(&[("packages/ui/node_modules/@solidjs/vite-plugin/package.json", plugin("3.0.1"))])
                .into_iter()
                .filter(|(path, _)| *path != "node_modules/@solidjs/vite-plugin/package.json")
                .collect(),
        ),
        (
            "lockfile-only",
            pnpm(&[(
                "pnpm-lock.yaml",
                "importers:\n  apps/web:\n    devDependencies:\n      '@solidjs/vite-plugin':\n        specifier: 3.0.1\n        version: 3.0.1\n".into(),
            )])
            .into_iter()
            .filter(|(path, _)| !path.starts_with("node_modules"))
            .collect(),
        ),
        // A Yarn Plug'n'Play install with a leftover `node_modules` holding the plugin: Node
        // resolves through `.pnp.cjs` (or `.pnp.js`) at the workspace's root, not there.
        ("pnp-cjs", pnpm(&[(".pnp.cjs", "module.exports = {};\n".into())])),
        ("pnp-js", pnpm(&[(".pnp.js", "module.exports = {};\n".into())])),
        // No one repository.
        (
            "no-git",
            pnpm(&[]).into_iter().filter(|(path, _)| !path.starts_with(".git")).collect(),
        ),
    ] {
        let root = fixture.project(name, &files);
        assert_eq!(workspace_compiles(&root), None, "{name}");
        assert_eq!(render_of(&root, "apps/web/src/a.tsx"), RenderConfig::UNKNOWN, "{name}");
    }
    // Not a workspace: the root's own reading (`root_compile`) or nothing; never this one.
    let single = fixture.project(
        "single",
        &pnpm(&[])
            .into_iter()
            .filter(|(path, _)| *path != "pnpm-workspace.yaml")
            .collect::<Vec<_>>(),
    );
    assert_eq!(workspace_compiles(&single), None);
}

#[test]
fn owners_and_compiler_names() {
    let packages = vec![
        "/r".to_owned(),
        "/r/apps/web".to_owned(),
        "/r/apps/web/nested".to_owned(),
    ];
    assert_eq!(
        owning_package(&packages, "/r/apps/web/src/a.tsx"),
        Some("/r/apps/web")
    );
    assert_eq!(
        owning_package(&packages, "/r/apps/web/nested/a.tsx"),
        Some("/r/apps/web/nested")
    );
    assert_eq!(owning_package(&packages, "/r/apps/webx/a.tsx"), Some("/r"));
    assert_eq!(
        owning_package(&packages, "/r/apps/web/node_modules/x/a.js"),
        None
    );
    assert_eq!(owning_package(&packages, "/elsewhere/a.tsx"), None);
    for (text, names) in [
        ("import solid from 'unplugin-solid/rolldown';", true),
        ("presets: [\"babel-preset-solid\"]", true),
        (
            "import { defineConfig } from '@solidjs/start/config';",
            true,
        ),
        ("const x = `vinxi`;", true),
        ("import x from 'unplugin-solidity';", false),
        ("import x from 'my-unplugin-solid';", false),
        ("// unplugin-solid", false),
    ] {
        assert_eq!(names_solid_compiler(text), names, "{text}");
    }
}

/// e81d891dd per package: a `staticMarker`/`builtIns` that `solid-check.json` states attests
/// nothing in an app whose build a read config contradicts (its own, or another's that may
/// compile its modules); it still attests the library packages, where nothing was read.
#[test]
fn a_stated_marker_a_config_contradicts() {
    let fixture = Fixture::new("stated");
    let stated = |root: &Path, file: &str, path: &str| {
        let mut config = Config::parse(file, &root.join("solid-check.json")).unwrap();
        config.with_vite(root);
        let checks = config.checks();
        let render = checks
            .render_of(&format!("{}/{path}", root.display()))
            .clone();
        (render.static_marker, render.built_ins)
    };
    let once = || Known::Known("@once".to_owned());
    let own = fixture.project(
        "own",
        &pnpm(&[(
            "apps/web/vite.config.ts",
            solid_config("{ solid: { staticMarker: '@once', builtIns: ['For'] } }"),
        )]),
    );
    // Agreeing: attested.
    let agreeing = r#"{ "staticMarker": "@once", "builtIns": ["For"] }"#;
    assert_eq!(
        stated(&own, agreeing, "apps/web/src/a.tsx"),
        (once(), Known::Known(vec!["For".to_owned()]))
    );
    // Contradicted by the app's own config: unknown in the app, the statement in the library.
    let contradicting = r#"{ "staticMarker": "@static", "builtIns": ["Show"] }"#;
    assert_eq!(
        stated(&own, contradicting, "apps/web/src/a.tsx"),
        (Known::Unknown, Known::Unknown)
    );
    assert_eq!(
        stated(&own, contradicting, "packages/ui/src/index.tsx"),
        (
            Known::Known("@static".to_owned()),
            Known::Known(vec!["Show".to_owned()])
        )
    );
    // Contradicted by another app's config only (the meet already unknown): still unknown.
    let other = fixture.project(
        "other",
        &pnpm(&[
            ("apps/web/vite.config.ts", solid_config("")),
            ("apps/admin/package.json", "{}".into()),
            (
                "apps/admin/vite.config.ts",
                solid_config("{ solid: { staticMarker: '@once' } }"),
            ),
        ]),
    );
    assert_eq!(
        stated(
            &other,
            r#"{ "staticMarker": "@static" }"#,
            "apps/web/src/a.tsx"
        )
        .0,
        Known::Unknown
    );
    assert_eq!(
        stated(
            &other,
            r#"{ "staticMarker": "@once" }"#,
            "apps/web/src/a.tsx"
        )
        .0,
        Known::Unknown
    );
}

#[test]
fn packages_the_walk_does_not_see() {
    let fixture = Fixture::new("unseen");
    // A workspace's root above the repository: a package of it outside the repository (its own
    // config, `ssr: false`) may compile the app's modules.
    let files: Vec<(&str, String)> = pnpm(&[])
        .into_iter()
        .filter(|(path, _)| *path != "pnpm-workspace.yaml")
        .map(|(path, text)| (&*Box::leak(format!("repo/{path}").into_boxed_str()), text))
        .chain([
            (
                "package.json",
                r#"{ "workspaces": ["repo/apps/*", "other"] }"#.to_owned(),
            ),
            ("other/package.json", "{}".to_owned()),
            ("other/vite.config.ts", solid_config("{ ssr: false }")),
        ])
        .collect();
    let root = fixture.project("meta", &files).join("repo");
    assert_eq!(workspace_compiles(&root), None);
    assert_eq!(
        render_of(&root, "apps/web/src/a.tsx"),
        RenderConfig::UNKNOWN
    );
    // A linked app (the walk does not follow links) with a config of its own.
    #[cfg(unix)]
    {
        let root = fixture.project("link", &pnpm(&[]));
        let outside = fixture.project(
            "outside",
            &[
                ("package.json", "{}".to_owned()),
                ("vite.config.ts", solid_config("{ ssr: false }")),
            ],
        );
        assert!(workspace_compiles(&root).is_some());
        // A link to a document only: still read.
        std::fs::write(root.join("AGENTS.md"), "").unwrap();
        std::os::unix::fs::symlink(root.join("AGENTS.md"), root.join("CLAUDE.md")).unwrap();
        assert!(workspace_compiles(&root).is_some());
        std::os::unix::fs::symlink(&outside, root.join("apps/ext")).unwrap();
        assert_eq!(workspace_compiles(&root), None);
    }
}
