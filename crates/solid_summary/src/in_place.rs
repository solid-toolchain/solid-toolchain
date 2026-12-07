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
//!   name), a module with a `@jsx` pragma (another JSX transform), or for a function deeper
//!   than [`MAX_DEPTH`] (the walk recurses on its subtree).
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
//! Eager (every summary), so kept to what a proof needs:
//!
//! - a syntactic pass over the top-level statements finds the exported functions with one
//!   plain parameter, and the text of each is searched for a JSX expression container that
//!   opens on that parameter's member (`{props.`): a proof needs one in the export's own code,
//!   so a module where no export has one stops there (no scopes, no walk);
//! - then only those exports are walked ([`solid_semantic::in_place::InPlace::walk`]), and the
//!   module's functions their in-place reads pass through, round by round, each once, each
//!   stopping past [`MAX_DEPTH`] in the same walk. Nothing else of the module is read: a parameter's uses, and the
//!   `arguments` that reach it, lie in its function. The module's imports are read only when a
//!   tag spells an in-place built-in's name;
//! - one scope build, shared with the constants' pass, when the caller passes none.

use oxc_ast::ast::*;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_str::Ident;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::in_place::{FunctionNode, InPlace, Tags};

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
    let Some(exported) = candidates(program, path) else {
        return Vec::new();
    };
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
    let tags = SummaryTags {
        program,
        scoping,
        imports: std::cell::OnceCell::new(),
        functions: top_level_functions(program, scoping),
    };
    // Each export's function, by span: a declaration's own, or the function a binding holds.
    let functions: Vec<Option<oxc_span::Span>> = exported
        .iter()
        .map(|(_, function)| match function {
            Exported::Function(span, _) => Some(*span),
            Exported::Binding(local) => {
                let symbol = scoping.get_root_binding(Ident::from(*local))?;
                tags.local(symbol)
            }
        })
        .collect();
    // The walk: only the exports whose own text opens on their parameter's member (a proof of a
    // key needs that read there: `reads_in_place`), then, round by round, the module's
    // functions their in-place reads pass through, each once, each stopping past `MAX_DEPTH` (the
    // walk recurses on its subtree). Nothing else of the module is read: a parameter's uses,
    // and the `arguments` that reach it, all lie in its function.
    let nodes = function_nodes(program);
    let by_name = top_level_by_name(program);
    let mut queue: Vec<oxc_span::Span> = exported
        .iter()
        .zip(&functions)
        .filter_map(|((_, export), span)| {
            let span = (*span)?;
            let param = match export {
                Exported::Function(_, param) => *param,
                Exported::Binding(local) => by_name.get(local)?.1,
            };
            let text = program
                .source_text
                .get(span.start as usize..span.end as usize)?;
            opens_on_member(text, param).then_some(span)
        })
        .collect();
    let mut in_place = InPlace::empty();
    let mut visited: FxHashSet<u32> = FxHashSet::default();
    while !queue.is_empty() {
        let first = in_place.records_len();
        for span in queue.drain(..) {
            if !visited.insert(span.start) {
                continue;
            }
            let Some(&node) = nodes.get(&span.start).filter(|node| node.span() == span) else {
                continue;
            };
            in_place.walk(node, scoping, true, &tags, MAX_DEPTH);
        }
        queue = in_place.callees(first);
    }
    let functions: Vec<(&str, oxc_span::Span)> = exported
        .iter()
        .zip(&functions)
        .filter_map(|((name, _), span)| Some((*name, (*span)?)))
        .collect();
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

/// Whether [`exported_in_place`] reads this module's scopes: it exports a candidate.
pub(crate) fn wants_scopes(program: &Program<'_>, path: &str) -> bool {
    candidates(program, path).is_some()
}

/// The exports that may be listed, when any may: syntax and text only (no scopes).
fn candidates<'p>(program: &'p Program<'_>, path: &str) -> Option<Vec<(&'p str, Exported<'p>)>> {
    if is_declaration_file(path)
        || program.source_type.is_typescript_definition()
        || !program.source_type.is_module()
        || !program.source_type.is_jsx()
    {
        return None;
    }
    let exported = exported_functions(program);
    (!exported.is_empty() && reads_in_place(program, &exported) && !jsx_pragma(program))
        .then_some(exported)
}

