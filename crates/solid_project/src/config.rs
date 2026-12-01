//! Rule configuration, shared by the project's tools (`solid-check`, `solid-lsp`): a small JSON
//! file (`solid-check.json` at the project root) and per-rule overrides (the CLI's
//! `--rule <id>=<level>`, the language server's settings), which win over the file.
//!
//! ```json
//! {
//!   "rules": { "solid/prefer-for": "off", "solid/no-accessor-as-prop": "error" },
//!   "builtIns": ["For", "Show"],
//!   "staticMarker": "@static",
//!   "resolve": { "platform": "browser", "packages": true }
//! }
//! ```
//!
//! Every rule is on as a warning unless configured; a level is `"off"`, `"warn"` or `"error"`.
//! `resolve` configures how imports resolve ([`ResolveConfig`]; the host's resolver reads it).

use std::collections::BTreeMap;
use std::path::Path;

use solid_compile::RuleSetting;
use solid_kernel::Severity;

use crate::{Checks, ProjectRule, ProjectRuleSetting};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Off,
    Warn,
    Error,
}

impl Level {
    pub fn parse(level: &str) -> Result<Level, String> {
        match level {
            "off" => Ok(Level::Off),
            "warn" | "warning" => Ok(Level::Warn),
            "error" => Ok(Level::Error),
            other => Err(format!(
                "unknown level `{other}` (expected off, warn or error)"
            )),
        }
    }
}

/// Every rule id the tools know: the single-file rules (D6), then the cross-module ones.
pub fn rule_ids() -> Vec<(&'static str, &'static str)> {
    solid_compile::check::RULES
        .iter()
        .map(|check| (check.rule(), check.description()))
        .chain(
            ProjectRule::ALL
                .into_iter()
                .map(|rule| (rule.id(), rule.description())),
        )
        .collect()
}

#[derive(Debug, Default)]
pub struct Config {
    pub rules: BTreeMap<String, Level>,
    pub built_ins: Option<Vec<String>>,
    pub static_marker: Option<String>,
    /// The `resolve` section.
    pub resolve: ResolveConfig,
}

/// The `resolve` section of `solid-check.json`: how the tools resolve imports (`solid_resolve`
/// maps it onto its resolver's options; a field left out keeps the resolver's default).
///
/// ```json
/// "resolve": {
///   "enabled": true,
///   "platform": "browser",
///   "conditions": ["solid", "browser", "import", "module", "default"],
///   "packages": true,
///   "workspaceSources": true
/// }
/// ```
///
/// `"resolve": false` is `{ "enabled": false }`: relative imports only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolveConfig {
    /// `false`: relative and absolute imports only; packages and `paths` aliases are external.
    pub enabled: Option<bool>,
    /// `"browser"` or `"node"`: the default `exports` conditions.
    pub platform: Option<String>,
    /// The `exports`/`imports` conditions, replacing the platform's.
    pub conditions: Option<Vec<String>>,
    /// Summarize the `node_modules` packages project files import.
    pub packages: Option<bool>,
    /// Map workspace packages' build outputs (`dist/`) to their sources.
    pub workspace_sources: Option<bool>,
}

impl ResolveConfig {
    /// Reads a `resolve` value (an object, or a boolean for `enabled`).
    pub fn from_json(value: &serde_json::Value) -> Result<ResolveConfig, String> {
        let error = |message: &str| format!("`resolve`{message}");
        if let Some(enabled) = value.as_bool() {
            return Ok(ResolveConfig {
                enabled: Some(enabled),
                ..ResolveConfig::default()
            });
        }
        let object = value
            .as_object()
            .ok_or_else(|| error(" must be an object or a boolean"))?;
        let mut config = ResolveConfig::default();
        let boolean = |value: &serde_json::Value, name: &str| {
            value
                .as_bool()
                .ok_or_else(|| error(&format!(".{name} must be a boolean")))
        };
        for (key, value) in object {
            match key.as_str() {
                "enabled" => config.enabled = Some(boolean(value, key)?),
                "packages" => config.packages = Some(boolean(value, key)?),
                "workspaceSources" => config.workspace_sources = Some(boolean(value, key)?),
                "platform" => {
                    let platform = value
                        .as_str()
                        .filter(|platform| matches!(*platform, "browser" | "node"))
                        .ok_or_else(|| error(".platform must be \"browser\" or \"node\""))?;
                    config.platform = Some(platform.to_owned());
                }
                "conditions" => {
                    let conditions = value
                        .as_array()
                        .and_then(|names| {
                            names
                                .iter()
                                .map(|name| name.as_str().map(str::to_owned))
                                .collect::<Option<Vec<_>>>()
                        })
                        .ok_or_else(|| error(".conditions must be an array of names"))?;
                    config.conditions = Some(conditions);
                }
                other => return Err(error(&format!(": unknown option `{other}`"))),
            }
        }
        Ok(config)
    }

