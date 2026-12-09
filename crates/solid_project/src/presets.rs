//! eslint-plugin-solid's presets (0.20.1, `configs`), level for level, and every rule id the
//! plugin defines (docs/lint-design.md, "Rule map").
//!
//! A registered rule declares its own levels (`solid_check::RuleMeta::presets` in its module,
//! [`ProjectRule::presets`] for a cross-module rule), and the presets read them from there: a
//! new rule edits nothing here. [`PLUGIN_RULES`] is the plugin's own table, every plugin rule
//! shipped here or not: the levels of a rule not registered, the option names its schema
//! accepts, and [`NotShipped`] (why it is not run). A registered plugin rule's levels must equal
//! the plugin's (`registered_levels_match_the_plugin`).

use crate::config::Level;
use crate::rules::ProjectRule;

/// A preset: `"extends": "solid/v2-strict"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    /// `solid/recommended`: the plugin's Solid 1.x rules.
    Recommended,
    /// `solid/typescript`: `recommended` for TypeScript projects.
    Typescript,
    /// `solid/v2`: `recommended` plus the Solid 2 rules (the official templates' config).
    V2,
    /// `solid/v2-strict`: `v2` plus the opinionated rules. The default.
    V2Strict,
}

impl Preset {
    pub const ALL: [Preset; 4] = [
        Preset::Recommended,
        Preset::Typescript,
        Preset::V2,
        Preset::V2Strict,
    ];

    /// The default with no `extends`.
    pub const DEFAULT: Preset = Preset::V2Strict;

    pub fn name(self) -> &'static str {
        match self {
            Preset::Recommended => "solid/recommended",
            Preset::Typescript => "solid/typescript",
            Preset::V2 => "solid/v2",
            Preset::V2Strict => "solid/v2-strict",
        }
    }

    /// `"solid/v2-strict"` (also as ESLint's legacy `"plugin:solid/v2-strict"`).
    pub fn parse(name: &str) -> Result<Preset, String> {
        let bare = name.strip_prefix("plugin:").unwrap_or(name);
        Preset::ALL
            .into_iter()
            .find(|preset| preset.name() == bare)
            .ok_or_else(|| {
                format!(
                    "unknown preset `{name}` (expected {})",
                    Preset::ALL.map(Preset::name).join(", ")
                )
            })
    }

    /// The preset's level for a rule; `None` when the preset does not name it (off). A
    /// registered rule's levels are its own metadata ([`registered_presets`]); a plugin rule
    /// not registered here keeps the plugin's ([`PLUGIN_RULES`]).
    pub fn level(self, rule: &str) -> Option<Level> {
        let presets = registered_presets(rule).or_else(|| {
            let entry = plugin_rule(rule)?;
            Some(solid_check::Presets {
                recommended: entry.recommended,
                typescript: entry.typescript,
                v2: entry.v2,
                v2_strict: entry.v2_strict,
            })
        })?;
        let level = match self {
            Preset::Recommended => presets.recommended,
            Preset::Typescript => presets.typescript,
            Preset::V2 => presets.v2,
            Preset::V2Strict => presets.v2_strict,
        };
        level.map(|level| match level {
            0 => Level::Off,
            1 => Level::Warn,
            _ => Level::Error,
        })
    }
}

/// A registered rule's own preset levels: a check's [`solid_check::RuleMeta`], or a
/// cross-module rule's [`ProjectRule::presets`].
pub fn registered_presets(rule: &str) -> Option<solid_check::Presets> {
    solid_check::registered(rule)
        .map(|meta| meta.presets)
        .or_else(|| ProjectRule::from_id(rule).map(ProjectRule::presets))
}

/// Why a plugin rule is not run (when no rule is registered under its id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotShipped {
    /// TypeScript reports it already (solid-check never duplicates a TypeScript check).
    TypeScript(&'static str),
    /// An ESLint scope helper, with no diagnostic of its own.
    EslintHelper,
    /// Advice that no longer applies to Solid 2.
    Obsolete,
    /// Not implemented yet.
    Future(&'static str),
    /// A heuristic no fact decides: what it reports is not wrong by anything the module says.
    Inexact(&'static str),
}

impl std::fmt::Display for NotShipped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotShipped::TypeScript(detail) => write!(f, "TypeScript duplicate ({detail})"),
            NotShipped::EslintHelper => f.write_str("ESLint helper"),
            NotShipped::Obsolete => f.write_str("obsolete in Solid 2"),
            NotShipped::Future(detail) => write!(f, "future ({detail})"),
            NotShipped::Inexact(detail) => write!(f, "not exact from the facts ({detail})"),
        }
    }
}

