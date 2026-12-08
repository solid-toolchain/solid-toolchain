//! Whether a set of bindings is read beyond the places where Solid binds a value once by
//! design ([`read_beyond_once`]), for `solid/no-destructure`. Where each reference is read (a
//! tracked JSX position, a marked one, how) is the facts layer's
//! (`solid_semantic::snapshots::Placements`, [`CheckCx::placements`]).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_syntax::scope::ScopeFlags;
use solid_semantic::snapshots::placements::untracked_attribute;

use crate::CheckCx;

/// Whether a binding in `wanted` is read, in `component`, anywhere but where Solid binds the
/// value once by design: the value itself of a native element's event handler or `ref` (the
/// DOM output binds it once), a component's tag (`<Icon />` creates that component once), a
/// value marked `/*@static*/`. A binding read only there, or never, holds what reading the
/// prop there would have: nothing a later value could change.
pub(crate) fn read_beyond_once(
    cx: &CheckCx<'_, '_>,
    component: crate::ComponentFn<'_, '_>,
    wanted: impl Fn(SymbolId) -> bool,
) -> bool {
    let mut visitor = BeyondOnce {
        cx,
        wanted,
        functions: 0,
        once: Vec::new(),
        found: false,
    };
    component.visit(&mut visitor);
    visitor.found
}

struct BeyondOnce<'s, 'c, 'a, W> {
    cx: &'s CheckCx<'c, 'a>,
    wanted: W,
    /// Functions entered, the component's own included.
    functions: u32,
    /// For each JSX expression or tag entered: whether Solid reads its value once.
    once: Vec<bool>,
    found: bool,
}

impl<W: Fn(SymbolId) -> bool> BeyondOnce<'_, '_, '_, W> {
    fn marked(&self, expression: &Expression<'_>) -> bool {
        self.cx
            .facts
            .jsx()
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.marked)
    }

    fn expression<'a>(&mut self, expression: &Expression<'a>, once: bool)
    where
        Self: Visit<'a>,
    {
        self.once.push(once || self.marked(expression));
        self.visit_expression(expression);
        self.once.pop();
    }
}

/// A native element whose event handlers and `ref` the DOM output binds once: a lowercase tag
/// that is not a custom element or a universal renderer's.
pub(crate) fn native(cx: &CheckCx<'_, '_>, name: &JSXElementName<'_>) -> bool {
    matches!(name, JSXElementName::Identifier(tag)
        if !tag.name.contains('-') && !cx.options.universal_tag(&tag.name))
}

impl<'a, W: Fn(SymbolId) -> bool> Visit<'a> for BeyondOnce<'_, '_, 'a, W> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        walk::walk_function(self, function, flags);
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.functions += 1;
        walk::walk_arrow_function_expression(self, arrow);
        self.functions -= 1;
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        self.once.push(true);
        walk::walk_jsx_element_name(self, name);
        self.once.pop();
    }

    fn visit_jsx_closing_element(&mut self, element: &JSXClosingElement<'a>) {
        self.visit_jsx_element_name(&element.name);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        let native = native(self.cx, &element.name);
        self.visit_jsx_element_name(&element.name);
        for item in &element.attributes {
            match item {
                JSXAttributeItem::Attribute(attribute) => {
                    if let Some(JSXAttributeValue::ExpressionContainer(container)) =
                        &attribute.value
                        && let Some(expression) = container.expression.as_expression()
                    {
                        let once = native && untracked_attribute(&attribute.name);
                        self.expression(expression, once);
                    } else {
                        walk::walk_jsx_attribute(self, attribute);
                    }
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.expression(&spread.argument, false);
                }
            }
        }
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        if let JSXChild::ExpressionContainer(container) = child
            && let Some(expression) = container.expression.as_expression()
        {
            self.expression(expression, false);
            return;
        }
        walk::walk_jsx_child(self, child);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.found {
            return;
        }
        let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
        else {
            return;
        };
        if !(self.wanted)(symbol) {
            return;
        }
        let once = self.functions <= 1 && self.once.last().is_some_and(|once| *once);
        self.found = !once;
    }
}
