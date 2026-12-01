//! Rule configuration, shared by the project's tools (`solid-check`, `solid-lsp`): a small JSON
//! file (`solid-check.json` at the project root) and per-rule overrides (the CLI's
//! `--rule <id>=<level>`, the language server's settings), which win over the file.
//!
//! ```json
//! {
//!   "rules": { "solid/prefer-for": "off", "solid/uncalled-signal": "error" },
//!   "builtIns": ["For", "Show"],
//!   "staticMarker": "@static"
//! }
//! ```
//!
//! Every rule is on as a warning unless configured; a level is `"off"`, `"warn"` or `"error"`.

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
