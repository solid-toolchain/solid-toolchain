//! A case: the entry module, the modules it imports that the run can load (relative imports that
//! resolve to files), each compiled by both sides in every mode, with what the runner needs to
//! know about them: the free names to stub, the top-level bindings to expose, and the roots to
//! render.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, Declaration, ExportDefaultDeclarationKind, Expression, ModuleExportName,
    Program, Statement,
};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use serde_json::{Value, json};
use solid_diff::{Input, InputKind};

use crate::backend::{Backend, Mode, save};

/// How many modules one case loads at most (the entry and its relative imports).
const MAX_MODULES: usize = 40;
/// Larger files are stubbed instead of loaded.
const MAX_SOURCE: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

/// What a case is made of.
#[derive(Clone, Debug)]
pub struct CaseInput {
    /// The report key (the entry's repository path, or `pairs/<case>`).
    pub key: String,
    pub entry: Input,
    /// Pair cases: the source each side compiles instead of the entry's, per environment
    /// (`[side][server]`).
    pub variants: Option<[[Option<Input>; 2]; 2]>,
}

impl CaseInput {
    pub fn single(entry: Input) -> Self {
        CaseInput {
            key: entry.key(),
            entry,
            variants: None,
        }
    }

    fn source_for(&self, side: Side, mode: Mode) -> &Input {
        if let Some(variants) = &self.variants {
            let [client, server] = &variants[match side {
                Side::A => 0,
                Side::B => 1,
            }];
            if mode.server()
                && let Some(input) = server
            {
                return input;
            }
            if let Some(input) = client {
                return input;
            }
        }
        &self.entry
    }
}

/// Whether the entry is one of Solid's runtime specs, and in which mode it runs.
pub fn spec_mode(input: &Input) -> Option<Mode> {
    let key = input.key();
    if !key.contains("packages/web/test/")
        || !(input.source.contains("\"vitest\"") || input.source.contains("'vitest'"))
    {
        return None;
    }
    Some(if key.contains("/server/") {
        Mode::SsrHydratable
    } else if key.contains("/hydration/") {
        Mode::DomHydratable
    } else {
        Mode::Dom
    })
}

struct Module {
    id: String,
    filename: String,
    imports: BTreeMap<String, String>,
    free: BTreeSet<String>,
    outputs: [[Result<String, String>; 4]; 2],
}

