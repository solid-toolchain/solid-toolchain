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
//!   ([`CheckCx::props_only_forward`] for that key: every use of the parameter a whole JSX
//!   value read, no write, method call, alias, argument or `arguments`), where Solid compiles the
//!   module's JSX, the component escapes nowhere (not exported, not a value, not
//!   `<Dynamic>`, not `lazy`, not a `<For>` child) and every one of its sites is a tag of this
//!   module (no direct call), and every tag gives `key` (not `children` or `ref`) with no spread
//!   and no namespaced or `__proto__` attribute, each value a string, a bare attribute
//!   (`true`), or an expression the text fact calls constant with the closed bindings above
//!   and (M9) forwarded props of other components, closed in turn: `<Html content={props.body}
//!   />` in a `Card` that only forwards ([`CheckCx::props_only_forward`]: every use of its
//!   parameter a whole JSX value read) and whose every tag gives `body` a closed value. The
//!   least fixpoint, asked once per component and key: a prop that rests on itself is not
//!   closed, nor one more than [`MAX_FORWARDS`] components away. The props object then reads
//!   at `key` only what those tags write. A `mergeProps` default is another use of the
//!   parameter, so it is not followed.
//!
//! # An opaque module (#316)
//!
//! [`CheckCx::read_from_global`] checks that the module's only opacity is from inert literal
//! evals ([`CheckCx::evals_inert`]). It then asks whether the value is
//! read from a global (`solid_semantic::written::global_read`) in a function the module
//! exports itself ([`CheckCx::runs_in_export`]). The eval check walks the module and parses
//! the literals once, on the first qualifying global read.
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
use oxc_span::GetSpan;
use oxc_str::CompactStr;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_semantic::calls::{Calls, FnId, Role, SiteKind, Tracked};
use solid_semantic::module_closed::ModuleClosed;
use solid_semantic::written::Written;

use crate::CheckCx;

mod eval;

#[derive(Default)]
pub(crate) struct Cells {
    answers: RefCell<FxHashMap<NodeId, Written>>,
    closed: OnceCell<ModuleClosed>,
    eval_only_inert: OnceCell<bool>,
    sites: OnceCell<Sites>,
    /// By component: it escapes nowhere and every site is a tag (one pass over its sites).
    tags_only: RefCell<FxHashMap<FnId, bool>>,
    /// By component and key: whether the forwarded prop is closed (`None` while asked: a
    /// prop that rests on itself is not).
    forwarded: RefCell<FxHashMap<(FnId, CompactStr), Option<bool>>>,
}

/// What the module's component tags pass, by component.
#[derive(Default)]
struct Sites {
    /// The tags of each component, and whether one hides its keys (a spread, a namespaced or
    /// `__proto__` attribute).
    tags: FxHashMap<FnId, (usize, bool)>,
    /// By component and key: how many tags give the key, whether every value given there is a
    /// module-closed literal, and the forwarded props (another component's, M9) those values
    /// rest on.
    given: FxHashMap<(FnId, CompactStr), Given>,
}

#[derive(Default)]
struct Given {
    tags: usize,
    closed: bool,
    rests_on: Vec<(FnId, CompactStr)>,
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

    /// Whether an exported function runs a global read in a module made opaque only by inert
    /// evals ([`Self::evals_inert`]: none declares, assigns, names a module binding or can
    /// certainly throw, so none stops the export from running; see "An opaque module").
    pub fn read_from_global(&self, expression: &Expression<'_>) -> bool {
        self.values().opaque()
            && solid_semantic::written::global_read(&self.facts.scoping, expression).is_some()
            && self.runs_in_export(expression.span())
            && self.evals_inert()
    }

    /// Whether the module's only opacity is literal evals whose code declares no binding,
    /// assigns no name, names none of the module's bindings and cannot certainly throw where
    /// the same code in place would be proven to (`eval::eval_only_inert`): no string touches a
    /// binding of the module, strict or sloppy, `const` or lowered to `var`, nor stops code that
    /// would run. Found once (a walk of the module, each literal parsed twice).
    pub(crate) fn evals_inert(&self) -> bool {
        *self.shared.written.eval_only_inert.get_or_init(|| {
            let names = self.facts.scoping.symbol_names().collect();
            eval::eval_only_inert(&self.module.program, &names)
        })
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
        self.forwarded_leaf(leaf)
            .is_some_and(|(id, key)| self.forwarded_key(id, key, 0))
    }

