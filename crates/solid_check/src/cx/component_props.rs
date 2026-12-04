//! The JSX a user component is handed as props ([`CheckCx::in_component_props`]): the
//! elements written in a component element's children or attribute values, at any depth,
//! unless the component is one of the runtime's control flow built-ins that renders its
//! children in place (`<Show>`, `<Switch>`, `<Match>`, `<For>`, `<Repeat>`).
//!
//! A component decides when, and whether, what it is handed is created and inserted: it may
//! resolve its children (`children(() => props.children)`, or read the getter) and insert them
//! later, elsewhere or never. During hydration the elements created while outside the document
//! claim the server's hydration keys at a different time than the server rendered them, so two
//! forms that create their elements at different moments (`.map`'s rows when the children are
//! read, `<For>`'s when its accessor is) hydrate the module's later elements differently
//! (`solid/prefer-for`, crates/solid_fuzz README F3). One walk on first use; ranges, binary
//! search.

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use solid_kernel::Span;

use crate::CheckCx;
use crate::model::built_in_in_scope;
use crate::rules::Scopes;

pub(crate) type Cells = OnceCell<Vec<Span>>;

/// The built-ins that render their children in place, when they render them.
const IN_PLACE: &[&str] = &["Show", "Switch", "Match", "For", "Repeat"];

impl CheckCx<'_, '_> {
    /// Whether `span` lies in a user component element's children or attribute values.
    pub fn in_component_props(&self, span: Span) -> bool {
        let ranges = self.shared.component_props.get_or_init(|| {
            let mut find = Find {
                cx: self,
                scopes: Scopes::default(),
                found: Vec::new(),
            };
            find.visit_program(&self.module.program);
            // Outermost ranges only, in source order (the walk enters an element before the
            // elements inside it).
            let mut ranges: Vec<Span> = Vec::new();
            for span in find.found {
                if ranges.last().is_none_or(|last| span.start >= last.end) {
                    ranges.push(span);
                }
            }
            ranges
        });
        let at = ranges.partition_point(|range| range.start <= span.start);
        at > 0 && ranges[at - 1].end >= span.end
    }
}

struct Find<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    scopes: Scopes,
    found: Vec<Span>,
}

impl<'a> Visit<'a> for Find<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn enter_scope(
        &mut self,
        _: oxc_syntax::scope::ScopeFlags,
        scope: &std::cell::Cell<Option<oxc_syntax::scope::ScopeId>>,
    ) {
        self.scopes.enter(scope);
    }

    fn leave_scope(&mut self) {
        self.scopes.leave();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let user_component = match &element.opening_element.name {
            JSXElementName::Identifier(_) | JSXElementName::NamespacedName(_) => false,
            JSXElementName::IdentifierReference(name) => {
                let cx = self.cx;
                !(IN_PLACE.contains(&name.name.as_str())
                    && built_in_in_scope(
                        &cx.facts.scoping,
                        cx.imports(),
                        cx.options.built_ins,
                        self.scopes.current(),
                        &name.name,
                    ))
            }
            JSXElementName::MemberExpression(_) | JSXElementName::ThisExpression(_) => true,
        };
        if user_component {
            let opening = &element.opening_element;
            self.found
                .push(Span::new(opening.name.span().end, element.span.end));
        }
        walk::walk_jsx_element(self, element);
    }
}