/// Whether some export's function writes, in its own text, what an in-place read needs: a JSX
/// expression container that opens on its parameter's member, `{props.` (spaces and opening
/// parentheses between). A proof of a key needs one in the export's own code (a read in place
/// is the whole expression of a child, `{props.children}`, parentheses and type syntax aside),
/// so a module where none does lists nothing: no scopes, no walk. Syntax and text
/// only: the exports' own spans, each read once.
fn reads_in_place(program: &Program<'_>, exported: &[(&str, Exported<'_>)]) -> bool {
    let mut by_name: Option<FxHashMap<&str, (oxc_span::Span, &str)>> = None;
    exported.iter().any(|(_, function)| {
        let found = match function {
            Exported::Function(span, param) => Some((*span, *param)),
            Exported::Binding(local) => by_name
                .get_or_insert_with(|| top_level_by_name(program))
                .get(local)
                .copied(),
        };
        found.is_some_and(|(span, param)| {
            let text = program
                .source_text
                .get(span.start as usize..span.end as usize)
                .unwrap_or_default();
            opens_on_member(text, param)
        })
    })
}

/// Whether `text` holds `{`, then spaces and `(`s, then `param.`.
fn opens_on_member(text: &str, param: &str) -> bool {
    text.match_indices('{').any(|(at, _)| {
        let rest = text[at + 1..].trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        rest.strip_prefix(param)
            .is_some_and(|after| after.starts_with('.'))
    })
}

/// The module's top-level functions with one plain parameter, by name, syntax only: each
/// one's span and its parameter's name ([`top_level_functions`]' shapes; which of them a tag
/// may bind is that function's question).
fn top_level_by_name<'p>(
    program: &'p Program<'_>,
) -> FxHashMap<&'p str, (oxc_span::Span, &'p str)> {
    let mut found = FxHashMap::default();
    let declaration = |found: &mut FxHashMap<&'p str, (oxc_span::Span, &'p str)>,
                       declaration: &'p Declaration<'_>| match declaration {
        Declaration::FunctionDeclaration(function) => {
            if let (Some(id), Some(param)) = (&function.id, parameter(&function.params)) {
                found.insert(id.name.as_str(), (function.span, param));
            }
        }
        Declaration::VariableDeclaration(variables)
            if variables.kind == VariableDeclarationKind::Const =>
        {
            for declarator in &variables.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some((span, param)) = declarator.init.as_ref().and_then(function_of)
                {
                    found.insert(id.name.as_str(), (span, param));
                }
            }
        }
        _ => {}
    };
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => declaration(&mut found, &export.declaration),
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &export.declaration
                    && let (Some(id), Some(param)) = (&function.id, parameter(&function.params))
                {
                    found.insert(id.name.as_str(), (function.span, param));
                }
            }
            statement => {
                if let Some(declared) = statement.as_declaration() {
                    declaration(&mut found, declared);
                }
            }
        }
    }
    found
}

/// Whether a comment names another JSX transform (`@jsx`, `@jsxImportSource` naming anything
/// but `@solidjs/web`, ...): Solid's does not compile the module's JSX then (the facts' reading,
/// `solid_syntax::comments::other_jsx_runtime`).
fn jsx_pragma(program: &Program<'_>) -> bool {
    solid_syntax::comments::other_jsx_runtime(&program.comments, program.source_text)
}

