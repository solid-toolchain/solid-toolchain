//! Rule configuration, shared by the project's tools (`solid-check`, `solid-lsp`, the compiler's
//! napi `check` and `checks`): a small JSON file (`solid-check.json` at the project root) and
//! per-rule overrides (the CLI's `--rule <id>=<level>`, the language server's settings), which
//! win over the file.
//!
//! ```json
//! {
//!   "extends": "solid/v2-strict",
//!   "rules": { "solid/prefer-for": "off", "solid/reactivity": ["warn", { "customReactiveFunctions": ["useThing"] }] },
//!   "builtIns": ["For", "Show"],
//!   "staticMarker": "@static",
//!   "serverDirective": "use server",
//!   "resolve": { "platform": "browser", "packages": true },
//!   "render": { "generate": "dom", "hydratable": false, "serverRender": false, "serverInstallsDom": false }
//! }
//! ```
//!
//! `extends` and `rules` take eslint-plugin-solid's presets and levels ([`crate::presets`]):
//! `extends` is a preset name or an array of them (a later one wins), `solid/v2-strict` when
//! left out; a level is `0`/`1`/`2` or `"off"`/`"warn"`/`"error"`, alone or as the plugin's
//! `[level, { options }]`. A rule `rules` names wins over the presets. A plugin rule
//! solid-check does not ship is accepted and ignored; an id the plugin does not define is an
//! error. An option a rule does not read is a warning ([`Config::warnings`]), not an error.
//! `resolve` configures how imports resolve ([`ResolveConfig`]; the host's resolver reads it).
//! `serverDirective` is the directive the project's server-function pass extracts, or `false`
//! when it runs none: `solid/no-invalid-server-capture` reports that directive's functions, and
//! nothing with `false` (the functions then stay in place). Left out, whether a pass runs is not
//! known: the facts read `use server`, and the rules whose premise is that the pass runs
//! (`solid/no-invalid-server-capture`, `solid/valid-use-server`,
//! `solid/require-async-server-function`, `solid/no-browser-globals-in-server-function`) are
//! silent.
//! `render` says what the project builds ([`RenderSettings`], the host render configuration
//! `solid_semantic::host::RenderConfig`): a rule whose premise is a field it leaves out stays
//! silent (`solid/no-react-specific-props` needs `generate`). With `serverRender: false` (and a
//! `generate` that is the DOM's or left out), the host adds the build its modules run in, from
//! its resolver's platform and conditions (`Checks::resolved_with`: `--platform node` is
//! Solid's server entry): `solid/no-single-arg-create-effect` needs it.
//! The command line's `--render` and `--server-directive` (the language server's `render` and
//! `serverDirective` settings) win over the file, field by field. Under both, the root's Vite
//! config, where it proves what Solid's plugin compiles ([`Config::with_vite`],
//! `crate::builds::compile`: only literals, only the project's one Vite config). No default of
//! the compiler's is laid under them (research 2.10): `render.effectWrapper`, `staticMarker`
//! and `builtIns` left out, and no Vite config read, are unknown. The rules whose premise is the
//! effect wrapper (`solid/prefer-structured-class`) are silent then, and a module whose meaning
//! a static marker (a comment in its JSX) or a built-in (an unbound component tag) may change
//! is not checked (`solid_check::run_typed`). A Vite config read whole attests the three as
//! the plugin compiles them: the `solid` object's literals, else the compiler's defaults
//! (Solid's plugin passes none of its own); where the file states no `staticMarker` or
//! `builtIns`, the analysis then reads the attested ones. A Vite config at the root that names
//! an option which may make the production build delete an unused property read
//! (`propertyReadSideEffects`, `pure_getters`) makes `null.x` no certain throw
//! (`RenderConfig::property_reads_kept`, research D2).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;
use solid_compile::RuleSetting;
use solid_kernel::Severity;
use solid_semantic::host::{Alias, Known, OutputMode, RenderConfig};

use crate::presets::{self, Preset};
use crate::{Checks, ProjectRule, ProjectRuleSetting};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Off,
    Warn,
    Error,
}

impl Level {
    /// `"off"`, `"warn"` (or `"warning"`), `"error"`, or the plugin's `0`, `1`, `2`.
    pub fn parse(level: &str) -> Result<Level, String> {
        match level {
            "off" | "0" => Ok(Level::Off),
            "warn" | "warning" | "1" => Ok(Level::Warn),
            "error" | "2" => Ok(Level::Error),
            other => Err(format!(
                "unknown level `{other}` (expected off, warn or error, or 0, 1 or 2)"
            )),
        }
    }

