//! What the development server's page loads besides the project's own modules, read from the
//! root's Vite config as written, never run (lane B, part 6): the input of the program fact
//! (`crate::instrumentation`), which asks only "may any module the page loads install a hook
//! that breaks a premise" (`solid_semantic::instrumentation::Premise`). Unlike the compile
//! reading ([`super::compile::root_compile`]), nothing here is about how Solid compiles: only
//! what a key may add to the page (a module, code, a redirected import) is read, and every key
//! that cannot is passed over whatever its value.
//!
//! # The program
//!
//! The page of `vite` (`vite dev`) at the root, mode `development`, command `serve`: the
//! program in which Solid's development build runs (a production build never throws). The
//! repository holds no other program that may load the modules ([`page`]'s first reasons:
//! exactly one config of Vite's names at the root, no other at the root, no script running
//! `vite` with another config, root or mode, no workspace, no other config or programmatic build
//! anywhere in the repository, [`super::compile::sole_vite_app`]); `@solidjs/vite-plugin`
//! installed at a 3.0.x release (the one read: [`super::compile::read_plugin_installed`]).
//!
//! # The config
//!
//! Its default export: an object literal, `defineConfig(object)`, or `defineConfig(fn)` with
//! `fn` an arrow or function returning an object literal (an expression body, or a body whose
//! last statement returns one after declarations alone), its parameter read as Vite calls it
//! for the development server (`command: "serve"`, `mode: "development"`, `isPreview: false`,
//! `isSsrBuild: false`); an identifier bound to one of those by a top-level `const`. A value is
//! read through `?:`, `&&`, `||` and `!`, `===`/`!==`/`==`/`!=` of strings and booleans:
//! [`Value::Unknown`] when the condition is not decided (`process.env.X`), where every branch
//! must then be read as safe.
//!
//! Each key of the object:
//!
//! - **passed over** (no module or code added, whatever the value): `server` but its
//!   `proxy` ([`Page::proxies`]), `preview`, `base`, `cacheDir`, `clearScreen`, `logLevel`,
//!   `appType`, `envDir`, `envPrefix` (data in `import.meta.env`), `css`, `json`,
//!   `assetsInclude`, `worker` (another realm), `ssr` and `test` (other programs),
//!   `customLogger`, `optimizeDeps` but its `esbuildOptions` and `rolldownOptions` (plugins
//!   that rewrite dependencies), `build` but its `rollupOptions` and `rolldownOptions` holding
//!   `plugins` (a `--mode development` build runs them);
//! - **`define`**: each value data once Vite inserts it (a string literal or a template with no
//!   substitution that parses as JSON, a number, a boolean, `null`, `JSON.stringify(…)`), or
//!   anything else (code) refuses;
//! - **`resolve`**: `alias` (an object of string keys, or an array of `{ find, replacement }`
//!   with string `find`s), each replacement a bare specifier or a path read statically
//!   (`path.resolve`/`path.join`/`resolve`/`join` of literals, `__dirname`,
//!   `import.meta.dirname` and a `const` bound to the config's directory;
//!   `fileURLToPath(new URL(literal, import.meta.url))`): [`Page::aliases`], applied as Vite's
//!   alias plugin applies them (the first whose `find` is the specifier or a path prefix of it);
//!   `dedupe`, `preserveSymlinks`, `tsconfigPaths` passed over; any other (`conditions`,
//!   `extensions`, `mainFields`: another file of a package) refuses;
//! - **`plugins`**: an array (nested arrays flattened, `false`/`null`/`undefined` dropped, each
//!   branch of a conditional read), each element one of
//!   - `@solidjs/vite-plugin`'s default export ([`solid_plugin`]),
//!   - `@tailwindcss/vite`'s default export, at 4.3.3 or 4.3.5 (read: three plugins, `scan`
//!     with `configResolved` and `configureServer` that only keep the config and the server,
//!     `generate:serve` and `generate:build` whose `transform` filter includes `.css` ids
//!     alone; [`TAILWIND_READ`]),
//!   - `vite-tsconfig-paths`'s default export called with no argument, at 6.1.1 (read:
//!     `resolveId` by the `tsconfig.json` `paths` the project's resolver follows too,
//!     `configResolved`, `configureServer` and `buildStart` that only load the tsconfigs; no
//!     `transform`, `load` or `transformIndexHtml`),
//!   - a plugin object written in the config (in place, or a `const`) applied only to builds
//!     (`apply: "build"`), or whose every key is one that adds nothing to the page (`name`,
//!     `enforce`, `apply`, and the build-output hooks [`OUTPUT_HOOKS`]);
//!
//!   any other plugin (another package's, one from the project's own code, a call of a local
//!   function) may transform the page's modules, and refuses;
//! - any other key (`root`, `publicDir`, `mode`, `esbuild`, `oxc`, `environments`,
//!   `experimental`, a spread, a computed key) refuses.
//!
//! # Solid's plugin
//!
//! [`solid_plugin`]: called with no argument or an object literal of statically named
//! properties. Under the development server it injects the performance tracks (on unless the
//! installed `@solidjs/web` lacks the subpath, whatever `performanceTracks` says: either way a
//! known module, `crate::instrumentation`), the diagnostics bridge (`diagnostics: false` or
//! `dev: false` off; `true` on; absent, on where the app declares `@solidjs/diagnostics`;
//! anything else may be on) and the refresh runtime (`solid-js/refresh`, on unless
//! `refresh: false`). `start` (its own client entry), `serverFunctions` (client stubs), `env`,
//! `frontends`, `babel` (another compiler's plugins), `observe` and `dev` other than absent,
//! `true` or `false` refuse, and `solid.moduleName` other than one of Solid's runtime entries
//! (a custom renderer's module, which compiled JSX loads). `dev: false` is the production
//! build: nothing throws there, and it refuses (no premise to prove).

use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use rustc_hash::FxHashMap;
use serde_json::Value as Json;

use super::compile;

/// The build-output hooks a plugin written in the config may have: they run when `vite build`
/// writes its output, never on the development server's page.
pub const OUTPUT_HOOKS: &[&str] = &[
    "augmentChunkHash",
    "banner",
    "closeBundle",
    "footer",
    "generateBundle",
    "intro",
    "outputOptions",
    "outro",
    "renderChunk",
    "renderStart",
    "writeBundle",
];

/// The releases of `@tailwindcss/vite` read (`dist/index.mjs`, sha256 `f8066282…` for 4.3.3,
/// `ddfead32…` for 4.3.5).
pub const TAILWIND_READ: &[&str] = &["4.3.3", "4.3.5"];