/// One plugin rule: its levels per preset (`None`: not in the preset; `0`/`1`/`2`), the option
/// names the plugin's schema accepts, and why solid-check does not ship it when it does not.
#[derive(Debug)]
pub struct PluginRule {
    pub id: &'static str,
    pub recommended: Option<u8>,
    pub typescript: Option<u8>,
    pub v2: Option<u8>,
    pub v2_strict: Option<u8>,
    /// The option names of the plugin's schema (one options object per rule).
    pub plugin_options: &'static [&'static str],
    /// Why it is not run when no rule is registered under the id.
    pub not_shipped: NotShipped,
}

const fn rule(
    id: &'static str,
    levels: [Option<u8>; 4],
    plugin_options: &'static [&'static str],
    not_shipped: NotShipped,
) -> PluginRule {
    PluginRule {
        id,
        recommended: levels[0],
        typescript: levels[1],
        v2: levels[2],
        v2_strict: levels[3],
        plugin_options,
        not_shipped,
    }
}

const fn all(level: u8) -> [Option<u8>; 4] {
    [Some(level); 4]
}

/// Only in `v2` and `v2-strict`.
const fn v2(v2: u8, strict: u8) -> [Option<u8>; 4] {
    [None, None, Some(v2), Some(strict)]
}

/// Only in `v2-strict`.
const fn strict(level: u8) -> [Option<u8>; 4] {
    [None, None, None, Some(level)]
}

/// In `recommended` and `typescript` at one level, in `v2`/`v2-strict` at another.
const fn split(v1: u8, v2: u8) -> [Option<u8>; 4] {
    [Some(v1), Some(v1), Some(v2), Some(v2)]
}

use NotShipped::{EslintHelper, Future, Inexact, Obsolete, TypeScript};

