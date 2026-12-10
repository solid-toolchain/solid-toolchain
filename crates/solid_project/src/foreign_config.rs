//! What a build tool's configuration may do to the closed world of [`crate::foreign_props`]
//! (PR2 X1): add an import the module graph never sees (an auto-import plugin, a Babel plugin,
//! an `inject` option), or resolve a specifier by a pattern the project's resolver does not
//! read (a `RegExp` alias, Jest's `moduleNameMapper`). Either way an importer of the component
//! may be invisible, so the world is open whatever the module.
//!
//! Read in full, each config refuses the world unless every one of these holds (default-deny,
//! review 3):
//!
//! - it mentions no Babel (case aside: a name, `babel-loader`, `babel-jest`, `@babel/*`, a
//!   comment): Babel is detected, never modelled (owner ruling, 2026-12-10);
//! - every `plugins` array (at any depth) holds only calls of a plugin modelled as adding no
//!   import of a project module ([`MODELLED_PLUGINS`]), imported by name from its package and
//!   given plain data only (no `projects`, `root`, `configFile`: the files they name are not
//!   read);
//! - no `presets` array holds anything, and no key is `babel`, `inject` or `moduleNameMapper`;
//! - every `alias` (and webpack's `fallback`), written as a key or assigned
//!   (`config.resolve.alias = …`), maps static keys (or `find` strings) to literal paths
//!   (strings, `__dirname`, `import.meta.dirname`, `path`'s and `url`'s functions over them,
//!   `new URL(…, import.meta.url)`, `process.cwd()`): what it names is in the config's text;
//! - no key names a config the walk does not read: `projects` and `workspace` but arrays of
//!   inline projects, `extends` but `true`, `root`, `configFile` but `false`, `viteFinal`,
//!   `webpackFinal`; no object spreads what is not an object literal (or a bundler's or
//!   Playwright's data);
//! - every import is placed: a file (read as a config in turn), a Node built-in, a bundler, a
//!   modelled plugin, Playwright's or Vitest's package; no `import()` or `require` of no
//!   literal, no `createRequire`, no `JSON.parse` (data from outside the text).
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
const BUNDLERS: &[&str] = &[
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
    "webpack-dev-server",
    "@rspack/cli",
    "@rspack/dev-server",
    "esbuild-wasm",
    "parcel",
    "@parcel/core",
    "@web/dev-server",
];

/// Whether the config file named `name` (code named `*.config.*`) is a tool's whose config is
/// never read ([`INERT_PREFIXES`]).
pub(crate) fn inert(name: &str) -> bool {
    let prefix = name.split(".config.").next().unwrap_or(name);
    let prefix = prefix.strip_prefix('.').unwrap_or(prefix);
    INERT_PREFIXES.contains(&prefix)
}

/// The code config at `path` (`text`) read: `None` when it opens the world (it does not
/// parse, or it does what the module documentation lists), else the alias keys it declares
/// ([`alias_keys`]).
pub(crate) fn config_read(path: &str, text: &str) -> Option<Vec<String>> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if mentions_babel(text) {
        return None;
    }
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

/// Whether `text` mentions Babel anywhere (case aside): a name, a `babel-loader`, `babel-jest`,
/// `@babel/*` or `@rollup/plugin-babel` string, a comment. Babel is detected, never modelled
/// (owner ruling, 2026-12-10): a config, a manifest or a script that names it opens the world.
pub(crate) fn mentions_babel(text: &str) -> bool {
    text.as_bytes()
        .windows(5)
        .any(|window| window.eq_ignore_ascii_case(b"babel"))
}

/// Node's built-in modules a config may import (`node:` prefixed or not): what they give is
/// read by the checks below (a path, a string), never a module the app loads.
const BUILTINS: [&str; 24] = [
    "path",
    "path/posix",
    "url",
    "fs",
    "fs/promises",
    "os",
    "process",
    "child_process",
    "module",
    "util",
    "crypto",
    "assert",
    "events",
    "stream",
    "zlib",
    "http",
    "https",
    "net",
    "readline",
    "worker_threads",
    "perf_hooks",
    "buffer",
    "timers",
    "tty",
];

