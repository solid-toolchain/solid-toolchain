//! Text the program writes (`solid_semantic::written`): [`CheckCx::written`].
//!
//! Question: can an expression produce a string that is not a constant written in the program?
//! Answer: `Written::{Constant, Dynamic { span, source }, Unknown}`, from the constants' result
//! leaves ([`CheckCx::values`]) and closed data ([`CheckCx::calls`], `Calls::data`). Confident
//! core: the module documentation of `solid_semantic::written` (`Constant` only when every leaf
//! is known to the constants, can be the result only as no string but `""`, or reads closed data
//! no code writes). One answer per node, kept: the same whichever rule asks first. Above the
//! depth gate the constants and the call graph are opaque, and every answer is `Unknown`.
//!
//! # Module-closed literals (ruling P)
//!
//! A leaf the constants call dynamic is a constant too when every value it can give is a
//! literal this module writes, through bindings nothing outside the module can reach:
//!
//! - a read of a closed signal, store or local function (`solid_semantic::module_closed`,
//!   found once per module on the first such leaf);
//! - a **forwarded prop**: `props.key` in a component whose props parameter only forwards
//!   ([`CheckCx::props_forwarded`] for that key: every use of the parameter a whole JSX value
//!   read, no write, method call, alias, argument or `arguments`), where Solid compiles the
//!   module's JSX, the component escapes nowhere (not exported, not a value, not
//!   `<Dynamic>`, not `lazy`, not a `<For>` child) and every one of its sites is a tag of this
//!   module (no direct call), and every tag gives `key` (not `children` or `ref`) with no spread
//!   and no namespaced or `__proto__` attribute, each value a string, a bare attribute
//!   (`true`), or an expression the text fact calls constant with the closed bindings above
//!   (one level: a site's value that is itself another component's prop stays dynamic). The
//!   props object then reads at `key` only what those tags write. A `mergeProps` default is
//!   another use of the parameter, so it is not followed.
//!
//! Cost: the closed bindings, one walk of the module on first need; the forwarded props, one
//! walk of the module's component tags on the first prop leaf, each attribute's value judged
//! once; whether a component is rendered only by its tags, once per component; then hash
//! lookups.

use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElementName,
    JSXOpeningElement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_str::CompactStr;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_semantic::calls::{Calls, FnId, Role, SiteKind, Tracked};
use solid_semantic::module_closed::ModuleClosed;
use solid_semantic::written::Written;

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    answers: RefCell<FxHashMap<NodeId, Written>>,
    closed: OnceCell<ModuleClosed>,
    sites: OnceCell<Sites>,
    /// By component: it escapes nowhere and every site is a tag (one pass over its sites).
    tags_only: RefCell<FxHashMap<FnId, bool>>,
}

/// What the module's component tags pass, by component.
#[derive(Default)]
struct Sites {
    /// The tags of each component, and whether one hides its keys (a spread, a namespaced or
    /// `__proto__` attribute).
    tags: FxHashMap<FnId, (usize, bool)>,
    /// By component and key: how many tags give the key, and whether every value given there
    /// is a module-closed literal.
    given: FxHashMap<(FnId, CompactStr), (usize, bool)>,
}

impl CheckCx<'_, '_> {
    /// Whether every string `expression` can produce is one the program writes
    /// (`solid_semantic::written`, with the module-closed literals of ruling P), kept by node.
    pub fn written(&self, expression: &Expression<'_>) -> Written {
        self.reads_identity();
        let node = expression.node_id();
        if let Some(found) = self.shared.written.answers.borrow().get(&node) {
            return *found;
        }
        let found = solid_semantic::written::written_where(
            self.values(),
            self.calls(),
            &self.facts.scoping,
            expression,
            &mut |leaf| {
                self.module_closed().holds(&self.facts.scoping, leaf) || self.forwarded_closed(leaf)
            },
        );
        self.shared.written.answers.borrow_mut().insert(node, found);
        found
    }

    /// The module's closed signals, stores and local functions, found once.
    fn module_closed(&self) -> &ModuleClosed {
        self.shared.written.closed.get_or_init(|| {
            if self.depth().is_err() {
                return ModuleClosed::default();
            }
            ModuleClosed::find(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                self.values(),
                self.source(),
            )
        })
    }

