//! Exported components that insert props in place (D8's `inplace` lines, #134): for each
//! exported component, the props it is proven to insert where the compiler inserts a JSX child
//! ([`solid_semantic::in_place`], #118's rule), so that an importer's `solid/prefer-for` may
//! offer its `<For>` fix inside that component's children.
//!
//! # What an entry proves
//!
//! `inplace Container children` says: the export `Container` is a function of this module
//! with one plain parameter, never reached another way (no `arguments`, no spread, no alias,
//! no write, no computed read), which reads `props.children` exactly once, as the whole
//! expression of a JSX child of a native element (or of the children of a component of this
//! module proven for that prop, through in-place built-ins), in JSX it returns, and nowhere
//! else. Under Solid's transform that read compiles to `insert(el, () => props.children)`.
//!
//! - **Local transitivity only.** A proof follows only this module's own top-level functions
//!   (a `function` declaration with a body, or a `const` bound to a function or arrow
//!   expression; neither written nor redeclared): a tag that names an import proves nothing
//!   here, so a summary depends on its module's text alone.
//! - **Only props read in place** are listed: a prop never read is in place too, but an
//!   importer that hands one to the component gets no fix.
//! - **Never** in a declaration file, a `"use server"` module (every export is a server
//!   reference on the client), a module that calls `eval` (it may read the parameter by
//!   name), a module with a `@jsx` pragma (another JSX transform), or a module deeper than
//!   [`MAX_DEPTH`] (the walk recurses on the tree).
//! - The importer's half is its own: the tag names the import with no spread attribute, under
//!   Solid's transform, and the host resolves the import to this declaration as it does an
//!   exported constant (`solid_project::query::ConstantQuery`).
//!
//! # Bounds
//!
//! At most [`MAX_IN_PLACE`] (export, prop) entries, by exported name then prop, and a prop
//! longer than [`MAX_KEY`] bytes is left out.
//!
//! # Cost
//!
//! A syntactic pass over the top-level statements finds the exported functions with one plain
//! parameter; only a module with one pays for the depth gate, its scopes (when the caller has
//! none) and one walk ([`solid_semantic::in_place::InPlace::find`]).

use oxc_ast::ast::*;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_str::Ident;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_semantic::in_place::{InPlace, Tags};

use crate::constants::is_declaration_file;

/// The most (export, prop) entries a summary holds.
pub const MAX_IN_PLACE: usize = 256;
/// The longest prop an entry holds, in bytes.
pub const MAX_KEY: usize = 128;
/// The deepest module the walk reads (the checks' planning depth).
pub const MAX_DEPTH: usize = 256;

