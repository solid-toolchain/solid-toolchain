//! What `solid/prefer-for`'s fix asks of a module that may hydrate server-rendered markup
//! (#232 (c), [`CheckCx::hydration`]): where its native elements' event handlers are, whether
//! it reads its environment outside them, and which plain signals are seeded with a value the
//! server's build and the client's share.
//!
//! An event handler written in place on a native element (`<button onClick={() => …}>`, a
//! function expression as the attribute's value, `on:click` too) runs on an event, in the
//! client, after the element is hydrated: the server's build never runs it (its output drops
//! the handler) and the client's runs it on an event only. What it reads or writes changes no
//! row the server rendered or the client hydrated. Code may dispatch it earlier, in the client
//! only (a `ref` calling `el.click()` while hydrating, an element made at module scope): under
//! Solid 2.0.4 the write still renders the same rows under both forms (a pending write commits
//! after the hydration; a committed one makes both create their rows anew). Runtime twins
//! `review-ref-click` and `review-module-click` (`solid_equiv/tests/prefer_for_fix.rs`).

use std::cell::OnceCell;

use oxc_ast::ast::{
    Expression, IdentifierReference, ImportMeta, JSXAttributeItem, JSXAttributeName,
    JSXAttributeValue, JSXElement, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::jsx::is_component_tag;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Hydration>;

/// What [`CheckCx::hydration`] finds, in one walk of the module.
#[derive(Default)]
pub(crate) struct Hydration {
    /// While walking: the outermost event handlers written in place on native elements, by
    /// span, in source order (disjoint).
    handlers: Vec<Span>,
    /// The module reads its environment outside those handlers: `isServer` (or a namespace of
    /// Solid's modules), `import.meta`, a host global (`window`, `fetch`, `Symbol`:
    /// `solid_semantic::modes::host_global`).
    pub(crate) environment: bool,
    /// The plain signals' accessors whose first argument the rule proves the same in both
    /// builds (the `seed` [`CheckCx::hydration`] is given), and every use of whose setter (if
    /// any) sits in one of the handlers.
    seeded: FxHashSet<SymbolId>,
}

impl Hydration {
    /// Whether the accessor `getter` is a plain signal's whose first argument the seed test
    /// proved the same in both builds, written by the native elements' event handlers only:
    /// run on an event, in the client, once the rows are hydrated. A write anywhere else (a
    /// timer, an effect, a component's body, an export) may commit before the hydration in one
    /// build and not in the other (ATTACKS.md: a timer write can commit during the first
    /// render), whatever value it writes.
    pub(crate) fn seeded(&self, getter: SymbolId) -> bool {
        self.seeded.contains(&getter)
    }
}

/// Whether a JSX attribute's name is an event handler's under Solid's compiler: `on…` (longer
/// than `on`) or the `on:` namespace.
pub(crate) fn handler_name(name: &JSXAttributeName<'_>) -> bool {
    match name {
        JSXAttributeName::Identifier(name) => name.name.len() > 2 && name.name.starts_with("on"),
        JSXAttributeName::NamespacedName(name) => name.namespace.name == "on",
    }
}

impl CheckCx<'_, '_> {
    /// The module's [`Hydration`] facts. `seed` decides a plain signal's first argument (asked
    /// once per proven `createSignal` given a value, with its accessor bound in a `const`
    /// tuple); it must not ask this again. One walk of the module on first use; lookups after.
    /// Asked past the depth gate only.
    pub(crate) fn hydration(
        &self,
        seed: impl Fn(&CheckCx<'_, '_>, &Expression<'_>) -> bool,
    ) -> &Hydration {
        self.shared.hydration.get_or_init(|| {
            let imports = self.imports();
            let environment_imports: FxHashSet<SymbolId> = imports
                .iter()
                .filter(|(_, import)| solid_semantic::modes::environment_import(import))
                .map(|(symbol, _)| symbol)
                .collect();
            // The plain signals' `createSignal` calls, by span.
            let calls = self.calls();
            let signals: FxHashMap<(u32, u32), SymbolId> = calls
                .primitive_calls()
                .filter(|(_, call)| {
                    call.proven
                        && call.value_first
                        && call.primitive == solid_semantic::calls::SolidPrimitive::CreateSignal
                })
                .filter_map(|(_, call)| {
                    let getter = call.getter.filter(|&getter| calls.plain_signal(getter))?;
                    Some(((call.span.start, call.span.end), getter))
                })
                .collect();
            let mut walk = Walk {
                cx: self,
                seed: &seed,
                environment_imports,
                signals,
                depth: 0,
                found: Hydration::default(),
            };
            walk.visit_program(&self.module.program);
            let mut found = walk.found;
            // A seeded signal written only by those handlers: once per signal, each setter's
            // uses looked up once.
            let handlers = std::mem::take(&mut found.handlers);
            let in_handler = |span: Span| {
                let at = handlers.partition_point(|handler| handler.start <= span.start);
                at > 0 && span.end <= handlers[at - 1].end
            };
            found.seeded.retain(|&getter| {
                calls.setter(getter).is_none_or(|setter| {
                    calls.uses(setter).iter().all(|(_, used)| {
                        solid_kernel::work::tick();
                        in_handler(used.span)
                    })
                })
            });
            found
        })
    }
}

struct Walk<'c, 'x, 'y, 's> {
    cx: &'c CheckCx<'x, 'y>,
    seed: &'s dyn Fn(&CheckCx<'_, '_>, &Expression<'_>) -> bool,
    environment_imports: FxHashSet<SymbolId>,
    signals: FxHashMap<(u32, u32), SymbolId>,
    /// Inside a handler.
    depth: usize,
    found: Hydration,
}

impl<'a> Visit<'a> for Walk<'_, '_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let opening = &element.opening_element;
        if is_component_tag(&opening.name) {
            walk::walk_jsx_element(self, element);
            return;
        }
        self.visit_jsx_element_name(&opening.name);
        for attribute in &opening.attributes {
            if let JSXAttributeItem::Attribute(attribute) = attribute
                && handler_name(&attribute.name)
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(value) = container.expression.as_expression()
                && let function @ (Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)) = value.without_parentheses()
            {
                if self.depth == 0 {
                    self.found.handlers.push(function.span());
                }
                self.depth += 1;
                self.visit_expression(function);
                self.depth -= 1;
                continue;
            }
            self.visit_jsx_attribute_item(attribute);
        }
        for child in &element.children {
            self.visit_jsx_child(child);
        }
        if let Some(closing) = &element.closing_element {
            self.visit_jsx_closing_element(closing);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.depth > 0 || self.found.environment {
            return;
        }
        let symbol = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id());
        self.found.environment = match symbol {
            Some(symbol) => self.environment_imports.contains(&symbol),
            None => solid_semantic::modes::host_global(&identifier.name),
        };
    }

    fn visit_import_meta(&mut self, _: &ImportMeta) {
        if self.depth == 0 {
            self.found.environment = true;
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        // A plain signal's tuple: `const [rows, setRows] = createSignal(seed)`.
        if let Some(Expression::CallExpression(call)) = declarator
            .init
            .as_ref()
            .map(|init| init.without_parentheses())
            && let Some(&getter) = self.signals.get(&(call.span.start, call.span.end))
            && let Some(first) = call
                .arguments
                .first()
                .and_then(|first| first.as_expression())
            && (self.seed)(self.cx, first)
        {
            self.found.seeded.insert(getter);
        }
        walk::walk_variable_declarator(self, declarator);
    }
}