/// The release of `vite-tsconfig-paths` read.
pub const TSCONFIG_PATHS_READ: &str = "6.1.1";

/// What the page loads besides the project's modules and Solid's runtime.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// `resolve.alias`, in order.
    pub aliases: Vec<Alias>,
    /// `server.proxy`'s paths: a module served under one is another server's.
    pub proxies: Vec<String>,
    /// Whether the diagnostics bridge may be injected regardless of the app's manifest
    /// (`diagnostics` other than absent or `false`).
    pub diagnostics_forced: bool,
    /// Whether `diagnostics: false` or `dev: false` turns the bridge off.
    pub diagnostics_off: bool,
    /// Whether the page's imports follow the `tsconfig.json` `paths` (`vite-tsconfig-paths`,
    /// `resolve.tsconfigPaths`).
    pub tsconfig_paths: bool,
    /// The config's path.
    pub config: PathBuf,
}

/// One `resolve.alias` entry: a specifier equal to `find`, or starting with `find` and `/`, has
/// that part replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alias {
    pub find: String,
    pub replacement: Replacement,
}

/// An alias's replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// An absolute path.
    Path(PathBuf),
    /// A bare specifier (`@solidjs/web`).
    Specifier(String),
}

impl Page {
    /// `specifier` as the aliases rewrite it: `None` where none applies.
    pub fn alias(&self, specifier: &str) -> Option<String> {
        self.aliases.iter().find_map(|alias| {
            let rest = specifier.strip_prefix(alias.find.as_str())?;
            if !(rest.is_empty() || rest.starts_with('/')) {
                return None;
            }
            Some(match &alias.replacement {
                Replacement::Path(path) => format!("{}{rest}", path.to_string_lossy()),
                Replacement::Specifier(to) => format!("{to}{rest}"),
            })
        })
    }
}

/// The page at `root` ([module documentation](self)), or why it is not read.
pub fn page(root: &Path) -> Result<Page, Vec<String>> {
    let configs = compile::configs_in(root);
    let config = match configs.as_slice() {
        [config] => config.clone(),
        [] => return Err(vec!["no Vite config at the root".to_owned()]),
        _ => return Err(vec!["more than one Vite config at the root".to_owned()]),
    };
    let mut reasons = Vec::new();
    if compile::other_configs_at(root, &config).0 {
        reasons
            .push("another config of Vite's names at the root (a command may read it)".to_owned());
    }
    if compile::scripts_elsewhere(root).0 {
        reasons.push("a script runs vite with another config, root or mode".to_owned());
    }
    if compile::in_workspace(root) {
        reasons.push("the root lies in a workspace (another app may load its modules)".to_owned());
    } else {
        match compile::repository(root) {
            None => reasons.push("the root lies in no one repository".to_owned()),
            Some(repository) => {
                if !compile::sole_vite_app(root, repository) {
                    reasons.push(
                        "another config or a programmatic build in the repository may load the modules"
                            .to_owned(),
                    );
                }
            }
        }
    }
    if !compile::read_plugin_installed(root) {
        reasons.push(
            "@solidjs/vite-plugin is not installed at a 3.0.x release (what its development server injects is read there)"
                .to_owned(),
        );
    }
    let page = match std::fs::read_to_string(&config) {
        Ok(text) => read(root, &config, &text),
        Err(error) => Err(vec![format!("the Vite config is unreadable: {error}")]),
    };
    match page {
        Ok(page) if reasons.is_empty() => Ok(page),
        Ok(_) => Err(reasons),
        Err(more) => {
            reasons.extend(more);
            Err(reasons)
        }
    }
}

/// [`page`]'s reading of the config's text alone (the installed packages it names are looked
/// up from `root`).
pub fn read(root: &Path, config: &Path, text: &str) -> Result<Page, Vec<String>> {
    let allocator = Allocator::default();
    let path = config.to_string_lossy();
    let source_type = solid_syntax::source_type(&path)
        .map_err(|_| vec!["the Vite config is of no JavaScript dialect".to_owned()])?;
    let module = solid_syntax::parse_source(&allocator, allocator.alloc_str(text), source_type)
        .map_err(|error| vec![format!("the Vite config does not parse: {}", error.message)])?;
    let directory = config.parent().unwrap_or(root).to_path_buf();
    let mut reader = Reader::new(&module.program, root, directory, config.to_path_buf());
    let object = reader.config_object();
    match object {
        Some(object) => reader.object(object),
        None => reader.refuse(
            "the config's default export is not an object literal, `defineConfig(object)` or `defineConfig(fn)` returning one",
        ),
    }
    if reader.reasons.is_empty() {
        Ok(reader.page)
    } else {
        reader.reasons.sort();
        reader.reasons.dedup();
        Err(reader.reasons)
    }
}

/// A value read statically.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Bool(bool),
    Str(String),
    Num,
    Nullish,
    /// An object or array, or a function: truthy.
    Truthy,
    Unknown,
}

impl Value {
    fn truthy(&self) -> Option<bool> {
        match self {
            Value::Bool(flag) => Some(*flag),
            Value::Str(text) => Some(!text.is_empty()),
            Value::Nullish => Some(false),
            Value::Truthy => Some(true),
            Value::Num | Value::Unknown => None,
        }
    }
}

/// What a binding of the config module is: an import, a `const`'s initializer, the config
/// function's parameter (or one of its destructured names).
enum Binding<'b, 'a> {
    Import {
        source: &'b str,
        imported: &'b str,
    },
    Const(&'b Expression<'a>),
    /// The config function's whole parameter (`env`).
    Env,
    /// One of its destructured names, by the property read.
    EnvField(&'b str),
    /// The config's directory (`const root = dirname(fileURLToPath(import.meta.url))`).
    Directory,
}

struct Reader<'b, 'a> {
    program: &'b Program<'a>,
    root: PathBuf,
    directory: PathBuf,
    bindings: FxHashMap<&'b str, Binding<'b, 'a>>,
    page: Page,
    reasons: Vec<String>,
}

impl<'b, 'a> Reader<'b, 'a> {
    fn new(program: &'b Program<'a>, root: &Path, directory: PathBuf, config: PathBuf) -> Self {
        let mut reader = Reader {
            program,
            root: root.to_path_buf(),
            directory,
            bindings: FxHashMap::default(),
            page: Page {
                config,
                ..Page::default()
            },
            reasons: Vec::new(),
        };
        reader.bind_top_level();
        reader
    }

    fn refuse(&mut self, why: impl Into<String>) {
        self.reasons.push(why.into());
    }