/// The exported functions of `program` that insert props in place, by exported name (sorted,
/// each with its props sorted, bounded: see the module documentation). `scoping` is the
/// program's own when the caller built it; otherwise it is built here when the module exports
/// a candidate (which sets the tree's scope cells).
pub(crate) fn exported_in_place(
    program: &Program<'_>,
    path: &str,
    scoping: Option<&Scoping>,
) -> Vec<(String, Vec<String>)> {
    if is_declaration_file(path)
        || program.source_type.is_typescript_definition()
        || !program.source_type.is_module()
        || !program.source_type.is_jsx()
        || !program.source_text.contains('<')
    {
        return Vec::new();
    }
    let exported = exported_functions(program);
    if exported.is_empty() || jsx_pragma(program) {
        return Vec::new();
    }
    if !solid_semantic::depth::within(program, MAX_DEPTH) {
        return Vec::new();
    }
    let built;
    let scoping = match scoping {
        Some(scoping) => scoping,
        None => {
            built = SemanticBuilder::new()
                .with_build_nodes(false)
                .build(program)
                .semantic
                .into_scoping();
            &built
        }
    };
    // `eval` may read the parameter by name.
    if scoping.root_unresolved_references().contains_key("eval") {
        return Vec::new();
    }
    let imports = solid_semantic::Imports::find(program);
    let tags = SummaryTags {
        scoping,
        imports: &imports,
        functions: top_level_functions(program, scoping),
    };
    // Each export's function, by span: a declaration's own, or the function a binding holds.
    let functions: Vec<(&str, oxc_span::Span)> = exported
        .into_iter()
        .filter_map(|(name, function)| {
            let span = match function {
                Exported::Function(span) => span,
                Exported::Binding(local) => {
                    let symbol = scoping.get_root_binding(Ident::from(local))?;
                    tags.local(symbol)?
                }
            };
            Some((name, span))
        })
        .collect();
    let in_place = InPlace::find(program, scoping, true, &tags);
    let mut found: Vec<(String, Vec<String>)> = in_place
        .exported(&functions, &tags)
        .into_iter()
        .filter_map(|(name, keys)| {
            let keys: Vec<String> = keys
                .into_iter()
                .filter(|key| key.len() <= MAX_KEY)
                .map(str::to_owned)
                .collect();
            (!keys.is_empty()).then(|| (name.to_owned(), keys))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.dedup_by(|later, earlier| later.0 == earlier.0);
    let mut entries = 0;
    found.retain_mut(|(_, keys)| {
        let room = MAX_IN_PLACE.saturating_sub(entries);
        keys.truncate(room);
        entries += keys.len();
        !keys.is_empty()
    });
    found
}

/// Whether a comment names another JSX transform (`@jsx`, `@jsxImportSource`, ...): Solid's
/// does not compile the module's JSX then.
fn jsx_pragma(program: &Program<'_>) -> bool {
    program.comments.iter().any(|comment| {
        program
            .source_text
            .get(comment.span.start as usize..comment.span.end as usize)
            .is_some_and(|text| text.contains("@jsx"))
    })
}

/// How an export names its function.
enum Exported<'p> {
    /// A function written in the export (`export function C`, `export default (props) => …`).
    Function(oxc_span::Span),
    /// A local binding (`export const C = …`, `export { C }`, `export default C`).
    Binding(&'p str),
}

/// The exports that may name a function with one plain parameter, by exported name. Syntax
/// only: the binding's function is found through [`top_level_functions`].
fn exported_functions<'p>(program: &'p Program<'_>) -> Vec<(&'p str, Exported<'p>)> {
    let mut found = Vec::new();
    for statement in &program.body {
        match statement {
            Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        continue;
                    }
                    found.push((
                        specifier.exported.name().as_str(),
                        Exported::Binding(specifier.local.name().as_str()),
                    ));
                }
            }
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => {
                    if let Some(id) = &function.id
                        && one_parameter(&function.params)
                    {
                        found.push((id.name.as_str(), Exported::Binding(id.name.as_str())));
                    }
                }
                Declaration::VariableDeclaration(declaration)
                    if declaration.kind == VariableDeclarationKind::Const
                        && !declaration.declare =>
                {
                    for declarator in &declaration.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &declarator.id
                            && declarator.init.as_ref().and_then(function_of).is_some()
                        {
                            found.push((id.name.as_str(), Exported::Binding(id.name.as_str())));
                        }
                    }
                }
                _ => {}
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    if function.body.is_some() && one_parameter(&function.params) {
                        // A named one exports its binding, which the module may write
                        // (`Box = …`): through the binding's rule ([`top_level_functions`]:
                        // never written nor redeclared). An anonymous one nothing can rebind.
                        found.push((
                            "default",
                            match &function.id {
                                Some(id) => Exported::Binding(id.name.as_str()),
                                None => Exported::Function(function.span),
                            },
                        ));
                    }
                }
                declaration => {
                    if let Some(expression) = declaration.as_expression() {
                        match unwrap(expression) {
                            Expression::Identifier(identifier) => {
                                found
                                    .push(("default", Exported::Binding(identifier.name.as_str())));
                            }
                            expression => {
                                if let Some(span) = function_of(expression) {
                                    found.push(("default", Exported::Function(span)));
                                }
                            }
                        }
                    }
                }
            },
            _ => {}
        }
    }
    found
}

