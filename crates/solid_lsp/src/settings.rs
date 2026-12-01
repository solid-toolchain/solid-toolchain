//! What configures the server: the project's `solid-check.json` (read as `solid-check` reads it,
//! `solid_project::config`) and the client's settings, which win over it per rule.
//!
//! Settings come in `initializationOptions` and `workspace/didChangeConfiguration`, either as
//! the `solid` section or as an object holding it:
//!
//! ```json
//! {
//!   "rules": { "solid/prefer-for": "off" },
//!   "diagnostics": { "workspace": false },
//!   "inlayHints": { "reactivity": false },
//!   "resolve": { "conditions": ["solid", "browser", "import", "default"] },
//!   "types": false
//! }
//! ```
//!
//! `resolve` takes `solid-check.json`'s `resolve` fields (`enabled`, `platform`, `conditions`,
//! `packages`, `workspaceSources`), each over the file's.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;
use solid_project::Checks;
use solid_project::config::{Config, Level, ResolveConfig};
use solid_resolve::ResolveOptions;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Rule id to level (`off`, `warn`, `error`), over `solid-check.json`.
    pub rules: BTreeMap<String, String>,
    /// Publish every project file's diagnostics, not only open documents'.
    pub workspace_diagnostics: bool,
    /// Inlay hints naming how each reactive JSX expression is evaluated.
    pub inlay_hints: bool,
    /// Module resolution, over `solid-check.json`'s `resolve`; `Err` keeps the problem to
    /// report.
    pub resolve: Result<ResolveConfig, String>,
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
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            rules: BTreeMap::new(),
            workspace_diagnostics: false,
            inlay_hints: false,
            resolve: Ok(ResolveConfig::default()),
            cache: true,
            tsrx_compile_errors: false,
            types: true,
        }
    }
}

impl Settings {
    pub fn from_json(value: &Value) -> Settings {
        let section = value.get("solid").unwrap_or(value);
        let rules = section
            .get("rules")
            .and_then(Value::as_object)
            .map(|rules| {
                rules
                    .iter()
                    .filter_map(|(rule, level)| Some((rule.clone(), level.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        Settings {
            rules,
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
    for (rule, level) in &settings.rules {
        if let Err(error) = Level::parse(level).and_then(|level| config.set_rule(rule, level)) {
            problems.push(format!("solid.rules: {error}"));
        }
    }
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
    (config.checks(), resolve, problems)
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
        assert_eq!(settings.rules["solid/prefer-for"], "off");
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

    #[test]
    fn settings_override_rules_and_report_unknown_ones() {
        let mut settings = Settings::default();
        settings
            .rules
            .insert("solid/prefer-for".into(), "off".into());
        settings.rules.insert("solid/nope".into(), "warn".into());
        let (checks, problems) = checks(&[], &settings);
        assert!(
            !checks
                .rules
                .iter()
                .any(|setting| setting.check.rule() == "solid/prefer-for")
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
    }
}