/// The packages a config may import besides [`BUNDLERS`] and [`MODELLED_PLUGINS`]: what they
/// give never enters a module's resolution (Playwright's `defineConfig` and `devices` are
/// plain data for its own runner).
const CONFIG_PACKAGES: [&str; 3] = ["@playwright/test", "playwright", "vitest"];

/// Whether a config may import `specifier`: a relative or absolute file (read as a config in
/// turn, `foreign_props::config_import`), a Node built-in, a bundler, a modelled plugin, or
/// one of [`CONFIG_PACKAGES`]. Any other package may hand the config an alias or a plugin the
/// walk never reads.
fn config_may_import(specifier: &str) -> bool {
    specifier.starts_with('.')
        || specifier.starts_with('/')
        || specifier.starts_with("node:")
        || BUILTINS.contains(&specifier)
        || BUNDLERS.contains(&specifier)
        || MODELLED_PLUGINS.contains(&specifier)
        || CONFIG_PACKAGES.contains(&specifier)
}

/// [`config_read`]'s checks of a parsed program: whether it opens the world.
pub(crate) fn program_opens(program: &Program<'_>) -> bool {
    // The local name of each value import, by its package.
    let mut imported: FxHashMap<&str, &str> = FxHashMap::default();
    let mut open = false;
    // Top-level `const` bindings and what they are initialised to: a path built from literals.
    let mut consts: FxHashMap<&str, &Expression<'_>> = FxHashMap::default();
    for statement in &program.body {
        let declaration = match statement {
            Statement::VariableDeclaration(declaration) => Some(&**declaration),
            Statement::ExportDeclaration(export) => match &export.declaration {
                oxc_ast::ast::Declaration::VariableDeclaration(declaration) => Some(&**declaration),
                _ => None,
            },
            _ => None,
        };
        if let Some(declaration) = declaration
            && declaration.kind == oxc_ast::ast::VariableDeclarationKind::Const
        {
            for declarator in &declaration.declarations {
                if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some(init) = &declarator.init
                {
                    consts.insert(id.name.as_str(), init);
                }
            }
        }
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() {
            continue;
        }
        let Some(source) = import.source.value.as_str() else {
            continue;
        };
        if !config_may_import(source) {
            open = true;
        }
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
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                    imported.insert(namespace.local.name.as_str(), source);
                }
                _ => {}
            }
        }
    }
    if open {
        return true;
    }
    let mut keys = Keys {
        imported: &imported,
        consts: &consts,
        open: false,
    };
    keys.visit_program(program);
    keys.open
}

struct Keys<'i, 'a> {
    imported: &'i FxHashMap<&'i str, &'i str>,
    consts: &'i FxHashMap<&'i str, &'i Expression<'a>>,
    open: bool,
}

/// The keys whose value names another config or project a tool reads (a `root` a resolver
/// plugin or a runner reads its configs under, Babel's or a loader's `configFile`) or edits the
/// bundler's config in code (Storybook's `viteFinal`, `webpackFinal`): what they name is not
/// read, so the world is open. Vitest's and Playwright's `projects` (and `workspace`) are read
/// when inline ([`inline_projects`]).
const UNREAD_KEYS: [&str; 4] = ["root", "configFile", "viteFinal", "webpackFinal"];

/// Whether a `projects` or `workspace` value is read in full: an array of object literals (each
/// an inline project, its keys read as the config's own). A string names a config or a glob of
/// them the walk does not place.
fn inline_projects(value: &Expression<'_>) -> bool {
    matches!(value.without_parentheses(), Expression::ArrayExpression(projects)
    if projects.elements.iter().all(|project| {
        matches!(project, ArrayExpressionElement::ObjectExpression(_))
    }))
}