    /// A level as JSON: a string or a number equal to `0`, `1` or `2`, however it is written
    /// (`1`, `1.0` and `1e0` are the same number, as for ESLint and for a JavaScript caller,
    /// whose `1.0` arrives as `1`).
    pub fn from_json(value: &Value) -> Result<Level, String> {
        match value {
            Value::String(level) => Level::parse(level),
            Value::Number(number) => match number.as_f64() {
                Some(0.0) => Ok(Level::Off),
                Some(1.0) => Ok(Level::Warn),
                Some(2.0) => Ok(Level::Error),
                _ => Err(format!("unknown level `{number}` (expected 0, 1 or 2)")),
            },
            other => Err(format!(
                "a level must be \"off\", \"warn\", \"error\", 0, 1 or 2, got `{other}`"
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }

    /// The severity its diagnostics carry, `None` when off.
    pub fn severity(self) -> Option<Severity> {
        match self {
            Level::Off => None,
            Level::Warn => Some(Severity::Warning),
            Level::Error => Some(Severity::Error),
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

/// Whether a rule runs under the id: registered here, not only a plugin id.
pub fn is_shipped(rule: &str) -> bool {
    rule_ids().iter().any(|(id, _)| *id == rule)
}

/// A rule as `rules` sets it: its level and the options object, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleEntry {
    pub level: Level,
    pub options: Option<Value>,
}

#[derive(Clone, Debug, Default)]
pub struct Config {
    /// The presets, in order (a later one wins); `None`: [`Preset::DEFAULT`].
    pub extends: Option<Vec<Preset>>,
    /// The rules set explicitly, over the presets: shipped rules and plugin rules alike.
    pub rules: BTreeMap<String, RuleEntry>,
    /// Report every rule's `error` as a warning (the compiler's `checks: true`, where an error
    /// would fail the compile).
    pub errors_as_warnings: bool,
    /// What was accepted but ignored (an option no rule reads), to report.
    pub warnings: Vec<String>,
    pub built_ins: Option<Vec<String>>,
    pub static_marker: Option<String>,
    /// `serverDirective`: the directive the server-function pass extracts (a string), or
    /// `false` where the project runs no server-function pass; unset, not known (the facts
    /// read `use server`).
    pub server_directive: Option<Option<String>>,
    /// The `resolve` section.
    pub resolve: ResolveConfig,
    /// The `render` section (and the command line's `--render`, the language server's
    /// `render` setting, over it).
    pub render: RenderSettings,
    /// What the project's Vite config proves of Solid's compiles, under `render`
    /// ([`Config::with_vite`]), with the app's directory.
    pub vite: Option<(String, crate::builds::compile::Compile)>,
    /// What the Vite configs of the workspace the root lies in prove, package by package, where
    /// no root config was read ([`Config::with_vite`]).
    pub workspace: Option<crate::builds::compile::Workspace>,
    /// The packages under and above the root, with whether another JSX runtime owns each
    /// ([`Config::with_jsx_packages`], [`crate::store::Checks::jsx_packages`]).
    pub jsx_packages: Vec<(String, bool)>,
    /// The project's stylesheets' rules that keep a press from starting a drag
    /// ([`Config::with_drag_styles`], [`crate::store::Checks::drag_styles`]).
    pub drag_styles: Option<solid_semantic::styles::DragStyles>,
}

/// The `render` section of `solid-check.json`: what the project builds, as a bundler plugin
/// would tell the compiler. Every field is optional; one left out is unknown.
///
/// ```json
/// "render": {
///   "generate": "dom",
///   "hydratable": true,
///   "serverRender": true,
///   "serverRuntime": "node",
///   "serverInstallsDom": false,
///   "dev": false,
///   "effectWrapper": true,
///   "aliases": { "~": "./src" }
/// }
/// ```
///
/// `effectWrapper` left out is unknown like every other field, not the compiler's default
/// `true`: a build that passes `effectWrapper: false` writes every value once, and a project
/// host that cannot read the build cannot tell (a Vite config read whole attests the default).
///
/// `generate` is `"dom"`, `"ssr"`, `"universal"` or `{ "dynamic": ["div", ...] }` (the native
/// tags the DOM renderer lays out; every other is the universal renderer's).
///
/// `serverInstallsDom: false` is the project's attestation of a DOM-free server (#291): the
/// server runtime defines no `document`, and no shim, preload, adapter or polyfill installs one
/// on its global object. Nothing else attests it (a scan of what a project may load proves no
/// absence): left out, it is unknown, and `solid/no-browser-globals-in-server-function` is
/// silent. The attestation is the project's word; the one check on it is
/// [`Config::with_server_installs`] (a known DOM installer listed overrides it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderSettings(pub RenderConfig);

impl RenderSettings {
    /// Reads a `render` value.
    pub fn from_json(value: &Value) -> Result<RenderSettings, String> {
        let error = |message: &str| format!("`render`{message}");
        let object = value
            .as_object()
            .ok_or_else(|| error(" must be an object"))?;
        let mut config = RenderConfig::UNKNOWN;
        let boolean = |value: &Value, name: &str| {
            value
                .as_bool()
                .map(Known::Known)
                .ok_or_else(|| error(&format!(".{name} must be a boolean")))
        };
        for (key, value) in object {
            match key.as_str() {
                "generate" => {
                    let mode = match value {
                        Value::String(mode) => match mode.as_str() {
                            "dom" => Some(OutputMode::Dom),
                            "ssr" => Some(OutputMode::Ssr),
                            "universal" => Some(OutputMode::Universal),
                            _ => None,
                        },
                        Value::Object(object) if object.len() == 1 => object
                            .get("dynamic")
                            .and_then(Value::as_array)
                            .and_then(|tags| {
                                tags.iter()
                                    .map(|tag| tag.as_str().map(str::to_owned))
                                    .collect::<Option<Vec<_>>>()
                            })
                            .map(OutputMode::Dynamic),
                        _ => None,
                    };
                    config.generate = Known::Known(mode.ok_or_else(|| {
                        error(r#".generate must be "dom", "ssr", "universal" or { "dynamic": [tags] }"#)
                    })?);
                }
                "hydratable" => config.hydratable = boolean(value, key)?,
                "serverRender" => config.server_render = boolean(value, key)?,
                // The project's own word (#291): `false` attests a DOM-free server.
                "serverInstallsDom" => config.server_installs_dom = boolean(value, key)?,
                // `false`: the pages' browser checks no spelling (`spellcheck` changes nothing).
                "spellChecker" => config.spell_checker = boolean(value, key)?,
                "dev" => config.dev = boolean(value, key)?,
                "effectWrapper" => config.effect_wrapper = boolean(value, key)?,
                "serverRuntime" => {
                    let runtime = value
                        .as_str()
                        .filter(|runtime| !runtime.is_empty())
                        .ok_or_else(|| error(".serverRuntime must be a non-empty string"))?;
                    config.server_runtime = Known::Known(runtime.to_owned());
                }
                "aliases" => {
                    let aliases = value
                        .as_object()
                        .and_then(|aliases| {
                            aliases
                                .iter()
                                .map(|(find, replacement)| {
                                    Some(Alias::Text {
                                        find: find.clone(),
                                        replacement: replacement.as_str()?.to_owned(),
                                    })
                                })
                                .collect::<Option<Vec<_>>>()
                        })
                        .ok_or_else(|| error(".aliases must map specifiers to strings"))?;
                    config.aliases = Known::Known(aliases);
                }
                other => return Err(error(&format!(": unknown option `{other}`"))),
            }
        }
        Ok(RenderSettings(config))
    }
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

    /// Parses a config file's text (`path` names it in errors and warnings).
    pub fn parse(text: &str, path: &Path) -> Result<Config, String> {
        let at = |error: String| format!("{}: {error}", path.display());
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|error| at(error.to_string()))?;
        let object = value
            .as_object()
            .ok_or_else(|| at("expected an object".to_owned()))?;
        let origin = path.display().to_string();
        let mut config = Config::default();
        for (key, value) in object {
            match key.as_str() {
                "extends" => config.set_extends_json(value).map_err(at)?,
                "rules" => config.set_rules_json(value, &origin).map_err(at)?,
                "builtIns" => {
                    let names = value
                        .as_array()
                        .and_then(|names| {
                            names
                                .iter()
                                .map(|name| name.as_str().map(str::to_owned))
                                .collect::<Option<Vec<_>>>()
                        })
                        .ok_or_else(|| at("`builtIns` must be an array of names".to_owned()))?;
                    config.built_ins = Some(names);
                }
                "staticMarker" => {
                    config.static_marker = Some(
                        value
                            .as_str()
                            .ok_or_else(|| at("`staticMarker` must be a string".to_owned()))?
                            .to_owned(),
                    );
                }
                "serverDirective" => config.set_server_directive_json(value).map_err(at)?,
                "resolve" => {
                    config.resolve = ResolveConfig::from_json(value).map_err(at)?;
                }
                "render" => {
                    config.render = RenderSettings::from_json(value).map_err(at)?;
                }
                other => return Err(at(format!("unknown option `{other}`"))),
            }
        }
        Ok(config)
    }

    /// The rule configuration alone, as the compiler's napi `check` and `checks` take it (JSON):
    /// a preset name or an array of them, `{ "extends": ..., "rules": ... }` (the file's fields),
    /// or a map of rule ids to levels, which runs only the rules it turns on (no preset).
    pub fn from_rules_json(text: &str) -> Result<Config, String> {
        let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        Config::from_rules_value(&value)
    }

    /// [`Config::from_rules_json`] on parsed JSON.
    pub fn from_rules_value(value: &Value) -> Result<Config, String> {
        let mut config = Config::default();
        match value {
            Value::String(_) | Value::Array(_) => config.set_extends_json(value)?,
            Value::Object(object)
                if !object.is_empty()
                    && object.keys().all(|key| key == "extends" || key == "rules") =>
            {
                if let Some(extends) = object.get("extends") {
                    config.set_extends_json(extends)?;
                }
                if let Some(rules) = object.get("rules") {
                    config.set_rules_json(rules, "rules")?;
                }
            }
            Value::Object(_) => {
                config.extends = Some(Vec::new());
                config.set_rules_json(value, "rules")?;
            }
            _ => {
                return Err(
                    "the rules must be a preset name, an array of them, { extends, rules } or a map of rule levels"
                        .to_owned(),
                );
            }
        }
        Ok(config)
    }

    /// `serverDirective`: a non-empty string, or `false` (no server-function pass). Replaces
    /// any earlier one (the language server's setting over the file's).
    pub fn set_server_directive_json(&mut self, value: &Value) -> Result<(), String> {
        self.server_directive = Some(match value {
            Value::Bool(false) => None,
            Value::String(directive) if !directive.is_empty() => Some(directive.clone()),
            _ => return Err("`serverDirective` must be a non-empty string or false".to_owned()),
        });
        Ok(())
    }

    /// A `render` object over this configuration's (the command line's `--render`, the
    /// language server's `render` setting): each field it sets wins; the others stay.
    pub fn set_render_json(&mut self, value: &Value) -> Result<(), String> {
        let over = RenderSettings::from_json(value)?;
        self.render = RenderSettings(over.0.over(std::mem::take(&mut self.render.0)));
        Ok(())
    }

    /// `--server-directive <directive>`: the directive, or `false`.
    pub fn set_server_directive_flag(&mut self, flag: &str) -> Result<(), String> {
        let value = match flag {
            "false" => Value::Bool(false),
            directive => Value::String(directive.to_owned()),
        };
        self.set_server_directive_json(&value)
            .map_err(|_| "--server-directive expects a directive or `false`".to_owned())
    }

    /// `--render <json>`: a `render` object (`solid-check.json`'s), over the file's.
    pub fn set_render_flag(&mut self, flag: &str) -> Result<(), String> {
        let value: Value =
            serde_json::from_str(flag).map_err(|error| format!("--render: {error}"))?;
        self.set_render_json(&value)
            .map_err(|error| format!("--render: {error}"))
    }

    /// `extends`: a preset name or an array of them. Replaces any earlier `extends`.
    pub fn set_extends_json(&mut self, value: &Value) -> Result<(), String> {
        let names: Vec<&str> = match value {
            Value::String(name) => vec![name],
            Value::Array(names) => names
                .iter()
                .map(Value::as_str)
                .collect::<Option<_>>()
                .ok_or("`extends` must be a preset name or an array of them")?,
            _ => return Err("`extends` must be a preset name or an array of them".to_owned()),
        };
        self.extends = Some(
            names
                .into_iter()
                .map(Preset::parse)
                .collect::<Result<_, _>>()?,
        );
        Ok(())
    }

    /// `rules`: rule ids to a level or `[level, options]`; `origin` names them in warnings.
    pub fn set_rules_json(&mut self, value: &Value, origin: &str) -> Result<(), String> {
        let rules = value.as_object().ok_or("`rules` must be an object")?;
        for (rule, entry) in rules {
            self.set_rule_json(rule, entry, origin)?;
        }
        Ok(())
    }

    /// One rule's entry: a level, or the plugin's `[level, options]`.
    pub fn set_rule_json(&mut self, rule: &str, entry: &Value, origin: &str) -> Result<(), String> {
        let (level, options) = match entry {
            Value::Array(items) => {
                let (level, options) = items
                    .split_first()
                    .ok_or_else(|| format!("the entry of `{rule}` is an empty array"))?;
                (level, options)
            }
            level => (level, &[][..]),
        };
        let level = Level::from_json(level).map_err(|error| format!("`{rule}`: {error}"))?;
        self.set_rule(rule, level)?;
        let options = match options {
            [] => None,
            [options] => Some(options.clone()),
            [options, ..] => {
                self.warnings.push(format!(
                    "{origin}: `{rule}` takes one options object; the others are ignored"
                ));
                Some(options.clone())
            }
        };
        if let Some(options) = &options
            && is_shipped(rule)
        {
            self.check_options(rule, options, origin);
        }
        if let Some(entry) = self.rules.get_mut(rule) {
            entry.options = options;
        }
        Ok(())
    }

    /// Warns of the options `rule` does not read: the plugin's (not supported here) and
    /// unknown ones.
    fn check_options(&mut self, rule: &str, options: &Value, origin: &str) {
        let Some(object) = options.as_object() else {
            self.warnings.push(format!(
                "{origin}: the options of `{rule}` must be an object; ignored"
            ));
            return;
        };
        let plugin = presets::plugin_rule(rule).map_or(&[][..], |rule| rule.plugin_options);
        for key in object.keys() {
            if presets::supported_options(rule).contains(&key.as_str()) {
                continue;
            }
            self.warnings.push(if plugin.contains(&key.as_str()) {
                let why = presets::unsupported_reason(rule, key)
                    .map_or(String::new(), |why| format!(" ({why})"));
                format!(
                    "{origin}: `{rule}` option `{key}` is not supported by solid-check{why}; ignored"
                )
            } else {
                format!("{origin}: `{rule}` has no option `{key}`; ignored")
            });
        }
        // self-closing-comp:begin
        if rule == "solid/self-closing-comp"
            && let Err(error) = self_closing_comp(Some(options))
        {
            self.warnings
                .push(format!("{origin}: `{rule}` {error}; the defaults are used"));
        }
        // self-closing-comp:end
        // style-prop:begin
        if rule == "solid/style-prop"
            && let Err(error) = style_prop(Some(options))
        {
            self.warnings
                .push(format!("{origin}: `{rule}` {error}; the defaults are used"));
        }
        // style-prop:end
    }

    /// `--rule id=level`.
    pub fn set_rule_flag(&mut self, flag: &str) -> Result<(), String> {
        let (rule, level) = flag
            .split_once('=')
            .ok_or_else(|| format!("--rule expects <id>=<level>, got `{flag}`"))?;
        self.set_rule(rule, Level::parse(level)?)
    }

    /// Sets a rule's level (its options unchanged). A plugin rule solid-check does not ship is
    /// accepted (and never run); an id the plugin does not define either is an error.
    pub fn set_rule(&mut self, rule: &str, level: Level) -> Result<(), String> {
        if !is_shipped(rule) && presets::plugin_rule(rule).is_none() {
            return Err(format!("unknown rule `{rule}` (see --list-rules)"));
        }
        self.rules
            .entry(rule.to_owned())
            .and_modify(|entry| entry.level = level)
            .or_insert(RuleEntry {
                level,
                options: None,
            });
        Ok(())
    }

    /// `over` (the language server's settings) over this configuration: its `extends`, when
    /// set, replaces this one's; its rules win over this one's. An entry with only a level
    /// keeps this one's options, as `--rule` does ([`Config::set_rule`]).
    pub fn overlay(&mut self, over: Config) {
        if over.extends.is_some() {
            self.extends = over.extends;
        }
        for (rule, entry) in over.rules {
            match self.rules.get_mut(&rule) {
                Some(existing) if entry.options.is_none() => existing.level = entry.level,
                _ => {
                    self.rules.insert(rule, entry);
                }
            }
        }
        self.warnings.extend(over.warnings);
    }

    /// The presets in effect, in order.
    pub fn presets(&self) -> &[Preset] {
        self.extends
            .as_deref()
            .unwrap_or(std::slice::from_ref(&Preset::DEFAULT))
    }

    /// A rule's level: the one `rules` sets, else the last preset's that names it, else off.
    pub fn level(&self, rule: &str) -> Level {
        let level = self.rules.get(rule).map(|entry| entry.level).or_else(|| {
            self.presets()
                .iter()
                .rev()
                .find_map(|preset| preset.level(rule))
        });
        match level.unwrap_or(Level::Off) {
            Level::Error if self.errors_as_warnings => Level::Warn,
            level => level,
        }
    }

    /// The options `rules` gives a rule.
    pub fn options(&self, rule: &str) -> Option<&Value> {
        self.rules.get(rule)?.options.as_ref()
    }

    /// The rule's severity, `None` when it is off.
    pub fn severity(&self, rule: &str) -> Option<Severity> {
        self.level(rule).severity()
    }

    /// The level of every shipped rule, in [`rule_ids`] order.
    pub fn levels(&self) -> Vec<(&'static str, Level)> {
        rule_ids()
            .into_iter()
            .map(|(id, _)| (id, self.level(id)))
            .collect()
    }

    /// What the Vite config at the project's `root` says of Solid's compiles, where `render`
    /// does not (`render` and the flags over it always win):
    ///
    /// - the output mode it declares to Solid's plugin when that is not the DOM's or the
    ///   server's (`solid({ solid: { generate: "universal" } })`,
    ///   [`crate::builds::declares_universal`]), which only silences the rules that read the
    ///   output mode (#147), into `render` itself;
    /// - what the config proves of the plugin's compiles ([`crate::builds::compile`]: the
    ///   config is the project's one Vite config, every option a literal): `generate`,
    ///   `hydratable`, `serverRender`, `effectWrapper` and the server-function pass's directive
    ///   where it says so ([`Config::checks`] lays them under `render`), and the
    ///   `staticMarker` and `builtIns` it compiles with (also the analysis's own where the file
    ///   states none). Nothing else is taken from it: unset stays unset;
    /// - whether the production build may delete an unused property read
    ///   ([`crate::builds::compile::directory_may_drop_property_reads`]: any config file of
    ///   the root naming such an option, read or not), into `render` itself.
    pub fn with_vite(&mut self, root: &Path) {
        if self.render.0.generate.known().is_none()
            && crate::builds::directory_declares_universal(root)
        {
            self.render.0.generate = Known::Known(OutputMode::Universal);
        }
        // A config that may opt the build into deleting a property read whose value is unused,
        // in any form (`RenderConfig::property_reads_kept`): research D2's premise does not
        // stand, whatever else is read.
        if self.render.0.property_reads_kept.known().is_none()
            && crate::builds::compile::directory_may_drop_property_reads(root)
        {
            self.render.0.property_reads_kept = Known::Known(false);
        }
        self.vite = crate::builds::compile::root_compile(root).map(|compile| {
            (
                crate::resolve::normalize_path(&root.to_string_lossy()),
                compile,
            )
        });
        // In a workspace (where no root config is read: `root_compile` refuses one), each app
        // package's own config, where every config of the repository agrees.
        self.workspace = match self.vite {
            Some(_) => None,
            None => crate::builds::compile::workspace_compiles(root),
        };
    }

    /// The one check on the project's attestation of a DOM-free server
    /// (`render.serverInstallsDom: false`, `RenderConfig::server_installs_dom`): where the
    /// manifests at `root` and above it list a known DOM installer or a preload
    /// ([`crate::installs::server_installs_dom`]: the deny-list, a fast path), the server may
    /// install one, whatever the project says. The manifests never attest absence (#291): a
    /// list of shims misses the next one, so without the attestation the field stays unknown.
    /// The command line and the language server call it with the project's root.
    pub fn with_server_installs(&mut self, root: &Path) {
        if crate::installs::server_installs_dom(root) == Some(true) {
            self.render.0.server_installs_dom = Known::Known(true);
        }
    }

    /// What the manifests at `root` and above it say of the browser the pages render in
    /// (`RenderConfig::spell_checker`): a VS Code extension's (`engines.vscode`,
    /// [`crate::installs::vscode_extension`]) checks no spelling, whatever the project says.
    /// Never attests one that does. The command line and the language server call it with the
    /// project's root.
    pub fn with_spell_checker(&mut self, root: &Path) {
        if crate::installs::vscode_extension(root) {
            self.render.0.spell_checker = Known::Known(false);
        }
    }

    /// The packages under and above `root` and whether React's or Preact's runtime owns each
    /// ([`crate::installs::jsx_packages`]): their modules' JSX is not Solid's. The command line
    /// and the language server call it with the project's root.
    pub fn with_jsx_packages(&mut self, root: &Path) {
        self.jsx_packages = crate::installs::jsx_packages(root);
    }

    /// The rules of the stylesheets under `root` that keep a press from starting a drag
    /// ([`crate::installs::drag_styles`]). The command line and the language server call it
    /// with the project's root.
    pub fn with_drag_styles(&mut self, root: &Path) {
        self.drag_styles = Some(crate::installs::drag_styles(root));
    }

    /// What the project's own files at `root` say beyond its configuration, the facts every
    /// project host reads with the project's root: whether the pages' browser checks spelling
    /// ([`Config::with_spell_checker`]), the packages another JSX runtime owns
    /// ([`Config::with_jsx_packages`]) and the stylesheets' drag rules
    /// ([`Config::with_drag_styles`]). The command line, the language server and the napi
    /// binding (`projectRoot`) call it, so the three hosts read the same facts.
    pub fn with_root_facts(&mut self, root: &Path) {
        self.with_spell_checker(root);
        self.with_jsx_packages(root);
        self.with_drag_styles(root);
    }

    /// The project's checks: `render` (and `serverDirective`), then what the Vite config
    /// proves ([`Config::with_vite`]), then the defaults.
    pub fn checks(&self) -> Checks {
        let defaults = Checks::default();
        let set = RenderConfig {
            server_directive: self
                .server_directive
                .clone()
                .map_or(Known::Unknown, Known::Known),
            ..self.render.0.clone()
        };
        let (render, runner_render, server_functions, outside) = match &self.vite {
            None => (set.clone().over(defaults.render.clone()), None, None, None),
            Some((directory, compile)) => {
                // No default under what the config proves: each field it covers is either
                // proven (its own default modeled, `effectWrapper` absent is `true`) or left
                // unknown on purpose, which a default must not fill (`effectWrapper: null`).
                let under = |vite: RenderConfig| set.clone().over(vite);
                // A test runner's module: what is proven of its compile, or nothing.
                let runner = compile
                    .runner
                    .clone()
                    .map_or_else(|| set.clone().over(defaults.render.clone()), &under);
                let server_functions = compile.server_functions.then(|| {
                    (
                        directory.clone(),
                        under(RenderConfig {
                            server_directive: Known::Known(Some(
                                solid_compile::DEFAULT_SERVER_DIRECTIVE.to_owned(),
                            )),
                            ..compile.render.clone()
                        }),
                    )
                });
                (
                    under(compile.render.clone()),
                    Some(runner),
                    server_functions,
                    // A module outside the app: nothing of its config.
                    Some((directory.clone(), set.clone().over(defaults.render.clone()))),
                )
            }
        };
        // A workspace's apps: each app package's modules under what every config agrees on
        // (the rest under `render`, which holds nothing of them).
        let workspace = self.workspace.as_ref().map(|workspace| {
            let under = |vite: RenderConfig| set.clone().over(vite);
            crate::store::WorkspaceApps {
                packages: workspace.packages.clone(),
                apps: workspace
                    .apps
                    .iter()
                    .map(|(directory, compile)| crate::store::WorkspaceApp {
                        directory: directory.clone(),
                        render: under(compile.render.clone()),
                        server_functions: compile.server_functions.then(|| {
                            under(RenderConfig {
                                server_directive: Known::Known(Some(
                                    solid_compile::DEFAULT_SERVER_DIRECTIVE.to_owned(),
                                )),
                                ..compile.render.clone()
                            })
                        }),
                    })
                    .collect(),
            }
        });
        // What the configuration states of the compiler's `staticMarker` and `builtIns`
        // attests them wherever its `render` holds (inside a Vite app or out of it); else only
        // the Vite config's reading does, inside its app. Inside it, a statement the reading
        // contradicts is no attestation: the build compiles with the reading's (unknown there).
        // In a workspace's app, every config's reading may compile its modules
        // (`crate::builds::compile::Workspace::readings`): one that contradicts the statement
        // leaves it unattested there.
        let app_reads: Vec<&RenderConfig> = match (&self.vite, &self.workspace) {
            (Some((_, compile)), _) => vec![&compile.render],
            (None, Some(workspace)) => workspace.readings.iter().collect(),
            (None, None) => Vec::new(),
        };
        let stated = |app: bool| {
            let reads: &[&RenderConfig] = if app { &app_reads } else { &[] };
            move |mut render: RenderConfig| {
                if let Some(marker) = &self.static_marker {
                    let contradicted = reads.iter().any(|read| {
                        read.static_marker
                            .known()
                            .is_some_and(|built| built != marker)
                    });
                    render.static_marker = if contradicted {
                        Known::Unknown
                    } else {
                        Known::Known(marker.clone())
                    };
                }
                if let Some(built_ins) = &self.built_ins {
                    let contradicted = reads.iter().any(|read| {
                        read.built_ins
                            .known()
                            .is_some_and(|built| built != built_ins)
                    });
                    render.built_ins = if contradicted {
                        Known::Unknown
                    } else {
                        Known::Known(built_ins.clone())
                    };
                }
                render
            }
        };
        let (render, runner_render, server_functions, outside) = (
            // In a workspace, `render` is what every module outside its apps is checked under.
            stated(self.vite.is_some())(render),
            runner_render.map(stated(true)),
            server_functions.map(|(directory, render)| (directory, stated(true)(render))),
            outside.map(|(directory, render)| (directory, stated(false)(render))),
        );
        // The analysis reads the marker and built-ins the configuration states, else the ones
        // the Vite config attests (its app's modules then check with the build's own; every
        // other module's are unattested, `solid_check`'s `attested`), else the compiler's.
        let vite = self
            .vite
            .as_ref()
            .map(|(_, compile)| &compile.render)
            .or_else(|| {
                // Every app of a workspace holds what all its configs agree on.
                self.workspace
                    .as_ref()
                    .and_then(|workspace| workspace.apps.first())
                    .map(|(_, compile)| &compile.render)
            });
        let static_marker = self
            .static_marker
            .clone()
            .or_else(|| vite.and_then(|render| render.static_marker.known().cloned()));
        let built_ins = self
            .built_ins
            .clone()
            .or_else(|| vite.and_then(|render| render.built_ins.known().cloned()));
        Checks {
            built_ins: built_ins.unwrap_or(defaults.built_ins),
            static_marker: static_marker.unwrap_or(defaults.static_marker),
            render,
            runner_render,
            server_functions,
            outside,
            jsx_packages: self.jsx_packages.clone(),
            drag_styles: self.drag_styles.clone(),
            workspace: workspace.map(|mut workspace| {
                for app in &mut workspace.apps {
                    app.render = stated(true)(app.render.clone());
                    app.server_functions = app.server_functions.take().map(stated(true));
                }
                workspace
            }),
            rules: solid_compile::check::RULES
                .iter()
                .filter_map(|check| {
                    let severity = self.severity(check.rule())?;
                    // self-closing-comp:begin
                    if check.rule() == "solid/self-closing-comp" {
                        let configured = self_closing_comp(self.options(check.rule()))
                            .or_else(|_| self_closing_comp(None))
                            .ok()?;
                        return Some(RuleSetting::new(configured, severity));
                    }
                    // self-closing-comp:end
                    // style-prop:begin
                    if check.rule() == "solid/style-prop" {
                        let configured = style_prop(self.options(check.rule()))
                            .unwrap_or(&solid_check::StyleProp::DEFAULT);
                        return Some(RuleSetting::new(configured, severity));
                    }
                    // style-prop:end
                    Some(RuleSetting::new(*check, severity))
                })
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
            // The host's to say (`solid-check`, the language server: a type layer linked).
            answers_types: false,
        }
    }
}

// self-closing-comp:begin
/// `solid/self-closing-comp` under its options object (`component`, `html`: the plugin's),
/// the defaults without one.
fn self_closing_comp(
    options: Option<&Value>,
) -> Result<&'static solid_check::SelfClosingComp, String> {
    let field = |key: &str| -> Result<Option<&str>, String> {
        match options.and_then(|options| options.get(key)) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.as_str())),
            Some(other) => Err(format!("`{key}` must be a string, not {other}")),
        }
    };
    solid_check::SelfClosingComp::with_options(field("component")?, field("html")?)
}
// self-closing-comp:end

// style-prop:begin
/// `solid/style-prop` under its options object (`allowString`: the plugin's, a boolean), the
/// default (`false`) without one or without the key: an absent option never allows strings.
fn style_prop(options: Option<&Value>) -> Result<&'static solid_check::StyleProp, String> {
    match options.and_then(|options| options.get("allowString")) {
        None => Ok(solid_check::StyleProp::with_options(None)),
        Some(Value::Bool(allow)) => Ok(solid_check::StyleProp::with_options(Some(*allow))),
        Some(other) => Err(format!("`allowString` must be a boolean, not {other}")),
    }
}
// style-prop:end

