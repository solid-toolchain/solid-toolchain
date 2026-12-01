//! The rules. Each is one [`crate::Check`], named after its eslint-plugin-solid counterpart
//! (MIT; the semantics follow it, narrowed to what the compiler's facts decide).

mod components_return_once;
mod no_destructure;
mod no_react_specific_props;
mod prefer_for;
mod reactivity;

use std::cell::Cell;

pub use components_return_once::ComponentsReturnOnce;
pub use no_destructure::NoDestructure;
pub use no_react_specific_props::NoReactSpecificProps;
use oxc_syntax::scope::ScopeId;
pub use prefer_for::PreferFor;
pub use reactivity::Reactivity;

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
