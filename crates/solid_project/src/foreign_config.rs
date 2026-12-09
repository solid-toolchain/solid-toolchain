//! What a build tool's configuration may do to the closed world of [`crate::foreign_props`]
//! (PR2 X1): add an import the module graph never sees (an auto-import plugin, a Babel plugin,
//! an `inject` option), or resolve a specifier by a pattern the project's resolver does not
//! read (a `RegExp` alias, Jest's `moduleNameMapper`). Either way an importer of the component
//! may be invisible, so the world is open whatever the module.
//!
//! Read as written, each config refuses the world unless every one of these holds:
//!
//! - every `plugins` array (at any depth) holds only calls of a plugin modelled as adding no
//!   import of a project module ([`MODELLED_PLUGINS`]), imported by name from its package and
//!   given plain data only;
//! - every `presets` array names only a modelled Babel preset ([`MODELLED_PRESETS`]);
//! - every `alias` is an object with static keys, or an array of objects whose `find` is a
//!   string;
//! - no key is `inject` or `moduleNameMapper`.
//!
//! Configs of tools whose `plugins` cannot touch a module's imports (linters, formatters, CSS
//! tools: [`INERT_PREFIXES`]) are not read: their text is watched as any config's.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpressionElement, Expression, ImportDeclarationSpecifier, ObjectExpression,
    ObjectPropertyKind, Program, Statement,
};
use oxc_ast_visit::Visit;
use rustc_hash::FxHashMap;

use crate::builds::{key_name, plain_data};

/// The plugins modelled as adding no import of a project module, whatever plain data they are
/// given: Solid's own (they compile JSX: the imports they add are Solid's runtime's; a Babel
/// plugin their `babel` option names is a `plugins` array of strings, refused), the tsconfig
/// `paths` resolver (the project's resolver reads `paths`), Tailwind's (styles), React's
/// (React's runtime and refresh), the basic SSL certificate, Cloudflare's (runs the Worker) and
/// the PWA plugin (its virtual modules export its own functions).
const MODELLED_PLUGINS: [&str; 11] = [
    "@solidjs/vite-plugin",
    "vite-plugin-solid",
    "@yumemi-thomas/solid-toolchain-vite-plugin",
    "vite-tsconfig-paths",
    "@tailwindcss/vite",
    "@vitejs/plugin-react",
    "@vitejs/plugin-react-swc",
    "@vitejs/plugin-basic-ssl",
    "@cloudflare/vite-plugin",
    "@cloudflare/vitest-plugin",
    "vite-plugin-pwa",
];

/// The Babel presets modelled as adding no import of a project module.
const MODELLED_PRESETS: [&str; 5] = [
    "babel-preset-solid",
    "@babel/preset-env",
    "@babel/preset-typescript",
    "solid",
    "@babel/env",
];

/// The tools (a config's name before `.config.`) whose `plugins`, `presets` and options never
/// add an import to a module the app or its tests load: linters, formatters, CSS and asset
/// tools. Their configs are not read here.
const INERT_PREFIXES: [&str; 19] = [
    "eslint",
    "prettier",
    "tailwind",
    "postcss",
    "stylelint",
    "commitlint",
    "oxlint",
    "oxfmt",
    "biome",
    "lint-staged",
    "cspell",
    "typedoc",
    "knip",
    "svgo",
    "release",
    "uno",
    "unocss",
    "panda",
    "drizzle",
];

/// The packages whose import makes a code file a bundler's driver: its `plugins`, aliases and
/// options are read as a config's.
const BUNDLERS: [&str; 19] = [
    "vite",
    "vitest/config",
    "vitest/node",
    "@solidjs/start/config",
    "@tanstack/solid-start/config",
    "vinxi",
    "astro/config",
    "webpack",
    "@rspack/core",
    "@rsbuild/core",
    "rollup",
    "rolldown",
    "esbuild",
    "tsup",
    "tsdown",
    "@farmfe/core",
    "electron-vite",
    "@playwright/experimental-ct-solid",
    "@storybook/builder-vite",
];

