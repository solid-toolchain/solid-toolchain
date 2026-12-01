//! `solid/no-destructure`: a component's props destructured, in its parameter
//! (`function Greeting({ name })`, eslint-plugin-solid's `no-destructure`) or in its body
//! (`const { name } = props`, which eslint-plugin-solid reports under `reactivity`).
//!
//! Props are getters: the compiler passes `name={user().name}` to a component as a getter, and
//! the component sees a change only where it reads `props.name` in a tracked place.
//! Destructuring reads every prop once, when the component runs.
//!
//! The parameter form gets a fix when it can be written faithfully: every property a plain
//! `key` or `key: local` (no default, no nested pattern, no rest, no computed key), every use of
//! the locals a read (`local` becomes `props.key`, a shorthand `{ local }` becomes
//! `{ local: props.key }`), and the name `props` neither bound nor read anywhere in the
//! function. The body form has none (what the rest of the body expects of the locals varies).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{ReferenceId, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::{Edit, Span, Suggestion};

use super::unwrap_ts;
use crate::{Check, CheckCx, ComponentFn, Visits};

pub struct NoDestructure;

const PARAMETER: &str = "Destructuring a component's props reads each prop once, when the component runs, which breaks Solid's reactivity: use property access instead (`props.name`)";
const BODY: &str = "Destructuring `props` reads each prop once, when the component runs, which breaks Solid's reactivity: use property access instead (`props.name`), or `splitProps`/`omit` to pass a group on";

impl Check for NoDestructure {
    fn rule(&self) -> &'static str {
        "solid/no-destructure"
    }

    fn description(&self) -> &'static str {
        "a component's props destructured in its parameter or body, which reads them once"
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            ..Visits::default()
        }
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        let mut found = Vec::new();
        Scan {
            cx: &*cx,
            found: &mut found,
        }
        .component(component);
        for (span, message, suggestion) in found {
            cx.report(span, message, suggestion.into_iter().collect());
        }
    }
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    found: &'s mut Vec<(Span, &'static str, Option<Suggestion>)>,
}

