//! Cross-module checks: rules whose answer depends on what another module exports
//! (ARCHITECTURE.md D10, reading D8's queries).
//!
//! A cross-module rule has two halves, so that a dependency's edit never re-reads the file:
//!
//! - **The file's side** ([`collect_uses`]): what the file does with its imports, read from its
//!   tree when its text (or the check options) changed, in the same parse as everything else.
//!   It is stored with the file's other results ([`crate::Project`]) and holds positions, never
//!   a dependency's answer.
//! - **The resolution** ([`check_uses`]): the stored uses against the summaries of the modules
//!   they name, through [`crate::query`]. It is all that runs when only a dependency changed (the
//!   file is dirty but its text is not), and it reads no syntax.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashMap;
use solid_kernel::{Diagnostic, Severity, Span};
use solid_summary::{ExportKind, Imported};

use crate::ModuleGraph;
use crate::graph::FileId;
use crate::query::{self, Resolved, Summaries};
use crate::resolve::Resolver;

/// A cross-module rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProjectRule {
    /// `solid/uncalled-signal`: an imported signal (D8's [`ExportKind::Signal`]: an accessor or
    /// a signal tuple, followed through re-exports) set as the value of a native element's
    /// attribute without being called: `<div class={count}>`. The DOM output writes the value
    /// once (`setAttribute(el, "title", count)`) or through a helper that does not call
    /// functions (`className`, `style`), so the attribute holds the function and never tracks the
    /// signal.
    UncalledSignal,
}

impl ProjectRule {
    pub const ALL: [ProjectRule; 1] = [ProjectRule::UncalledSignal];

    /// The rule id, every diagnostic's code.
    pub fn id(self) -> &'static str {
        match self {
            ProjectRule::UncalledSignal => "solid/uncalled-signal",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ProjectRule::UncalledSignal => {
                "an imported signal set as a native element's attribute without being called"
            }
        }
    }

    pub fn from_id(id: &str) -> Option<ProjectRule> {
        ProjectRule::ALL.into_iter().find(|rule| rule.id() == id)
    }
}

/// A cross-module rule to run, and its severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectRuleSetting {
    pub rule: ProjectRule,
    pub severity: Severity,
}

/// One use of an imported binding that a cross-module rule decides once it knows what the
/// binding is: the file's side of the rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportUse {
    pub rule: ProjectRule,
    /// The import's specifier, as written.
    pub specifier: String,
    /// The exported name the use reads (`"default"` for a default import; the member for
    /// `ns.member` on a namespace import).
    pub imported: String,
    /// The expression as written (`count`, `ns.count`).
    pub local: String,
    /// The attribute (`class`, `attr:title`) and the element (`div`).
    pub attribute: String,
    pub tag: String,
    /// The attribute value's expression.
    pub span: Span,
}

/// The import bindings of a module: local name to (specifier, imported name, or the namespace).
fn import_bindings<'p>(program: &'p Program<'_>) -> FxHashMap<&'p str, (&'p str, Imported)> {
    let mut bindings = FxHashMap::default();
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
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    if specifier.import_kind.is_type() {
                        continue;
                    }
                    bindings.insert(
                        specifier.local.name.as_str(),
                        (
                            source,
                            Imported::Name(specifier.imported.name().as_str().to_owned()),
                        ),
                    );
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                    bindings.insert(
                        specifier.local.name.as_str(),
                        (source, Imported::Name("default".to_owned())),
                    );
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                    bindings.insert(specifier.local.name.as_str(), (source, Imported::Namespace));
                }
            }
        }
    }
    bindings
}