/// Whether the config file named `name` (code named `*.config.*`) is a tool's whose config is
/// never read ([`INERT_PREFIXES`]).
fn inert(name: &str) -> bool {
    let prefix = name.split(".config.").next().unwrap_or(name);
    let prefix = prefix.strip_prefix('.').unwrap_or(prefix);
    INERT_PREFIXES.contains(&prefix)
}

/// The code config at `path` (`text`) read: `None` when it opens the world (it does not
/// parse, or it does what the module documentation lists), else the alias keys it declares
/// ([`alias_keys`]).
pub(crate) fn config_read(path: &str, text: &str) -> Option<Vec<String>> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if inert(name) {
        return Some(Vec::new());
    }
    let allocator = Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, text, solid_syntax::lenient_source_type(path))
            .ok()?;
    if !solid_semantic::depth::within(&module.program, solid_check::depth::MAX_PLANNED_DEPTH) {
        return None;
    }
    if program_opens(&module.program) {
        return None;
    }
    Some(alias_keys(&module.program))
}

/// The keys of every `alias` a config declares (an object's static keys, an array's `find`
/// strings): a specifier one covers ([`alias_covers`]) reaches a file by the rest of its path,
/// which names it.
fn alias_keys(program: &Program<'_>) -> Vec<String> {
    struct Aliases(Vec<String>);
    impl<'a> Visit<'a> for Aliases {
        fn visit_object_property(&mut self, it: &oxc_ast::ast::ObjectProperty<'a>) {
            solid_kernel::work::tick();
            if matches!(key_name(&it.key), Ok(Some("alias"))) {
                match it.value.without_parentheses() {
                    Expression::ObjectExpression(aliases) => {
                        for alias in &aliases.properties {
                            if let ObjectPropertyKind::ObjectProperty(alias) = alias
                                && let Ok(Some(key)) = key_name(&alias.key)
                            {
                                self.0.push(key.to_owned());
                            }
                        }
                    }
                    Expression::ArrayExpression(aliases) => {
                        for alias in &aliases.elements {
                            if let ArrayExpressionElement::ObjectExpression(alias) = alias {
                                for item in &alias.properties {
                                    if let ObjectPropertyKind::ObjectProperty(item) = item
                                        && matches!(key_name(&item.key), Ok(Some("find")))
                                        && let Expression::StringLiteral(find) =
                                            item.value.without_parentheses()
                                        && let Some(find) = find.value.as_str()
                                    {
                                        self.0.push(find.to_owned());
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            oxc_ast_visit::walk::walk_object_property(self, it);
        }
    }
    let mut aliases = Aliases(Vec::new());
    aliases.visit_program(program);
    aliases.0
}

/// Whether the alias key or path pattern `key` (`@`, `~/`, `@/*`, `#lib/*`) covers
/// `specifier`: Vite's and webpack's prefix match (the whole specifier, or the key and a `/`),
/// or TypeScript's and Node's pattern (one `*`).
pub(crate) fn alias_covers(key: &str, specifier: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    match key.split_once('*') {
        Some((prefix, suffix)) => {
            specifier.len() >= prefix.len() + suffix.len()
                && specifier.starts_with(prefix)
                && specifier.ends_with(suffix)
        }
        None => {
            specifier == key
                || specifier
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('/') || key.ends_with('/'))
        }
    }
}

/// Whether `program` imports a bundler ([`BUNDLERS`]) as a value: a driver read as a config.
pub(crate) fn drives_bundler(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| {
        matches!(statement, Statement::ImportDeclaration(import)
        if !import.import_kind.is_type()
            && import.source.value.as_str().is_some_and(|source| BUNDLERS.contains(&source))
            && import.specifiers.as_ref().is_none_or(|specifiers| {
                specifiers.is_empty()
                    || specifiers.iter().any(|specifier| match specifier {
                        ImportDeclarationSpecifier::ImportSpecifier(named) => {
                            !named.import_kind.is_type()
                        }
                        _ => true,
                    })
            }))
    })
}

/// [`config_opens`] for a parsed program.
pub(crate) fn program_opens(program: &Program<'_>) -> bool {
    // The local name of each value import, by its package.
    let mut imported: FxHashMap<&str, &str> = FxHashMap::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() {
            continue;
        }
        let Some(source) = import.source.value.as_str() else {
            continue;
        };
        for specifier in import.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named)
                    if !named.import_kind.is_type() =>
                {
                    imported.insert(named.local.name.as_str(), source);
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                    imported.insert(default.local.name.as_str(), source);
                }
                _ => {}
            }
        }
    }
    let mut keys = Keys {
        imported: &imported,
        open: false,
    };
    keys.visit_program(program);
    keys.open
}

struct Keys<'i> {
    imported: &'i FxHashMap<&'i str, &'i str>,
    open: bool,
}

