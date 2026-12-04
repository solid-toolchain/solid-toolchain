//! Exported constants (D8's `const` lines): what an importer of the module may take as known
//! about an export without reading the module, [`Constant`].
//!
//! # What an entry proves
//!
//! An entry is exactly what every importer sees at run time, whenever its read produces a value:
//!
//! - **A `const`, declared at the module's top level** (`export const A = …`, `const A = …;
//!   export { A as B }`, `export default A`), bound to a plain identifier, with an initializer.
//!   A `const` is never written: an assignment to it throws, so it holds the value its
//!   initializer produced, once; a read before that (its temporal dead zone, an import cycle)
//!   throws and produces no value. Never `let` or `var` (`export let` is a live binding the
//!   module may write), never `using`, never a function, class or enum.
//! - **`export default <expression>`** binds `default` once, to the expression's value then:
//!   the same proof, for a primitive (never an object, which an importer may change).
//! - **A primitive the module's own constants fold** ([`solid_semantic::values`],
//!   `Value::Known`, under no [`Outside`](solid_semantic::values::Outside): an import is not
//!   known there): a literal, a template without holes, an operator over such constants,
//!   another such `const` of the module. Never an array or an object, written in place or
//!   not: any importer may change its items (closed data is closed within its module only).
//! - **Or a read of the build's environment, or a test of one that converts nothing**
//!   (`import.meta.env.MODE`, `import.meta.env.VITE_BETA === "1"`,
//!   [`solid_semantic::origins::environment_test`]): the same at every read of one build (the
//!   bundler's value), not known at compile time ([`Constant::Environment`]; #149). A value that
//!   differs per build (`import.meta.env.SSR`) is a constant of one build only, as it is for a
//!   local `const` of it (`Origins::environment`).
//! - **Never ambient**: a `declare const` (TypeScript erases it: no value at run time) and
//!   anything in a declaration file (`.d.ts`, `.d.mts`, `.d.cts`, `.d.<ext>.ts`, where every
//!   declaration is ambient) record nothing. Neither do members of a TypeScript `namespace` or
//!   `declare module` block (not top-level statements).
//! - **Never a `"use server"` module's**: every export of one is a server reference on the
//!   client (a function) and a server function on the server, whatever it declares.
//! - **Never forwarded**: a re-export (`export { A } from "./a"`, `import { A }; export { A }`)
//!   is the summary's [`Binding::ReExport`](crate::Binding::ReExport) line, which the host
//!   resolves to the declaring module's own entry; `export const B = A` with `A` imported is
//!   not folded here (`A` is not known in this module), so it records nothing. `export *` adds
//!   no entry of its own: a name two stars provide is exported by neither (the host's query
//!   answers it ambiguous, and stays opaque).
//!
//! # Bounds
//!
//! A string longer than [`MAX_CONSTANT_TEXT`] bytes is left out, at most [`MAX_CONSTANTS`]
//! entries are kept (by exported name), and their strings hold at most
//! [`MAX_CONSTANTS_TEXT`] bytes together: a summary stays small whatever the module declares.
//!
//! # Cost
//!
//! A syntactic pass over the top-level statements finds the candidates (an exported `const`
//! whose initializer has a foldable shape, [`foldable`]); only a module with one pays for its
//! scopes (when the caller has none) and its constants' fold, which is linear in the module.

use oxc_ast::ast::*;
use oxc_semantic::{Scoping, SemanticBuilder};
use rustc_hash::FxHashMap;
use solid_semantic::origins::{environment_read, environment_test};
use solid_semantic::values::{Const, Value, Values};

/// The longest string an entry holds, in bytes.
pub const MAX_CONSTANT_TEXT: usize = 1024;
/// The most entries a summary holds.
pub const MAX_CONSTANTS: usize = 256;
/// The most string bytes a summary's entries hold together.
pub const MAX_CONSTANTS_TEXT: usize = 16 * 1024;

/// The largest initializer [`foldable`] reads, in nodes.
const MAX_SHAPE: usize = 64;

/// What an exported constant holds (see the [module documentation](self)).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Constant {
    Undefined,
    Null,
    Bool(bool),
    /// A number, by its IEEE 754 bits ([`Constant::number`]; `-0` and `NaN` as JavaScript
    /// computes them, one `NaN`).
    Number(u64),
    String(String),
    /// A read of the build's environment: the same at every read of one build, not known.
    Environment,
}

impl Constant {
    /// A number constant.
    pub fn number(value: f64) -> Constant {
        Constant::Number(if value.is_nan() {
            f64::NAN.to_bits()
        } else {
            value.to_bits()
        })
    }

    /// The constant as the constants' facts hold it; `None` for [`Constant::Environment`].
    pub fn value(&self) -> Option<Const> {
        Some(match self {
            Constant::Undefined => Const::Undefined,
            Constant::Null => Const::Null,
            Constant::Bool(value) => Const::Bool(*value),
            Constant::Number(bits) => Const::Number(f64::from_bits(*bits)),
            Constant::String(text) => Const::String(text.as_str().into()),
            Constant::Environment => return None,
        })
    }

