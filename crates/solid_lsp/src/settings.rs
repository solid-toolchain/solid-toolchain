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
//!   "inlayHints": { "reactivity": false }
//! }
//! ```

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;
use solid_project::Checks;
use solid_project::config::{Config, Level};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Rule id to level (`off`, `warn`, `error`), over `solid-check.json`.
    pub rules: BTreeMap<String, String>,
    /// Publish every project file's diagnostics, not only open documents'.
    pub workspace_diagnostics: bool,
    /// Inlay hints naming how each reactive JSX expression is evaluated.
    pub inlay_hints: bool,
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
        }
    }
}

/// The name of the configuration file at a workspace root.
pub const CONFIG_FILE: &str = "solid-check.json";

/// The project's checks: the first root's `solid-check.json`, then the settings' rules; and the
/// problems found reading them (the defaults stand in for a file that does not read).
pub fn checks(roots: &[String], settings: &Settings) -> (Checks, Vec<String>) {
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
    (config.checks(), problems)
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