/// Whether an `extends` value is read in full: `true` (an inline project's: the config it sits
/// in) or absent. A string names a config the walk does not place.
fn extends_read(value: &Expression<'_>) -> bool {
    matches!(value.without_parentheses(), Expression::BooleanLiteral(_))
}

/// The keys whose value maps a specifier to a file (Vite's, webpack's and esbuild's `alias`,
/// webpack's `fallback`): each value must be a literal path ([`Keys::literal_path`]).
const ALIAS_KEYS: [&str; 2] = ["alias", "fallback"];

/// Whether `source` is Node's `path` or `url` module (a path built from literals by them is
/// one).
fn path_module(source: &str) -> bool {
    matches!(
        source.strip_prefix("node:").unwrap_or(source),
        "path" | "path/posix" | "url"
    )
}

impl Keys<'_, '_> {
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

    /// Whether `expression` is a path written from literals: a string, a template whose parts
    /// are such paths, `__dirname`, `__filename`, `import.meta.dirname`, `filename` or `url`,
    /// `process.cwd()`, a call of `path`'s or `url`'s functions (`resolve`, `join`,
    /// `fileURLToPath`, …) on such paths, `new URL(…)` of them (or its `pathname` or `href`), a
    /// `+` of them, or a top-level `const` bound to one. What it names is in the config's text.
    fn literal_path(&self, expression: &Expression<'_>, depth: u32) -> bool {
        solid_kernel::work::tick();
        if depth > 8 {
            return false;
        }
        match expression.without_parentheses() {
            Expression::StringLiteral(_) => true,
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .all(|part| self.literal_path(part, depth + 1)),
            Expression::Identifier(identifier) => match identifier.name.as_str() {
                "__dirname" | "__filename" => true,
                name => self
                    .consts
                    .get(name)
                    .is_some_and(|init| self.literal_path(init, depth + 1)),
            },
            Expression::StaticMemberExpression(member) => match &member.object {
                Expression::ImportMeta(_) => {
                    matches!(
                        member.property.name.as_str(),
                        "dirname" | "filename" | "url"
                    )
                }
                Expression::NewExpression(_) => {
                    matches!(member.property.name.as_str(), "pathname" | "href")
                        && self.literal_path(&member.object, depth + 1)
                }
                _ => false,
            },
            Expression::BinaryExpression(binary) => {
                binary.operator == oxc_syntax::operator::BinaryOperator::Addition
                    && self.literal_path(&binary.left, depth + 1)
                    && self.literal_path(&binary.right, depth + 1)
            }
            Expression::NewExpression(new) => {
                matches!(new.callee.without_parentheses(), Expression::Identifier(url) if url.name == "URL")
                    && new.arguments.iter().all(|argument| {
                        argument
                            .as_expression()
                            .is_some_and(|argument| self.literal_path(argument, depth + 1))
                    })
            }
            Expression::CallExpression(call) => {
                let callee = match call.callee.without_parentheses() {
                    // `resolve(…)`, `fileURLToPath(…)`: imported from `path` or `url`.
                    Expression::Identifier(callee) => self
                        .imported
                        .get(callee.name.as_str())
                        .is_some_and(|source| path_module(source)),
                    // `path.resolve(…)`, `path.posix.join(…)`, `process.cwd()`.
                    Expression::StaticMemberExpression(member) => {
                        let mut object = &member.object;
                        if let Expression::StaticMemberExpression(inner) = object
                            && inner.property.name == "posix"
                        {
                            object = &inner.object;
                        }
                        match object.without_parentheses() {
                            Expression::Identifier(object) if object.name == "process" => {
                                member.property.name == "cwd" && call.arguments.is_empty()
                            }
                            Expression::Identifier(object) => self
                                .imported
                                .get(object.name.as_str())
                                .is_some_and(|source| path_module(source)),
                            _ => false,
                        }
                    }
                    _ => false,
                };
                callee
                    && call.arguments.iter().all(|argument| {
                        argument
                            .as_expression()
                            .is_some_and(|argument| self.literal_path(argument, depth + 1))
                    })
            }
            _ => false,
        }
    }