/// How an export names its function.
enum Exported<'p> {
    /// A function written in the export (`export default (props) => …`, an anonymous
    /// `export default function`), and its parameter's name.
    Function(oxc_span::Span, &'p str),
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
                        && parameter(&function.params).is_some()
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
                    if function.body.is_some()
                        && let Some(param) = parameter(&function.params)
                    {
                        // A named one exports its binding, which the module may write
                        // (`Box = …`): through the binding's rule ([`top_level_functions`]:
                        // never written nor redeclared). An anonymous one nothing can rebind.
                        found.push((
                            "default",
                            match &function.id {
                                Some(id) => Exported::Binding(id.name.as_str()),
                                None => Exported::Function(function.span, param),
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
                                if let Some((span, param)) = function_of(expression) {
                                    found.push(("default", Exported::Function(span, param)));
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

/// The name of `params`' one plain parameter (no pattern, default or rest).
fn parameter<'p>(params: &'p FormalParameters<'_>) -> Option<&'p str> {
    match (params.items.as_slice(), &params.rest) {
        ([param], None) if param.initializer.is_none() => match &param.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// The span of the function `expression` is (through parentheses and type syntax), and its
/// parameter's name, when it has one plain parameter and a body.
fn function_of<'p>(expression: &'p Expression<'_>) -> Option<(oxc_span::Span, &'p str)> {
    match unwrap(expression) {
        Expression::FunctionExpression(function) if function.body.is_some() => {
            Some((function.span, parameter(&function.params)?))
        }
        Expression::ArrowFunctionExpression(arrow) => Some((arrow.span, parameter(&arrow.params)?)),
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
                            && let Some((span, _)) = declarator.init.as_ref().and_then(function_of)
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

/// The module's top-level functions (those [`top_level_functions`] may bind, whatever their
/// binding), and an anonymous default-exported one, by start: where a walk starts.
fn function_nodes<'p, 'a>(program: &'p Program<'a>) -> FxHashMap<u32, FunctionNode<'p, 'a>> {
    let mut nodes = FxHashMap::default();
    let mut add = |node: FunctionNode<'p, 'a>| {
        nodes.insert(node.span().start, node);
    };
    let declaration = |declaration: &'p Declaration<'a>,
                       add: &mut dyn FnMut(FunctionNode<'p, 'a>)| {
        match declaration {
            Declaration::FunctionDeclaration(function) => add(FunctionNode::Function(function)),
            Declaration::VariableDeclaration(variables) => {
                for declarator in &variables.declarations {
                    if let Some(init) = &declarator.init
                        && let Some(node) = node_of(init)
                    {
                        add(node);
                    }
                }
            }
            _ => {}
        }
    };
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => declaration(&export.declaration, &mut add),
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    add(FunctionNode::Function(function));
                }
                declaration => {
                    if let Some(node) = declaration.as_expression().and_then(node_of) {
                        add(node);
                    }
                }
            },
            statement => {
                if let Some(declared) = statement.as_declaration() {
                    declaration(declared, &mut add);
                }
            }
        }
    }
    nodes
}

/// The function `expression` is, through parentheses and type syntax.
fn node_of<'p, 'a>(expression: &'p Expression<'a>) -> Option<FunctionNode<'p, 'a>> {
    match unwrap(expression) {
        Expression::FunctionExpression(function) => Some(FunctionNode::Function(function)),
        Expression::ArrowFunctionExpression(arrow) => Some(FunctionNode::Arrow(arrow)),
        _ => None,
    }
}

/// Tags as a summary binds them: the module's top-level functions, the built-ins imported from
/// Solid under their names (the module's imports read only when a tag spells a built-in's
/// name; an unbound tag is never one: the build's `builtIns` are not known here), and no
/// import.
struct SummaryTags<'s, 'a> {
    program: &'s Program<'a>,
    scoping: &'s Scoping,
    imports: std::cell::OnceCell<solid_semantic::Imports>,
    functions: FxHashMap<SymbolId, oxc_span::Span>,
}

impl Tags for SummaryTags<'_, '_> {
    fn local(&self, symbol: SymbolId) -> Option<oxc_span::Span> {
        self.functions.get(&symbol).copied()
    }

    fn built_in(&self, scope: ScopeId, name: &str) -> bool {
        match solid_semantic::shadowing::shadowing_at(self.scoping, scope, name) {
            Some(symbol) => self
                .imports
                .get_or_init(|| solid_semantic::Imports::find(self.program))
                .is_solid(symbol, name),
            // An unbound tag is a built-in only under the build's `builtIns`, which a summary
            // (a function of the module's text and path alone) does not know: the compiler's
            // default list would be a premise no host attested (W4). Not proven.
            None => false,
        }
    }
}