impl Keys<'_> {
    /// Whether one element of a `plugins` array is a modelled plugin's call.
    fn modelled(&self, element: &ArrayExpressionElement<'_>) -> bool {
        let ArrayExpressionElement::CallExpression(call) = element else {
            return false;
        };
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return false;
        };
        self.imported
            .get(callee.name.as_str())
            .is_some_and(|source| MODELLED_PLUGINS.contains(source))
            && call.arguments.iter().all(|argument| {
                argument.as_expression().is_some_and(|argument| {
                    plain_data(argument) && !names_unmodelled_keys(argument)
                })
            })
    }
}

/// Whether plain data holds a key this module refuses (`inject`, `moduleNameMapper`), or a
/// `plugins` or `presets` array that is not empty (strings: Babel's).
fn names_unmodelled_keys(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .any(|element| element.as_expression().is_some_and(names_unmodelled_keys)),
        Expression::ObjectExpression(object) => object.properties.iter().any(|item| {
            let ObjectPropertyKind::ObjectProperty(item) = item else {
                return true;
            };
            match key_name(&item.key) {
                Ok(Some("inject" | "moduleNameMapper")) | Err(()) => true,
                Ok(Some("plugins" | "presets")) => !matches!(
                    item.value.without_parentheses(),
                    Expression::ArrayExpression(array) if array.elements.is_empty()
                ),
                Ok(Some("alias")) => !alias_clear(&item.value),
                _ => names_unmodelled_keys(&item.value),
            }
        }),
        _ => false,
    }
}

/// Whether an `alias` value matches by whole specifiers or prefixes only: an object with static
/// keys, or an array of objects whose `find` is a string.
fn alias_clear(value: &Expression<'_>) -> bool {
    match value.without_parentheses() {
        Expression::ObjectExpression(aliases) => aliases.properties.iter().all(|alias| {
            matches!(alias, ObjectPropertyKind::ObjectProperty(alias)
                if matches!(key_name(&alias.key), Ok(Some(_))))
        }),
        Expression::ArrayExpression(aliases) => aliases.elements.iter().all(|alias| match alias {
            ArrayExpressionElement::ObjectExpression(alias) => find_is_string(alias),
            _ => false,
        }),
        _ => false,
    }
}

/// An alias entry of `find` (a string) and `replacement` only (a `customResolver` resolves as
/// it likes).
fn find_is_string(alias: &ObjectExpression<'_>) -> bool {
    let mut find = None;
    for item in &alias.properties {
        let ObjectPropertyKind::ObjectProperty(item) = item else {
            return false;
        };
        match key_name(&item.key) {
            Ok(Some("find")) => find = Some(&item.value),
            Ok(Some("replacement")) => {}
            _ => return false,
        }
    }
    find.is_some_and(|find| {
        matches!(find.without_parentheses(), Expression::StringLiteral(_))
            || matches!(find.without_parentheses(), Expression::TemplateLiteral(template)
                if template.expressions.is_empty())
    })
}

impl<'a> Visit<'a> for Keys<'_> {
    fn visit_object_property(&mut self, it: &oxc_ast::ast::ObjectProperty<'a>) {
        solid_kernel::work::tick();
        let key = key_name(&it.key).ok().flatten();
        match key {
            Some("plugins") => match it.value.without_parentheses() {
                Expression::ArrayExpression(plugins) => {
                    if !plugins.elements.iter().all(|element| self.modelled(element)) {
                        self.open = true;
                    }
                }
                _ => self.open = true,
            },
            Some("presets") => match it.value.without_parentheses() {
                Expression::ArrayExpression(presets) => {
                    if !presets.elements.iter().all(|element| {
                        matches!(element, ArrayExpressionElement::StringLiteral(preset)
                            if preset.value.as_str().is_some_and(|preset| MODELLED_PRESETS.contains(&preset)))
                    }) {
                        self.open = true;
                    }
                }
                _ => self.open = true,
            },
            Some("inject" | "moduleNameMapper") => self.open = true,
            Some("alias") if !alias_clear(&it.value) => self.open = true,
            _ => {}
        }
        oxc_ast_visit::walk::walk_object_property(self, it);
    }
}

