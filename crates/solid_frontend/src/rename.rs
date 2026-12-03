//! The renames TypeScript cannot spell in a `.tsrx` file, and their exact TSRX spelling.
//!
//! TypeScript reads a `.tsrx` file through the content mapper's virtual TSX (ARCHITECTURE.md
//! §3.7), where a shorthand attribute `{title}` is the attribute `title={title}`: renaming the
//! binding `title` there edits the value, which maps back to the one authored `title`, and
//! `<input {label} />` (the attribute renamed too) is what TypeScript writes. The right edit,
//! `title={label}`, is not a mapping of any edit TypeScript makes, so the content mapper takes
//! the rename of such a binding away from TypeScript (it strips the rename feature from every
//! occurrence) and `solid-lsp` answers it, both reading [`renamable`]: one decision, made once,
//! for both.
//!
//! A binding is renamable here when a shorthand attribute reads it and the rename stays in the
//! file, as TypeScript's own rename of a local name does (an import is renamed with an alias:
//! `import { title as label }`): declared in the file (an import included) and not exported by
//! name (`export const`, `export { title }`), with one declaration, and every occurrence an
//! authored identifier reading as the name. Anything else (an exported binding, a global, a
//! name the front end generated) is left to TypeScript, so exactly one of the two answers.
//!
//! The occurrences come from the scoping of the lowered tree (`oxc_semantic`, the tree every
//! tool reads: ARCHITECTURE.md D11), their spelling from the file's TSRX constructs
//! ([`solid_tsrx::spelling::Spelling`]): a shorthand attribute is written out (`title={label}`),
//! a shorthand property or binding keeps its key (`{ title: label }`), an import its imported
//! name (`title as label`), and an occurrence in a dynamic tag's `<{...}>` is made in its
//! `</{...}>` too (the closing tag is not in the lowered tree).

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SemanticBuilder;
use oxc_span::{GetSpan, Span};
use oxc_syntax::{reference::ReferenceId, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Edit;
use solid_tsrx::spelling::Spelling;

use crate::{FrontEnd, Language};

/// A binding whose rename TypeScript cannot spell (see the module documentation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renamable {
    name: String,
    /// Sorted by span, one per authored identifier.
    occurrences: Vec<Occurrence>,
}

/// One authored identifier of a [`Renamable`] binding and how a rename spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub span: Span,
    pub form: Form,
}

/// How an occurrence is written after a rename to `new`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// `new`.
    Plain,
    /// An import specifier with no alias: `name as new`.
    Import,
    /// A shorthand property or destructured binding: `name: new`.
    Property,
    /// A shorthand attribute `{name}`, written out over its braces: `name={new}`.
    Attribute { braces: Span },
}

impl Renamable {
    /// The binding's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Every authored identifier of the binding, sorted.
    pub fn occurrences(&self) -> &[Occurrence] {
        &self.occurrences
    }

    /// The identifier at `offset` (its ends included), if it is one of the binding's.
    pub fn at(&self, offset: u32) -> Option<Span> {
        self.occurrences
            .iter()
            .map(|occurrence| occurrence.span)
            .find(|span| span.start <= offset && offset <= span.end)
    }

    /// The edits renaming the binding to `new`, sorted and disjoint.
    pub fn edits(&self, new: &str) -> Vec<Edit> {
        let name = &self.name;
        self.occurrences
            .iter()
            .map(|occurrence| match occurrence.form {
                Form::Plain => Edit::new(occurrence.span, new),
                Form::Import => Edit::new(occurrence.span, format!("{name} as {new}")),
                Form::Property => Edit::new(occurrence.span, format!("{name}: {new}")),
                Form::Attribute { braces } => Edit::new(braces, format!("{name}={{{new}}}")),
            })
            .collect()
    }
}

