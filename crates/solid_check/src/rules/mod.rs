//! The rules. Each is one [`crate::Check`], named after its eslint-plugin-solid counterpart
//! (MIT; the semantics follow it, narrowed to what the compiler's facts decide).

mod components_return_once;
mod event_handlers; // rule: event-handlers
// imports:begin
mod imports;
// imports:end
mod jsx_no_script_url;
mod no_destructure;
// no-invalid-server-capture: begin
mod no_invalid_server_capture;
// no-invalid-server-capture: end
mod no_react_specific_props;
// no-unassigned-vars:begin
mod no_unassigned_vars;
// no-unassigned-vars:end
// no-unused-signal: begin
mod no_unused_signal;
// no-unused-signal: end
// no-write-in-pure-computation: begin
mod no_write_in_pure_computation;
// no-write-in-pure-computation: end
mod prefer_for;
// prefer-structured-class:begin
mod prefer_structured_class;
// prefer-structured-class:end
mod reactivity;
// self-closing-comp:begin
mod self_closing_comp;
// self-closing-comp:end
mod no_innerhtml; // rule: no-innerhtml
mod no_restated_default_options; // rule: no-restated-default-options
mod no_single_arg_create_effect; // rule: no-single-arg-create-effect
mod style_prop; // rule: style-prop
mod tracked;

use std::cell::Cell;

use oxc_ast::ast::{BindingPattern, Expression, PropertyKey, Statement, VariableDeclarationKind};
use oxc_semantic::SymbolId;
use rustc_hash::FxHashSet;

use crate::CheckCx;

pub use components_return_once::ComponentsReturnOnce;
pub use event_handlers::EventHandlers; // rule: event-handlers
// imports:begin
pub use imports::{Imports, preferred_source};
// imports:end
pub use jsx_no_script_url::JsxNoScriptUrl;
pub use no_destructure::NoDestructure;
// no-invalid-server-capture: begin
pub use no_invalid_server_capture::NoInvalidServerCapture;
// no-invalid-server-capture: end
pub use no_react_specific_props::NoReactSpecificProps;
// no-unassigned-vars:begin
pub use no_unassigned_vars::NoUnassignedVars;
// no-unassigned-vars:end
// no-unused-signal: begin
pub use no_unused_signal::NoUnusedSignal;
// no-unused-signal: end
// no-write-in-pure-computation: begin
pub use no_write_in_pure_computation::NoWriteInPureComputation;
// no-write-in-pure-computation: end
use oxc_syntax::scope::ScopeId;
pub use prefer_for::PreferFor;
// prefer-structured-class:begin
pub use prefer_structured_class::PreferStructuredClass;
// prefer-structured-class:end
pub use reactivity::Reactivity;
// self-closing-comp:begin
pub use self_closing_comp::{Components, Html, SelfClosingComp};
// self-closing-comp:end
pub use no_innerhtml::NoInnerhtml;
pub use no_restated_default_options::NoRestatedDefaultOptions; // rule: no-restated-default-options
pub use no_single_arg_create_effect::NoSingleArgCreateEffect; // rule: no-single-arg-create-effect
pub use style_prop::StyleProp; // rule: style-prop // rule: no-innerhtml

/// The scope a visitor is in, from `Visit::enter_scope`/`leave_scope`.
#[derive(Default)]
pub(crate) struct Scopes(Vec<ScopeId>);

impl Scopes {
    pub(crate) fn enter(&mut self, scope: &Cell<Option<ScopeId>>) {
        let id = scope.get().unwrap_or_else(|| self.current());
        self.0.push(id);
    }

    pub(crate) fn leave(&mut self) {
        self.0.pop();
    }

    pub(crate) fn current(&self) -> ScopeId {
        self.0.last().copied().unwrap_or(ScopeId::new(0))
    }
}

/// Whether a prop or variable name opts into a one-time read by eslint-plugin-solid's
/// convention: `initial*`, `default*`, `static[A-Z]*`.
pub(crate) fn snapshot_name(name: &str) -> bool {
    name.starts_with("initial")
        || name.starts_with("default")
        || name
            .strip_prefix("static")
            .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_uppercase()))
}