fn has_use_server(directives: &[Directive<'_>]) -> bool {
    directives
        .iter()
        .any(|directive| directive.expression.value.as_str() == Some("use server"))
}

/// Through parentheses and TypeScript's expression wrappers.
fn unwrap<'p, 'a>(expression: &'p Expression<'a>) -> &'p Expression<'a> {
    match expression {
        Expression::ParenthesizedExpression(inner) => unwrap(&inner.expression),
        Expression::TSAsExpression(inner) => unwrap(&inner.expression),
        Expression::TSSatisfiesExpression(inner) => unwrap(&inner.expression),
        Expression::TSNonNullExpression(inner) => unwrap(&inner.expression),
        Expression::TSTypeAssertion(inner) => unwrap(&inner.expression),
        other => other,
    }
}

/// Whether an attribute takes its value as data: not an event handler (`on*`, `on:`), a ref, a
/// directive (`use:`), a property (`prop:`, which may legitimately hold a function) or
/// `children`.
fn value_attribute(name: &JSXAttributeName<'_>) -> Option<String> {
    match name {
        JSXAttributeName::Identifier(identifier) => {
            let name = identifier.name.as_str();
            (!name.starts_with("on") && name != "ref" && name != "children")
                .then(|| name.to_owned())
        }
        JSXAttributeName::NamespacedName(namespaced) => {
            let namespace = namespaced.namespace.name.as_str();
            matches!(namespace, "attr" | "bool")
                .then(|| format!("{namespace}:{}", namespaced.name.name))
        }
    }
}

/// The candidate uses of a module, before scoping: attribute values that name an import, by
/// syntax, with the reference to resolve. A module without one never builds its scopes here.
struct Candidates<'b> {
    bindings: &'b FxHashMap<&'b str, (&'b str, Imported)>,
    found: Vec<(Option<ReferenceId>, String, ImportUse)>,
}

impl<'a> Visit<'a> for Candidates<'_> {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // Server-only code renders once, on the server (as D6's rules skip it).
        if function
            .body
            .as_ref()
            .is_some_and(|body| has_use_server(&body.directives))
        {
            return;
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        walk::walk_jsx_opening_element(self, element);
        // A native element whose attributes the DOM output writes: not a component, not a
        // custom element (`my-el`, `is="…"`: its properties may hold functions).
        let JSXElementName::Identifier(tag) = &element.name else {
            return;
        };
        let tag = tag.name.as_str();
        if tag.contains('-') || !tag.starts_with(|c: char| c.is_ascii_lowercase()) {
            return;
        }
        let custom = element.attributes.iter().any(|attribute| {
            matches!(attribute, JSXAttributeItem::Attribute(attribute)
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "is"))
        });
        if custom {
            return;
        }
        for attribute in &element.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                continue;
            };
            let Some(name) = value_attribute(&attribute.name) else {
                continue;
            };
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                continue;
            };
            let Some(expression) = container.expression.as_expression() else {
                continue;
            };
            let expression = unwrap(expression);
            let (reference, binding, imported, local) = match expression {
                Expression::Identifier(identifier) => {
                    let Some((_, Imported::Name(imported))) =
                        self.bindings.get(identifier.name.as_str())
                    else {
                        continue;
                    };
                    (
                        &**identifier,
                        identifier.name.as_str(),
                        imported.clone(),
                        identifier.name.to_string(),
                    )
                }
                Expression::StaticMemberExpression(member) => {
                    let Expression::Identifier(object) = &member.object else {
                        continue;
                    };
                    let Some((_, Imported::Namespace)) = self.bindings.get(object.name.as_str())
                    else {
                        continue;
                    };
                    (
                        &**object,
                        object.name.as_str(),
                        member.property.name.to_string(),
                        format!("{}.{}", object.name, member.property.name),
                    )
                }
                _ => continue,
            };
            let specifier = self.bindings[binding].0;
            self.found.push((
                reference.reference_id.get(),
                binding.to_owned(),
                ImportUse {
                    rule: ProjectRule::UncalledSignal,
                    specifier: specifier.to_owned(),
                    imported,
                    local,
                    attribute: name,
                    tag: tag.to_owned(),
                    span: expression.span(),
                },
            ));
        }
    }
}

/// The file's side of the cross-module rules in `rules`, before scoping: attribute values that
/// name an import, by syntax. [`UseCandidates::resolve`] then keeps those whose name resolves to
/// the module's import binding (not a local that shadows it); a module without a candidate
/// never needs its scopes. A `"use server"` module has none.
pub fn collect_uses(program: &Program<'_>, rules: &[ProjectRuleSetting]) -> UseCandidates {
    if !rules
        .iter()
        .any(|setting| setting.rule == ProjectRule::UncalledSignal)
        || has_use_server(&program.directives)
    {
        return UseCandidates(Vec::new());
    }
    let bindings = import_bindings(program);
    if bindings.is_empty() {
        return UseCandidates(Vec::new());
    }
    let mut candidates = Candidates {
        bindings: &bindings,
        found: Vec::new(),
    };
    candidates.visit_program(program);
    UseCandidates(candidates.found)
}

/// Uses found by syntax ([`collect_uses`]), not yet checked against the scopes.
pub struct UseCandidates(Vec<(Option<ReferenceId>, String, ImportUse)>);

impl UseCandidates {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The candidates whose reference resolves to the module's import binding of that name, in
    /// `scoping` (the scopes of the tree they were collected from).
    pub fn resolve(self, scoping: &Scoping) -> Vec<ImportUse> {
        let root = scoping.root_scope_id();
        self.0
            .into_iter()
            .filter(|(reference, name, _)| {
                reference
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                    .is_some_and(|symbol| {
                        scoping.symbol_scope_id(symbol) == root
                            && scoping.symbol_flags(symbol).is_import()
                            && scoping.symbol_name(symbol) == name.as_str()
                    })
            })
            .map(|(_, _, found)| found)
            .collect()
    }
}

/// The resolution half: `uses` (the file's, from [`collect_uses`]) against the summaries the
/// graph reaches, for the rules in `rules`. Reads no syntax.
pub fn check_uses<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    uses: &[ImportUse],
    rules: &[ProjectRuleSetting],
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for found in uses {
        let Some(setting) = rules.iter().find(|setting| setting.rule == found.rule) else {
            continue;
        };
        let resolved = query::resolve_import(
            graph,
            summaries,
            file,
            &found.specifier,
            &Imported::Name(found.imported.clone()),
        );
        let Resolved::Export {
            file: origin,
            name,
            kind: ExportKind::Signal,
        } = resolved
        else {
            continue;
        };
        // The origin as a path from the importer's directory (`./state.ts`, `../lib/a.ts`).
        let importer = graph.path(file).unwrap_or("");
        let directory = importer
            .rfind('/')
            .map_or("", |slash| &importer[..slash.max(1)]);
        let origin = solid_kernel::location::relative_path(
            Some(directory),
            graph.path(origin).unwrap_or(""),
        );
        let origin = if origin.starts_with("..") {
            origin
        } else {
            format!("./{origin}")
        };
        let mut diagnostic = Diagnostic::error(
            found.rule.id(),
            found.span,
            format!(
                "`{local}` is a signal (`{name}` in {origin}): as the value of `{attribute}` on \
                 `<{tag}>` the function itself is set, never called or tracked; read the signal \
                 there (`{local}()` for an accessor)",
                local = found.local,
                attribute = found.attribute,
                tag = found.tag,
            ),
        );
        diagnostic.severity = setting.severity;
        diagnostics.push(diagnostic);
    }
    diagnostics
}