    /// Whether an `alias` (or `fallback`) value maps by literal keys to literal paths only: an
    /// object with static keys whose values are literal paths, or an array of objects whose
    /// `find` is a string and whose `replacement` is a literal path.
    fn alias_literal(&self, value: &Expression<'_>) -> bool {
        match value.without_parentheses() {
            Expression::ObjectExpression(aliases) => aliases.properties.iter().all(|alias| {
                matches!(alias, ObjectPropertyKind::ObjectProperty(alias)
                    if matches!(key_name(&alias.key), Ok(Some(_)))
                        && self.literal_path(&alias.value, 0))
            }),
            Expression::ArrayExpression(aliases) => {
                aliases.elements.iter().all(|alias| match alias {
                    ArrayExpressionElement::ObjectExpression(alias) => {
                        find_is_string(alias)
                            && alias.properties.iter().all(|item| {
                                matches!(item, ObjectPropertyKind::ObjectProperty(item)
                                    if !matches!(key_name(&item.key), Ok(Some("replacement")))
                                        || self.literal_path(&item.value, 0))
                            })
                    }
                    _ => false,
                })
            }
            _ => false,
        }
    }

    /// The static property names along an assignment's member target, outermost last; `None`
    /// when a member is computed from no literal.
    fn chain<'e>(target: &'e Expression<'_>, names: &mut Vec<&'e str>) -> Option<()> {
        match target.without_parentheses() {
            Expression::StaticMemberExpression(member) => {
                Self::chain(&member.object, names)?;
                names.push(member.property.name.as_str());
                Some(())
            }
            Expression::ComputedMemberExpression(member) => {
                Self::chain(&member.object, names)?;
                match member.expression.without_parentheses() {
                    Expression::StringLiteral(key) => {
                        names.push(key.value.as_str()?);
                        Some(())
                    }
                    Expression::NumericLiteral(_) => Some(()),
                    _ => None,
                }
            }
            _ => Some(()),
        }
    }
}

/// Whether plain data holds a key this module refuses (`inject`, `moduleNameMapper`, a key
/// whose value names a config not read, [`UNREAD_KEYS`]), or a `plugins` or `presets` array
/// that is not empty (strings: Babel's).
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
                Ok(Some("inject" | "moduleNameMapper" | "babel")) | Err(()) => true,
                Ok(Some(key)) if UNREAD_KEYS.contains(&key) => true,
                Ok(Some("projects" | "workspace")) => !inline_projects(&item.value),
                Ok(Some("extends")) => !extends_read(&item.value),
                Ok(Some("plugins" | "presets")) => !matches!(
                    item.value.without_parentheses(),
                    Expression::ArrayExpression(array) if array.elements.is_empty()
                ),
                Ok(Some("alias" | "fallback")) => !alias_clear(&item.value),
                _ => names_unmodelled_keys(&item.value),
            }
        }),
        _ => false,
    }
}

/// Whether an `alias` value given a modelled plugin as plain data maps by literals only: an
/// object with static keys and string values, or an array of objects whose `find` and
/// `replacement` are strings.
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