/// Whether `params` is one plain parameter (no pattern, default or rest).
fn one_parameter(params: &FormalParameters<'_>) -> bool {
    params.rest.is_none()
        && matches!(params.items.as_slice(), [param]
            if param.initializer.is_none()
                && matches!(param.pattern, BindingPattern::BindingIdentifier(_)))
}

/// The span of the function `expression` is (through parentheses and type syntax), when it
/// has one plain parameter and a body.
fn function_of(expression: &Expression<'_>) -> Option<oxc_span::Span> {
    match unwrap(expression) {
        Expression::FunctionExpression(function)
            if function.body.is_some() && one_parameter(&function.params) =>
        {
            Some(function.span)
        }
        Expression::ArrowFunctionExpression(arrow) if one_parameter(&arrow.params) => {
            Some(arrow.span)
        }
        _ => None,
    }
}

fn unwrap<'p, 'a>(mut expression: &'p Expression<'a>) -> &'p Expression<'a> {
    loop {
        expression = match expression {
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// The module's top-level functions a tag can be bound to, by symbol: a `function`
/// declaration with a body, or a `const` declarator bound to a function or arrow expression
/// (exported or not), whose binding is never written nor redeclared (an overload, a `var` of
/// the same name).
fn top_level_functions(
    program: &Program<'_>,
    scoping: &Scoping,
) -> FxHashMap<SymbolId, oxc_span::Span> {
    let mut functions = FxHashMap::default();
    let mut function = |id: &BindingIdentifier<'_>, span: oxc_span::Span| {
        let Some(symbol) = id.symbol_id.get() else {
            return;
        };
        let plain = scoping.symbol_redeclarations(symbol).is_empty()
            && !scoping
                .get_resolved_references(symbol)
                .any(|reference| reference.is_write());
        if plain {
            functions.insert(symbol, span);
        }
    };
    let declaration =
        |declaration: &Declaration<'_>,
         function: &mut dyn FnMut(&BindingIdentifier<'_>, oxc_span::Span)| {
            match declaration {
                Declaration::FunctionDeclaration(declared) => {
                    if let Some(id) = &declared.id
                        && declared.body.is_some()
                        && !declared.declare
                    {
                        function(id, declared.span);
                    }
                }
                Declaration::VariableDeclaration(variables)
                    if variables.kind == VariableDeclarationKind::Const && !variables.declare =>
                {
                    for declarator in &variables.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &declarator.id
                            && let Some(span) = declarator.init.as_ref().and_then(function_of)
                        {
                            function(id, span);
                        }
                    }
                }
                _ => {}
            }
        };
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => {
                declaration(&export.declaration, &mut function);
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::FunctionDeclaration(declared) =
                    &export.declaration
                    && let Some(id) = &declared.id
                    && declared.body.is_some()
                {
                    function(id, declared.span);
                }
            }
            statement => {
                if let Some(declared) = statement.as_declaration() {
                    declaration(declared, &mut function);
                }
            }
        }
    }
    functions
}

/// Tags as a summary binds them: the module's top-level functions, the built-ins in scope
/// under the default options, and no import.
struct SummaryTags<'s> {
    scoping: &'s Scoping,
    imports: &'s solid_semantic::Imports,
    functions: FxHashMap<SymbolId, oxc_span::Span>,
}

impl Tags for SummaryTags<'_> {
    fn local(&self, symbol: SymbolId) -> Option<oxc_span::Span> {
        self.functions.get(&symbol).copied()
    }

    fn built_in(&self, scope: ScopeId, name: &str) -> bool {
        match solid_semantic::shadowing::shadowing_at(self.scoping, scope, name) {
            Some(symbol) => self.imports.is_solid(symbol, name),
            None => solid_compile::DEFAULT_BUILT_INS.contains(&name),
        }
    }
}