/// `--list-rules`: every plugin rule and every shipped one, with its level in each preset and
/// what it reports, or why it is not shipped.
pub fn list_rules() -> String {
    use std::fmt::Write;
    let mut ids: Vec<&str> = presets::PLUGIN_RULES.iter().map(|rule| rule.id).collect();
    for (id, _) in rule_ids() {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    let described = rule_ids();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:44} {:5} {:5} {:5} {:9} status",
        "rule", "rec", "ts", "v2", "v2-strict"
    );
    for id in ids {
        let level = |preset: Preset| preset.level(id).map_or("-", Level::name);
        let status = match described.iter().find(|(rule, _)| *rule == id) {
            Some((_, description)) => description.to_string(),
            None => match presets::plugin_rule(id) {
                Some(rule) => format!("not shipped: {}", rule.not_shipped),
                None => "not shipped".to_owned(),
            },
        };
        let _ = writeln!(
            out,
            "{id:44} {:5} {:5} {:5} {:9} {status}",
            level(Preset::Recommended),
            level(Preset::Typescript),
            level(Preset::V2),
            level(Preset::V2Strict),
        );
    }
    let _ = write!(
        out,
        "\nWith no `extends`, {} applies. A rule \"not shipped\" is accepted in the configuration and ignored.",
        Preset::DEFAULT.name()
    );
    out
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

    fn parse(text: &str) -> Result<Config, String> {
        Config::parse(text, Path::new("solid-check.json"))
    }

    #[test]
    fn reads_the_server_directive() {
        assert_eq!(
            parse("{}").unwrap().checks().server_directive(),
            Some("use server")
        );
        assert_eq!(
            parse(r#"{ "serverDirective": "use remote" }"#)
                .unwrap()
                .checks()
                .server_directive(),
            Some("use remote")
        );
        assert_eq!(
            parse(r#"{ "serverDirective": false }"#)
                .unwrap()
                .checks()
                .render
                .server_directive,
            Known::Known(None)
        );
        for bad in [
            r#"{ "serverDirective": true }"#,
            r#"{ "serverDirective": "" }"#,
            r#"{ "serverDirective": 1 }"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// Two configurations differing only in a rule's options are two checks: their equality
    /// and their `Debug` (the persistent cache's key) both tell them apart.
    #[test]
    fn a_rule_s_options_are_part_of_the_checks() {
        let checks = |html: &str| {
            parse(&format!(
                r#"{{ "rules": {{ "solid/self-closing-comp": ["warn", {{ "html": "{html}" }}] }} }}"#
            ))
            .unwrap()
            .checks()
        };
        let (all, none) = (checks("all"), checks("none"));
        assert_ne!(all, none);
        assert_ne!(format!("{all:?}"), format!("{none:?}"));
        assert_eq!(all, checks("all"));
        assert_eq!(format!("{all:?}"), format!("{:?}", checks("all")));
    }

    /// H1: the layers of the host render configuration: the command line's `--render` (and
    /// the language server's `render` setting) over the file's, both over what the Vite config
    /// proves, all over the defaults; a test runner's module and the server-function pass's
    /// modules under their own.
    #[test]
    fn the_render_layers() {
        use crate::builds::compile::Compile;
        use solid_semantic::host::RenderConfig;
        let render = RenderConfig {
            generate: Known::Known(OutputMode::Web),
            hydratable: Known::Known(true),
            server_render: Known::Known(true),
            ..RenderConfig::UNKNOWN
        };
        let vite = Compile {
            runner: Some(RenderConfig {
                hydratable: Known::Unknown,
                ..render.clone()
            }),
            render,
            server_functions: true,
        };
        let mut config = parse(r#"{ "render": { "hydratable": false } }"#).unwrap();
        config.vite = Some(("/app".to_owned(), vite.clone()));
        let checks = config.checks();
        // The file over the Vite config, and no default under it: an effect wrapper the
        // config leaves unknown (`effectWrapper: null`) stays unknown (B1).
        assert_eq!(checks.render.hydratable, Known::Known(false));
        assert_eq!(checks.render.generate, Known::Known(OutputMode::Web));
        assert_eq!(checks.render.server_render, Known::Known(true));
        assert_eq!(checks.render.effect_wrapper, Known::Unknown);
        assert_eq!(
            checks.render_of("/app/src/a.ts").effect_wrapper,
            Known::Unknown
        );
        assert_eq!(
            checks.render_of("/app/src/a.test.ts").effect_wrapper,
            Known::Unknown
        );
        // A module outside the app (B2: another workspace folder, `/app2` beside `/app`):
        // the file alone, nothing of the app's config, test module or not, and no default.
        for path in ["/app2/src/a.ts", "/app2/src/a.test.ts", "/other.ts"] {
            let outside = checks.render_of(path);
            assert_eq!(outside.hydratable, Known::Known(false), "{path}");
            assert_eq!(outside.generate, Known::Unknown, "{path}");
            assert_eq!(outside.server_render, Known::Unknown, "{path}");
            assert_eq!(outside.effect_wrapper, Known::Unknown, "{path}");
            assert_eq!(outside.server_directive, Known::Unknown, "{path}");
        }
        assert_eq!(
            checks.render_of("/app/lib/a.ts").generate,
            Known::Known(OutputMode::Web)
        );
        // With no Vite config read, no default stands in (research 2.10).
        assert_eq!(
            parse("{}").unwrap().checks().render.effect_wrapper,
            Known::Unknown
        );
        assert_eq!(checks.render.server_directive, Known::Unknown);
        // The server-function pass's modules, and no other.
        let directive = Known::Known(Some("use server".to_owned()));
        assert_eq!(
            checks.render_of("/app/src/a.ts").server_directive,
            directive
        );
        assert_eq!(
            checks.render_of("/app/lib/a.ts").server_directive,
            Known::Unknown
        );
        // A test runner's: Vitest compiles `hydratable: false` whatever `ssr` says, so only
        // what the file (or the `solid` object) says stands; no pass's directive.
        let runner = checks.render_of("/app/src/a.test.ts");
        assert_eq!(runner.hydratable, Known::Known(false));
        assert_eq!(runner.server_directive, Known::Unknown);
        let unset = Config {
            vite: Some(("/app".to_owned(), vite.clone())),
            ..Config::default()
        }
        .checks();
        assert_eq!(unset.render.hydratable, Known::Known(true));
        assert_eq!(
            unset.render_of("/app/src/a.test.ts").hydratable,
            Known::Unknown
        );
        // Where Vitest may read another config, nothing of the Vite config reaches a test
        // runner's module.
        let elsewhere = Config {
            vite: Some((
                "/app".to_owned(),
                Compile {
                    runner: None,
                    ..vite.clone()
                },
            )),
            ..Config::default()
        }
        .checks();
        assert_eq!(
            elsewhere.render_of("/app/src/a.test.ts").generate,
            Known::Unknown
        );
        assert_eq!(
            elsewhere.render_of("/app/src/a.ts").hydratable,
            Known::Known(true)
        );
        // A file's `serverDirective` wins over the pass's.
        let mut named = parse(r#"{ "serverDirective": false }"#).unwrap();
        named.vite = Some(("/app".to_owned(), vite));
        assert_eq!(
            named.checks().render_of("/app/src/a.ts").server_directive,
            Known::Known(None)
        );
        // `--render` over the file, field by field; `--server-directive` replaces it.
        let mut flags =
            parse(r#"{ "render": { "hydratable": false, "serverRender": true } }"#).unwrap();
        flags
            .set_render_flag(r#"{ "hydratable": true, "generate": "dom" }"#)
            .unwrap();
        flags.set_server_directive_flag("use remote").unwrap();
        let checks = flags.checks();
        assert_eq!(checks.render.hydratable, Known::Known(true));
        assert_eq!(checks.render.generate, Known::Known(OutputMode::Dom));
        assert_eq!(checks.render.server_render, Known::Known(true));
        assert_eq!(checks.server_directive(), Some("use remote"));
        flags.set_server_directive_flag("false").unwrap();
        assert_eq!(flags.checks().render.server_directive, Known::Known(None));
        assert!(flags.set_render_flag(r#"{ "hydratable": "yes" }"#).is_err());
        assert!(flags.set_render_flag("{").is_err());
        assert!(flags.set_server_directive_flag("").is_err());
        // With no Vite config read, nothing more than the file and the defaults.
        let plain = parse("{}").unwrap().checks();
        assert_eq!(plain.runner_render, None);
        assert_eq!(plain.server_functions, None);
        assert_eq!(plain.render.hydratable, Known::Unknown);
    }

    /// M13: the marker and built-ins a Vite config read whole attests are the analysis's own
    /// where the file states none, so the app's modules check with the build's; a module
    /// outside the app has no attestation (the `attested` gate); the file's win.
    #[test]
    fn the_vite_marker_is_the_analysis_s() {
        use crate::builds::compile::Compile;
        use solid_semantic::host::RenderConfig;
        let compile = Compile {
            render: RenderConfig {
                static_marker: Known::Known("@once".to_owned()),
                built_ins: Known::Known(vec!["For".to_owned()]),
                property_reads_kept: Known::Known(true),
                ..RenderConfig::UNKNOWN
            },
            runner: None,
            server_functions: false,
        };
        let mut config = parse("{}").unwrap();
        config.vite = Some(("/app".to_owned(), compile.clone()));
        let checks = config.checks();
        assert_eq!(checks.static_marker, "@once");
        assert_eq!(checks.built_ins, ["For"]);
        let inside = checks.render_of("/app/src/a.tsx");
        assert_eq!(inside.static_marker, Known::Known("@once".to_owned()));
        assert_eq!(inside.built_ins, Known::Known(vec!["For".to_owned()]));
        assert_eq!(inside.property_reads_kept, Known::Known(true));
        let outside = checks.render_of("/lib/b.tsx");
        assert_eq!(outside.static_marker, Known::Unknown);
        assert_eq!(outside.property_reads_kept, Known::Unknown);
        // The file's for the analysis; inside the app, one the Vite config contradicts is
        // unattested (the build compiles `@once`), one it agrees with attested.
        let mut stated = parse(r#"{ "staticMarker": "@static", "builtIns": ["Show"] }"#).unwrap();
        stated.vite = Some(("/app".to_owned(), compile.clone()));
        let checks = stated.checks();
        assert_eq!(checks.static_marker, "@static");
        let inside = checks.render_of("/app/src/a.tsx");
        assert_eq!(inside.static_marker, Known::Unknown);
        assert_eq!(inside.built_ins, Known::Unknown);
        let outside = checks.render_of("/lib/b.tsx");
        assert_eq!(outside.static_marker, Known::Known("@static".to_owned()));
        assert_eq!(outside.built_ins, Known::Known(vec!["Show".to_owned()]));
        let mut agreeing = parse(r#"{ "staticMarker": "@once", "builtIns": ["For"] }"#).unwrap();
        agreeing.vite = Some(("/app".to_owned(), compile.clone()));
        let checks = agreeing.checks();
        let inside = checks.render_of("/app/src/a.tsx");
        assert_eq!(inside.static_marker, Known::Known("@once".to_owned()));
        assert_eq!(inside.built_ins, Known::Known(vec!["For".to_owned()]));
        // A marker the Vite config leaves unknown: the compiler's default for the analysis,
        // unattested for the app (the gate).
        let mut unknown = parse("{}").unwrap();
        unknown.vite = Some((
            "/app".to_owned(),
            Compile {
                render: RenderConfig {
                    static_marker: Known::Unknown,
                    ..compile.render.clone()
                },
                ..compile
            },
        ));
        let checks = unknown.checks();
        assert_eq!(checks.static_marker, solid_compile::DEFAULT_STATIC_MARKER);
        assert_eq!(
            checks.render_of("/app/src/a.tsx").static_marker,
            Known::Unknown
        );
    }

    /// M13 (W5): a config at the root naming an option that may delete an unused property read
    /// makes `property_reads_kept` known `false`, everywhere, over what the reading proves.
    #[test]
    fn a_config_naming_an_optimizer_flag() {
        let base = std::env::temp_dir().join(format!("solid-config-reads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for (name, file, text, kept) in [
            (
                "plain",
                "vite.config.ts",
                "export default { plugins: [] };",
                Known::Unknown,
            ),
            (
                "flag",
                "vite.config.ts",
                "export default { build: { rollupOptions: { treeshake: { propertyReadSideEffects: false } } } };",
                Known::Known(false),
            ),
            (
                "spread",
                "vite.config.mjs",
                "const t = { propertyReadSideEffects: false };\nexport default { build: { rolldownOptions: { treeshake: { ...t } } } };",
                Known::Known(false),
            ),
            (
                "terser",
                "vite.config.js",
                "export default { build: { minify: 'terser', terserOptions: { compress: { pure_getters: true } } } };",
                Known::Known(false),
            ),
            (
                "preset",
                "vite.config.js",
                "export default { build: { rollupOptions: { treeshake: 'smallest' } } };",
                Known::Known(false),
            ),
            (
                "other name",
                "vite.prod.config.ts",
                "export default { build: { rollupOptions: { treeshake: { propertyReadSideEffects: false } } } };",
                Known::Known(false),
            ),
            (
                "vitest only",
                "vitest.config.ts",
                "export default { build: { rollupOptions: { treeshake: { propertyReadSideEffects: false } } } };",
                Known::Unknown,
            ),
        ] {
            let dir = base.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(file), text).unwrap();
            let mut config = parse("{}").unwrap();
            config.with_vite(&dir);
            let checks = config.checks();
            assert_eq!(checks.render.property_reads_kept, kept, "{name}");
            assert_eq!(
                checks
                    .render_of(&format!("{}/src/a.ts", dir.display()))
                    .property_reads_kept,
                kept,
                "{name}"
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn reads_the_render_section() {
        let render = |text: &str| parse(text).map(|config| config.checks().render);
        let defaults = render("{}").unwrap();
        assert_eq!(defaults.generate, Known::Unknown);
        assert_eq!(defaults.server_render, Known::Unknown);
        // The effect wrapper, the static marker and the built-ins are unknown until the
        // project says (the compiler's defaults are not the build's: research 2.10).
        assert_eq!(defaults.effect_wrapper, Known::Unknown);
        assert_eq!(defaults.static_marker, Known::Unknown);
        assert_eq!(defaults.built_ins, Known::Unknown);
        let stated = parse(r#"{ "staticMarker": "@once", "builtIns": ["For"] }"#)
            .unwrap()
            .checks();
        assert_eq!(stated.static_marker, "@once");
        assert_eq!(
            stated.render.static_marker,
            Known::Known("@once".to_owned())
        );
        assert_eq!(
            stated.render.built_ins,
            Known::Known(vec!["For".to_owned()])
        );
        let off = render(r#"{ "render": { "effectWrapper": false } }"#).unwrap();
        assert_eq!(off.effect_wrapper, Known::Known(false));
        assert!(render(r#"{ "render": { "effectWrapper": "effect" } }"#).is_err());
        let set = render(
            r#"{ "render": { "generate": "ssr", "hydratable": true, "serverRender": true,
                "serverRuntime": "workerd", "dev": false, "aliases": { "~": "./src" } } }"#,
        )
        .unwrap();
        assert_eq!(set.generate, Known::Known(OutputMode::Ssr));
        assert_eq!(set.hydratable, Known::Known(true));
        assert_eq!(set.server_render, Known::Known(true));
        assert_eq!(set.server_runtime, Known::Known("workerd".to_owned()));
        assert_eq!(set.dev, Known::Known(false));
        assert_eq!(set.server_installs_dom, Known::Unknown);
        let attested = render(r#"{ "render": { "serverInstallsDom": false } }"#).unwrap();
        assert_eq!(attested.server_installs_dom, Known::Known(false));
        assert!(render(r#"{ "render": { "serverInstallsDom": "no" } }"#).is_err());
        assert_eq!(
            set.aliases,
            Known::Known(vec![Alias::Text {
                find: "~".to_owned(),
                replacement: "./src".to_owned()
            }])
        );
        // The first alias that matches applies: the written order is kept whatever the
        // feature graph (rev2-pr38: `{"@/first", "@"}` came back reversed without
        // `preserve_order`, which this crate now enables itself).
        let order =
            render(r#"{ "render": { "aliases": { "@/first": "/first", "@": "/second" } } }"#)
                .unwrap()
                .aliases;
        let finds: Vec<&str> = order
            .known()
            .into_iter()
            .flatten()
            .filter_map(|alias| match alias {
                Alias::Text { find, .. } => Some(find.as_str()),
                Alias::Regex { .. } | Alias::Opaque | Alias::OpaqueSolidAsk => None,
            })
            .collect();
        assert_eq!(finds, ["@/first", "@"]);
        assert_eq!(
            render(r#"{ "render": { "generate": { "dynamic": ["div"] } } }"#)
                .unwrap()
                .generate,
            Known::Known(OutputMode::Dynamic(vec!["div".to_owned()]))
        );
        for bad in [
            r#"{ "render": { "generate": "html" } }"#,
            r#"{ "render": { "serverRender": "yes" } }"#,
            r#"{ "render": { "nope": 1 } }"#,
            r#"{ "render": [] }"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    fn levels(config: &Config) -> BTreeMap<&'static str, Level> {
        config.levels().into_iter().collect()
    }

    #[test]
    fn defaults_to_v2_strict() {
        let config = Config::default();
        assert_eq!(config.presets(), [Preset::V2Strict]);
        assert_eq!(config.level("solid/no-destructure"), Level::Error);
        assert_eq!(config.level("solid/prefer-for"), Level::Error);
        assert_eq!(config.level("solid/no-react-specific-props"), Level::Error);
        assert_eq!(config.level("solid/no-accessor-as-prop"), Level::Error);
        assert_eq!(config.level("solid/reactivity"), Level::Warn);
        assert_eq!(config.level("solid/components-return-once"), Level::Warn);
        // Every shipped rule is on by default.
        for (id, level) in config.levels() {
            assert_ne!(level, Level::Off, "{id}");
        }
        assert_eq!(levels(&parse("{}").unwrap()), levels(&config));
        let checks = config.checks();
        assert_eq!(checks.rules.len(), solid_compile::check::RULES.len());
        assert_eq!(checks.project_rules.len(), ProjectRule::ALL.len());
    }

    #[test]
    fn reads_every_level_form() {
        let config = parse(
            r#"{ "rules": {
                "solid/prefer-for": 0, "solid/reactivity": 2, "solid/no-destructure": "warn",
                "solid/components-return-once": ["off"], "solid/no-react-specific-props": [1],
                "solid/no-accessor-as-prop": "warning"
            } }"#,
        )
        .unwrap();
        assert_eq!(config.level("solid/prefer-for"), Level::Off);
        assert_eq!(config.level("solid/reactivity"), Level::Error);
        assert_eq!(config.level("solid/no-destructure"), Level::Warn);
        assert_eq!(config.level("solid/components-return-once"), Level::Off);
        assert_eq!(config.level("solid/no-react-specific-props"), Level::Warn);
        assert_eq!(config.level("solid/no-accessor-as-prop"), Level::Warn);
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        // A number is its value, not its spelling: the file's `1.0` is a JavaScript caller's `1`.
        let config = parse(
            r#"{ "rules": {
                "solid/prefer-for": 0.0, "solid/reactivity": 2e0, "solid/no-destructure": 1.0,
                "solid/components-return-once": [1e0], "solid/no-accessor-as-prop": -0.0
            } }"#,
        )
        .unwrap();
        assert_eq!(config.level("solid/prefer-for"), Level::Off);
        assert_eq!(config.level("solid/reactivity"), Level::Error);
        assert_eq!(config.level("solid/no-destructure"), Level::Warn);
        assert_eq!(config.level("solid/components-return-once"), Level::Warn);
        assert_eq!(config.level("solid/no-accessor-as-prop"), Level::Off);
        for bad in [
            r#"{ "rules": { "solid/prefer-for": 3 } }"#,
            r#"{ "rules": { "solid/prefer-for": 1.5 } }"#,
            r#"{ "rules": { "solid/prefer-for": 0.5 } }"#,
            r#"{ "rules": { "solid/prefer-for": 2.0000001 } }"#,
            r#"{ "rules": { "solid/prefer-for": -1 } }"#,
            r#"{ "rules": { "solid/prefer-for": 1e-1 } }"#,
            r#"{ "rules": { "solid/prefer-for": "loud" } }"#,
            r#"{ "rules": { "solid/prefer-for": true } }"#,
            r#"{ "rules": { "solid/prefer-for": [] } }"#,
            r#"{ "rules": [] }"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn presets_and_later_wins() {
        let recommended = parse(r#"{ "extends": "solid/recommended" }"#).unwrap();
        assert_eq!(
            recommended.level("solid/no-react-specific-props"),
            Level::Warn
        );
        // Not in `recommended`: off.
        assert_eq!(recommended.level("solid/no-accessor-as-prop"), Level::Off);
        let v2 = parse(r#"{ "extends": ["solid/recommended", "solid/v2"] }"#).unwrap();
        assert_eq!(v2.level("solid/no-react-specific-props"), Level::Error);
        assert_eq!(v2.level("solid/no-accessor-as-prop"), Level::Error);
        let back = parse(r#"{ "extends": ["solid/v2", "solid/recommended"] }"#).unwrap();
        assert_eq!(back.level("solid/no-react-specific-props"), Level::Warn);
        // Kept from `v2`: `recommended` does not name it.
        assert_eq!(back.level("solid/no-accessor-as-prop"), Level::Error);
        let typescript = parse(r#"{ "extends": "solid/typescript" }"#).unwrap();
        assert_eq!(typescript.level("solid/no-unknown-namespaces"), Level::Off);
        // `rules` wins over the presets, wherever it is written.
        let over =
            parse(r#"{ "rules": { "solid/prefer-for": "warn" }, "extends": "solid/v2" }"#).unwrap();
        assert_eq!(over.level("solid/prefer-for"), Level::Warn);
        let none = parse(r#"{ "extends": [] }"#).unwrap();
        assert!(none.checks().rules.is_empty() && none.checks().project_rules.is_empty());
        for bad in [
            r#"{ "extends": "solid/strict" }"#,
            r#"{ "extends": 1 }"#,
            r#"{ "extends": ["solid/v2", 2] }"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            parse(r#"{ "extends": "plugin:solid/v2" }"#)
                .unwrap()
                .presets(),
            [Preset::V2]
        );
    }

    #[test]
    fn plugin_rules_not_shipped_are_accepted_and_ignored() {
        let config = parse(
            r#"{ "rules": { "solid/jsx-no-undef": ["error", { "typescriptEnabled": true }], "solid/jsx-uses-vars": 2 } }"#,
        )
        .unwrap();
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        assert_eq!(levels(&config), levels(&Config::default()));
        assert!(!is_shipped("solid/jsx-no-undef"));
        let error = parse(r#"{ "rules": { "solid/nope": "warn" } }"#).unwrap_err();
        assert!(error.contains("unknown rule `solid/nope`"), "{error}");
        assert!(parse(r#"{ "rules": { "no-unused-vars": "warn" } }"#).is_err());
    }

    #[test]
    fn options_the_rules_do_not_read_are_warnings() {
        let config = parse(
            r#"{ "rules": {
                "solid/reactivity": ["warn", { "customReactiveFunctions": ["useThing"], "nope": 1 }],
                "solid/prefer-for": ["error", 1],
                "solid/no-destructure": ["error", {}, {}]
            } }"#,
        )
        .unwrap();
        assert_eq!(config.level("solid/reactivity"), Level::Warn);
        assert_eq!(
            config.options("solid/reactivity"),
            Some(&serde_json::json!({ "customReactiveFunctions": ["useThing"], "nope": 1 }))
        );
        let warnings = config.warnings.join("\n");
        assert_eq!(config.warnings.len(), 4, "{warnings}");
        assert!(
            warnings
                .contains("`solid/reactivity` option `customReactiveFunctions` is not supported")
        );
        assert!(warnings.contains("`solid/reactivity` has no option `nope`"));
        assert!(warnings.contains("options of `solid/prefer-for` must be an object"));
        assert!(warnings.contains("`solid/no-destructure` takes one options object"));
        assert!(
            config
                .warnings
                .iter()
                .all(|warning| warning.starts_with("solid-check.json: "))
        );
        // A level alone keeps the rule's options.
        let mut config = config;
        config.set_rule("solid/reactivity", Level::Error).unwrap();
        assert!(config.options("solid/reactivity").is_some());
    }

    // self-closing-comp:begin
    /// `solid/self-closing-comp`'s options reach the rule; an invalid one is a warning and
    /// the defaults run.
    #[test]
    fn self_closing_comp_options() {
        use solid_check::SelfClosingComp;
        // The instance `checks()` runs, and the one `with_options` gives.
        let runs = |config: &Config, component: Option<&str>, html: Option<&str>| {
            let checks = config.checks();
            let setting = checks
                .rules
                .iter()
                .find(|setting| setting.check.rule() == "solid/self-closing-comp")
                .unwrap();
            let expected = SelfClosingComp::with_options(component, html).unwrap();
            std::ptr::addr_eq(setting.check, expected)
        };
        let config = parse(
            r#"{ "rules": { "solid/self-closing-comp": ["warn", { "component": "none", "html": "void" }] } }"#,
        )
        .unwrap();
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        assert!(runs(&config, Some("none"), Some("void")));
        let config =
            parse(r#"{ "rules": { "solid/self-closing-comp": ["warn", { "html": "some" }] } }"#)
                .unwrap();
        assert_eq!(config.warnings.len(), 1, "{:?}", config.warnings);
        assert!(
            config.warnings[0].contains("`html` is"),
            "{:?}",
            config.warnings
        );
        assert!(runs(&config, None, None));
        let config = parse(r#"{ "rules": { "solid/self-closing-comp": "warn" } }"#).unwrap();
        assert!(runs(&config, None, None));
    }

    /// A language-server entry with only a level keeps the file's options, as `--rule` does
    /// (and as ESLint keeps them on a severity-only override); one with options replaces them.
    #[test]
    fn a_level_only_overlay_keeps_the_options() {
        let file = r#"{ "rules": { "solid/self-closing-comp": ["warn", { "html": "void" }] } }"#;
        let void = serde_json::json!({ "html": "void" });
        let overlaid = |entry: serde_json::Value| {
            let mut config = parse(file).unwrap();
            let mut settings = Config::default();
            settings
                .set_rules_json(
                    &serde_json::json!({ "solid/self-closing-comp": entry }),
                    "solid.rules",
                )
                .unwrap();
            config.overlay(settings);
            config
        };
        let config = overlaid(serde_json::json!("error"));
        assert_eq!(config.level("solid/self-closing-comp"), Level::Error);
        assert_eq!(config.options("solid/self-closing-comp"), Some(&void));
        let mut flagged = parse(file).unwrap();
        flagged
            .set_rule_flag("solid/self-closing-comp=error")
            .unwrap();
        assert_eq!(
            flagged.options("solid/self-closing-comp"),
            config.options("solid/self-closing-comp")
        );
        let config = overlaid(serde_json::json!(["error", { "html": "none" }]));
        assert_eq!(
            config.options("solid/self-closing-comp"),
            Some(&serde_json::json!({ "html": "none" }))
        );
    }
    // self-closing-comp:end

    // style-prop:begin
    /// `solid/style-prop`'s `allowString` reaches the rule; absent is `false`; an invalid value
    /// is a warning and the default runs; `styleProps` stays unsupported, with its reason.
    #[test]
    fn style_prop_options() {
        use solid_check::StyleProp;
        let runs = |config: &Config| -> bool {
            let checks = config.checks();
            let setting = checks
                .rules
                .iter()
                .find(|setting| setting.check.rule() == "solid/style-prop")
                .unwrap();
            assert!(
                std::ptr::addr_eq(setting.check, StyleProp::with_options(Some(true)))
                    || std::ptr::addr_eq(setting.check, &StyleProp::DEFAULT)
            );
            setting.check.options() == "allowString: true"
        };
        let config =
            parse(r#"{ "rules": { "solid/style-prop": ["warn", { "allowString": true }] } }"#)
                .unwrap();
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        assert!(runs(&config));
        let config =
            parse(r#"{ "rules": { "solid/style-prop": ["warn", { "allowString": false }] } }"#)
                .unwrap();
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        assert!(!runs(&config));
        // Absent: the default, never `true`.
        for file in [
            r#"{ "rules": { "solid/style-prop": "warn" } }"#,
            r#"{ "rules": { "solid/style-prop": ["warn", {}] } }"#,
        ] {
            let config = parse(file).unwrap();
            assert!(config.warnings.is_empty(), "{:?}", config.warnings);
            assert!(!runs(&config), "{file}");
        }
        for value in [r#""true""#, "1", "null"] {
            let config = parse(&format!(
                r#"{{ "rules": {{ "solid/style-prop": ["warn", {{ "allowString": {value} }}] }} }}"#
            ))
            .unwrap();
            assert_eq!(config.warnings.len(), 1, "{:?}", config.warnings);
            assert!(
                config.warnings[0].contains("`allowString` must be a boolean"),
                "{:?}",
                config.warnings
            );
            assert!(!runs(&config), "{value}");
        }
        let config = parse(
            r#"{ "rules": { "solid/style-prop": ["warn", { "styleProps": ["css"], "allowString": true }] } }"#,
        )
        .unwrap();
        assert_eq!(config.warnings.len(), 1, "{:?}", config.warnings);
        assert!(
            config.warnings[0].contains("option `styleProps` is not supported by solid-check (")
                && config.warnings[0].contains("camelCase"),
            "{:?}",
            config.warnings
        );
        assert!(runs(&config));
    }
    // style-prop:end

    #[test]
    fn flags_and_overlays() {
        let mut config =
            parse(r#"{ "extends": "solid/recommended", "rules": { "solid/reactivity": "off" } }"#)
                .unwrap();
        config.set_rule_flag("solid/prefer-for=1").unwrap();
        assert_eq!(config.level("solid/prefer-for"), Level::Warn);
        assert!(config.set_rule_flag("solid/prefer-for=3").is_err());
        assert!(config.set_rule_flag("solid/nope=off").is_err());
        let mut settings = Config::default();
        settings
            .set_extends_json(&serde_json::json!("solid/v2"))
            .unwrap();
        settings
            .set_rules_json(
                &serde_json::json!({ "solid/no-destructure": 1 }),
                "solid.rules",
            )
            .unwrap();
        config.overlay(settings);
        assert_eq!(config.presets(), [Preset::V2]);
        assert_eq!(config.level("solid/no-destructure"), Level::Warn);
        // The file's rules stay under the settings' presets.
        assert_eq!(config.level("solid/reactivity"), Level::Off);
        assert_eq!(config.level("solid/no-accessor-as-prop"), Level::Error);
    }

    #[test]
    fn rules_alone_as_the_compiler_takes_them() {
        let preset = Config::from_rules_json(r#""solid/recommended""#).unwrap();
        assert_eq!(preset.presets(), [Preset::Recommended]);
        let presets = Config::from_rules_json(r#"["solid/recommended", "solid/v2"]"#).unwrap();
        assert_eq!(presets.presets(), [Preset::Recommended, Preset::V2]);
        let object =
            Config::from_rules_json(r#"{ "rules": { "solid/prefer-for": "off" } }"#).unwrap();
        assert_eq!(object.presets(), [Preset::V2Strict]);
        assert_eq!(object.level("solid/prefer-for"), Level::Off);
        // A map of levels runs only what it turns on, as before presets.
        let map = Config::from_rules_json(r#"{ "solid/prefer-for": "error" }"#).unwrap();
        let on: Vec<_> = map
            .levels()
            .into_iter()
            .filter(|(_, level)| *level != Level::Off)
            .collect();
        assert_eq!(on, [("solid/prefer-for", Level::Error)]);
        assert!(
            Config::from_rules_json("{}")
                .unwrap()
                .checks()
                .rules
                .is_empty()
        );
        for bad in [
            "1",
            "true",
            r#""solid/nope""#,
            r#"{ "solid/nope": "warn" }"#,
            "{",
        ] {
            assert!(Config::from_rules_json(bad).is_err(), "{bad}");
        }
        let capped = Config {
            errors_as_warnings: true,
            ..Config::default()
        };
        assert!(
            capped
                .levels()
                .iter()
                .all(|(_, level)| *level == Level::Warn)
        );
    }

    #[test]
    fn lists_plugin_rules_and_why_they_are_not_shipped() {
        let list = list_rules();
        for rule in presets::PLUGIN_RULES.iter() {
            assert!(list.contains(rule.id), "{}", rule.id);
        }
        let line = |id: &str| {
            list.lines()
                .find(|line| line.split_whitespace().next() == Some(id))
                .unwrap()
                .to_owned()
        };
        assert!(line("solid/jsx-no-undef").contains("not shipped: TypeScript duplicate"));
        assert!(line("solid/jsx-uses-vars").contains("not shipped: ESLint helper"));
        assert!(line("solid/prefer-classlist").contains("not shipped: obsolete"));
        assert!(
            line("solid/prefer-onSettled-for-side-effects")
                .contains("not shipped: not exact from the facts")
        );
        assert!(!line("solid/prefer-for").contains("not shipped"));
        let prefer_for: Vec<_> = line("solid/prefer-for")
            .split_whitespace()
            .take(5)
            .map(str::to_owned)
            .collect();
        assert_eq!(
            prefer_for,
            ["solid/prefer-for", "error", "error", "error", "error"]
        );
    }
}