impl<'a> Scan<'_, '_, 'a> {
    fn component(&mut self, component: ComponentFn<'_, 'a>) {
        let params = component.params();
        let statements = component.statements();
        if params.items.len() != 1 || params.rest.is_some() {
            return;
        }
        let parameter = &params.items[0];
        match &parameter.pattern {
            BindingPattern::ObjectPattern(pattern) => {
                let fix = self.fix(parameter, pattern, component);
                self.found.push((pattern.span, PARAMETER, fix));
            }
            BindingPattern::BindingIdentifier(props) => {
                let Some(props) = props.symbol_id.get() else {
                    return;
                };
                for statement in statements {
                    let Statement::VariableDeclaration(declaration) = statement else {
                        continue;
                    };
                    for declarator in &declaration.declarations {
                        if let BindingPattern::ObjectPattern(pattern) = &declarator.id
                            && let Some(init) = &declarator.init
                            && let Expression::Identifier(init) = unwrap_ts(init)
                            && self.resolves_to(init, props)
                        {
                            self.found.push((pattern.span, BODY, None));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn resolves_to(&self, identifier: &IdentifierReference<'_>, symbol: SymbolId) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
            == Some(symbol)
    }

    /// The parameter rewritten to `props` and every use of its locals to a property access.
    fn fix(
        &self,
        parameter: &FormalParameter<'a>,
        pattern: &ObjectPattern<'a>,
        component: ComponentFn<'_, 'a>,
    ) -> Option<Suggestion> {
        if parameter.initializer.is_some() || pattern.rest.is_some() {
            return None;
        }
        let scoping = &self.cx.facts.scoping;
        // Each local's symbol, and the access it becomes.
        let mut accesses: FxHashMap<SymbolId, (String, bool)> = FxHashMap::default();
        for property in &pattern.properties {
            let BindingPattern::BindingIdentifier(local) = &property.value else {
                return None;
            };
            let key = match &property.key {
                PropertyKey::StaticIdentifier(key) => key.name.as_str(),
                PropertyKey::StaticStringLiteral(key) => key.value.as_str()?,
                _ => return None,
            };
            let access = if is_identifier_name(key) {
                (format!("props.{key}"), true)
            } else {
                (format!("props[{}]", quote(key)), false)
            };
            accesses.insert(local.symbol_id.get()?, access);
        }
        let mut uses = Uses {
            scoping,
            locals: &accesses,
            edits: Vec::new(),
            shorthands: FxHashSet::default(),
            spells_props: false,
            refused: false,
        };
        component.visit(&mut uses);
        if uses.refused || uses.spells_props {
            return None;
        }
        // Every reference was found where the tree holds it.
        let references: usize = accesses
            .keys()
            .map(|symbol| scoping.get_resolved_reference_ids(*symbol).len())
            .sum();
        if uses.edits.len() != references {
            return None;
        }
        let mut edits = uses.edits;
        edits.push(Edit::new(pattern.span, "props"));
        Some(Suggestion::new(
            "Use `props` and read each prop where it is used",
            edits,
        ))
    }
}

/// The uses of destructured locals in a component, as the edits that turn them into property
/// accesses; refused when one is not a plain read.
struct Uses<'s> {
    scoping: &'s oxc_semantic::Scoping,
    locals: &'s FxHashMap<SymbolId, (String, bool)>,
    edits: Vec<Edit>,
    shorthands: FxHashSet<ReferenceId>,
    /// The name `props` is bound or read somewhere in the function.
    spells_props: bool,
    refused: bool,
}

impl Uses<'_> {
    fn local(
        &self,
        identifier: &IdentifierReference<'_>,
    ) -> Option<(ReferenceId, &(String, bool))> {
        let reference = identifier.reference_id.get()?;
        let symbol = self.scoping.get_reference(reference).symbol_id()?;
        Some((reference, self.locals.get(&symbol)?))
    }
}

impl<'a> Visit<'a> for Uses<'_> {
    fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
        if identifier.name == "props" {
            self.spells_props = true;
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && let Expression::Identifier(value) = &property.value
            && let Some((reference, (access, _))) = self.local(value)
        {
            let replacement = format!("{}: {access}", value.name);
            self.shorthands.insert(reference);
            self.edits.push(Edit::new(property.span, replacement));
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if identifier.name == "props" {
            self.spells_props = true;
        }
        let Some((reference, (access, _))) = self.local(identifier) else {
            return;
        };
        if self.shorthands.contains(&reference) {
            return;
        }
        if self.scoping.get_reference(reference).is_write() {
            self.refused = true;
            return;
        }
        let access = access.clone();
        self.edits.push(Edit::new(identifier.span, access));
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        // `<local />` becomes `<props.key />`, which JSX can only spell for an identifier key.
        if let JSXElementName::IdentifierReference(identifier) = name
            && let Some((_, (_, member))) = self.local(identifier)
            && !member
        {
            self.refused = true;
        }
        walk::walk_jsx_element_name(self, name);
    }

    fn visit_jsx_member_expression_object(&mut self, object: &JSXMemberExpressionObject<'a>) {
        if let JSXMemberExpressionObject::IdentifierReference(identifier) = object
            && let Some((_, (_, member))) = self.local(identifier)
            && !member
        {
            self.refused = true;
        }
        walk::walk_jsx_member_expression_object(self, object);
    }
}

fn is_identifier_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$')
        && !matches!(
            name,
            "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "debugger"
                | "default"
                | "delete"
                | "do"
                | "else"
                | "export"
                | "extends"
                | "false"
                | "finally"
                | "for"
                | "function"
                | "if"
                | "import"
                | "in"
                | "instanceof"
                | "new"
                | "null"
                | "return"
                | "super"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "typeof"
                | "var"
                | "void"
                | "while"
                | "with"
        )
}

fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
