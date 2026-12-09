//! What configures the server: the project's `solid-check.json` (read as `solid-check` reads it,
//! `solid_project::config`) and the client's settings, which win over it per rule.
//!
//! Settings come in `initializationOptions` and `workspace/didChangeConfiguration`, either as
//! the `solid` section or as an object holding it:
//!
//! ```json
//! {
//!   "extends": "solid/v2",
//!   "rules": { "solid/prefer-for": "off", "solid/reactivity": 2 },
//!   "diagnostics": { "workspace": false },
//!   "inlayHints": { "reactivity": false },
//!   "resolve": { "conditions": ["solid", "browser", "import", "default"] },
//!   "types": false,
//!   "typescript": { "inferredCheckJs": false }
//! }
//! ```
//!
//! `typescript.inferredCheckJs` is what the editor's TypeScript does with a JavaScript file no
//! `tsconfig.json` or `jsconfig.json` holds (its inferred project's `checkJs`: VS Code's
//! `js/ts.implicitProjectConfig.checkJs`, which no file of the workspace holds). The server
//! also reads it from a `js/ts` (or `javascript`) section sent beside `solid`
//! (`implicitProjectConfig.checkJs`), as an editor that synchronizes those sections sends it.
//! Not said: unknown, and the rules that report only where TypeScript does not check are
//! silent in such a file ([`solid_project::InferredProject`]).
//!
//! `extends` and `rules` take `solid-check.json`'s forms (eslint-plugin-solid's presets and levels,
//! `solid_project::config`): `extends`, when set, replaces the file's presets (the file's own
//! `rules` still apply over it), and `rules` win over the file's.
//!
//! `resolve` takes `solid-check.json`'s `resolve` fields (`enabled`, `platform`, `conditions`,
//! `packages`, `workspaceSources`), each over the file's.
//!
//! `render` takes `solid-check.json`'s `render` fields (`generate`, `hydratable`,
//! `serverRender`, ...), each over the file's and over what the project's Vite config proves
//! (`Config::with_vite`); `serverDirective` (a directive, or `false`) replaces the file's.

use std::path::Path;

use serde_json::Value;
use solid_project::config::{Config, ResolveConfig};
use solid_project::{Checks, InferredProject};
use solid_resolve::ResolveOptions;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Presets (a name or an array of them), replacing `solid-check.json`'s `extends`.
    pub extends: Option<Value>,
    /// Rule id to level (`off`/`warn`/`error`, `0`/`1`/`2`, or `[level, options]`), over
    /// `solid-check.json`'s.
    pub rules: Option<Value>,
    /// Publish every project file's diagnostics, not only open documents'.
    pub workspace_diagnostics: bool,
    /// Inlay hints naming how each reactive JSX expression is evaluated.
    pub inlay_hints: bool,
    /// Module resolution, over `solid-check.json`'s `resolve`; `Err` keeps the problem to
    /// report.
    pub resolve: Result<ResolveConfig, String>,
    /// What the project builds (`solid-check.json`'s `render` object), each field over the
    /// file's and the Vite config's.
    pub render: Option<Value>,
    /// The server-function directive (a string, or `false`), over the file's.
    pub server_directive: Option<Value>,
    /// Keep each file's results and the packages' summaries in the persistent cache
    /// (`solid_cache`, the first workspace folder's pack), so the next start skips the
    /// analyses of unchanged files. On by default.
    pub cache: bool,
    /// Publish a `.tsrx` file's compile errors too. Off by default: the `.tsrx` content mapper
    /// (`solid-tsrx-mapper`) already reports exactly the compiler's error in the editor, so
    /// solid-lsp would show it a second time. The rules' diagnostics are published either way.
    pub tsrx_compile_errors: bool,
    /// Ask the type layer what the compiler's facts cannot decide (ARCHITECTURE.md D12): a
    /// second, debounced pass refines the diagnostics. On by default (`"types": false`, or
    /// `"types": { "enabled": false }`, turns it off).
    pub types: bool,
    /// Whether the editor's inferred TypeScript project checks JavaScript
    /// (`typescript.inferredCheckJs`, or the editor's own `js/ts.implicitProjectConfig.checkJs`
    /// section); `None` when the client did not say.
    pub inferred_check_js: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            extends: None,
            rules: None,
            workspace_diagnostics: false,
            inlay_hints: false,
            resolve: Ok(ResolveConfig::default()),
            render: None,
            server_directive: None,
            cache: true,
            tsrx_compile_errors: false,
            types: true,
            inferred_check_js: None,
        }
    }
}