    /// The module's imports and top-level `const`s (the last declaration of a name wins; a
    /// name declared twice reads as unknown).
    fn bind_top_level(&mut self) {
        for statement in &self.program.body {
            match statement {
                Statement::ImportDeclaration(import) if !import.import_kind.is_type() => {
                    let Some(source) = import.source.value.as_str() else {
                        continue;
                    };
                    for specifier in import.specifiers.iter().flatten() {
                        let (local, imported) = match specifier {
                            ImportDeclarationSpecifier::ImportSpecifier(specifier) => (
                                specifier.local.name.as_str(),
                                specifier.imported.name().as_str(),
                            ),
                            ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                                (specifier.local.name.as_str(), "default")
                            }
                            ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                                (specifier.local.name.as_str(), "*")
                            }
                        };
                        self.bindings
                            .insert(local, Binding::Import { source, imported });
                    }
                }
                Statement::VariableDeclaration(declaration)
                    if declaration.kind == VariableDeclarationKind::Const =>
                {
                    for declarator in &declaration.declarations {
                        if let BindingPattern::BindingIdentifier(name) = &declarator.id
                            && let Some(init) = &declarator.init
                        {
                            let binding = if self.directory_expression(init) {
                                Binding::Directory
                            } else {
                                Binding::Const(init)
                            };
                            self.bindings.insert(name.name.as_str(), binding);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether `name` is bound to an import of `imported` from one of `sources`.
    fn imported(&self, name: &str, sources: &[&str], imported: &str) -> bool {
        matches!(self.bindings.get(name), Some(Binding::Import { source, imported: what })
            if sources.contains(source) && *what == imported)
    }

    /// The object the default export configures, the config function's parameter bound.
    fn config_object(&mut self) -> Option<&'b ObjectExpression<'a>> {
        let program = self.program;
        let exported = program.body.iter().find_map(|statement| match statement {
            Statement::ExportDefaultDeclaration(export) => Some(&export.declaration),
            _ => None,
        })?;
        let mut expression = match exported {
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
            | ExportDefaultDeclarationKind::ClassDeclaration(_)
            | ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => return None,
            other => other.to_expression(),
        };
        for _ in 0..4 {
            match expression.without_parentheses() {
                Expression::ObjectExpression(object) => return Some(object),
                Expression::TSAsExpression(cast) => expression = &cast.expression,
                Expression::TSSatisfiesExpression(cast) => expression = &cast.expression,
                Expression::Identifier(name) => match self.bindings.get(name.name.as_str()) {
                    Some(Binding::Const(init)) => expression = init,
                    _ => return None,
                },
                Expression::CallExpression(call) => {
                    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
                        return None;
                    };
                    if !self.imported(
                        callee.name.as_str(),
                        &["vite", "vitest/config"],
                        "defineConfig",
                    ) {
                        return None;
                    }
                    let [argument] = call.arguments.as_slice() else {
                        return None;
                    };
                    let argument = argument.as_expression()?;
                    match argument.without_parentheses() {
                        Expression::ArrowFunctionExpression(function) => {
                            self.bind_parameters(&function.params)?;
                            return match &function.body {
                                ArrowFunctionBody::FunctionBody(body) => self.returned(body),
                                body => match body.to_expression().without_parentheses() {
                                    Expression::ObjectExpression(object) => Some(object),
                                    _ => None,
                                },
                            };
                        }
                        Expression::FunctionExpression(function) => {
                            self.bind_parameters(&function.params)?;
                            return self.returned(function.body.as_ref()?);
                        }
                        _ => expression = argument,
                    }
                }
                _ => return None,
            }
        }
        None
    }

    /// Binds the config function's parameter: none, an identifier, or an object pattern of
    /// plain names (no rest, no default).
    fn bind_parameters(&mut self, params: &'b FormalParameters<'a>) -> Option<()> {
        if params.rest.is_some() || params.items.len() > 1 {
            return None;
        }
        let Some(param) = params.items.first() else {
            return Some(());
        };
        match &param.pattern {
            BindingPattern::BindingIdentifier(name) => {
                self.bindings.insert(name.name.as_str(), Binding::Env);
            }
            BindingPattern::ObjectPattern(pattern) => {
                if pattern.rest.is_some() {
                    return None;
                }
                for property in &pattern.properties {
                    let PropertyKey::StaticIdentifier(key) = &property.key else {
                        return None;
                    };
                    let BindingPattern::BindingIdentifier(name) = &property.value else {
                        return None;
                    };
                    let field = match key.name.as_str() {
                        "command" => "command",
                        "mode" => "mode",
                        "isPreview" => "isPreview",
                        "isSsrBuild" => "isSsrBuild",
                        _ => return None,
                    };
                    self.bindings
                        .insert(name.name.as_str(), Binding::EnvField(field));
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// The object literal a function body returns (an expression body, or a block whose last
    /// statement returns one after variable declarations).
    fn returned(&mut self, body: &'b FunctionBody<'a>) -> Option<&'b ObjectExpression<'a>> {
        let (last, before) = body.statements.split_last()?;
        if !before
            .iter()
            .all(|statement| matches!(statement, Statement::VariableDeclaration(_)))
        {
            return None;
        }
        for statement in before {
            if let Statement::VariableDeclaration(declaration) = statement
                && declaration.kind == VariableDeclarationKind::Const
            {
                for declarator in &declaration.declarations {
                    if let BindingPattern::BindingIdentifier(name) = &declarator.id
                        && let Some(init) = &declarator.init
                    {
                        self.bindings
                            .insert(name.name.as_str(), Binding::Const(init));
                    }
                }
            }
        }
        let value = match last {
            Statement::ReturnStatement(statement) => statement.argument.as_ref()?,
            _ => return None,
        };
        match value.without_parentheses() {
            Expression::ObjectExpression(object) => Some(object),
            _ => None,
        }
    }

    /// The value of a field of the development server's `env`.
    fn env_field(field: &str) -> Value {
        match field {
            "command" => Value::Str("serve".to_owned()),
            "mode" => Value::Str("development".to_owned()),
            "isPreview" | "isSsrBuild" => Value::Bool(false),
            _ => Value::Nullish,
        }
    }

    /// `expression`'s value, read statically.
    fn value(&self, expression: &Expression<'a>, depth: u8) -> Value {
        if depth > 16 {
            return Value::Unknown;
        }
        match expression.without_parentheses() {
            Expression::BooleanLiteral(flag) => Value::Bool(flag.value),
            Expression::StringLiteral(text) => text
                .value
                .as_str()
                .map_or(Value::Unknown, |text| Value::Str(text.to_owned())),
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
                .quasis
                .first()
                .and_then(|quasi| quasi.value.cooked.as_ref())
                .and_then(|text| text.as_str())
                .map_or(Value::Unknown, |text| Value::Str(text.to_owned())),
            Expression::NumericLiteral(_) => Value::Num,
            Expression::NullLiteral(_) => Value::Nullish,
            Expression::Identifier(name)
                if name.name == "undefined" && !self.bindings.contains_key("undefined") =>
            {
                Value::Nullish
            }
            Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => Value::Truthy,
            Expression::Identifier(name) => match self.bindings.get(name.name.as_str()) {
                Some(Binding::EnvField(field)) => Self::env_field(field),
                Some(Binding::Const(init)) => self.value(init, depth + 1),
                Some(Binding::Env) => Value::Truthy,
                _ => Value::Unknown,
            },
            Expression::StaticMemberExpression(member) => match member.object.without_parentheses()
            {
                Expression::Identifier(object)
                    if matches!(self.bindings.get(object.name.as_str()), Some(Binding::Env)) =>
                {
                    Self::env_field(member.property.name.as_str())
                }
                _ => Value::Unknown,
            },
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                match self.value(&unary.argument, depth + 1).truthy() {
                    Some(flag) => Value::Bool(!flag),
                    None => Value::Unknown,
                }
            }
            Expression::BinaryExpression(binary) if binary.operator.is_equality() => {
                use oxc_syntax::operator::BinaryOperator;
                let left = self.value(&binary.left, depth + 1);
                let right = self.value(&binary.right, depth + 1);
                let strict = matches!(
                    binary.operator,
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                );
                let same = match (&left, &right) {
                    (Value::Str(a), Value::Str(b)) => a == b,
                    (Value::Bool(a), Value::Bool(b)) => a == b,
                    // Review 10 of lane B, B6: `==` converts both to numbers (`'1' == true`
                    // holds); only `===` tells the types apart.
                    (Value::Str(_), Value::Bool(_)) | (Value::Bool(_), Value::Str(_)) if strict => {
                        false
                    }
                    _ => return Value::Unknown,
                };
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::Equality => Value::Bool(same),
                    _ => Value::Bool(!same),
                }
            }
            Expression::LogicalExpression(logical) => {
                use oxc_syntax::operator::LogicalOperator;
                let left = self.value(&logical.left, depth + 1);
                match (logical.operator, left.truthy()) {
                    (LogicalOperator::And, Some(false)) | (LogicalOperator::Or, Some(true)) => left,
                    (LogicalOperator::And, Some(true)) | (LogicalOperator::Or, Some(false)) => {
                        self.value(&logical.right, depth + 1)
                    }
                    _ => Value::Unknown,
                }
            }
            Expression::ConditionalExpression(conditional) => {
                match self.value(&conditional.test, depth + 1).truthy() {
                    Some(true) => self.value(&conditional.consequent, depth + 1),
                    Some(false) => self.value(&conditional.alternate, depth + 1),
                    None => Value::Unknown,
                }
            }
            _ => Value::Unknown,
        }
    }

    /// The expressions `expression` may evaluate to: through a conditional or a logical
    /// operator whose test is not decided, each branch (`a && b`: `a` falsy, or `b`).
    fn branches(&self, expression: &'b Expression<'a>, out: &mut Vec<&'b Expression<'a>>) {
        use oxc_syntax::operator::LogicalOperator;
        match expression.without_parentheses() {
            Expression::ConditionalExpression(conditional) => {
                match self.value(&conditional.test, 0).truthy() {
                    Some(true) => self.branches(&conditional.consequent, out),
                    Some(false) => self.branches(&conditional.alternate, out),
                    None => {
                        self.branches(&conditional.consequent, out);
                        self.branches(&conditional.alternate, out);
                    }
                }
            }
            Expression::LogicalExpression(logical) => {
                match (logical.operator, self.value(&logical.left, 0).truthy()) {
                    (LogicalOperator::And, Some(false)) | (LogicalOperator::Or, Some(true)) => {
                        self.branches(&logical.left, out)
                    }
                    (LogicalOperator::And, Some(true)) | (LogicalOperator::Or, Some(false)) => {
                        self.branches(&logical.right, out)
                    }
                    (LogicalOperator::And, None) => {
                        // `a && b`: `b`, or `a` itself when falsy (a value Vite drops only if
                        // it is falsy, which it is then).
                        out.push(&logical.left);
                        self.branches(&logical.right, out);
                    }
                    _ => {
                        self.branches(&logical.left, out);
                        self.branches(&logical.right, out);
                    }
                }
            }
            Expression::Identifier(name) => match self.bindings.get(name.name.as_str()) {
                Some(Binding::Const(init)) if !std::ptr::eq(*init, expression) => {
                    self.branches(init, out)
                }
                _ => out.push(expression),
            },
            Expression::TSAsExpression(cast) => self.branches(&cast.expression, out),
            Expression::TSSatisfiesExpression(cast) => self.branches(&cast.expression, out),
            _ => out.push(expression),
        }
    }

    /// The object literals `expression` may be (`None` where one branch is anything else but
    /// nothing: `undefined`, `null`, `false`).
    fn objects(&self, expression: &'b Expression<'a>) -> Option<Vec<&'b ObjectExpression<'a>>> {
        let mut branches = Vec::new();
        self.branches(expression, &mut branches);
        let mut objects = Vec::new();
        for branch in branches {
            match branch.without_parentheses() {
                Expression::ObjectExpression(object) => objects.push(&**object),
                other => {
                    if self.value(other, 0).truthy() != Some(false) {
                        return None;
                    }
                }
            }
        }
        Some(objects)
    }

    /// The statically named properties of `object` (`None` for a spread, a computed key, an
    /// accessor).
    fn properties(object: &'b ObjectExpression<'a>) -> Option<Vec<(&'b str, &'b Expression<'a>)>> {
        let mut out = Vec::new();
        for item in &object.properties {
            match item {
                ObjectPropertyKind::ObjectProperty(property) => {
                    let name = match &property.key {
                        PropertyKey::StaticIdentifier(key) => key.name.as_str(),
                        PropertyKey::StaticStringLiteral(key) => key.value.as_str()?,
                        _ => return None,
                    };
                    if name == "__proto__" {
                        return None;
                    }
                    out.push((name, &property.value));
                }
                _ => return None,
            }
        }
        Some(out)
    }

    /// The config object's keys ([module documentation](self), "The config").
    fn object(&mut self, object: &'b ObjectExpression<'a>) {
        let Some(properties) = Self::properties(object) else {
            return self.refuse("the config object has a spread, a computed key or an accessor");
        };
        for (name, value) in properties {
            match name {
                "preview" | "base" | "cacheDir" | "clearScreen" | "logLevel" | "appType"
                | "envDir" | "envPrefix" | "css" | "json" | "assetsInclude" | "worker" | "ssr"
                | "test" | "customLogger" => {}
                "server" => self.server(value),
                "optimizeDeps" => self.nested(
                    value,
                    "optimizeDeps",
                    &["esbuildOptions", "rolldownOptions"],
                ),
                "build" => self.build(value),
                "define" => self.define(value),
                "resolve" => self.resolve(value),
                "plugins" => self.plugins(value),
                other => self.refuse(format!(
                    "the config's `{other}` may add code or move the page"
                )),
            }
        }
    }

    /// An object (any branch) whose keys `refused` refuse, any other passed over.
    fn nested(&mut self, value: &'b Expression<'a>, key: &str, refused: &[&str]) {
        let Some(objects) = self.objects(value) else {
            return self.refuse(format!("`{key}` is not read as an object"));
        };
        for object in objects {
            let Some(properties) = Self::properties(object) else {
                return self.refuse(format!(
                    "`{key}` has a spread, a computed key or an accessor"
                ));
            };
            for (name, _) in properties {
                if refused.contains(&name) {
                    self.refuse(format!("`{key}.{name}` may rewrite modules"));
                }
            }
        }
    }

    fn build(&mut self, value: &'b Expression<'a>) {
        let Some(objects) = self.objects(value) else {
            return self.refuse("`build` is not read as an object");
        };
        for object in objects {
            let Some(properties) = Self::properties(object) else {
                return self.refuse("`build` has a spread, a computed key or an accessor");
            };
            for (name, value) in properties {
                if matches!(name, "rollupOptions" | "rolldownOptions") {
                    self.nested(value, name, &["plugins"]);
                }
            }
        }
    }

    fn server(&mut self, value: &'b Expression<'a>) {
        let Some(objects) = self.objects(value) else {
            return self.refuse("`server` is not read as an object");
        };
        for object in objects {
            let Some(properties) = Self::properties(object) else {
                return self.refuse("`server` has a spread, a computed key or an accessor");
            };
            for (name, value) in properties {
                if name != "proxy" {
                    continue;
                }
                let Some(proxies) = self.objects(value) else {
                    self.refuse("`server.proxy` is not read as an object");
                    continue;
                };
                for proxy in proxies {
                    let Some(entries) = Self::properties(proxy) else {
                        self.refuse("`server.proxy` has a spread, a computed key or an accessor");
                        continue;
                    };
                    for (path, _) in entries {
                        if !path.starts_with('/') || path == "/" {
                            self.refuse(format!(
                                "`server.proxy` serves `{path}` from another server (the page's modules may be among them)"
                            ));
                        } else {
                            self.page.proxies.push(path.to_owned());
                        }
                    }
                }
            }
        }
    }

    fn define(&mut self, value: &'b Expression<'a>) {
        let Some(objects) = self.objects(value) else {
            return self.refuse("`define` is not read as an object");
        };
        for object in objects {
            let Some(properties) = Self::properties(object) else {
                return self.refuse("`define` has a spread, a computed key or an accessor");
            };
            for (name, value) in properties {
                let data = match value.without_parentheses() {
                    Expression::StringLiteral(text) => text
                        .value
                        .as_str()
                        .is_some_and(|text| serde_json::from_str::<Json>(text).is_ok()),
                    Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                        template
                            .quasis
                            .first()
                            .and_then(|quasi| quasi.value.cooked.as_ref())
                            .and_then(|text| text.as_str())
                            .is_some_and(|text| serde_json::from_str::<Json>(text).is_ok())
                    }
                    Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_) => true,
                    Expression::CallExpression(call) => {
                        // `JSON.stringify(x)`: JSON text, or `undefined` (which Vite leaves out).
                        matches!(call.callee.without_parentheses(),
                            Expression::StaticMemberExpression(member)
                                if member.property.name == "stringify"
                                    && matches!(member.object.without_parentheses(),
                                        Expression::Identifier(json) if json.name == "JSON"
                                            && !self.bindings.contains_key("JSON")))
                    }
                    _ => false,
                };
                if !data {
                    self.refuse(format!("`define`'s `{name}` may insert code"));
                }
            }
        }
    }

    fn resolve(&mut self, value: &'b Expression<'a>) {
        let Some(objects) = self.objects(value) else {
            return self.refuse("`resolve` is not read as an object");
        };
        for object in objects {
            let Some(properties) = Self::properties(object) else {
                return self.refuse("`resolve` has a spread, a computed key or an accessor");
            };
            for (name, value) in properties {
                match name {
                    "dedupe" | "preserveSymlinks" => {}
                    "tsconfigPaths" => {
                        if self.value(value, 0).truthy() != Some(false) {
                            self.page.tsconfig_paths = true;
                        }
                    }
                    "alias" => self.alias(value),
                    other => self.refuse(format!(
                        "`resolve.{other}` may resolve another file of a package"
                    )),
                }
            }
        }
    }

    fn alias(&mut self, value: &'b Expression<'a>) {
        let mut branches = Vec::new();
        self.branches(value, &mut branches);
        if branches.len() != 1 {
            return self.refuse("`resolve.alias` depends on a condition not read");
        }
        match branches[0].without_parentheses() {
            Expression::ObjectExpression(object) => {
                let Some(properties) = Self::properties(object) else {
                    return self
                        .refuse("`resolve.alias` has a spread, a computed key or an accessor");
                };
                for (find, replacement) in properties {
                    self.alias_entry(find, replacement);
                }
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    let Some(Expression::ObjectExpression(entry)) =
                        element.as_expression().map(Expression::without_parentheses)
                    else {
                        return self.refuse("a `resolve.alias` entry is not an object literal");
                    };
                    let Some(properties) = Self::properties(entry) else {
                        return self
                            .refuse("a `resolve.alias` entry has a spread or a computed key");
                    };
                    let mut find = None;
                    let mut replacement = None;
                    for (name, value) in properties {
                        match name {
                            "find" => find = Some(value),
                            "replacement" => replacement = Some(value),
                            other => {
                                return self.refuse(format!(
                                    "a `resolve.alias` entry's `{other}` (another resolver)"
                                ));
                            }
                        }
                    }
                    let (Some(find), Some(replacement)) = (find, replacement) else {
                        return self
                            .refuse("a `resolve.alias` entry lacks `find` or `replacement`");
                    };
                    let Value::Str(find) = self.value(find, 0) else {
                        return self
                            .refuse("a `resolve.alias` entry's `find` is no string (a RegExp)");
                    };
                    self.alias_entry(&find, replacement);
                }
            }
            _ => self.refuse("`resolve.alias` is not an object or array literal"),
        }
    }

    fn alias_entry(&mut self, find: &str, replacement: &'b Expression<'a>) {
        if find.is_empty() {
            return self.refuse("a `resolve.alias` entry finds every specifier");
        }
        match self.path(replacement, 0) {
            Some(PathValue::Absolute(path)) => self.page.aliases.push(Alias {
                find: find.to_owned(),
                replacement: Replacement::Path(path),
            }),
            Some(PathValue::Literal(text)) if !text.starts_with('.') && !text.is_empty() => {
                self.page.aliases.push(Alias {
                    find: find.to_owned(),
                    replacement: Replacement::Specifier(text),
                })
            }
            _ => self.refuse(format!(
                "`resolve.alias`'s `{find}` is replaced by a path not read statically"
            )),
        }
    }

    /// A path expression's value: an absolute path, or a literal (absolute or a specifier).
    fn path(&self, expression: &Expression<'a>, depth: u8) -> Option<PathValue> {
        if depth > 8 {
            return None;
        }
        match expression.without_parentheses() {
            Expression::StringLiteral(text) => {
                let text = text.value.as_str()?.to_owned();
                Some(if Path::new(&text).is_absolute() {
                    PathValue::Absolute(PathBuf::from(text))
                } else {
                    PathValue::Literal(text)
                })
            }
            Expression::TemplateLiteral(_) => match self.value(expression, 0) {
                Value::Str(text) => Some(PathValue::Literal(text)),
                _ => None,
            },
            Expression::Identifier(name) if name.name == "__dirname" => {
                Some(PathValue::Absolute(self.directory.clone()))
            }
            Expression::Identifier(name) => match self.bindings.get(name.name.as_str()) {
                Some(Binding::Directory) => Some(PathValue::Absolute(self.directory.clone())),
                Some(Binding::Const(init)) => self.path(init, depth + 1),
                _ => None,
            },
            Expression::StaticMemberExpression(member)
                if member.property.name == "dirname"
                    && matches!(member.object, Expression::ImportMeta(_)) =>
            {
                Some(PathValue::Absolute(self.directory.clone()))
            }
            Expression::CallExpression(call) => {
                let callee = call.callee.without_parentheses();
                let function = match callee {
                    Expression::Identifier(name) => match self.bindings.get(name.name.as_str()) {
                        Some(Binding::Import { source, imported })
                            if matches!(*source, "path" | "node:path" | "url" | "node:url") =>
                        {
                            *imported
                        }
                        _ => return None,
                    },
                    Expression::StaticMemberExpression(member) => {
                        let Expression::Identifier(object) = member.object.without_parentheses()
                        else {
                            return None;
                        };
                        match self.bindings.get(object.name.as_str()) {
                            Some(Binding::Import { source, imported })
                                if matches!(*source, "path" | "node:path")
                                    && matches!(*imported, "default" | "*") =>
                            {
                                member.property.name.as_str()
                            }
                            _ => return None,
                        }
                    }
                    _ => return None,
                };
                match function {
                    "resolve" | "join" => {
                        let mut path = if function == "resolve" {
                            self.root.clone()
                        } else {
                            PathBuf::new()
                        };
                        for argument in &call.arguments {
                            let argument = argument.as_expression()?;
                            match self.path(argument, depth + 1)? {
                                PathValue::Absolute(absolute) => path = absolute,
                                PathValue::Literal(part) => path.push(part),
                            }
                        }
                        if !path.is_absolute() {
                            return None;
                        }
                        Some(PathValue::Absolute(normalize(&path)))
                    }
                    "fileURLToPath" => {
                        let [argument] = call.arguments.as_slice() else {
                            return None;
                        };
                        self.url(argument.as_expression()?)
                    }
                    "dirname" => {
                        let [argument] = call.arguments.as_slice() else {
                            return None;
                        };
                        let argument = argument.as_expression()?;
                        // `dirname(fileURLToPath(import.meta.url))`.
                        self.directory_expression_call(argument)
                            .then(|| PathValue::Absolute(self.directory.clone()))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// `new URL(literal, import.meta.url)`'s path.
    fn url(&self, expression: &Expression<'a>) -> Option<PathValue> {
        let Expression::NewExpression(new) = expression.without_parentheses() else {
            return None;
        };
        if !matches!(new.callee.without_parentheses(), Expression::Identifier(name) if name.name == "URL")
        {
            return None;
        }
        let [relative, base] = new.arguments.as_slice() else {
            return None;
        };
        if !Self::meta_url(base.as_expression()?) {
            return None;
        }
        let Value::Str(relative) = self.value(relative.as_expression()?, 0) else {
            return None;
        };
        let file = self.page.config.clone();
        let mut path = file.parent()?.to_path_buf();
        path.push(relative.trim_end_matches('/'));
        Some(PathValue::Absolute(normalize(&path)))
    }

    /// `import.meta.url`.
    fn meta_url(expression: &Expression<'_>) -> bool {
        matches!(expression.without_parentheses(), Expression::StaticMemberExpression(member)
            if member.property.name == "url" && matches!(member.object, Expression::ImportMeta(_)))
    }

    /// Whether `expression` is the config's directory: `dirname(fileURLToPath(import.meta.url))`,
    /// `path.dirname(…)`, `fileURLToPath(new URL(".", import.meta.url))`, `import.meta.dirname`.
    fn directory_expression(&self, expression: &Expression<'a>) -> bool {
        match expression.without_parentheses() {
            Expression::StaticMemberExpression(member) => {
                member.property.name == "dirname"
                    && matches!(member.object, Expression::ImportMeta(_))
            }
            Expression::CallExpression(call) => {
                let name = match call.callee.without_parentheses() {
                    Expression::Identifier(name) => name.name.as_str(),
                    Expression::StaticMemberExpression(member) => member.property.name.as_str(),
                    _ => return false,
                };
                match (name, call.arguments.as_slice()) {
                    ("dirname", [argument]) => argument
                        .as_expression()
                        .is_some_and(|argument| self.directory_expression_call(argument)),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `fileURLToPath(import.meta.url)` (the config's file), read for `dirname`.
    fn directory_expression_call(&self, expression: &Expression<'a>) -> bool {
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return false;
        };
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return false;
        };
        self.imported(callee.name.as_str(), &["url", "node:url"], "fileURLToPath")
            && matches!(call.arguments.as_slice(), [argument]
                if argument.as_expression().is_some_and(Self::meta_url))
    }

    fn plugins(&mut self, value: &'b Expression<'a>) {
        let mut branches = Vec::new();
        self.branches(value, &mut branches);
        for branch in branches {
            match branch.without_parentheses() {
                Expression::ArrayExpression(array) => self.plugin_array(array, 0),
                other if self.value(other, 0).truthy() == Some(false) => {}
                _ => self.refuse("`plugins` is not read as an array"),
            }
        }
    }

    fn plugin_array(&mut self, array: &'b ArrayExpression<'a>, depth: u8) {
        if depth > 4 {
            return self.refuse("`plugins` nests too deep");
        }
        for element in &array.elements {
            let expression = match element {
                ArrayExpressionElement::SpreadElement(spread) => &spread.argument,
                ArrayExpressionElement::Elision(_) => continue,
                element => element.to_expression(),
            };
            let mut branches = Vec::new();
            self.branches(expression, &mut branches);
            for branch in branches {
                self.plugin(branch, depth);
            }
        }
    }

    fn plugin(&mut self, expression: &'b Expression<'a>, depth: u8) {
        match expression.without_parentheses() {
            Expression::ArrayExpression(array) => self.plugin_array(array, depth + 1),
            Expression::ObjectExpression(object) => self.plugin_object(object),
            Expression::CallExpression(call) => self.plugin_call(call),
            other if self.value(other, 0).truthy() == Some(false) => {}
            _ => self
                .refuse("a plugin not read (neither a known package's nor written in the config)"),
        }
    }

    /// A plugin object written in the config.
    fn plugin_object(&mut self, object: &'b ObjectExpression<'a>) {
        let mut build_only = false;
        let mut others = Vec::new();
        for item in &object.properties {
            let key = match item {
                ObjectPropertyKind::ObjectProperty(property) => Some(&property.key),
                ObjectPropertyKind::MethodProperty(method) => Some(&method.key),
                ObjectPropertyKind::SpreadProperty(_) => None,
            };
            let name = key.and_then(|key| match key {
                PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
                PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
                _ => None,
            });
            let Some(name) = name else {
                return self
                    .refuse("a plugin written in the config has a spread or a computed key");
            };
            if name == "apply"
                && let ObjectPropertyKind::ObjectProperty(property) = item
                && self.value(&property.value, 0) == Value::Str("build".to_owned())
            {
                build_only = true;
            }
            if !matches!(name, "name" | "enforce" | "apply") && !OUTPUT_HOOKS.contains(&name) {
                others.push(name);
            }
        }
        if !build_only && let Some(hook) = others.first() {
            self.refuse(format!(
                "a plugin written in the config has `{hook}` (it may change the page's modules)"
            ));
        }
    }

    /// A plugin made by a call of an imported factory.
    fn plugin_call(&mut self, call: &'b CallExpression<'a>) {
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return self.refuse("a plugin made by a call not read");
        };
        let Some(Binding::Import { source, imported }) = self.bindings.get(callee.name.as_str())
        else {
            return self.refuse(format!(
                "a plugin made by `{}` (not a known package's factory)",
                callee.name
            ));
        };
        let (source, imported) = (*source, *imported);
        match (source, imported) {
            ("@solidjs/vite-plugin", "default") => self.solid_plugin(call),
            ("@tailwindcss/vite", "default") => {
                if !call.arguments.is_empty()
                    && !matches!(call.arguments.as_slice(), [argument]
                        if argument.as_expression().is_some_and(|argument|
                            matches!(argument.without_parentheses(), Expression::ObjectExpression(_))))
                {
                    self.refuse("@tailwindcss/vite called with options not read");
                }
                match installed_version(&self.root, "@tailwindcss/vite") {
                    Some(version) if TAILWIND_READ.contains(&version.as_str()) => {}
                    Some(version) => self.refuse(format!(
                        "@tailwindcss/vite {version} is not a release read ({})",
                        TAILWIND_READ.join(", ")
                    )),
                    None => self.refuse("@tailwindcss/vite is not installed"),
                }
            }
            ("vite-tsconfig-paths", "default") => {
                self.page.tsconfig_paths = true;
                if !call.arguments.is_empty() {
                    self.refuse("vite-tsconfig-paths called with options (its tsconfigs not read)");
                }
                match installed_version(&self.root, "vite-tsconfig-paths") {
                    Some(version) if version == TSCONFIG_PATHS_READ => {}
                    Some(version) => self.refuse(format!(
                        "vite-tsconfig-paths {version} is not the release read ({TSCONFIG_PATHS_READ})"
                    )),
                    None => self.refuse("vite-tsconfig-paths is not installed"),
                }
            }
            (source, _) => self.refuse(format!(
                "a plugin of `{source}` (its transforms are not read)"
            )),
        }
    }

    /// `@solidjs/vite-plugin`'s options ([module documentation](self), "Solid's plugin").
    fn solid_plugin(&mut self, call: &'b CallExpression<'a>) {
        let options = match call.arguments.as_slice() {
            [] => return,
            [argument] => match argument
                .as_expression()
                .map(Expression::without_parentheses)
            {
                Some(Expression::ObjectExpression(object)) => object,
                _ => {
                    return self.refuse("@solidjs/vite-plugin's options are not an object literal");
                }
            },
            _ => return self.refuse("@solidjs/vite-plugin called with more than one argument"),
        };
        let Some(properties) = Self::properties(options) else {
            return self.refuse(
                "@solidjs/vite-plugin's options have a spread, a computed key or an accessor",
            );
        };
        for (name, value) in properties {
            let read = self.value(value, 0);
            match name {
                "include" | "exclude" | "extensions" | "ssr" | "performanceTracks" | "refresh"
                | "compiler" | "css" | "checks" | "hmrFacts" => {}
                "diagnostics" => match read {
                    Value::Bool(false) => self.page.diagnostics_off = true,
                    Value::Nullish => {}
                    _ => self.page.diagnostics_forced = true,
                },
                "dev" => match read {
                    Value::Bool(true) | Value::Nullish => {}
                    Value::Bool(false) => self.refuse(
                        "@solidjs/vite-plugin's `dev: false` (the production build, which throws nothing)",
                    ),
                    _ => self.refuse("@solidjs/vite-plugin's `dev` is not read"),
                },
                "start" | "serverFunctions" | "observe" => match read {
                    Value::Bool(false) | Value::Nullish => {}
                    _ => self.refuse(format!(
                        "@solidjs/vite-plugin's `{name}` (its own entries, stubs or build)"
                    )),
                },
                "solid" => self.solid_compiler(value),
                other => self.refuse(format!(
                    "@solidjs/vite-plugin's `{other}` (another compiler, entries or modules)"
                )),
            }
        }
    }

    /// The `solid` object: `moduleName` one of Solid's runtime entries or absent, no
    /// `generate: "universal"`.
    fn solid_compiler(&mut self, value: &'b Expression<'a>) {
        let Some(objects) = self.objects(value) else {
            return self.refuse("@solidjs/vite-plugin's `solid` is not read as an object");
        };
        for object in objects {
            let Some(properties) = Self::properties(object) else {
                return self
                    .refuse("@solidjs/vite-plugin's `solid` has a spread or a computed key");
            };
            for (name, value) in properties {
                match (name, self.value(value, 0)) {
                    ("moduleName", Value::Str(module))
                        if solid_semantic::instrumentation::solid_module(&module) => {}
                    ("moduleName", _) => self.refuse(
                        "`solid.moduleName` is not one of Solid's runtime entries (compiled JSX loads it)",
                    ),
                    ("generate", Value::Str(generate)) if generate != "universal" => {}
                    ("generate", _) => self.refuse("`solid.generate` is not read as dom or ssr"),
                    _ => {}
                }
            }
        }
    }
}

/// A path expression's value ([`Reader::path`]).
enum PathValue {
    Absolute(PathBuf),
    Literal(String),
}

/// `path` with `.` and `..` components folded.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The version of `package` installed where Node resolves it from `root` (its `package.json`
/// in a `node_modules` at the root or above it).
pub fn installed_version(root: &Path, package: &str) -> Option<String> {
    let manifest = root
        .ancestors()
        .map(|directory| {
            directory
                .join("node_modules")
                .join(package)
                .join("package.json")
        })
        .find(|manifest| manifest.exists())?;
    let text = std::fs::read_to_string(manifest).ok()?;
    let json: Json = serde_json::from_str(&text).ok()?;
    (json.get("name").and_then(Json::as_str) == Some(package))
        .then(|| {
            json.get("version")
                .and_then(Json::as_str)
                .map(str::to_owned)
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_config(text: &str) -> Result<Page, Vec<String>> {
        read(Path::new("/app"), Path::new("/app/vite.config.ts"), text)
    }

    #[test]
    fn plain_configs_read() {
        let page = read_config(
            r#"import { defineConfig } from "vite";
            import solid from "@solidjs/vite-plugin";
            import path from "node:path";
            import { fileURLToPath } from "node:url";
            export default defineConfig(({ mode, command }) => ({
              base: command === "build" ? "/x/" : "/",
              plugins: [solid({ performanceTracks: mode !== "e2e", diagnostics: false }), mode === "e2e" && false],
              resolve: {
                tsconfigPaths: true,
                alias: { "@": path.resolve(__dirname, "./src"), "solid-js/web": "@solidjs/web", "~": fileURLToPath(new URL("./lib", import.meta.url)) },
              },
              define: { __V__: JSON.stringify("1"), __N__: "1", __S__: '"x"' },
              server: { port: Number(process.env.PORT ?? 3000), proxy: { "/api": "http://localhost:8000" } },
              build: { outDir: "dist", sourcemap: true },
              optimizeDeps: { exclude: ["x"] },
              worker: { format: "iife" },
            }));"#,
        )
        .expect("read");
        assert_eq!(page.proxies, ["/api"]);
        assert!(page.diagnostics_off && !page.diagnostics_forced);
        assert_eq!(page.alias("@/a/b"), Some("/app/src/a/b".to_owned()));
        assert_eq!(page.alias("@x"), None);
        assert_eq!(page.alias("solid-js/web"), Some("@solidjs/web".to_owned()));
        assert_eq!(page.alias("~/c"), Some("/app/lib/c".to_owned()));
    }

    #[test]
    fn inline_plugins_read_by_their_hooks() {
        let ok = read_config(
            r#"import { defineConfig, type Plugin } from "vite";
            const versions: Plugin = { name: "v", generateBundle() {} };
            export default defineConfig({ plugins: [versions, { name: "w", apply: "build", transform() {} }] });"#,
        );
        assert!(ok.is_ok(), "{ok:?}");
        for (code, why) in [
            (
                r#"export default { plugins: [{ name: "t", transform(c) { return c; } }] };"#,
                "`transform`",
            ),
            (
                r#"import x from "./plugin"; export default { plugins: [x()] };"#,
                "`./plugin`",
            ),
            (
                r#"import x from "vite-plugin-solid"; export default { plugins: [x()] };"#,
                "`vite-plugin-solid`",
            ),
            (
                r#"export default { define: { __X__: "window.hook()" } };"#,
                "`__X__`",
            ),
            (
                r#"export default { define: { __X__: process.env.X } };"#,
                "`__X__`",
            ),
            (
                r#"export default { resolve: { conditions: ["browser"] } };"#,
                "`resolve.conditions`",
            ),
            (
                r#"export default { resolve: { alias: [{ find: /^x/, replacement: "y" }] } };"#,
                "RegExp",
            ),
            (r#"export default { root: "src" };"#, "`root`"),
            (
                r#"export default { esbuild: { jsxInject: "import x" } };"#,
                "`esbuild`",
            ),
            (
                r#"import solid from "@solidjs/vite-plugin"; export default { plugins: [solid({ start: {} })] };"#,
                "`start`",
            ),
            (
                r#"import solid from "@solidjs/vite-plugin"; export default { plugins: [solid({ solid: { moduleName: "./renderer" } })] };"#,
                "moduleName",
            ),
            (
                r#"import solid from "@solidjs/vite-plugin"; export default { plugins: [solid({ babel: {} })] };"#,
                "`babel`",
            ),
            (
                r#"export default { server: { proxy: { "/": "http://x" } } };"#,
                "server.proxy",
            ),
            (
                r#"export default { plugins: process.env.X ? [a()] : [] };"#,
                "a plugin made by `a`",
            ),
            (
                r#"export default { build: { rollupOptions: { plugins: [] } } };"#,
                "rollupOptions.plugins",
            ),
            (r#"const base = {}; export default { ...base };"#, "spread"),
            (
                r#"import { mergeConfig } from "vite"; export default mergeConfig(a, b);"#,
                "default export",
            ),
        ] {
            let reasons = read_config(code).expect_err(code);
            assert!(
                reasons.iter().any(|reason| reason.contains(why)),
                "{code}: {reasons:?}"
            );
        }
    }
}