impl<'a> Visit<'a> for Keys<'_, '_> {
    fn visit_object_property(&mut self, it: &oxc_ast::ast::ObjectProperty<'a>) {
        solid_kernel::work::tick();
        let key = match key_name(&it.key) {
            Ok(key) => key,
            // A computed key may be any of the keys below.
            Err(()) => {
                self.open = true;
                return;
            }
        };
        match key {
            Some("plugins") => match it.value.without_parentheses() {
                Expression::ArrayExpression(plugins) => {
                    if !plugins
                        .elements
                        .iter()
                        .all(|element| self.modelled(element))
                    {
                        self.open = true;
                    }
                }
                _ => self.open = true,
            },
            // Babel's presets, or a Babel config handed to a plugin (`babel: { … }`): Babel is
            // detected, never modelled.
            Some("presets") => {
                if !matches!(it.value.without_parentheses(),
                    Expression::ArrayExpression(presets) if presets.elements.is_empty())
                {
                    self.open = true;
                }
            }
            Some("babel" | "inject" | "moduleNameMapper") => self.open = true,
            // `configFile: false`: no config file read.
            Some("configFile")
                if matches!(it.value.without_parentheses(),
                    Expression::BooleanLiteral(read) if !read.value) => {}
            Some(key) if UNREAD_KEYS.contains(&key) => self.open = true,
            Some("projects" | "workspace") if !inline_projects(&it.value) => self.open = true,
            Some("extends") if !extends_read(&it.value) => self.open = true,
            Some(key) if ALIAS_KEYS.contains(&key) && !self.alias_literal(&it.value) => {
                self.open = true;
            }
            _ => {}
        }
        oxc_ast_visit::walk::walk_object_property(self, it);
    }

    fn visit_object_method_property(&mut self, it: &oxc_ast::ast::ObjectMethodProperty<'a>) {
        // `async viteFinal(config) { … }`, `get alias() { … }`: a key whose value is code.
        match key_name(&it.key) {
            Ok(Some(key))
                if UNREAD_KEYS.contains(&key)
                    || ALIAS_KEYS.contains(&key)
                    || matches!(
                        key,
                        "plugins"
                            | "presets"
                            | "babel"
                            | "inject"
                            | "moduleNameMapper"
                            | "projects"
                            | "workspace"
                            | "extends"
                    ) =>
            {
                self.open = true;
            }
            Err(()) => self.open = true,
            _ => {}
        }
        oxc_ast_visit::walk::walk_object_method_property(self, it);
    }

    fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
        // A spread may hand the config any key (`{ ...table }`): only a spread of an object
        // literal, or of a top-level `const` bound to one, is read.
        for item in &it.properties {
            if let ObjectPropertyKind::SpreadProperty(spread) = item
                && !self.literal_object(&spread.argument, 0)
            {
                self.open = true;
            }
        }
        oxc_ast_visit::walk::walk_object_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &oxc_ast::ast::AssignmentExpression<'a>) {
        // `config.resolve.alias = …`, `config.resolve.alias.ui = …` (Storybook's `viteFinal`,
        // tsup's `esbuildOptions`): the value must be a literal map, or path.
        if let Some(target) = it.left.as_simple_assignment_target()
            && let Some(target) = target.as_member_expression()
        {
            let mut names = Vec::new();
            let object = target.object();
            let last = target.static_property_name().and_then(|name| name.as_str());
            let chained = Self::chain(object, &mut names).and_then(|()| {
                names.push(last?);
                Some(())
            });
            match chained {
                None => self.open = true,
                Some(()) => {
                    if let Some(at) = names.iter().position(|name| ALIAS_KEYS.contains(name)) {
                        let literal = if at + 1 == names.len() {
                            self.alias_literal(&it.right)
                        } else {
                            self.literal_path(&it.right, 0)
                        };
                        if !literal {
                            self.open = true;
                        }
                    }
                    if names.iter().any(|name| {
                        UNREAD_KEYS.contains(name)
                            || matches!(
                                *name,
                                "plugins"
                                    | "presets"
                                    | "babel"
                                    | "inject"
                                    | "projects"
                                    | "workspace"
                                    | "extends"
                            )
                    }) {
                        self.open = true;
                    }
                }
            }
        }
        self.visit_expression(&it.right);
    }

    fn visit_static_member_expression(&mut self, it: &oxc_ast::ast::StaticMemberExpression<'a>) {
        // An alias table read as a value (`Object.assign(config.resolve.alias, …)`, a spread of
        // it): what it is given is not read.
        if ALIAS_KEYS.contains(&it.property.name.as_str()) || it.property.name == "plugins" {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(
        &mut self,
        it: &oxc_ast::ast::ComputedMemberExpression<'a>,
    ) {
        if let Expression::StringLiteral(key) = it.expression.without_parentheses()
            && let Some(key) = key.value.as_str()
            && (ALIAS_KEYS.contains(&key) || key == "plugins")
        {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_computed_member_expression(self, it);
    }

    fn visit_import_expression(&mut self, it: &oxc_ast::ast::ImportExpression<'a>) {
        // A computed `import()`: what it loads is not placed.
        match it.source.without_parentheses() {
            Expression::StringLiteral(source)
                if source.value.as_str().is_some_and(config_may_import) => {}
            Expression::TemplateLiteral(source)
                if source.expressions.is_empty()
                    && source
                        .quasis
                        .first()
                        .is_some_and(|quasi| config_may_import(quasi.value.raw.as_str())) => {}
            _ => self.open = true,
        }
        oxc_ast_visit::walk::walk_import_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &oxc_ast::ast::CallExpression<'a>) {
        if let Expression::Identifier(callee) = it.callee.without_parentheses()
            && callee.name == "require"
        {
            // `require` of a literal the walk places; any other is not placed.
            let placed = it.arguments.len() == 1
                && matches!(it.arguments.first().and_then(|argument| argument.as_expression()),
                    Some(Expression::StringLiteral(source))
                        if source.value.as_str().is_some_and(config_may_import));
            if !placed {
                self.open = true;
            }
            for argument in &it.arguments {
                self.visit_argument(argument);
            }
            return;
        }
        // Structured data from outside the config's text (`JSON.parse(readFileSync(…))`): any
        // key may be in it.
        if let Expression::StaticMemberExpression(member) = it.callee.without_parentheses()
            && matches!(member.object.without_parentheses(), Expression::Identifier(json) if json.name == "JSON")
            && member.property.name == "parse"
        {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_call_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &oxc_ast::ast::IdentifierReference<'a>) {
        // `require` passed on, or a `require` made (`createRequire`): its loads are not placed.
        if matches!(it.name.as_str(), "require" | "createRequire") {
            self.open = true;
        }
    }
}

impl Keys<'_, '_> {
    /// Whether a spread's argument is an object literal, or a top-level `const` bound to one
    /// (its keys read as the config's own), or data a bundler's or a runner's package exports
    /// (Playwright's `devices[…]`, Vitest's `configDefaults`: its own defaults, naming no
    /// project file).
    fn literal_object(&self, expression: &Expression<'_>, depth: u32) -> bool {
        if depth > 8 {
            return false;
        }
        let mut object = expression.without_parentheses();
        while let Some(member) = object.as_member_expression() {
            object = member.object().without_parentheses();
            if let Expression::Identifier(identifier) = object
                && self
                    .imported
                    .get(identifier.name.as_str())
                    .is_some_and(|source| {
                        BUNDLERS.contains(source) || CONFIG_PACKAGES.contains(source)
                    })
            {
                return true;
            }
        }
        match expression.without_parentheses() {
            Expression::ObjectExpression(_) => true,
            Expression::Identifier(identifier) => self
                .consts
                .get(identifier.name.as_str())
                .is_some_and(|init| self.literal_object(init, depth + 1)),
            _ => false,
        }
    }
}

/// Whether a manifest the walk reads (`name`, `text`) opens the world: a `package.json` that
/// mentions Babel outside its dependency lists (a `babel` field, a `babel-jest` transform, a
/// `babel` command: Babel is detected, never modelled) or names Jest's `moduleNameMapper`.
/// Babel's own config files open it by their names (`foreign_props::Listing::opens`).
pub(crate) fn manifest_opens(name: &str, text: &str) -> bool {
    if name != "package.json" {
        return false;
    }
    if text.contains("moduleNameMapper") {
        return true;
    }
    if !mentions_babel(text) {
        return false;
    }
    let Ok(serde_json::Value::Object(mut manifest)) = serde_json::from_str(text) else {
        return true;
    };
    // A package that depends on Babel runs it only where a config or a command names it.
    for key in [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "peerDependenciesMeta",
        "optionalDependencies",
        "bundledDependencies",
        "bundleDependencies",
        "resolutions",
        "overrides",
        "pnpm",
    ] {
        manifest.remove(key);
    }
    mentions_babel(&serde_json::Value::Object(manifest).to_string())
}

/// The files a `package.json`'s scripts hand a tool as its config (`--config X`, `--config=X`,
/// `-c X`) or a runtime as code to run first (`--require`, `-r`, `--import`, `--loader`,
/// `--experimental-loader`), as written (relative to the manifest's directory). A tool whose
/// configs are never read ([`INERT_PREFIXES`]) in the same command is passed over.
pub(crate) fn manifest_named_configs(text: &str) -> Vec<String> {
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(scripts) = manifest
        .get("scripts")
        .and_then(serde_json::Value::as_object)
    else {
        return Vec::new();
    };
    let mut named = Vec::new();
    for script in scripts.values().filter_map(serde_json::Value::as_str) {
        for command in script.split(['&', '|', ';']) {
            let words: Vec<&str> = command
                .split_whitespace()
                .map(|word| word.trim_matches(|c| c == '"' || c == '\''))
                .collect();
            if words.iter().any(|word| {
                let tool = word.rsplit('/').next().unwrap_or(word);
                INERT_PREFIXES.contains(&tool)
            }) {
                continue;
            }
            // The command's program: past variable assignments and runners (`npx`, `pnpm
            // exec`, `cross-env`).
            let program = words
                .iter()
                .find(|word| {
                    !word.contains('=')
                        && !matches!(
                            **word,
                            "npx"
                                | "pnpm"
                                | "yarn"
                                | "npm"
                                | "bunx"
                                | "exec"
                                | "dlx"
                                | "run"
                                | "cross-env"
                                | "env"
                                | "--"
                        )
                })
                .map(|word| word.rsplit('/').next().unwrap_or(word));
            // A runtime's preload flags; any program's config flags.
            let runtime = matches!(
                program,
                Some("node" | "tsx" | "ts-node" | "bun" | "vite-node" | "nodemon")
            );
            let flag = |word: &str| match word {
                "--config" | "-c" | "--config-dir" => true,
                "--require" | "-r" | "--import" | "--loader" | "--experimental-loader" => runtime,
                _ => false,
            };
            let mut words = words.into_iter();
            while let Some(word) = words.next() {
                if flag(word) {
                    named.extend(words.next().map(str::to_owned));
                } else if let Some((name, value)) = word.split_once('=')
                    && flag(name)
                {
                    named.push(value.to_owned());
                }
            }
        }
    }
    named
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

/// What a `tsconfig*.json` or `jsconfig*.json` (`text`) extends, as written (a string or an
/// array of them): each is read too, its `paths` keys aliases ([`manifest_aliases`]).
pub(crate) fn tsconfig_extends(text: &str) -> Vec<String> {
    let Some(value) = parse_jsonc(text) else {
        return Vec::new();
    };
    match value.get("extends") {
        Some(serde_json::Value::String(extended)) => vec![extended.clone()],
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether a code file importing `specifier` drives a bundler ([`BUNDLERS`]): its aliases are
/// read and its text watched as a config's, and so are the files it imports.
pub(crate) fn is_bundler(specifier: &str) -> bool {
    BUNDLERS.contains(&specifier)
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