/// The bindings of `front` whose renames TypeScript cannot spell: none for a script, nor for a
/// `.tsrx` file with no shorthand attribute (which costs one walk of the tree, no scoping, and
/// no token table; the table is built only for a dynamic tag with a closing tag).
pub fn renamable(front: &FrontEnd<'_>) -> Vec<Renamable> {
    if front.language != Language::Tsrx {
        return Vec::new();
    }
    let source = front.source();
    let program = &front.module.program;
    // The token table only for a dynamic tag's closing tag.
    let spelling = Spelling::find(program, source, || front.tokens());
    let shorthands: FxHashMap<Span, Span> = spelling.shorthands().collect();
    if shorthands.is_empty() {
        return Vec::new();
    }
    let semantic = SemanticBuilder::new().build(program).semantic;
    let scoping = semantic.scoping();
    let mut walk = Walk {
        front,
        references: FxHashMap::default(),
        forms: FxHashMap::default(),
        generated_forms: FxHashSet::default(),
        exported_names: Vec::new(),
        exported_references: Vec::new(),
    };
    walk.visit_program(program);
    let exported: FxHashSet<SymbolId> = walk
        .exported_names
        .iter()
        .copied()
        .chain(
            walk.exported_references
                .iter()
                .filter_map(|reference| scoping.get_reference(*reference).symbol_id()),
        )
        .collect();
    let by_reference: FxHashMap<ReferenceId, Span> = walk
        .references
        .iter()
        .flat_map(|(span, ids)| ids.iter().map(move |id| (*id, *span)))
        .collect();

    let text = |span: Span| source.get(span.start as usize..span.end as usize);
    let mut seen = FxHashSet::default();
    let mut out = Vec::new();
    let mut values: Vec<Span> = shorthands.keys().copied().collect();
    values.sort_by_key(|span| (span.start, span.end));
    for value in values {
        let Some(ids) = walk.references.get(&value) else {
            continue;
        };
        let symbols: FxHashSet<Option<SymbolId>> = ids
            .iter()
            .map(|id| scoping.get_reference(*id).symbol_id())
            .collect();
        // A global, or copies that disagree: TypeScript's.
        let [Some(symbol)] = symbols.into_iter().collect::<Vec<_>>()[..] else {
            continue;
        };
        if !seen.insert(symbol) || exported.contains(&symbol) {
            continue;
        }
        if !scoping.symbol_redeclarations(symbol).is_empty() {
            continue;
        }
        let name = scoping.symbol_name(symbol);
        let mut spans = vec![scoping.symbol_span(symbol)];
        let mut complete = true;
        for reference in scoping.get_resolved_reference_ids(symbol) {
            match by_reference.get(reference) {
                Some(span) => spans.push(*span),
                // A reference the walk did not see: no exact answer.
                None => complete = false,
            }
        }
        if !complete {
            continue;
        }
        // An occurrence in a dynamic tag's `<{...}>` is also in its `</{...}>`.
        let mirrored: Vec<Span> = spans
            .iter()
            .filter_map(|span| {
                let (opening, closing) = spelling
                    .dynamic_tags()
                    .iter()
                    .find(|(opening, _)| opening.start <= span.start && span.end <= opening.end)?;
                let offset = closing.start - opening.start;
                Some(Span::new(span.start + offset, span.end + offset))
            })
            .collect();
        spans.extend(mirrored);
        spans.sort_by_key(|span| (span.start, span.end));
        spans.dedup();

        let mut occurrences = Vec::with_capacity(spans.len());
        for span in spans {
            let authored = !span.is_empty()
                && !front.origin.is_generated_span(span)
                && text(span) == Some(name)
                && !walk.generated_forms.contains(&span);
            if !authored {
                complete = false;
                break;
            }
            let form = match shorthands.get(&span) {
                Some(braces) => Form::Attribute { braces: *braces },
                None => walk.forms.get(&span).copied().unwrap_or(Form::Plain),
            };
            occurrences.push(Occurrence { span, form });
        }
        // Overlapping occurrences have no single edit.
        let disjoint = occurrences
            .windows(2)
            .all(|pair| pair[0].span.end <= pair[1].span.start);
        if complete && disjoint {
            out.push(Renamable {
                name: name.to_owned(),
                occurrences,
            });
        }
    }
    out
}

/// One walk of the lowered tree: each identifier reference's ids by span (a node the front end
/// copies is read once per copy), the occurrences a rename spells other than plainly, and what
/// the module exports by name.
struct Walk<'f, 'a> {
    front: &'f FrontEnd<'a>,
    references: FxHashMap<Span, Vec<ReferenceId>>,
    forms: FxHashMap<Span, Form>,
    /// Occurrences whose spelling the front end generated (a shorthand property it built): no
    /// exact edit.
    generated_forms: FxHashSet<Span>,
    exported_names: Vec<SymbolId>,
    exported_references: Vec<ReferenceId>,
}

impl Walk<'_, '_> {
    fn form(&mut self, span: Span, form: Form, node: AstKind<'_>) {
        if self.front.origin.is_generated(node) {
            self.generated_forms.insert(span);
        } else {
            self.forms.insert(span, form);
        }
    }
}

impl<'a> Visit<'a> for Walk<'_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(id) = it.reference_id.get() {
            self.references.entry(it.span).or_default().push(id);
        }
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        if it.shorthand
            && let Expression::Identifier(value) = &it.value
        {
            self.form(value.span, Form::Property, AstKind::ObjectProperty(it));
        }
        walk::walk_object_property(self, it);
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        if it.shorthand {
            let binding = match &it.value {
                BindingPattern::BindingIdentifier(binding) => Some(binding.span),
                BindingPattern::AssignmentPattern(pattern) => match &pattern.left {
                    BindingPattern::BindingIdentifier(binding) => Some(binding.span),
                    _ => None,
                },
                _ => None,
            };
            if let Some(span) = binding {
                self.form(span, Form::Property, AstKind::BindingProperty(it));
            }
        }
        walk::walk_binding_property(self, it);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.form(
            it.binding.span,
            Form::Property,
            AstKind::AssignmentTargetPropertyIdentifier(it),
        );
        walk::walk_assignment_target_property_identifier(self, it);
    }

    fn visit_import_specifier(&mut self, it: &ImportSpecifier<'a>) {
        if it.imported.span() == it.local.span {
            self.form(it.local.span, Form::Import, AstKind::ImportSpecifier(it));
        }
        walk::walk_import_specifier(self, it);
    }

    fn visit_export_declaration(&mut self, it: &ExportDeclaration<'a>) {
        match &it.declaration {
            Declaration::VariableDeclaration(variables) => {
                for declarator in &variables.declarations {
                    for binding in declarator.id.get_binding_identifiers() {
                        self.exported_names.push(binding.symbol_id());
                    }
                }
            }
            Declaration::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    self.exported_names.push(id.symbol_id());
                }
            }
            Declaration::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    self.exported_names.push(id.symbol_id());
                }
            }
            Declaration::TSEnumDeclaration(declaration) => {
                self.exported_names.push(declaration.id.symbol_id());
            }
            _ => {}
        }
        walk::walk_export_declaration(self, it);
    }

    fn visit_export_named_declaration(&mut self, it: &ExportNamedDeclaration<'a>) {
        for specifier in &it.specifiers {
            if let ModuleExportName::IdentifierReference(local) = &specifier.local
                && let Some(id) = local.reference_id.get()
            {
                self.exported_references.push(id);
            }
        }
        walk::walk_export_named_declaration(self, it);
    }
}