    /// The component and key of `leaf` when it is `props.key` of a component that only
    /// forwards the key and is rendered only by this module's tags (see the module
    /// documentation); what its tags give is not asked.
    fn forwarded_leaf(&self, leaf: &Expression<'_>) -> Option<(FnId, CompactStr)> {
        let Expression::StaticMemberExpression(member) = strip(leaf) else {
            return None;
        };
        if member.optional {
            return None;
        }
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        let calls = self.calls();
        let scoping = &self.facts.scoping;
        let parameter = scoping.get_reference(object.reference_id()).symbol_id()?;
        if calls.tracked(parameter) != Some(Tracked::Props) || !calls.solid_jsx() {
            return None;
        }
        let scope = scoping.symbol_scope_id(parameter);
        if !scoping.scope_flags(scope).is_function() {
            return None;
        }
        let id = calls.function(scoping.get_node_id(scope))?;
        let key = member.property.name.as_str();
        if matches!(key, "children" | "ref") || !self.props_only_forward(id, key) {
            return None;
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
        tags_only.then(|| (id, CompactStr::from(key)))
    }

    /// Whether every tag of component `id` gives `key` as a module-closed literal, or as a
    /// forwarded prop of another component that is one in turn (M9: the least fixpoint; a prop
    /// that rests on itself is not), asked once per component and key. At most
    /// [`MAX_FORWARDS`] components deep (a deeper chain is not followed: reported).
    fn forwarded_key(&self, id: FnId, key: CompactStr, depth: usize) -> bool {
        solid_kernel::work::tick();
        let at = (id, key);
        if let Some(known) = self.shared.written.forwarded.borrow().get(&at) {
            return known.unwrap_or(false);
        }
        if depth > MAX_FORWARDS {
            return false;
        }
        self.shared
            .written
            .forwarded
            .borrow_mut()
            .insert(at.clone(), None);
        let found = self.shared.written.sites.get_or_init(|| {
            let mut walk = SiteWalk {
                cx: self,
                calls: self.calls(),
                sites: Sites::default(),
            };
            walk.visit_program(&self.module.program);
            walk.sites
        });
        let sites = self.calls().sites(id).len();
        let closed = found.tags.get(&id).is_some_and(|&(tags, hidden)| {
            found.given.get(&at).is_some_and(|given| {
                !hidden
                    && tags == sites
                    && given.tags == tags
                    && given.closed
                    && given
                        .rests_on
                        .iter()
                        .all(|(other, key)| self.forwarded_key(*other, key.clone(), depth + 1))
            })
        });
        self.shared
            .written
            .forwarded
            .borrow_mut()
            .insert(at, Some(closed));
        closed
    }
}

/// The longest chain of forwarding components followed (M9).
const MAX_FORWARDS: usize = 32;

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
        let mut site: FxHashMap<CompactStr, (bool, Vec<(FnId, CompactStr)>)> = FxHashMap::default();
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
            let mut rests_on = Vec::new();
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
                                &mut |leaf| {
                                    if closed.holds(scoping, leaf) {
                                        return true;
                                    }
                                    // Another component's forwarded prop (M9): closed when
                                    // its own tags give closed values, asked after the walk.
                                    self.cx
                                        .forwarded_leaf(leaf)
                                        .map(|other| rests_on.push(other))
                                        .is_some()
                                },
                            ),
                            Written::Constant
                        )
                    })
                }
                Some(_) => false,
            };
            let entry = site
                .entry(CompactStr::from(key))
                .or_insert((true, Vec::new()));
            entry.0 &= closed;
            entry.1.extend(rests_on);
        }
        for (key, (closed, rests_on)) in site {
            let given = self.sites.given.entry((id, key)).or_insert(Given {
                closed: true,
                ..Given::default()
            });
            given.tags += 1;
            given.closed &= closed;
            given.rests_on.extend(rests_on);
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
