//! The module's `const`s whose value is written as literal text in their own declaration
//! ([`CheckCx::literal_const`]), with the declarator a TypeScript error about that value starts
//! in: what a rule that judges a folded value reads to ask the type layer about every
//! declaration the value came through (`jsx-no-script-url`, #244).

use std::cell::OnceCell;

use oxc_ast::ast::{
    BinaryOperator, BindingPattern, Declaration, ExportDeclaration, Expression, LogicalOperator,
    TSModuleBlock, VariableDeclaration, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_kernel::Span;
use solid_syntax::comments::Comments;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<FxHashMap<SymbolId, LiteralConst>>;

/// A result leaf of a value, as far as its own text says ([`literal_leaves`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Literal {
    /// The leaf's text written in place: the whole string when `whole`, else its start (the
    /// literal text before the first part that is not one), possibly empty.
    pub(crate) text: Box<str>,
    /// Whether `text` is the leaf's whole value.
    pub(crate) whole: bool,
}

/// A `const` of the module whose value is written in its declaration (see [`literal_leaves`]).
#[derive(Clone, Debug)]
pub(crate) struct LiteralConst {
    /// The declarator (`U: T = value satisfies S`): its name, its type annotation and its
    /// initializer with every TypeScript wrapper on it, where TypeScript reports an error about
    /// the value written in code (TS2322 at the name, TS1360 at a `satisfies` type, TS2352 at an
    /// `as`). An error about it written in a comment (a JSDoc `@type` or `@satisfies` before the
    /// statement, TS1360 at the tag; a `@ts-expect-error` above it) starts outside this span:
    /// a declaration with any comment before it or inside it is not one of these `const`s.
    pub(crate) declarator: Span,
    /// The initializer's result leaves, each as its own text says.
    pub(crate) leaves: Box<[Literal]>,
}

impl CheckCx<'_, '_> {
    /// The `const` `symbol` binds, when its value is written in its declaration: a `const` of
    /// this module (not `declare`, not in a TypeScript namespace, whose members another module
    /// may reassign), one name (no destructuring) with an initializer, never written and never
    /// redeclared, and no comment of any kind before its statement (with only whitespace
    /// between, before its `export` too) or inside it: a comment may type the value where
    /// TypeScript reports outside the declarator (a JSDoc `@type` or `@satisfies`, TS1360 at
    /// the tag in checked JavaScript), or turn the error into another (`@ts-expect-error`). Its
    /// leaves are the initializer's own ([`literal_leaves`]: another name read
    /// there is not followed). One walk of the module on first use; a lookup after.
    pub(crate) fn literal_const(&self, symbol: SymbolId) -> Option<&LiteralConst> {
        self.shared
            .literal_consts
            .get_or_init(|| {
                let mut walk = Consts {
                    scoping: &self.facts.scoping,
                    comments: self.comments(),
                    source: self.source(),
                    export: None,
                    namespaces: 0,
                    found: FxHashMap::default(),
                };
                walk.visit_program(&self.module.program);
                walk.found
            })
            .get(&symbol)
    }
}

struct Consts<'s> {
    scoping: &'s Scoping,
    comments: Comments<'s>,
    source: &'s str,
    /// The `export` statement being walked, after the span of its variable declaration.
    export: Option<(Span, Span)>,
    namespaces: usize,
    found: FxHashMap<SymbolId, LiteralConst>,
}

impl Consts<'_> {
    /// Whether a comment starts inside `span`, or ends right before it (only whitespace
    /// between).
    fn commented(&self, span: Span) -> bool {
        if !self.comments.in_span(span).is_empty() {
            return true;
        }
        let before = self
            .source
            .get(..span.start as usize)
            .map_or(span.start as usize, |text| text.trim_end().len());
        self.comments.ending_at(before as u32).is_some()
    }
}

impl<'a> Visit<'a> for Consts<'_> {
    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        let declaration = match &export.declaration {
            Declaration::VariableDeclaration(declaration) => Some((declaration.span, export.span)),
            _ => None,
        };
        let outer = std::mem::replace(&mut self.export, declaration);
        walk::walk_export_declaration(self, export);
        self.export = outer;
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        self.namespaces += 1;
        walk::walk_ts_module_block(self, block);
        self.namespaces -= 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        // Its `export`, when it is that statement's declaration (not a `const` deeper inside).
        let export = self
            .export
            .take()
            .filter(|(exported, _)| *exported == declaration.span)
            .map(|(_, export)| export);
        if declaration.kind == VariableDeclarationKind::Const
            && !declaration.declare
            && self.namespaces == 0
            && !self.commented(declaration.span)
            && !export.is_some_and(|export| self.commented(export))
        {
            for declarator in &declaration.declarations {
                solid_kernel::work::tick();
                let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                let Some(symbol) = id.symbol_id.get() else {
                    continue;
                };
                let written = self
                    .scoping
                    .get_resolved_references(symbol)
                    .any(|reference| reference.is_write());
                if written || !self.scoping.symbol_redeclarations(symbol).is_empty() {
                    continue;
                }
                let mut leaves = Vec::new();
                literal_leaves(init, &mut |leaf| {
                    leaves.push(match leaf {
                        Leaf::Literal(literal) => literal,
                        // Not followed: a name read in the initializer is a leaf whose text
                        // says nothing.
                        Leaf::Name(_) => Literal {
                            text: "".into(),
                            whole: false,
                        },
                    });
                });
                self.found.insert(
                    symbol,
                    LiteralConst {
                        declarator: declarator.span,
                        leaves: leaves.into_boxed_slice(),
                    },
                );
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }
}