/// Every eslint-plugin-solid 0.20.1 rule, in id order, levels as its `configs` set them
/// (`[recommended, typescript, v2, v2-strict]`).
pub static PLUGIN_RULES: [PluginRule; 38] = [
    rule(
        "solid/action-yield-after-await",
        [None; 4],
        &[],
        Future("in no preset"),
    ),
    rule(
        "solid/components-return-once",
        all(1),
        &[],
        Future("components"),
    ),
    rule(
        "solid/event-handlers",
        split(1, 2),
        &["ignoreCase", "warnOnSpread"],
        Future("Solid 2 correctness"),
    ),
    rule("solid/imports", all(1), &[], Future("style")),
    rule(
        "solid/jsx-no-duplicate-props",
        all(2),
        &["ignoreCase"],
        TypeScript("TS17001"),
    ),
    rule("solid/jsx-no-script-url", all(2), &[], Future("security")),
    rule(
        "solid/jsx-no-undef",
        all(2),
        &["allowGlobals", "autoImport", "typescriptEnabled"],
        TypeScript("TS2304"),
    ),
    rule("solid/jsx-uses-vars", all(2), &[], EslintHelper),
    rule(
        "solid/no-accessor-as-prop",
        v2(2, 2),
        &[],
        Future("correctness"),
    ),
    rule(
        "solid/no-array-handlers",
        all(0),
        &[],
        Future("off in every preset"),
    ),
    rule(
        "solid/no-boolean-enumerated-attribute",
        v2(2, 2),
        &[],
        Future("correctness"),
    ),
    rule(
        "solid/no-browser-globals-in-server-function",
        v2(2, 2),
        &[],
        Future("server functions"),
    ),
    rule("solid/no-destructure", all(2), &[], Future("components")),
    rule(
        "solid/no-innerhtml",
        all(2),
        &["allowStatic"],
        Future("security"),
    ),
    rule(
        "solid/no-invalid-server-capture",
        v2(2, 2),
        &[],
        Future("server functions"),
    ),
    rule(
        "solid/no-module-scope-reactive-primitive",
        strict(2),
        &[],
        Future("SSR correctness"),
    ),
    rule(
        "solid/no-proxy-apis",
        all(0),
        &[],
        Future("off in every preset"),
    ),
    rule(
        "solid/no-react-deps",
        [Some(1), Some(1), Some(0), Some(0)],
        &[],
        Obsolete,
    ),
    rule(
        "solid/no-react-specific-props",
        split(1, 2),
        &[],
        Future("correctness"),
    ),
    rule(
        "solid/no-restated-default-options",
        strict(2),
        &[],
        Future("style"),
    ),
    rule(
        "solid/no-single-arg-create-effect",
        v2(2, 2),
        &[],
        Future("correctness"),
    ),
    rule(
        "solid/no-store-mutation-outside-setter",
        v2(2, 2),
        &[],
        Future("correctness"),
    ),
    // no-unassigned-vars:begin
    rule(
        "solid/no-unassigned-vars",
        all(2),
        &[],
        Future("correctness"),
    ),
    // no-unassigned-vars:end
    rule(
        "solid/no-unknown-namespaces",
        [Some(2), Some(0), Some(2), Some(2)],
        &["allowedNamespaces"],
        TypeScript(
            "TS2322 on undeclared names; removed prefixes: the build's solid/removed-attribute",
        ),
    ),
    rule(
        "solid/no-unused-signal",
        v2(1, 2),
        &[],
        Future("correctness"),
    ),
    rule(
        "solid/no-write-in-pure-computation",
        v2(2, 2),
        &[],
        Future("correctness"),
    ),
    rule(
        "solid/prefer-classlist",
        [Some(0), Some(0), Some(0), Some(0)],
        &["classnames"],
        Obsolete,
    ),
    rule("solid/prefer-for", all(2), &[], Future("components")),
    rule(
        "solid/prefer-onSettled-for-side-effects",
        strict(1),
        &[],
        Inexact(
            "whether setup code runs on a server is build configuration; docs/rules/prefer-onSettled-for-side-effects.md",
        ),
    ),
    rule(
        "solid/prefer-show",
        all(0),
        &[],
        Future("off in every preset"),
    ),
    rule(
        "solid/prefer-structured-class",
        v2(1, 2),
        &[],
        Future("style"),
    ),
    rule(
        "solid/reactivity",
        all(1),
        &["customReactiveFunctions"],
        Future("correctness"),
    ),
    rule(
        "solid/removed-api",
        v2(2, 2),
        &[],
        Future("Solid 2 migration"),
    ),
    rule(
        "solid/require-async-server-function",
        v2(2, 2),
        &[],
        Future("server functions"),
    ),
    rule(
        "solid/self-closing-comp",
        all(1),
        &["component", "html"],
        Future("style"),
    ),
    rule(
        "solid/style-prop",
        all(1),
        &["styleProps", "allowString"],
        Future("style"),
    ),
    rule(
        "solid/valid-use-server",
        v2(2, 2),
        &["clientWrappers"],
        Future("server functions"),
    ),
    rule(
        "solid/validate-jsx-nesting",
        all(2),
        &[],
        Future("the compiler's template validation, not yet under this id"),
    ),
];

/// The plugin rule with id `id`.
pub fn plugin_rule(id: &str) -> Option<&'static PluginRule> {
    PLUGIN_RULES.iter().find(|rule| rule.id == id)
}

/// The option names solid-check's rule `id` reads (a subset of the plugin's), from its
/// registration ([`solid_check::RuleMeta::options`]); the plugin's other options are accepted
/// and reported as unsupported.
pub fn supported_options(id: &str) -> &'static [&'static str] {
    solid_check::registered(id).map_or(&[], |meta| meta.options)
}