    /// `self` with `over`'s fields where `over` sets them (a client's settings over the file).
    pub fn overridden_by(&self, over: &ResolveConfig) -> ResolveConfig {
        ResolveConfig {
            enabled: over.enabled.or(self.enabled),
            platform: over.platform.clone().or_else(|| self.platform.clone()),
            conditions: over.conditions.clone().or_else(|| self.conditions.clone()),
            packages: over.packages.or(self.packages),
            workspace_sources: over.workspace_sources.or(self.workspace_sources),
        }
    }
}

impl Config {
    /// Reads a config file.
    pub fn read(path: &Path) -> Result<Config, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Config::parse(&text, path)
    }

    /// Parses a config file's text (`path` names it in errors).
    pub fn parse(text: &str, path: &Path) -> Result<Config, String> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|error| format!("{}: {error}", path.display()))?;
        let object = value
            .as_object()
            .ok_or_else(|| format!("{}: expected an object", path.display()))?;
        let mut config = Config::default();
        for (key, value) in object {
            match key.as_str() {
                "rules" => {
                    let rules = value
                        .as_object()
                        .ok_or_else(|| format!("{}: `rules` must be an object", path.display()))?;
                    for (rule, level) in rules {
                        let level = level.as_str().ok_or_else(|| {
                            format!("{}: the level of `{rule}` must be a string", path.display())
                        })?;
                        config.set_rule(rule, Level::parse(level)?)?;
                    }
                }
                "builtIns" => {
                    let names = value
                        .as_array()
                        .and_then(|names| {
                            names
                                .iter()
                                .map(|name| name.as_str().map(str::to_owned))
                                .collect::<Option<Vec<_>>>()
                        })
                        .ok_or_else(|| {
                            format!("{}: `builtIns` must be an array of names", path.display())
                        })?;
                    config.built_ins = Some(names);
                }
                "staticMarker" => {
                    config.static_marker = Some(
                        value
                            .as_str()
                            .ok_or_else(|| {
                                format!("{}: `staticMarker` must be a string", path.display())
                            })?
                            .to_owned(),
                    );
                }
                "resolve" => {
                    config.resolve = ResolveConfig::from_json(value)
                        .map_err(|error| format!("{}: {error}", path.display()))?;
                }
                other => return Err(format!("{}: unknown option `{other}`", path.display())),
            }
        }
        Ok(config)
    }

    /// `--rule id=level`.
    pub fn set_rule_flag(&mut self, flag: &str) -> Result<(), String> {
        let (rule, level) = flag
            .split_once('=')
            .ok_or_else(|| format!("--rule expects <id>=<level>, got `{flag}`"))?;
        self.set_rule(rule, Level::parse(level)?)
    }

    /// Sets a rule's level; an unknown rule id is an error.
    pub fn set_rule(&mut self, rule: &str, level: Level) -> Result<(), String> {
        if !rule_ids().iter().any(|(id, _)| *id == rule) {
            return Err(format!("unknown rule `{rule}` (see --list-rules)"));
        }
        self.rules.insert(rule.to_owned(), level);
        Ok(())
    }

    /// The rule's severity, `None` when it is off.
    pub fn severity(&self, rule: &str) -> Option<Severity> {
        match self.rules.get(rule).copied().unwrap_or(Level::Warn) {
            Level::Off => None,
            Level::Warn => Some(Severity::Warning),
            Level::Error => Some(Severity::Error),
        }
    }

    /// The project's checks.
    pub fn checks(&self) -> Checks {
        let defaults = Checks::default();
        Checks {
            built_ins: self.built_ins.clone().unwrap_or(defaults.built_ins),
            static_marker: self.static_marker.clone().unwrap_or(defaults.static_marker),
            rules: solid_compile::check::RULES
                .iter()
                .filter_map(|check| Some(RuleSetting::new(*check, self.severity(check.rule())?)))
                .collect(),
            project_rules: ProjectRule::ALL
                .into_iter()
                .filter_map(|rule| {
                    Some(ProjectRuleSetting {
                        rule,
                        severity: self.severity(rule.id())?,
                    })
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_resolve_section() {
        let path = Path::new("solid-check.json");
        let config = Config::parse(
            r#"{ "resolve": { "platform": "node", "conditions": ["node", "default"], "packages": false, "workspaceSources": false } }"#,
            path,
        )
        .unwrap();
        assert_eq!(
            config.resolve,
            ResolveConfig {
                enabled: None,
                platform: Some("node".into()),
                conditions: Some(vec!["node".into(), "default".into()]),
                packages: Some(false),
                workspace_sources: Some(false),
            }
        );
        let off = Config::parse(r#"{ "resolve": false }"#, path).unwrap();
        assert_eq!(off.resolve.enabled, Some(false));
        assert_eq!(
            Config::parse("{}", path).unwrap().resolve,
            ResolveConfig::default()
        );
        for bad in [
            r#"{ "resolve": { "platform": "deno" } }"#,
            r#"{ "resolve": { "conditions": "solid" } }"#,
            r#"{ "resolve": { "nope": 1 } }"#,
            r#"{ "resolve": 1 }"#,
        ] {
            assert!(Config::parse(bad, path).is_err(), "{bad}");
        }
    }
}
