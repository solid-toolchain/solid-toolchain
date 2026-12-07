//! Cancellers F4 leaves to the premise (#274): [`reaches_canceller`].
//!
//! F4 (`crate::intrinsics`) answers whether the module may replace or cancel a timer, or reach
//! the global object or code in a string (`Intrinsics::intact(Builtin::Timer)`): a timer given
//! a string, a `javascript:` URL, an inline handler, a canceller named anywhere. Where it leaves
//! a value to the premise but the route may still reach a canceller, the global object or code,
//! this scan declines the whole module, so that fact F1-Q (`crate::executes::Entry::Timer`)
//! never claims a callback the module may clear runs:
//!
//! - a computed member read whose key the module does not spell
//!   (`document["default" + "View"]["clear" + "Timeout"](i)`, `f["constr" + "uctor"]`, a loop
//!   counter's `x[i]`), on anything but a proven store's proxy (a member of its seed: fact
//!   Starvation's `ANY_NAME`);
//! - a computed key of an object or a pattern (`const { [k]: w } = document`,
//!   `{ [Symbol.iterator]() {} }`);
//! - `Reflect`, unshadowed (`Reflect.get(document, k)`);
//! - the global `close`, unshadowed (an ambient declaration does not count), read at all (`close()`: a worker's discards every task it
//!   queued, a window's closes it, and jsdom's stops its timers; `self.close` and
//!   `window.close` are F4's, which reads the global object as opaque);
//! - a member named like an enumerator: `values`, `entries`, `getOwnPropertyDescriptor(s)`
//!   (`Object.values(document)[0]` is `location`, whose `assign` may navigate to a
//!   `javascript:` URL; a descriptor's getter the global object).
//!
//! Silencing only. Cost: one walk of the program, constant work per node.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use crate::calls::{Calls, Tracked};

/// Members that hand out an object's values or descriptors, where F4 leaves what they yield
/// to the premise.
const ENUMERATORS: [&str; 4] = [
    "values",
    "entries",
    "getOwnPropertyDescriptor",
    "getOwnPropertyDescriptors",
];

/// Whether `program` may reach a canceller, the global object or code where F4 leaves the
/// value to the premise ([module documentation](self)).
pub fn reaches_canceller(program: &Program<'_>, scoping: &Scoping, calls: &Calls) -> bool {
    let stores: FxHashSet<SymbolId> = calls
        .primitive_calls()
        .filter(|(_, call)| call.proven && !call.spread)
        .filter_map(|(_, call)| call.getter.or(call.result))
        .filter(|symbol| calls.tracked(*symbol) == Some(Tracked::Store))
        .collect();
    let mut scan = Scan {
        scoping,
        stores: &stores,
        reaches: false,
    };
    scan.visit_program(program);
    scan.reaches
}

struct Scan<'s> {
    scoping: &'s Scoping,
    stores: &'s FxHashSet<SymbolId>,
    reaches: bool,
}

/// Whether the module spells a computed key: a string or number literal, or a template with
/// no substitution.
fn spelled(key: &Expression<'_>) -> bool {
    match key.without_parentheses() {
        Expression::StringLiteral(_) | Expression::NumericLiteral(_) => true,
        Expression::TemplateLiteral(key) => key.expressions.is_empty(),
        _ => false,
    }
}

impl Scan<'_> {
    /// The binding a bare identifier reads.
    fn symbol(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = expression else {
            return None;
        };
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        // Unshadowed, or bound only by an ambient declaration (`declare function close():
        // void;`), which TypeScript erases: the read is the global's.
        if (identifier.name == "Reflect" || identifier.name == "close")
            && identifier.reference_id.get().is_some_and(|reference| {
                self.scoping
                    .get_reference(reference)
                    .symbol_id()
                    .is_none_or(|symbol| self.scoping.symbol_flags(symbol).is_ambient())
            })
        {
            self.reaches = true;
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if ENUMERATORS.contains(&member.property.name.as_str()) {
            self.reaches = true;
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        let store = self
            .symbol(&member.object)
            .is_some_and(|symbol| self.stores.contains(&symbol));
        if !spelled(&member.expression) && !store {
            self.reaches = true;
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        let spelled = match key {
            PropertyKey::StaticIdentifier(_)
            | PropertyKey::StaticStringLiteral(_)
            | PropertyKey::StringLiteral(_)
            | PropertyKey::PrivateIdentifier(_)
            | PropertyKey::NumericLiteral(_) => true,
            PropertyKey::TemplateLiteral(template) => template.expressions.is_empty(),
            _ => false,
        };
        if !spelled {
            self.reaches = true;
        }
        walk::walk_property_key(self, key);
    }
}
