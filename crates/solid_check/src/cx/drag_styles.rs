//! Whether the project's stylesheets or the element's own markup keep a press from starting a
//! drag on a native element ([`CheckCx::styles_drag_nothing`]): `pointer-events: none` on it
//! or on one of its JSX ancestors (the property is inherited), or `user-drag: none` on it.

use oxc_ast::ast::{
    Expression, ImportDeclarationSpecifier, JSXAttributeItem, JSXAttributeName, JSXAttributeValue,
    JSXChild, JSXElement, JSXElementName, JSXFragment, ObjectPropertyKind, Program, PropertyKey,
    Statement,
};
use oxc_ast_visit::{Visit, walk};
use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::styles::{Compound, DragStyles, Subject, drag_declaration};

use crate::CheckCx;

/// Solid's components that render their children where they stand (`solid-js`'s control
/// flow): an element in their children has the element around them for its parent.
const IN_PLACE: [&str; 11] = [
    "Show",
    "For",
    "Index",
    "Repeat",
    "Switch",
    "Match",
    "Suspense",
    "Loading",
    "ErrorBoundary",
    "Errored",
    "Reveal",
];

/// What an element's JSX proves it always is: its tag, the classes, `id`s and attributes it
/// is always written with, and the drag-keeping declarations of its own `style` and utility
/// classes.
#[derive(Clone, Default)]
struct Facts {
    tag: String,
    classes: FxHashSet<String>,
    ids: FxHashSet<String>,
    attributes: FxHashSet<String>,
    /// `pointer-events: none` in its own `style` or a utility class (`pointer-events-none`).
    pointer_none: bool,
    /// `user-drag: none` the same way.
    drag_none: bool,
}

impl CheckCx<'_, '_> {
    /// Whether a press can never start a drag on the native `element` for the styles the
    /// project host read ([`solid_semantic::host::Host::drag_styles`]) and the element's
    /// markup: so whether it is draggable changes nothing. Read from what is always so:
    ///
    /// - its own `style` (a string or an object literal) or a utility class it is always
    ///   written with (`pointer-events-none`, `[-webkit-user-drag:none]`) declaring
    ///   `pointer-events: none` or `user-drag: none`, or such a declaration of a JSX ancestor's
    ///   (`pointer-events` only: it is inherited);
    /// - a stylesheet rule ([`Subject`]) whose compound the element (or, for
    ///   `pointer-events`, an ancestor) matches with its tag, the classes it is always written
    ///   with (a string, a template's whole words, an array's or a call's such members, a
    ///   stylesheet module's member name, a key of `true`), its `id` and the attributes it
    ///   always writes; a child combinator's compound matched by its JSX parent (through
    ///   `solid-js`'s control flow, which renders in place); a descendant combinator's context
    ///   matched by a JSX ancestor, unless the compound itself or its parent's asks for a class,
    ///   `id` or attribute (`.chanwin .kart-img`, `.chanwin .kna > *`: the context is outside
    ///   the component, the class is the element's or its parent's own).
    ///
    /// A class only some renders write (a condition's branch, an object's key of another
    /// value) proves nothing: the element is draggable in the others. `false` where the host
    /// read no stylesheet and the markup declares nothing.
    pub(crate) fn styles_drag_nothing(&self, element: &JSXElement<'_>) -> bool {
        let program = &self.module.program;
        let (in_place, sheets) = imported_names(program);
        let mut walk = Walk {
            target: element.span,
            in_place,
            sheets,
            stack: Vec::new(),
            in_jsx: false,
            found: None,
        };
        walk.visit_program(program);
        let Some((chain, facts)) = walk.found else {
            return false;
        };
        let start = chain
            .iter()
            .rposition(Option::is_none)
            .map_or(0, |at| at + 1);
        let chain: Vec<&Facts> = chain[start..].iter().flatten().collect();
        let subjects: &[Subject] = self
            .options
            .host
            .drag_styles
            .map_or(&[], |styles: &DragStyles| &styles.subjects);
        if facts.pointer_none
            || facts.drag_none
            || subjects
                .iter()
                .any(|subject| selects(subject, &chain, &facts))
        {
            return true;
        }
        (0..chain.len()).any(|at| {
            chain[at].pointer_none
                || subjects
                    .iter()
                    .any(|subject| subject.inherited && selects(subject, &chain[..at], chain[at]))
        })
    }
}