    /// The entry for a folded value: a primitive within the bounds.
    fn of(value: Value) -> Option<Constant> {
        let Value::Known(constant) = value else {
            return None;
        };
        Some(match constant {
            Const::Undefined => Constant::Undefined,
            Const::Null => Constant::Null,
            Const::Bool(value) => Constant::Bool(value),
            Const::Number(value) => Constant::number(value),
            Const::String(text) if text.len() <= MAX_CONSTANT_TEXT => {
                Constant::String(text.to_string())
            }
            // An object: any importer may change its items.
            Const::String(_) | Const::Array(_) => return None,
        })
    }

    /// The constant as one string, as a `const` line writes it after the name (`true`,
    /// `number 1.5`, `string Save all`, unescaped); [`Constant::decode`] reads it back.
    pub fn encode(&self) -> String {
        match self {
            Constant::Undefined => "undefined".to_owned(),
            Constant::Null => "null".to_owned(),
            Constant::Bool(true) => "true".to_owned(),
            Constant::Bool(false) => "false".to_owned(),
            Constant::Environment => "env".to_owned(),
            Constant::Number(bits) => format!("number {}", f64::from_bits(*bits)),
            Constant::String(text) => format!("string {text}"),
        }
    }

    /// What [`Constant::encode`] wrote; `None` for any other text.
    pub fn decode(text: &str) -> Option<Constant> {
        let (kind, rest) = match text.split_once(' ') {
            Some((kind, rest)) => (kind, Some(rest)),
            None => (text, None),
        };
        Some(match (kind, rest) {
            ("undefined", None) => Constant::Undefined,
            ("null", None) => Constant::Null,
            ("true", None) => Constant::Bool(true),
            ("false", None) => Constant::Bool(false),
            ("env", None) => Constant::Environment,
            ("number", Some(number)) => Constant::number(number.parse().ok()?),
            ("string", Some(text)) => Constant::String(text.to_owned()),
            _ => return None,
        })
    }

    fn text_len(&self) -> usize {
        match self {
            Constant::String(text) => text.len(),
            _ => 0,
        }
    }
}

/// Whether `path` names a declaration file: every declaration there is ambient (no value).
pub fn is_declaration_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some(stem) = name
        .strip_suffix(".ts")
        .or_else(|| name.strip_suffix(".mts"))
        .or_else(|| name.strip_suffix(".cts"))
    else {
        return false;
    };
    // `a.d.ts`, `a.d.mts`, and `a.d.css.ts` (an arbitrary extension's declarations).
    stem.ends_with(".d")
        || stem
            .rsplit_once('.')
            .is_some_and(|(rest, _)| rest.ends_with(".d"))
}

/// One exported name whose value may be a constant.
enum Candidate<'p, 'a> {
    /// A top-level `const` declarator (not `declare`) bound to a plain identifier.
    Binding(&'p VariableDeclarator<'a>),
    /// `export default <expression>`.
    Expression(&'p Expression<'a>),
}

/// Whether [`exported_constants`] reads this module's scopes: it exports a candidate.
pub(crate) fn wants_scopes(program: &Program<'_>, path: &str) -> bool {
    !is_declaration_file(path)
        && !program.source_type.is_typescript_definition()
        && !candidates(program).is_empty()
}