/// Why solid-check does not read a plugin option, where that is a decision (not yet done).
pub fn unsupported_reason(id: &str, option: &str) -> Option<&'static str> {
    match (id, option) {
        ("solid/style-prop", "styleProps") => Some(
            "a native element's `style` is always checked: a camelCase key there writes no declaration in Solid 2",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_id_order_without_duplicates() {
        for pair in PLUGIN_RULES.windows(2) {
            assert!(pair[0].id < pair[1].id, "{} / {}", pair[0].id, pair[1].id);
        }
    }

    /// The plugin's configs, as eslint-plugin-solid 0.20.1 writes them (`src/configs`).
    #[test]
    fn levels_match_the_plugin() {
        let recommended: &[(&str, u8)] = &[
            ("jsx-no-duplicate-props", 2),
            ("jsx-no-undef", 2),
            ("jsx-uses-vars", 2),
            ("no-unassigned-vars", 2),
            ("no-unknown-namespaces", 2),
            ("validate-jsx-nesting", 2),
            ("no-innerhtml", 2),
            ("jsx-no-script-url", 2),
            ("components-return-once", 1),
            ("no-destructure", 2),
            ("prefer-for", 2),
            ("reactivity", 1),
            ("event-handlers", 1),
            ("imports", 1),
            ("style-prop", 1),
            ("no-react-deps", 1),
            ("no-react-specific-props", 1),
            ("self-closing-comp", 1),
            ("no-array-handlers", 0),
            ("prefer-show", 0),
            ("no-proxy-apis", 0),
            ("prefer-classlist", 0),
        ];
        let typescript_over: &[(&str, u8)] = &[("jsx-no-undef", 2), ("no-unknown-namespaces", 0)];
        let v2_over: &[(&str, u8)] = &[
            ("removed-api", 2),
            ("no-single-arg-create-effect", 2),
            ("no-store-mutation-outside-setter", 2),
            ("no-write-in-pure-computation", 2),
            ("no-unused-signal", 1),
            ("no-accessor-as-prop", 2),
            ("no-boolean-enumerated-attribute", 2),
            ("prefer-structured-class", 1),
            ("event-handlers", 2),
            ("no-react-specific-props", 2),
            ("valid-use-server", 2),
            ("require-async-server-function", 2),
            ("no-invalid-server-capture", 2),
            ("no-browser-globals-in-server-function", 2),
            ("no-react-deps", 0),
            ("prefer-classlist", 0),
        ];
        let strict_over: &[(&str, u8)] = &[
            ("no-module-scope-reactive-primitive", 2),
            ("prefer-onSettled-for-side-effects", 1),
            ("no-restated-default-options", 2),
            ("prefer-structured-class", 2),
            ("no-unused-signal", 2),
        ];
        let layered = |layers: &[&[(&str, u8)]]| {
            let mut levels = std::collections::BTreeMap::new();
            for layer in layers {
                for (id, level) in *layer {
                    levels.insert(format!("solid/{id}"), *level);
                }
            }
            levels
        };
        let expected = [
            (Preset::Recommended, layered(&[recommended])),
            (Preset::Typescript, layered(&[recommended, typescript_over])),
            (Preset::V2, layered(&[recommended, v2_over])),
            (
                Preset::V2Strict,
                layered(&[recommended, v2_over, strict_over]),
            ),
        ];
        for (preset, levels) in expected {
            let table: std::collections::BTreeMap<String, u8> = PLUGIN_RULES
                .iter()
                .filter_map(|rule| {
                    let level = match preset {
                        Preset::Recommended => rule.recommended,
                        Preset::Typescript => rule.typescript,
                        Preset::V2 => rule.v2,
                        Preset::V2Strict => rule.v2_strict,
                    }?;
                    Some((rule.id.to_owned(), level))
                })
                .collect();
            assert_eq!(table, levels, "{}", preset.name());
        }
    }

    /// A registered plugin rule declares the plugin's own levels (its metadata is what runs).
    #[test]
    fn registered_levels_match_the_plugin() {
        for (id, _) in crate::config::rule_ids() {
            let (Some(own), Some(plugin)) = (registered_presets(id), plugin_rule(id)) else {
                continue;
            };
            assert_eq!(
                [own.recommended, own.typescript, own.v2, own.v2_strict],
                [
                    plugin.recommended,
                    plugin.typescript,
                    plugin.v2,
                    plugin.v2_strict
                ],
                "`{id}`: its RuleMeta's presets differ from eslint-plugin-solid 0.20.1's"
            );
        }
    }

    #[test]
    fn every_registered_rule_is_a_plugin_rule() {
        for (id, _) in crate::config::rule_ids() {
            assert!(
                plugin_rule(id).is_some(),
                "`{id}` is registered but not in PLUGIN_RULES: add it with its preset levels"
            );
        }
    }

    #[test]
    fn presets_parse_by_name() {
        for preset in Preset::ALL {
            assert_eq!(Preset::parse(preset.name()), Ok(preset));
        }
        assert_eq!(Preset::parse("plugin:solid/v2"), Ok(Preset::V2));
        assert!(Preset::parse("solid/strict").is_err());
        assert!(Preset::parse("v2-strict").is_err());
    }
}