/// Whether a JSON config the walk reads (`name`, `text`: a `.babelrc`, `babel.config.json`, a
/// `package.json`'s `babel` and `jest` fields) opens the world: it names a Babel plugin, a
/// preset not modelled, or a `moduleNameMapper`; or, a Babel config, does not parse.
pub(crate) fn manifest_opens(name: &str, text: &str) -> bool {
    let babel = name == ".babelrc" || name.starts_with(".babelrc.") || name.starts_with("babel.");
    if name == "package.json" {
        if text.contains("moduleNameMapper") {
            return true;
        }
        if !text.contains("\"babel\"") {
            return false;
        }
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(text) else {
            return true;
        };
        return manifest.get("babel").is_some_and(babel_opens);
    }
    if !babel {
        return false;
    }
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(config) => babel_opens(&config),
        Err(_) => true,
    }
}

/// Whether a Babel config's value names a plugin or a preset not modelled, at any depth (`env`,
/// `overrides`).
fn babel_opens(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => map.iter().any(|(key, item)| match key.as_str() {
            "plugins" => !matches!(item, serde_json::Value::Array(items) if items.is_empty()),
            "presets" => match item {
                serde_json::Value::Array(presets) => !presets.iter().all(|preset| {
                    let name = match preset {
                        serde_json::Value::Array(pair) => pair.first(),
                        preset => Some(preset),
                    };
                    name.and_then(serde_json::Value::as_str)
                        .is_some_and(|name| MODELLED_PRESETS.contains(&name))
                }),
                _ => true,
            },
            "moduleNameMapper" => true,
            _ => babel_opens(item),
        }),
        serde_json::Value::Array(items) => items.iter().any(babel_opens),
        _ => false,
    }
}

/// The alias keys and path patterns a manifest declares: `compilerOptions.paths` (a
/// `tsconfig*.json` or `jsconfig*.json`, comments and trailing commas allowed), `imports` (a
/// `package.json`'s subpath imports, `deno.json`, an import map). A text that does not parse
/// declares none.
pub(crate) fn manifest_aliases(name: &str, text: &str) -> Vec<String> {
    let Some(value) = parse_jsonc(text) else {
        return Vec::new();
    };
    let map = if name.starts_with("tsconfig") || name.starts_with("jsconfig") {
        value
            .get("compilerOptions")
            .and_then(|options| options.get("paths"))
    } else {
        value.get("imports")
    };
    map.and_then(serde_json::Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// JSON with comments and trailing commas (TypeScript's configs, `deno.jsonc`), parsed.
fn parse_jsonc(text: &str) -> Option<serde_json::Value> {
    if let Ok(value) = serde_json::from_str(text) {
        return Some(value);
    }
    // Comments out, strings kept.
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut string = false;
    while let Some(c) = chars.next() {
        solid_kernel::work::tick();
        if string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut previous = ' ';
                for next in chars.by_ref() {
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
            }
            _ => out.push(c),
        }
    }
    // Trailing commas out: a `,` before `}` or `]` (whitespace between), outside strings.
    let chars: Vec<char> = out.chars().collect();
    let mut cleaned = String::with_capacity(out.len());
    let mut string = false;
    let mut escaped = false;
    for (at, &c) in chars.iter().enumerate() {
        solid_kernel::work::tick();
        if string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => string = false,
                _ => {}
            }
            cleaned.push(c);
            continue;
        }
        if c == '"' {
            string = true;
        }
        if c == ','
            && chars[at + 1..]
                .iter()
                .find(|next| !next.is_whitespace())
                .is_some_and(|next| matches!(next, '}' | ']'))
        {
            continue;
        }
        cleaned.push(c);
    }
    serde_json::from_str(&cleaned).ok()
}