/// The exported constants of `program`, by exported name (sorted, bounded: see the module
/// documentation). `scoping` is the program's own when the caller built it; otherwise it is
/// built here when the module has a candidate (which sets the tree's scope cells).
pub(crate) fn exported_constants(
    program: &Program<'_>,
    path: &str,
    scoping: Option<&Scoping>,
) -> Vec<(String, Constant)> {
    if is_declaration_file(path) || program.source_type.is_typescript_definition() {
        return Vec::new();
    }
    let candidates = candidates(program);
    if candidates.is_empty() {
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
    let imports = solid_semantic::Imports::find(program);
    let values = Values::find(program, scoping, &imports, None);
    let mut found: Vec<(String, Constant)> = candidates
        .into_iter()
        .filter_map(|(name, candidate)| {
            let constant = match candidate {
                Candidate::Binding(declarator) => {
                    let init = declarator.init.as_ref()?;
                    if environment_test(scoping, init) {
                        Constant::Environment
                    } else {
                        let symbol = declarator.id.get_binding_identifier()?.symbol_id.get()?;
                        Constant::of(values.binding(symbol)?)?
                    }
                }
                Candidate::Expression(expression) => {
                    if environment_test(scoping, expression) {
                        Constant::Environment
                    } else {
                        Constant::of(values.of(scoping, expression))?
                    }
                }
            };
            Some((name.to_owned(), constant))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.dedup_by(|later, earlier| later.0 == earlier.0);
    let mut text = 0;
    found.retain(|(_, constant)| {
        text += constant.text_len();
        text <= MAX_CONSTANTS_TEXT
    });
    found.truncate(MAX_CONSTANTS);
    found
}

/// The exported names whose value may be a constant: an exported top-level `const` (directly,
/// by a local `export { … }`, or `export default name`) or `export default <expression>`,
/// whose initializer has a foldable shape. Syntax only.
fn candidates<'p, 'a>(program: &'p Program<'a>) -> Vec<(&'p str, Candidate<'p, 'a>)> {
    // The module's top-level `const` declarators, by name (a local `export { … }` names them).
    let mut constants: FxHashMap<&'p str, &'p VariableDeclarator<'a>> = FxHashMap::default();
    let mut found = Vec::new();
    let declare =
        |declaration: &'p VariableDeclaration<'a>,
         constants: &mut FxHashMap<&'p str, &'p VariableDeclarator<'a>>| {
            if declaration.kind != VariableDeclarationKind::Const || declaration.declare {
                return;
            }
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id
                    && declarator.init.as_ref().is_some_and(foldable)
                {
                    constants.insert(id.name.as_str(), declarator);
                }
            }
        };
    // `export { local as exported }` and `export default local`: matched against the `const`s
    // once every statement was read (a declaration may follow its export).
    let mut named: Vec<(&'p str, &'p str)> = Vec::new();
    let mut default: Option<&'p Expression<'a>> = None;
    for statement in &program.body {
        match statement {
            Statement::VariableDeclaration(declaration) => declare(declaration, &mut constants),
            Statement::ExportDeclaration(export) => {
                if let Declaration::VariableDeclaration(declaration) = &export.declaration
                    && declaration.kind == VariableDeclarationKind::Const
                    && !declaration.declare
                {
                    for declarator in &declaration.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &declarator.id
                            && declarator.init.as_ref().is_some_and(foldable)
                        {
                            constants.insert(id.name.as_str(), declarator);
                            found.push((id.name.as_str(), Candidate::Binding(declarator)));
                        }
                    }
                }
            }
            Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        continue;
                    }
                    named.push((
                        specifier.local.name().as_str(),
                        specifier.exported.name().as_str(),
                    ));
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let Some(expression) = export.declaration.as_expression() {
                    match unwrap(expression) {
                        Expression::Identifier(identifier) => {
                            named.push((identifier.name.as_str(), "default"));
                        }
                        _ if foldable(expression) => default = Some(expression),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if !constants.is_empty() {
        for (local, exported) in named {
            if let Some(declarator) = constants.get(local) {
                found.push((exported, Candidate::Binding(declarator)));
            }
        }
    }
    if let Some(expression) = default {
        found.push(("default", Candidate::Expression(expression)));
    }
    found
}

/// Whether `expression` has a shape the constants may fold to a primitive: literals,
/// templates, identifiers, operators over them, `import.meta.env.NAME`, through parentheses
/// and type syntax, at most [`MAX_SHAPE`] nodes and [`MAX_CONSTANT_TEXT`] bytes of text written
/// in place (a longer text is never an entry: a module exporting one pays no fold). Calls, members, functions, objects and arrays
/// are not (an array or object is never an entry). A filter only: the fold decides.
fn foldable(expression: &Expression<'_>) -> bool {
    let mut work = vec![expression];
    let mut nodes = 0;
    // The text the initializer writes, in bytes.
    let mut text = 0;
    while let Some(expression) = work.pop() {
        nodes += 1;
        if nodes > MAX_SHAPE {
            return false;
        }
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::Identifier(_) => {}
            // A text longer than an entry holds is never one: no fold for it.
            Expression::StringLiteral(literal) => {
                text += literal.value.len();
                if text > MAX_CONSTANT_TEXT {
                    return false;
                }
            }
            Expression::TemplateLiteral(template) => {
                text += template
                    .quasis
                    .iter()
                    .map(|quasi| quasi.value.raw.len())
                    .sum::<usize>();
                if text > MAX_CONSTANT_TEXT {
                    return false;
                }
                work.extend(template.expressions.iter());
            }
            Expression::UnaryExpression(unary) => {
                if unary.operator == UnaryOperator::Delete {
                    return false;
                }
                work.push(&unary.argument);
            }
            Expression::BinaryExpression(binary) => {
                work.push(&binary.left);
                work.push(&binary.right);
            }
            Expression::LogicalExpression(logical) => {
                work.push(&logical.left);
                work.push(&logical.right);
            }
            Expression::ConditionalExpression(conditional) => {
                work.push(&conditional.test);
                work.push(&conditional.consequent);
                work.push(&conditional.alternate);
            }
            Expression::SequenceExpression(sequence) => work.extend(sequence.expressions.iter()),
            Expression::ParenthesizedExpression(inner) => work.push(&inner.expression),
            Expression::TSAsExpression(inner) => work.push(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => work.push(&inner.expression),
            Expression::TSNonNullExpression(inner) => work.push(&inner.expression),
            Expression::TSTypeAssertion(inner) => work.push(&inner.expression),
            expression if environment_read(expression) => {}
            _ => return false,
        }
    }
    true
}

/// `expression` without parentheses and type syntax.
fn unwrap<'p, 'a>(mut expression: &'p Expression<'a>) -> &'p Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}