/// The functions that join their arguments' classes (`clsx`, `classnames`, Tailwind's
/// `twMerge`): every string argument is written.
const CLASS_JOINERS: [&str; 6] = ["clsx", "cn", "classnames", "classNames", "cx", "twMerge"];

/// The extensions of a stylesheet module, whose default or namespace import is an object of
/// its class names (the bundler's CSS modules).
const SHEETS: [&str; 5] = [".css", ".scss", ".sass", ".less", ".pcss"];

/// The local names of `solid-js`'s in-place components ([`IN_PLACE`]) the module imports, and
/// of its stylesheet modules' default and namespace imports.
fn imported_names(program: &Program<'_>) -> (FxHashSet<String>, FxHashSet<String>) {
    let mut in_place = FxHashSet::default();
    let mut sheets = FxHashSet::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(declaration) = statement else {
            continue;
        };
        let Some(source) = declaration.source.value.as_str() else {
            continue;
        };
        let sheet = SHEETS.iter().any(|extension| source.ends_with(extension));
        for specifier in declaration.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier)
                    if source == "solid-js"
                        && IN_PLACE.contains(&specifier.imported.name().as_str()) =>
                {
                    in_place.insert(specifier.local.name.to_string());
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) if sheet => {
                    sheets.insert(specifier.local.name.to_string());
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) if sheet => {
                    sheets.insert(specifier.local.name.to_string());
                }
                _ => {}
            }
        }
    }
    (in_place, sheets)
}

fn compound_matches(compound: &Compound, facts: &Facts) -> bool {
    compound.tag.as_deref().is_none_or(|tag| tag == facts.tag)
        && compound
            .classes
            .iter()
            .all(|class| facts.classes.contains(&**class))
        && compound.ids.iter().all(|id| facts.ids.contains(&**id))
        && compound
            .attributes
            .iter()
            .all(|attribute| facts.attributes.contains(&**attribute))
}

/// Whether `subject` selects the element of `facts`, whose JSX ancestors in the component are
/// `chain` (outermost first).
fn selects(subject: &Subject, chain: &[&Facts], facts: &Facts) -> bool {
    if !compound_matches(&subject.compound, facts) {
        return false;
    }
    let mut above = chain;
    if let Some(parent) = &subject.parent {
        let Some((last, rest)) = chain.split_last() else {
            return false;
        };
        if !compound_matches(parent, last) {
            return false;
        }
        above = rest;
    }
    match &subject.context {
        None => true,
        // A class, an `id` or an attribute of the element's own, or of its parent's, is the
        // rule's evidence: its context may lie outside the component.
        Some(_)
            if subject.compound.specific()
                || subject.parent.as_ref().is_some_and(Compound::specific) =>
        {
            true
        }
        Some(context) => above.iter().any(|facts| compound_matches(context, facts)),
    }
}

struct Walk {
    target: Span,
    in_place: FxHashSet<String>,
    sheets: FxHashSet<String>,
    /// The JSX elements around the visit: a native element's facts, `None` for another
    /// component's children or an attribute's value (placed where the walk cannot see).
    stack: Vec<Option<Facts>>,
    in_jsx: bool,
    found: Option<(Vec<Option<Facts>>, Facts)>,
}

impl Walk {
    fn enter<R>(&mut self, visit: impl FnOnce(&mut Self) -> R) -> R {
        if self.in_jsx {
            return visit(self);
        }
        let stack = std::mem::take(&mut self.stack);
        self.in_jsx = true;
        let out = visit(self);
        self.in_jsx = false;
        self.stack = stack;
        out
    }
}

impl<'a> Visit<'a> for Walk {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if self.found.is_some() {
            return;
        }
        self.enter(|walk| {
            if element.span == walk.target {
                walk.found = Some((walk.stack.clone(), walk.facts_of(element)));
                return;
            }
            match &element.opening_element.name {
                JSXElementName::Identifier(_) | JSXElementName::NamespacedName(_) => {
                    // Attribute values: placed where the walk cannot see.
                    walk.stack.push(None);
                    for attribute in &element.opening_element.attributes {
                        walk.visit_jsx_attribute_item(attribute);
                    }
                    walk.stack.pop();
                    let facts = walk.facts_of(element);
                    walk.stack.push(Some(facts));
                    walk.visit_children(&element.children);
                    walk.stack.pop();
                }
                // Rendered where it stands, its children and its other branches (`fallback`)
                // with it.
                JSXElementName::IdentifierReference(name)
                    if walk.in_place.contains(name.name.as_str()) =>
                {
                    for attribute in &element.opening_element.attributes {
                        walk.visit_jsx_attribute_item(attribute);
                    }
                    walk.visit_children(&element.children);
                }
                _ => {
                    walk.stack.push(None);
                    for attribute in &element.opening_element.attributes {
                        walk.visit_jsx_attribute_item(attribute);
                    }
                    walk.visit_children(&element.children);
                    walk.stack.pop();
                }
            }
        });
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        if self.found.is_some() {
            return;
        }
        self.enter(|walk| walk.visit_children(&fragment.children));
    }
}