/// A result leaf [`literal_leaves`] hands over.
pub(crate) enum Leaf<'e, 'a> {
    /// A leaf as its own text says.
    Literal(Literal),
    /// A name read as the whole leaf (through parentheses and TypeScript's wrappers).
    Name(&'e oxc_ast::ast::IdentifierReference<'a>),
}

/// The result leaves of `expression`, each as its own text says, in source order, through
/// parentheses and TypeScript's wrappers (`as`, `satisfies`, `!`, `<T>`): a conditional's
/// branches (its test aside), the right operand of `&&` (its left gives only a falsy value,
/// never a string a URL could be: `""` is no scheme), both operands of `||` and `??`, and
/// otherwise the expression itself, as [`Leaf::Name`] when it is a name, else its text: a string
/// literal, a template, a `+` whose leftmost operand is one, as far as the parts are literal
/// text (`` `javascript:${code}` ``: the start `javascript:`), possibly no text at all (a call,
/// a member, a number). What the leaves' parts may be at run time is not read: a leaf whose
/// start leaves a question open is undecided by its text alone.
pub(crate) fn literal_leaves<'e, 'a>(
    expression: &'e Expression<'a>,
    found: &mut impl FnMut(Leaf<'e, 'a>),
) {
    let mut pending: Vec<&'e Expression<'a>> = vec![expression];
    while let Some(expression) = pending.pop() {
        solid_kernel::work::tick();
        match crate::rules::unwrap_ts(expression) {
            Expression::ConditionalExpression(conditional) => {
                // Popped in source order: the consequent first.
                pending.push(&conditional.alternate);
                pending.push(&conditional.consequent);
            }
            Expression::LogicalExpression(logical) => {
                pending.push(&logical.right);
                if logical.operator != LogicalOperator::And {
                    pending.push(&logical.left);
                }
            }
            Expression::Identifier(identifier) => found(Leaf::Name(identifier)),
            expression => {
                let (text, whole) = literal_text(expression);
                found(Leaf::Literal(Literal {
                    text: text.into_boxed_str(),
                    whole,
                }));
            }
        }
    }
}

/// The literal text of `expression` and whether it is the whole value (see [`literal_leaves`]):
/// a string literal's value, a template's quasis and the literal text of its substitutions up
/// to the first that is not wholly literal, a `+` chain from its leftmost operand while each is
/// wholly literal. The `+` chain is walked along its left operands without recursion.
fn literal_text(expression: &Expression<'_>) -> (String, bool) {
    let mut rights: Vec<&Expression<'_>> = Vec::new();
    let mut leftmost = crate::rules::unwrap_ts(expression);
    while let Expression::BinaryExpression(binary) = leftmost
        && binary.operator == BinaryOperator::Addition
    {
        solid_kernel::work::tick();
        rights.push(&binary.right);
        leftmost = crate::rules::unwrap_ts(&binary.left);
    }
    let (mut text, mut whole) = match leftmost {
        Expression::StringLiteral(literal) => match literal.value.as_str() {
            Some(value) => (value.to_owned(), true),
            None => (String::new(), false),
        },
        Expression::TemplateLiteral(template) => {
            let mut text = String::new();
            let mut whole = true;
            for (index, quasi) in template.quasis.iter().enumerate() {
                solid_kernel::work::tick();
                let Some(cooked) = quasi
                    .value
                    .cooked
                    .as_ref()
                    .and_then(|cooked| cooked.as_str())
                else {
                    whole = false;
                    break;
                };
                text.push_str(cooked);
                let Some(part) = template.expressions.get(index) else {
                    continue;
                };
                let (part, part_whole) = literal_text(part);
                text.push_str(&part);
                if !part_whole {
                    whole = false;
                    break;
                }
            }
            (text, whole)
        }
        _ => (String::new(), false),
    };
    // A string on the left: each `+` concatenates.
    for right in rights.iter().rev() {
        if !whole {
            break;
        }
        let (part, part_whole) = literal_text(right);
        text.push_str(&part);
        whole = part_whole;
    }
    (text, whole)
}