/// `expression` without the TypeScript wrappers that do not change its value (`x as T`,
/// `x satisfies T`, `x!`, `<T>x`).
pub(crate) fn unwrap_ts<'b, 'a>(
    mut expression: &'b oxc_ast::ast::Expression<'a>,
) -> &'b oxc_ast::ast::Expression<'a> {
    use oxc_ast::ast::Expression;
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

/// The component's props objects: its parameter (one plain parameter, never written), and the
/// `const`s of its body that Solid derives from one (`merge(defaults, props)`,
/// `mergeProps(...)`, `omit(props, ...)`, each element of `splitProps(props, ...)`), imported
/// from Solid and never written. Their members are the props' getters.
pub(crate) fn props_objects(
    cx: &CheckCx<'_, '_>,
    params: &oxc_ast::ast::FormalParameters<'_>,
    statements: &[Statement<'_>],
) -> FxHashSet<SymbolId> {
    let scoping = &cx.facts.scoping;
    let mut objects = FxHashSet::default();
    let unwritten = |symbol: SymbolId| {
        !scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
    };
    if let [parameter] = params.items.as_slice()
        && params.rest.is_none()
        && let BindingPattern::BindingIdentifier(props) = &parameter.pattern
        && let Some(symbol) = props.symbol_id.get()
        && unwritten(symbol)
    {
        objects.insert(symbol);
    } else {
        return objects;
    }
    if !cx.imports_props_helpers() {
        return objects;
    }
    let resolve = |expression: &Expression<'_>| match unwrap_ts(expression) {
        Expression::Identifier(identifier) => scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id(),
        _ => None,
    };
    for statement in statements {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        if declaration.kind != VariableDeclarationKind::Const {
            continue;
        }
        for declarator in &declaration.declarations {
            let Some(Expression::CallExpression(call)) = declarator.init.as_ref().map(unwrap_ts)
            else {
                continue;
            };
            let Some(callee) = resolve(&call.callee) else {
                continue;
            };
            let imports = cx.imports();
            let solid = |name| imports.is_solid(callee, name);
            let arguments: Vec<Option<SymbolId>> = call
                .arguments
                .iter()
                .map(|argument| argument.as_expression().and_then(resolve))
                .collect();
            let from_props = |index: usize| {
                arguments
                    .get(index)
                    .copied()
                    .flatten()
                    .is_some_and(|symbol| objects.contains(&symbol))
            };
            let derived: Vec<SymbolId> = if solid("merge") || solid("mergeProps") {
                if (0..arguments.len()).any(from_props)
                    && let BindingPattern::BindingIdentifier(id) = &declarator.id
                {
                    id.symbol_id.get().into_iter().collect()
                } else {
                    Vec::new()
                }
            } else if solid("omit") && from_props(0) {
                match &declarator.id {
                    BindingPattern::BindingIdentifier(id) => {
                        id.symbol_id.get().into_iter().collect()
                    }
                    _ => Vec::new(),
                }
            } else if solid("splitProps") && from_props(0) {
                match &declarator.id {
                    BindingPattern::ArrayPattern(pattern) => pattern
                        .elements
                        .iter()
                        .filter_map(|element| match element {
                            Some(BindingPattern::BindingIdentifier(id)) => id.symbol_id.get(),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            } else {
                Vec::new()
            };
            objects.extend(derived.into_iter().filter(|symbol| unwritten(*symbol)));
        }
    }
    objects
}

/// `.key`, or `["key"]` when `key` is not an identifier name.
pub(crate) fn member_access(key: &str) -> String {
    if is_identifier_name(key) {
        format!(".{key}")
    } else {
        format!("[{}]", quote(key))
    }
}

pub(crate) fn is_identifier_name(name: &str) -> bool {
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

/// `value` as a double-quoted JavaScript string.
pub(crate) fn quote(value: &str) -> String {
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

/// A property key's name when it is not computed, or computed from a string literal
/// (`a`, `"a-b"`, `["a"]`).
pub(crate) fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
            key.value.as_str()
        }
        _ => None,
    }
}