impl Settings {
    pub fn from_json(value: &Value) -> Settings {
        let section = value.get("solid").unwrap_or(value);
        Settings {
            extends: section
                .get("extends")
                .filter(|value| !value.is_null())
                .cloned(),
            rules: section
                .get("rules")
                .filter(|value| !value.is_null())
                .cloned(),
            workspace_diagnostics: section
                .pointer("/diagnostics/workspace")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            inlay_hints: section
                .pointer("/inlayHints/reactivity")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            resolve: section
                .get("resolve")
                .map_or(Ok(ResolveConfig::default()), ResolveConfig::from_json),
            render: section
                .get("render")
                .filter(|value| !value.is_null())
                .cloned(),
            server_directive: section
                .get("serverDirective")
                .filter(|value| !value.is_null())
                .cloned(),
            cache: section
                .get("cache")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            tsrx_compile_errors: section
                .pointer("/diagnostics/tsrxCompileErrors")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            types: section
                .get("types")
                .and_then(|types| types.as_bool().or_else(|| types.get("enabled")?.as_bool()))
                .unwrap_or(true),
            // The server's own key, and the editor's sections as synchronized whole (VS Code
            // reads both of its names): checked when any says so, unchecked when one says so
            // and none says otherwise.
            inferred_check_js: [
                section.pointer("/typescript/inferredCheckJs"),
                value.pointer("/js~1ts/implicitProjectConfig/checkJs"),
                value.pointer("/javascript/implicitProjectConfig/checkJs"),
            ]
            .into_iter()
            .flatten()
            .filter_map(Value::as_bool)
            .reduce(|checked, next| checked || next),
        }
    }

    /// What the settings attest of the editor's inferred project (the coverage fact's input,
    /// [`InferredProject`]): an editor reads this server's results, so never absent.
    pub fn inferred_project(&self) -> InferredProject {
        match self.inferred_check_js {
            Some(checks) => InferredProject::CheckJs(checks),
            None => InferredProject::Unattested,
        }
    }
}

/// The name of the configuration file at a workspace root.
pub const CONFIG_FILE: &str = "solid-check.json";

/// The project's checks: the first root's `solid-check.json`, then the settings' rules; and the
/// problems found reading them (the defaults stand in for a file that does not read).
pub fn checks(roots: &[String], settings: &Settings) -> (Checks, Vec<String>) {
    let (checks, _, problems) = configure(roots, settings);
    (checks, problems)
}