impl Walk {
    fn visit_children<'a>(&mut self, children: &oxc_allocator::Vec<'a, JSXChild<'a>>) {
        for child in children {
            walk::walk_jsx_child(self, child);
        }
    }
}

fn attribute_name<'n>(name: &'n JSXAttributeName<'_>) -> Option<&'n str> {
    match name {
        JSXAttributeName::Identifier(identifier) => Some(identifier.name.as_str()),
        JSXAttributeName::NamespacedName(_) => None,
    }
}

impl Walk {
    fn facts_of(&self, element: &JSXElement<'_>) -> Facts {
        let mut facts = Facts {
            tag: match &element.opening_element.name {
                JSXElementName::Identifier(identifier) => identifier.name.to_ascii_lowercase(),
                _ => String::new(),
            },
            ..Facts::default()
        };
        for item in &element.opening_element.attributes {
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            let Some(name) = attribute_name(&attribute.name) else {
                continue;
            };
            let expression = match &attribute.value {
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    container.expression.as_expression()
                }
                _ => None,
            };
            let text = match &attribute.value {
                None => Some(String::new()),
                Some(JSXAttributeValue::StringLiteral(literal)) => {
                    literal.value.as_str().map(str::to_owned)
                }
                Some(JSXAttributeValue::ExpressionContainer(_)) => {
                    expression.and_then(|expression| match expression.without_parentheses() {
                        Expression::StringLiteral(literal) => {
                            literal.value.as_str().map(str::to_owned)
                        }
                        Expression::TemplateLiteral(template)
                            if template.expressions.is_empty() =>
                        {
                            template
                                .quasis
                                .first()
                                .map(|quasi| quasi.value.raw.to_string())
                        }
                        _ => None,
                    })
                }
                _ => None,
            };
            // An attribute always written: bare, or a string.
            if text.is_some() {
                facts.attributes.insert(name.to_ascii_lowercase());
            }
            match name {
                "class" | "className" => {
                    let mut classes = Vec::new();
                    if let Some(text) = &text {
                        classes.extend(text.split_whitespace().map(str::to_owned));
                    } else if let Some(expression) = expression {
                        always_classes(&self.sheets, expression, &mut classes);
                    }
                    facts.classes.extend(classes);
                }
                "classList" => {
                    if let Some(Expression::ObjectExpression(object)) =
                        expression.map(Expression::without_parentheses)
                    {
                        true_keys(object, &mut facts.classes);
                    }
                }
                "id" => facts.ids.extend(text.iter().map(|id| id.trim().to_owned())),
                "style" => {
                    if let Some(text) = &text {
                        for declaration in text.split(';') {
                            match drag_declaration(declaration) {
                                Some(true) => facts.pointer_none = true,
                                Some(false) => facts.drag_none = true,
                                None => {}
                            }
                        }
                    } else if let Some(Expression::ObjectExpression(object)) =
                        expression.map(Expression::without_parentheses)
                    {
                        for property in &object.properties {
                            let ObjectPropertyKind::ObjectProperty(property) = property else {
                                continue;
                            };
                            let key = match &property.key {
                                PropertyKey::StaticIdentifier(identifier) => {
                                    identifier.name.as_str()
                                }
                                PropertyKey::StringLiteral(literal)
                                | PropertyKey::StaticStringLiteral(literal) => {
                                    let Some(key) = literal.value.as_str() else {
                                        continue;
                                    };
                                    key
                                }
                                _ => continue,
                            };
                            let Expression::StringLiteral(value) =
                                property.value.without_parentheses()
                            else {
                                continue;
                            };
                            let Some(value) = value.value.as_str() else {
                                continue;
                            };
                            let key = kebab(key);
                            match drag_declaration(&format!("{key}:{value}")) {
                                Some(true) => facts.pointer_none = true,
                                Some(false) => facts.drag_none = true,
                                None => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Utility classes (Tailwind's, UnoCSS's): with no variant, always applied.
        for class in &facts.classes {
            let class = class.trim_start_matches('!');
            if class == "pointer-events-none" || class == "[pointer-events:none]" {
                facts.pointer_none = true;
            }
            if let Some(arbitrary) = class
                .strip_prefix('[')
                .and_then(|class| class.strip_suffix(']'))
                && drag_declaration(arbitrary) == Some(false)
            {
                facts.drag_none = true;
            }
        }
        facts
    }
}

/// `pointerEvents` as `pointer-events`, `WebkitUserDrag` as `-webkit-user-drag`.
fn kebab(key: &str) -> String {
    if key.contains('-') {
        return key.to_owned();
    }
    let mut out = String::new();
    for ch in key.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// The keys of `object` whose value is `true`.
fn true_keys(object: &oxc_ast::ast::ObjectExpression<'_>, out: &mut FxHashSet<String>) {
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            continue;
        };
        if !matches!(
            property.value.without_parentheses(),
            Expression::BooleanLiteral(literal) if literal.value
        ) {
            continue;
        }
        match &property.key {
            PropertyKey::StaticIdentifier(identifier) => {
                out.insert(identifier.name.to_string());
            }
            PropertyKey::StringLiteral(literal) | PropertyKey::StaticStringLiteral(literal) => {
                out.extend(
                    literal
                        .value
                        .as_str()
                        .unwrap_or_default()
                        .split_whitespace()
                        .map(str::to_owned),
                );
            }
            _ => {}
        }
    }
}

/// The classes `expression` always writes: a string's words, a template's whole words, the
/// members of an array or of a call's arguments (`clsx`, `cn`), a stylesheet module's member
/// name (`styles.picture`, and its kebab-case spelling), an object's keys of `true`, and the
/// classes both branches of a condition write.
fn always_classes(sheets: &FxHashSet<String>, expression: &Expression<'_>, out: &mut Vec<String>) {
    match expression.without_parentheses() {
        Expression::StringLiteral(literal) => {
            out.extend(
                literal
                    .value
                    .as_str()
                    .unwrap_or_default()
                    .split_whitespace()
                    .map(str::to_owned),
            );
        }
        Expression::TemplateLiteral(template) => {
            let last = template.quasis.len().saturating_sub(1);
            for (at, quasi) in template.quasis.iter().enumerate() {
                let text = quasi.value.raw.as_str();
                let mut words: Vec<&str> = text.split_whitespace().collect();
                // A word touching an interpolation is only part of a class.
                if at < last && !text.ends_with(char::is_whitespace) {
                    words.pop();
                }
                if at > 0 && !text.starts_with(char::is_whitespace) && !words.is_empty() {
                    words.remove(0);
                }
                out.extend(words.into_iter().map(str::to_owned));
            }
        }
        Expression::ArrayExpression(array) => {
            for element in &array.elements {
                if let Some(element) = element.as_expression() {
                    always_classes(sheets, element, out);
                }
            }
        }
        Expression::CallExpression(call)
            if matches!(
                call.callee.without_parentheses(),
                Expression::Identifier(callee) if CLASS_JOINERS.contains(&callee.name.as_str())
            ) =>
        {
            for argument in &call.arguments {
                if let Some(argument) = argument.as_expression() {
                    always_classes(sheets, argument, out);
                }
            }
        }
        Expression::StaticMemberExpression(member)
            if matches!(
                member.object.without_parentheses(),
                Expression::Identifier(object) if sheets.contains(object.name.as_str())
            ) =>
        {
            let name = member.property.name.as_str();
            out.push(name.to_owned());
            if name.chars().any(|ch| ch.is_ascii_uppercase()) {
                out.push(kebab(name));
            }
        }
        Expression::ObjectExpression(object) => {
            let mut keys = FxHashSet::default();
            true_keys(object, &mut keys);
            out.extend(keys);
        }
        Expression::ConditionalExpression(conditional) => {
            let mut consequent = Vec::new();
            let mut alternate = Vec::new();
            always_classes(sheets, &conditional.consequent, &mut consequent);
            always_classes(sheets, &conditional.alternate, &mut alternate);
            out.extend(
                consequent
                    .into_iter()
                    .filter(|class| alternate.contains(class)),
            );
        }
        _ => {}
    }
}