/// Builds the case's JSON for the runner: compiles every module of the graph on both sides.
pub fn build_case(
    case: &CaseInput,
    a: &Backend,
    b: &Backend,
    save_a: Option<&Path>,
    normalize_keys: bool,
    dump: bool,
) -> Value {
    let spec = spec_mode(&case.entry);
    let entry_id = case.key.clone();
    let mut modules: Vec<Module> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    // The ids of the modules in the graph (loaded, or queued to be).
    let mut known: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<(String, Option<Input>)> = VecDeque::new();
    queue.push_back((entry_id.clone(), None));
    seen.insert(case.entry.path.clone());
    while let Some((id, input)) = queue.pop_front() {
        let is_entry = input.is_none();
        let source_for = |side: Side, mode: Mode| -> &Input {
            match &input {
                Some(input) => input,
                None => case.source_for(side, mode),
            }
        };
        let compile = |side: Side, mode: Mode| -> Result<String, String> {
            let input = source_for(side, mode);
            if input.kind == InputKind::Script {
                return Ok(input.source.clone());
            }
            let backend = if side == Side::A { a } else { b };
            let key = if is_entry && case.variants.is_some() {
                format!("{}#{}", input.key(), mode.key())
            } else {
                input.key()
            };
            let output = backend.compile(&key, &input.filename, &input.source, mode);
            if side == Side::A
                && let Some(dir) = save_a
            {
                save(dir, &key, mode, &output);
            }
            output
        };
        let outputs = [Side::A, Side::B].map(|side| Mode::ALL.map(|mode| compile(side, mode)));
        // Free names come from the sources, never from the outputs: a compiler that emits a
        // reference it does not declare must fail with a ReferenceError, not get a stub. TSRX
        // (which oxc does not parse) is read from its outputs, without generated-looking names.
        let mut free = BTreeSet::new();
        let mut specifiers = BTreeSet::new();
        let mut ignored = BTreeSet::new();
        for (index, output) in outputs.iter().flatten().enumerate() {
            let input = source_for(
                if index < 4 { Side::A } else { Side::B },
                Mode::ALL[index % 4],
            );
            if input.kind == InputKind::Tsrx {
                let Ok(code) = output else { continue };
                let mut names = BTreeSet::new();
                analyze(code, "output.tsx", &mut names, &mut specifiers);
                free.extend(names.into_iter().filter(|name| !is_generated(name)));
            } else {
                analyze(&input.source, &input.filename, &mut free, &mut ignored);
                if let Ok(code) = output {
                    analyze(code, &input.filename, &mut ignored, &mut specifiers);
                }
            }
        }
        let base = source_for(Side::A, Mode::Dom).path.clone();
        let mut imports = BTreeMap::new();
        for specifier in specifiers {
            if !(specifier.starts_with('.') || specifier.starts_with('/')) {
                continue;
            }
            let Some(dir) = base.parent() else { continue };
            let joined = normalize(&dir.join(&specifier));
            if spec.is_some() && is_web_source(&joined) {
                imports.insert(specifier, "=@solidjs/web".to_owned());
                continue;
            }
            let Some(path) = resolve(&joined) else {
                continue;
            };
            if path == case.entry.path {
                imports.insert(specifier, entry_id.clone());
                continue;
            }
            let target = module_id(&path);
            if seen.insert(path.clone()) {
                if modules.len() + queue.len() + 1 >= MAX_MODULES {
                    continue;
                }
                let Some(input) = module_input(&path) else {
                    continue;
                };
                known.insert(target.clone());
                queue.push_back((target.clone(), Some(input)));
            }
            if known.contains(&target) {
                imports.insert(specifier, target);
            }
        }
        modules.push(Module {
            id,
            filename: source_for(Side::A, Mode::Dom).filename.clone(),
            imports,
            free,
            outputs,
        });
    }

    let (roots, tops) = if spec.is_some() {
        (Vec::new(), Vec::new())
    } else {
        roots_of(case, &modules[0])
    };
    let modules_json: serde_json::Map<String, Value> = modules
        .iter()
        .map(|module| {
            let side = |outputs: &[Result<String, String>; 4]| {
                let mut map = serde_json::Map::new();
                for (mode, output) in Mode::ALL.iter().zip(outputs) {
                    map.insert(
                        mode.key().to_owned(),
                        match output {
                            Ok(code) => json!({ "code": code }),
                            Err(error) => json!({ "error": error }),
                        },
                    );
                }
                Value::Object(map)
            };
            (
                module.id.clone(),
                json!({
                    "filename": module.filename,
                    "imports": module.imports,
                    "free": module.free,
                    "tops": if module.id == entry_id { tops.clone() } else { Vec::new() },
                    "a": side(&module.outputs[0]),
                    "b": side(&module.outputs[1]),
                }),
            )
        })
        .collect();
    json!({
        "key": case.key,
        "kind": if spec.is_some() { "spec" } else { "module" },
        "specMode": spec.map(Mode::key),
        "entry": entry_id,
        "roots": roots.iter().map(|(name, export)| json!({ "name": name, "export": export })).collect::<Vec<_>>(),
        "normalizeKeys": normalize_keys,
        "dump": dump,
        "modules": modules_json,
    })
}

/// `conformance/solid/packages/web/src/...`: the runtime package's sources, which the vendored
/// specs import by path; the run gives them the runtime instance.
fn is_web_source(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('\\', "/");
    text.contains("conformance/solid/packages/web/src/")
}