/// The checks and the resolver's options: the first root's `solid-check.json`, then the
/// settings over it; and the problems found reading them.
pub fn configure(roots: &[String], settings: &Settings) -> (Checks, ResolveOptions, Vec<String>) {
    let mut problems = Vec::new();
    let file = roots
        .first()
        .map(|root| Path::new(root).join(CONFIG_FILE))
        .filter(|file| file.is_file());
    let mut config = match file {
        Some(file) => Config::read(&file).unwrap_or_else(|error| {
            problems.push(error);
            Config::default()
        }),
        None => Config::default(),
    };
    let mut over = Config::default();
    if let Some(extends) = &settings.extends
        && let Err(error) = over.set_extends_json(extends)
    {
        problems.push(format!("solid.extends: {error}"));
    }
    match &settings.rules {
        Some(Value::Object(rules)) => {
            // Each rule on its own: one bad entry leaves the others applied.
            for (rule, entry) in rules {
                if let Err(error) = over.set_rule_json(rule, entry, "solid.rules") {
                    problems.push(format!("solid.rules: {error}"));
                }
            }
        }
        Some(_) => problems.push("solid.rules: `rules` must be an object".to_owned()),
        None => {}
    }
    config.overlay(over);
    if let Some(render) = &settings.render
        && let Err(error) = config.set_render_json(render)
    {
        problems.push(format!("solid.{error}"));
    }
    if let Some(directive) = &settings.server_directive
        && let Err(error) = config.set_server_directive_json(directive)
    {
        problems.push(format!("solid.{error}"));
    }
    // What the first root's Vite config proves of Solid's compiles, where the file and the
    // settings do not say, for that root's modules only (`Checks::outside`: another workspace
    // folder's modules keep the file, the settings and the defaults). Whether the server may run with DOM globals installed: the first
    // root's manifests.
    if let Some(root) = roots.first() {
        config.with_vite(Path::new(root));
        config.with_server_installs(Path::new(root));
        config.with_spell_checker(Path::new(root));
        config.with_jsx_packages(Path::new(root));
        config.with_drag_styles(Path::new(root));
    }
    problems.append(&mut config.warnings);
    let resolve = match &settings.resolve {
        Ok(over) => config.resolve.overridden_by(over),
        Err(error) => {
            problems.push(format!("solid.{error}"));
            config.resolve.clone()
        }
    };
    // Non-relative imports are worked out when a cross-module rule or a hover needs them.
    let resolve = ResolveOptions {
        lazy: true,
        ..ResolveOptions::from_config(&resolve)
    };
    let mut checks = config
        .checks()
        .resolved_with(resolve.platform, resolve.conditions.as_deref());
    // The type layer answers the type questions: the grants only it can make are asked.
    checks.answers_types = settings.types && solid_types::linked().is_some();
    (checks, resolve, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_section_or_its_parent() {
        let inner = serde_json::json!({
            "rules": { "solid/prefer-for": "off" },
            "diagnostics": { "workspace": true },
            "inlayHints": { "reactivity": true },
        });
        let settings = Settings::from_json(&inner);
        assert_eq!(
            settings,
            Settings::from_json(&serde_json::json!({ "solid": inner }))
        );
        assert!(settings.workspace_diagnostics && settings.inlay_hints);
        assert_eq!(
            settings.rules,
            Some(serde_json::json!({ "solid/prefer-for": "off" }))
        );
        assert_eq!(Settings::from_json(&Value::Null), Settings::default());
    }

    #[test]
    fn resolve_settings_override_the_file() {
        let settings = Settings::from_json(&serde_json::json!({
            "resolve": { "conditions": ["browser", "default"], "packages": false }
        }));
        let (_, options, problems) = configure(&[], &settings);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(options.conditions(), ["browser", "default"]);
        assert!(!options.packages && options.enabled);
        let off = Settings::from_json(&serde_json::json!({ "resolve": false }));
        assert!(!configure(&[], &off).1.enabled);
        let bad = Settings::from_json(&serde_json::json!({ "resolve": { "platform": 1 } }));
        let (_, options, problems) = configure(&[], &bad);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(options.enabled);
    }

    /// The build the project's modules run in (`solid/no-single-arg-create-effect`'s premise)
    /// follows the merged `resolve` settings: the platform with the listed conditions
    /// (opus-pr23-r2 B2: Node resolves with `node` whatever is listed).
    #[test]
    fn the_build_follows_the_resolve_settings() {
        use solid_semantic::host::{Build, Unbuilt};
        let root = std::env::temp_dir().join(format!("solid-lsp-build-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // The root's `solid-check.json` (`render`, and `resolve` when `file` has one), then the
        // editor's `resolve` settings over it.
        let build = |file: Value, settings: Value| {
            std::fs::write(root.join(CONFIG_FILE), file.to_string()).unwrap();
            let settings = Settings::from_json(&settings);
            let roots = [root.to_string_lossy().into_owned()];
            let (checks, _, problems) = configure(&roots, &settings);
            assert!(problems.is_empty(), "{problems:?}");
            checks.render.module_build()
        };
        let none = || serde_json::json!({});
        let no_server = || serde_json::json!({ "render": { "serverRender": false } });
        let resolving =
            |resolve: Value| build(no_server(), serde_json::json!({ "resolve": resolve }));
        assert_eq!(build(none(), none()), Err(Unbuilt::Unstated));
        assert_eq!(build(no_server(), none()), Ok(Build::Client));
        assert_eq!(
            resolving(serde_json::json!({ "platform": "node" })),
            Ok(Build::Server)
        );
        assert_eq!(
            resolving(serde_json::json!({ "platform": "node", "conditions": ["development"] })),
            Ok(Build::Server)
        );
        assert_eq!(
            resolving(serde_json::json!({ "conditions": ["development"] })),
            Ok(Build::Client)
        );
        assert_eq!(
            resolving(serde_json::json!({ "conditions": ["node"] })),
            Err(Unbuilt::Conditions)
        );
        // The file's own `resolve` (the review's reproducer), and the editor's over it.
        let file = || {
            serde_json::json!({
                "render": { "serverRender": false },
                "resolve": { "platform": "node", "conditions": ["development"] }
            })
        };
        assert_eq!(build(file(), none()), Ok(Build::Server));
        assert_eq!(
            build(
                file(),
                serde_json::json!({ "resolve": { "platform": "browser", "conditions": ["browser"] } })
            ),
            Ok(Build::Client)
        );
        assert_eq!(
            build(
                serde_json::json!({ "render": { "serverRender": true } }),
                none()
            ),
            Err(Unbuilt::ServerRender)
        );
        assert_eq!(
            build(
                serde_json::json!({
                    "render": { "serverRender": false, "generate": { "dynamic": ["div"] } }
                }),
                none()
            ),
            Err(Unbuilt::Universal)
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// H1: the render configuration the server checks under: the root's Vite config where
    /// nothing else says (each option it proves, the server-function pass on `src/`), the
    /// file's `render` over it, the settings' `render` and `serverDirective` over both.
    #[test]
    fn the_render_follows_the_vite_config_the_file_and_the_settings() {
        use solid_semantic::host::{Known, OutputMode};
        let root = std::env::temp_dir().join(format!("solid-lsp-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("node_modules/@solidjs/vite-plugin")).unwrap();
        // A repository's root: the walk for a second app stops there.
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(
            root.join("node_modules/@solidjs/vite-plugin/package.json"),
            r#"{ "name": "@solidjs/vite-plugin", "version": "3.0.1" }"#,
        )
        .unwrap();
        std::fs::write(
            root.join("vite.config.ts"),
            "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid({ ssr: true, serverFunctions: true })] };\n",
        )
        .unwrap();
        let roots = [root.to_string_lossy().into_owned()];
        let app = format!("{}/src/app.ts", roots[0]);
        let configure = |settings: Value| {
            let (checks, _, problems) = configure(&roots, &Settings::from_json(&settings));
            (checks, problems)
        };
        let (vite, problems) = configure(serde_json::json!({}));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(vite.render.generate, Known::Known(OutputMode::Web));
        assert_eq!(vite.render.hydratable, Known::Known(true));
        assert_eq!(vite.render.server_render, Known::Known(true));
        assert_eq!(
            vite.render_of(&app).server_directive,
            Known::Known(Some("use server".to_owned()))
        );
        std::fs::write(
            root.join(CONFIG_FILE),
            r#"{ "render": { "hydratable": false, "serverRender": true } }"#,
        )
        .unwrap();
        let (file, _) = configure(serde_json::json!({}));
        assert_eq!(file.render.hydratable, Known::Known(false));
        let (set, problems) = configure(serde_json::json!({
            "render": { "hydratable": true, "generate": "dom" },
            "serverDirective": false,
        }));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(set.render.hydratable, Known::Known(true));
        assert_eq!(set.render.generate, Known::Known(OutputMode::Dom));
        assert_eq!(set.render.server_render, Known::Known(true));
        assert_eq!(set.render_of(&app).server_directive, Known::Known(None));
        let (bad, problems) = configure(serde_json::json!({
            "render": { "hydratable": "yes" },
            "serverDirective": 1,
        }));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert_eq!(bad.render.hydratable, Known::Known(false));
        // A second Vite app in the workspace: the root's config proves nothing.
        std::fs::remove_file(root.join(CONFIG_FILE)).unwrap();
        std::fs::create_dir_all(root.join("web")).unwrap();
        std::fs::write(root.join("web/vite.config.js"), "export default {};\n").unwrap();
        let (second, _) = configure(serde_json::json!({}));
        assert_eq!(second.render.hydratable, Known::Unknown);
        assert_eq!(second.render.generate, Known::Unknown);
        assert_eq!(second.render_of(&app).server_directive, Known::Unknown);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn settings_override_rules_and_report_unknown_ones() {
        let settings = Settings::from_json(&serde_json::json!({
            "rules": { "solid/prefer-for": "off", "solid/nope": "warn", "solid/reactivity": 2 }
        }));
        let (checks, problems) = checks(&[], &settings);
        let level = |id: &str| {
            checks
                .rules
                .iter()
                .find(|setting| setting.check.rule() == id)
                .map(|setting| setting.severity)
        };
        assert_eq!(level("solid/prefer-for"), None);
        assert_eq!(
            level("solid/reactivity"),
            Some(solid_kernel::Severity::Error)
        );
        // The default preset, `solid/v2-strict`, for the others.
        assert_eq!(
            level("solid/no-destructure"),
            Some(solid_kernel::Severity::Error)
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("unknown rule `solid/nope`"),
            "{problems:?}"
        );
    }

    #[test]
    fn settings_take_presets_levels_and_options() {
        let settings = Settings::from_json(&serde_json::json!({ "solid": {
            "extends": ["solid/recommended"],
            "rules": {
                "solid/no-destructure": ["warn", { "nope": 1 }],
                "solid/jsx-no-undef": [2, { "typescriptEnabled": true }]
            }
        } }));
        let (checks, problems) = checks(&[], &settings);
        let severity = |id: &str| {
            checks
                .rules
                .iter()
                .find(|setting| setting.check.rule() == id)
                .map(|setting| setting.severity)
        };
        assert_eq!(
            severity("solid/no-destructure"),
            Some(solid_kernel::Severity::Warning)
        );
        assert_eq!(
            severity("solid/prefer-for"),
            Some(solid_kernel::Severity::Error)
        );
        assert_eq!(
            severity("solid/no-react-specific-props"),
            Some(solid_kernel::Severity::Warning)
        );
        // Not in `solid/recommended`.
        assert!(checks.project_rules.is_empty());
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("has no option `nope`"), "{problems:?}");

        let bad = Settings::from_json(&serde_json::json!({ "extends": "solid/v9", "rules": [] }));
        let (defaults, problems) = super::checks(&[], &bad);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems[0].starts_with("solid.extends: unknown preset"),
            "{problems:?}"
        );
        // The defaults stand.
        assert_eq!(defaults.rules.len(), solid_compile::check::RULES.len());

        // A numeric level is its value (a client may send `1.0`); a fraction is a problem.
        let floats = Settings::from_json(&serde_json::json!({
            "rules": { "solid/no-destructure": 1.0, "solid/prefer-for": 0.5 }
        }));
        let (checks, problems) = super::checks(&[], &floats);
        assert!(
            checks
                .rules
                .iter()
                .any(|setting| setting.check.rule() == "solid/no-destructure"
                    && setting.severity == solid_kernel::Severity::Warning)
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("unknown level `0.5`"), "{problems:?}");
    }

    #[test]
    fn settings_presets_replace_the_files() {
        let root = std::env::temp_dir().join(format!("solid-lsp-presets-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(CONFIG_FILE),
            r#"{ "extends": "solid/v2", "rules": { "solid/prefer-for": "off" } }"#,
        )
        .unwrap();
        let roots = [root.to_string_lossy().into_owned()];
        let (file, problems) = checks(&roots, &Settings::default());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(file.project_rules.len(), 1);
        assert!(
            !file
                .rules
                .iter()
                .any(|setting| setting.check.rule() == "solid/prefer-for")
        );
        let settings = Settings::from_json(&serde_json::json!({ "extends": "solid/recommended" }));
        let (over, problems) = checks(&roots, &settings);
        assert!(problems.is_empty(), "{problems:?}");
        // `recommended` has no `no-accessor-as-prop`; the file's `prefer-for: off` still applies.
        assert!(over.project_rules.is_empty());
        assert!(
            !over
                .rules
                .iter()
                .any(|setting| setting.check.rule() == "solid/prefer-for")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