    /// Whether `leaf` is a forwarded prop every tag of the module gives as a module-closed
    /// literal (see the module documentation).
    fn forwarded_closed(&self, leaf: &Expression<'_>) -> bool {
        let Expression::StaticMemberExpression(member) = strip(leaf) else {
            return false;
        };
        if member.optional {
            return false;
        }
        let Expression::Identifier(object) = &member.object else {
            return false;
        };
        let calls = self.calls();
        let scoping = &self.facts.scoping;
        let Some(parameter) = scoping.get_reference(object.reference_id()).symbol_id() else {
            return false;
        };
        if calls.tracked(parameter) != Some(Tracked::Props) || !calls.solid_jsx() {
            return false;
        }
        let scope = scoping.symbol_scope_id(parameter);
        if !scoping.scope_flags(scope).is_function() {
            return false;
        }
        let Some(id) = calls.function(scoping.get_node_id(scope)) else {
            return false;
        };
        let key = member.property.name.as_str();
        if matches!(key, "children" | "ref") || self.props_forwarded(id, key).is_empty() {
            return false;
        }
        // Rendered only by this module's tags: no escape, every site a tag. Once per component
        // (a component may hold many sinks: review of P, B1).
        let sites = calls.sites(id);
        let cached = self.shared.written.tags_only.borrow().get(&id).copied();
        let tags_only = cached.unwrap_or_else(|| {
            let tags_only = calls.get(id).escape.is_none()
                && !sites.is_empty()
                && sites.iter().all(|site| {
                    solid_kernel::work::tick();
                    site.kind == SiteKind::Callback(Role::Render)
                });
            self.shared
                .written
                .tags_only
                .borrow_mut()
                .insert(id, tags_only);
            tags_only
        });
        if !tags_only {
            return false;
        }
        let found = self.shared.written.sites.get_or_init(|| {
            let mut walk = SiteWalk {
                cx: self,
                calls,
                sites: Sites::default(),
            };
            walk.visit_program(&self.module.program);
            walk.sites
        });
        let Some(&(tags, hidden)) = found.tags.get(&id) else {
            return false;
        };
        let Some(&(given, closed)) = found.given.get(&(id, CompactStr::from(key))) else {
            return false;
        };
        !hidden && tags == sites.len() && given == tags && closed
    }
}

/// Through parentheses and TypeScript's wrappers, which do not run.
fn strip<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
    let mut current = expression;
    loop {
        current = match current {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return current,
        };
    }
}

/// The module's component tags, each attribute's value judged once.
struct SiteWalk<'w, 'c, 'a> {
    cx: &'w CheckCx<'c, 'a>,
    calls: &'w Calls,
    sites: Sites,
}

impl SiteWalk<'_, '_, '_> {
    fn tag(&mut self, opening: &JSXOpeningElement<'_>) {
        let JSXElementName::IdentifierReference(tag) = &opening.name else {
            return;
        };
        let scoping = &self.cx.facts.scoping;
        let Some(id) = scoping
            .get_reference(tag.reference_id())
            .symbol_id()
            .and_then(|symbol| self.calls.bound(symbol))
        else {
            return;
        };
        let (tags, hidden) = self.sites.tags.entry(id).or_default();
        *tags += 1;
        let mut site: FxHashMap<CompactStr, bool> = FxHashMap::default();
        for item in &opening.attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = item else {
                *hidden = true;
                continue;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                *hidden = true;
                continue;
            };
            let key = name.name.as_str();
            if key == "__proto__" {
                *hidden = true;
                continue;
            }
            let closed = match &attribute.value {
                None | Some(JSXAttributeValue::StringLiteral(_)) => true,
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    container.expression.as_expression().is_some_and(|value| {
                        let closed = self.cx.module_closed();
                        matches!(
                            solid_semantic::written::written_where(
                                self.cx.values(),
                                self.calls,
                                scoping,
                                value,
                                &mut |leaf| closed.holds(scoping, leaf),
                            ),
                            Written::Constant
                        )
                    })
                }
                Some(_) => false,
            };
            let entry = site.entry(CompactStr::from(key)).or_insert(true);
            *entry &= closed;
        }
        for (key, closed) in site {
            let (given, all) = self.sites.given.entry((id, key)).or_insert((0, true));
            *given += 1;
            *all &= closed;
        }
    }
}

impl<'a> Visit<'a> for SiteWalk<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_opening_element(&mut self, opening: &JSXOpeningElement<'a>) {
        self.tag(opening);
        walk::walk_jsx_opening_element(self, opening);
    }
}