fn module_id(path: &Path) -> String {
    let repo = solid_diff::repo_dir();
    path.strip_prefix(repo)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn module_input(path: &Path) -> Option<Input> {
    let source = std::fs::read_to_string(path).ok()?;
    if source.len() > MAX_SOURCE {
        return None;
    }
    let filename = path.file_name()?.to_string_lossy().into_owned();
    let kind = InputKind::of(&filename);
    Some(Input {
        path: path.to_path_buf(),
        filename,
        source,
        kind,
    })
}

/// `a/./b/../c` → `a/c`, without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

const EXTENSIONS: [&str; 7] = ["tsx", "ts", "jsx", "js", "tsrx", "mts", "mjs"];

/// A relative import as a bundler resolves it: the file, the file with an extension, an index
/// file, or (TypeScript's ESM style) `./x.js` naming `./x.ts`.
fn resolve(path: &Path) -> Option<PathBuf> {
    let loadable = |p: &Path| {
        p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.contains(&e))
            && !p.to_string_lossy().ends_with(".d.ts")
    };
    if loadable(path) {
        return Some(path.to_path_buf());
    }
    let text = path.to_string_lossy().into_owned();
    for extension in EXTENSIONS {
        let candidate = PathBuf::from(format!("{text}.{extension}"));
        if loadable(&candidate) {
            return Some(candidate);
        }
    }
    for extension in EXTENSIONS {
        let candidate = path.join(format!("index.{extension}"));
        if loadable(&candidate) {
            return Some(candidate);
        }
    }
    for (written, actual) in [
        (".js", ".ts"),
        (".js", ".tsx"),
        (".jsx", ".tsx"),
        (".mjs", ".mts"),
    ] {
        if let Some(stem) = text.strip_suffix(written) {
            let candidate = PathBuf::from(format!("{stem}{actual}"));
            if loadable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn source_type(filename: &str) -> SourceType {
    if filename.ends_with(".tsrx") {
        return SourceType::tsx();
    }
    SourceType::from_path(filename)
        .unwrap_or_else(|_| SourceType::tsx())
        .with_module(true)
}

/// A name the compilers generate (`_el$3`, `_tmpl$`, `_$p`).
fn is_generated(name: &str) -> bool {
    name.starts_with('_') && name.contains('$')
}

/// The free (unresolved, value) names of a module, and its import specifiers.
fn analyze(
    code: &str,
    filename: &str,
    free: &mut BTreeSet<String>,
    specifiers: &mut BTreeSet<String>,
) {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, code, source_type(filename)).parse();
    if parsed.fatal_error {
        return;
    }
    let program = parsed.program;
    let semantic = SemanticBuilder::new().build(&program).semantic;
    let scoping = semantic.scoping();
    for (name, references) in scoping.root_unresolved_references() {
        if references
            .iter()
            .any(|id| scoping.get_reference(*id).is_value())
        {
            free.insert(name.to_string());
        }
    }
    for statement in &program.body {
        // Ambient declarations (`declare const sig: …`) resolve the references, but stripping
        // the types removes them: at run time they are free names too.
        let ambient = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        match ambient {
            Some(Declaration::VariableDeclaration(variables)) if variables.declare => {
                for declarator in &variables.declarations {
                    if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                        free.insert(id.name.to_string());
                    }
                }
            }
            Some(Declaration::FunctionDeclaration(function))
                if function.declare || function.body.is_none() =>
            {
                if let Some(id) = &function.id {
                    free.insert(id.name.to_string());
                }
            }
            Some(Declaration::ClassDeclaration(class)) if class.declare => {
                if let Some(id) = &class.id {
                    free.insert(id.name.to_string());
                }
            }
            _ => {}
        }
        match statement {
            Statement::ImportDeclaration(import) => {
                specifiers.insert(import.source.value.display().to_string());
            }
            Statement::ExportAllDeclaration(export) => {
                specifiers.insert(export.source.value.display().to_string());
            }
            Statement::ExportFromDeclaration(export) => {
                specifiers.insert(export.source.value.display().to_string());
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct ContainsJsx(bool);

impl<'a> Visit<'a> for ContainsJsx {
    fn visit_jsx_element(&mut self, _: &oxc_ast::ast::JSXElement<'a>) {
        self.0 = true;
    }
    fn visit_jsx_fragment(&mut self, _: &oxc_ast::ast::JSXFragment<'a>) {
        self.0 = true;
    }
}

/// One top-level binding the roots may name.
struct Top {
    /// The local name.
    name: String,
    /// The name it is exported as, if it is.
    export: Option<String>,
    function: bool,
    jsx: bool,
}

/// The roots to render (name, export) and the top-level bindings the runner must expose.
///
/// A module with exports renders its exported components (functions or classes that are named
/// with a capital, are the default export, or contain JSX) and its exported JSX values, in
/// source order. A module without exports (Babel fixtures) renders every top-level binding that
/// contains JSX. Roots come from side A's entry source (from its `dom` output for TSRX, which
/// oxc does not parse; there, only capitalized exported functions qualify).
fn roots_of(case: &CaseInput, entry: &Module) -> (Vec<(String, Option<String>)>, Vec<String>) {
    let input = case.source_for(Side::A, Mode::Dom);
    let (text, filename) = if input.kind == InputKind::Tsrx {
        match &entry.outputs[0][0] {
            Ok(code) => (code.as_str(), "output.tsx"),
            Err(_) => return (Vec::new(), Vec::new()),
        }
    } else {
        (input.source.as_str(), input.filename.as_str())
    };
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(filename)).parse();
    if parsed.fatal_error {
        return (Vec::new(), Vec::new());
    }
    select_roots(&top_level(&parsed.program))
}

/// The roots among a module's top-level bindings (see [`roots_of`]).
fn select_roots(tops: &[Top]) -> (Vec<(String, Option<String>)>, Vec<String>) {
    let exported = tops.iter().any(|top| top.export.is_some());
    let capital = |name: &str| name.starts_with(|c: char| c.is_ascii_uppercase());
    let mut roots: Vec<(String, Option<String>)> = Vec::new();
    let mut expose = Vec::new();
    for top in tops {
        if exported {
            let Some(export) = &top.export else { continue };
            let qualifies = if top.function {
                capital(export) || capital(&top.name) || export == "default" || top.jsx
            } else {
                top.jsx
            };
            if qualifies && !roots.iter().any(|(_, e)| e.as_ref() == Some(export)) {
                roots.push((export.clone(), Some(export.clone())));
            }
        } else if top.jsx && !expose.contains(&top.name) {
            roots.push((top.name.clone(), None));
            expose.push(top.name.clone());
        }
    }
    (roots, expose)
}

fn jsx_in(visit: impl FnOnce(&mut ContainsJsx)) -> bool {
    let mut found = ContainsJsx::default();
    visit(&mut found);
    found.0
}

fn top_level(program: &Program<'_>) -> Vec<Top> {
    let mut tops: Vec<Top> = Vec::new();
    fn declaration(declaration: &Declaration<'_>, export: bool, tops: &mut Vec<Top>) {
        match declaration {
            Declaration::FunctionDeclaration(function) => {
                if let Some(id) = &function.id
                    && function.body.is_some()
                {
                    let name = id.name.to_string();
                    tops.push(Top {
                        export: export.then(|| name.clone()),
                        name,
                        function: true,
                        jsx: jsx_in(|v| {
                            v.visit_function(function, oxc_semantic::ScopeFlags::empty())
                        }),
                    });
                }
            }
            Declaration::ClassDeclaration(class) => {
                if let Some(id) = &class.id
                    && !class.declare
                {
                    let name = id.name.to_string();
                    tops.push(Top {
                        export: export.then(|| name.clone()),
                        name,
                        function: true,
                        jsx: jsx_in(|v| v.visit_class(class)),
                    });
                }
            }
            Declaration::VariableDeclaration(variables) if !variables.declare => {
                for declarator in &variables.declarations {
                    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                        continue;
                    };
                    let name = id.name.to_string();
                    let function = matches!(
                        declarator
                            .init
                            .as_ref()
                            .map(Expression::without_parentheses),
                        Some(
                            Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_)
                                | Expression::ClassExpression(_)
                        )
                    );
                    tops.push(Top {
                        export: export.then(|| name.clone()),
                        name,
                        function,
                        jsx: jsx_in(|v| v.visit_variable_declarator(declarator)),
                    });
                }
            }
            _ => {}
        }
    }
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => {
                declaration(&export.declaration, true, &mut tops)
            }
            Statement::ExportNamedDeclaration(export) => {
                if !export.export_kind.is_type() {
                    for specifier in &export.specifiers {
                        let local = specifier.local.name().to_string();
                        let exported = match &specifier.exported {
                            ModuleExportName::IdentifierName(n) => n.name.to_string(),
                            ModuleExportName::IdentifierReference(n) => n.name.to_string(),
                            ModuleExportName::StringLiteral(s) => s.value.display().to_string(),
                        };
                        if let Some(top) = tops
                            .iter_mut()
                            .find(|t| t.name == local && t.export.is_none())
                        {
                            top.export = Some(exported);
                        } else if let Some(top) = tops.iter().find(|t| t.name == local) {
                            let (function, jsx) = (top.function, top.jsx);
                            tops.push(Top {
                                name: local,
                                export: Some(exported),
                                function,
                                jsx,
                            });
                        }
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                let (function, jsx) = match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => (
                        true,
                        jsx_in(|v| v.visit_function(function, oxc_semantic::ScopeFlags::empty())),
                    ),
                    ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                        (true, jsx_in(|v| v.visit_class(class)))
                    }
                    ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => continue,
                    other => {
                        let Some(expression) = other.as_expression() else {
                            continue;
                        };
                        let function = matches!(
                            expression.without_parentheses(),
                            Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_)
                                | Expression::ClassExpression(_)
                        );
                        let function = function
                            || matches!(expression.without_parentheses(), Expression::Identifier(id)
                                if tops.iter().any(|t| t.name == id.name.as_str() && t.function));
                        (function, jsx_in(|v| v.visit_expression(expression)))
                    }
                };
                tops.push(Top {
                    name: "default".to_owned(),
                    export: Some("default".to_owned()),
                    function,
                    jsx,
                });
            }
            other => {
                if let Some(decl) = other.as_declaration() {
                    declaration(decl, false, &mut tops);
                }
            }
        }
    }
    tops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots(source: &str) -> (Vec<(String, Option<String>)>, Vec<String>) {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, source_type("x.tsx")).parse();
        select_roots(&top_level(&parsed.program))
    }

    #[test]
    fn exported_components_and_jsx_values_are_roots() {
        let (roots, expose) = roots(
            "function Local() { return <i/>; }\n\
             export function App() { return null; }\n\
             export const helper = (x: number) => x + 1;\n\
             export const view = <b/>;\n\
             export const n = 1;\n\
             const Inner = () => <p/>;\n\
             export { Inner as Renamed };\n\
             export default function () { return <main/>; }",
        );
        let names: Vec<&str> = roots.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["App", "view", "Renamed", "default"]);
        assert!(expose.is_empty());
    }

    #[test]
    fn a_module_without_exports_renders_its_jsx_bindings() {
        let (roots, expose) = roots(
            "const template = <div/>;\nconst n = 1;\nconst Child = props => <p>{props.x}</p>;\nfunction f() {}",
        );
        assert_eq!(expose, ["template", "Child"]);
        assert!(roots.iter().all(|(_, export)| export.is_none()));
    }

    #[test]
    fn free_names_include_ambient_declarations_and_skip_types() {
        let mut free = BTreeSet::new();
        let mut specifiers = BTreeSet::new();
        analyze(
            "import { a } from './a';\ndeclare const sig: () => number;\ndeclare function f(): void;\n\
             type T = Missing;\nexport * from '../b';\nexport { c } from './c';\n\
             const x = sig() + a + state.data + f();",
            "x.tsx",
            &mut free,
            &mut specifiers,
        );
        assert_eq!(free.into_iter().collect::<Vec<_>>(), ["f", "sig", "state"]);
        assert_eq!(
            specifiers.into_iter().collect::<Vec<_>>(),
            ["../b", "./a", "./c"]
        );
    }

    #[test]
    fn generated_names() {
        assert!(is_generated("_el$3") && is_generated("_tmpl$") && is_generated("_$p"));
        assert!(!is_generated("state") && !is_generated("_private") && !is_generated("$store"));
    }

    #[test]
    fn spec_modes_follow_the_directory() {
        let spec = |key: &str| Input {
            path: solid_diff::repo_dir().join(key),
            filename: "x.spec.tsx".into(),
            source: "import { test } from \"vitest\";".into(),
            kind: InputKind::Jsx,
        };
        assert_eq!(
            spec_mode(&spec("conformance/solid/packages/web/test/a.spec.tsx")),
            Some(Mode::Dom)
        );
        assert_eq!(
            spec_mode(&spec(
                "conformance/solid/packages/web/test/server/a.spec.tsx"
            )),
            Some(Mode::SsrHydratable)
        );
        assert_eq!(
            spec_mode(&spec(
                "conformance/solid/packages/web/test/hydration/a.spec.tsx"
            )),
            Some(Mode::DomHydratable)
        );
        assert_eq!(spec_mode(&spec("crates/solid_diff/probes/a.tsx")), None);
    }
}
