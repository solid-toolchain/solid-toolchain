//! Solid 2.0.4's defaults: for each of Solid's primitives and components, the options and props
//! whose default a value can restate, and that value ([`SolidPrimitive::defaults`],
//! [`SolidComponent::default_of`]). A rule that says "this restates the default" reads them here,
//! never from its own list.
//!
//! # The question
//!
//! "Does passing this option (or prop) this value do exactly what leaving it out does, in every
//! build of Solid 2.0.4?" An entry is listed only when the runtime reads the option in a way that
//! cannot tell the value from its absence, in each of `@solidjs/signals`' `prod`, `dev` and
//! `observe` builds and `solid-js`' client (`solid.js`, `solid.dev.js`, `solid.observe.js`) and
//! server (`server.js`, `server.dev.js`, `server.observe.js`) builds:
//!
//! | Primitive | Options argument | Option | Default | How every build reads it |
//! | --- | --- | --- | --- | --- |
//! | `createSignal`, `createOptimistic` | 1 | `ownedWrite` | `false` | truthiness: `signal()` and `computed()`'s `options?.ownedWrite ? CONFIG_OWNED_WRITE : 0`; the server's never reads it |
//! | `createMemo` | 1 | `lazy` | `false` | truthiness: `computed()` (`!context \|\| options?.lazy`, `options?.lazy ? REACTIVE_LAZY`), `setupComputedNode()` (`!options?.lazy`); the server's `createMemo`/`createSyncMemo` (`!options?.lazy`) |
//! | `createMemo` | 1 | `sync` | `false` | truthiness: `computed()` (`options?.sync ? CONFIG_SYNC`); the server's `if (options?.sync)` |
//! | `createMemo` | 1 | `transparent` | `false` | `options?.transparent ?? false` (`computed()`, the server's `createOwner`); the hydrating client's `options?.transparent \|\|` |
//! | `createEffect`, `createRenderEffect` | 2 | `defer` | `false` | truthiness: `effect()`'s `options?.defer ? applyStaged(node) : …`; the server's `!options?.defer` |
//! | `createEffect`, `createRenderEffect` | 2 | `schedule` | `false` | truthiness: `effect()`'s `… \|\| options?.schedule ? enqueue : run`; the server's never reads it |
//! | `createEffect`, `createRenderEffect` | 2 | `sync` | `false` | truthiness: `createEffectNode()` (`options?.sync ? CONFIG_SYNC`); the server's never reads it |
//! | `createEffect`, `createRenderEffect` | 2 | `transparent` | `false` | as `createMemo`'s; the hydrating client's `hydratedEffect` `options?.transparent \|\|` |
//! | `mapArray` | 2 | `keyed` | `true` | `typeof keyed === "function"`, `keyed === false`, `keyed !== false` (client `mapArray`, the server's `mapArray`): `true` and absent take the same branches |
//!
//! | Component | Prop | Default | How every build reads it |
//! | --- | --- | --- | --- |
//! | `For` | `keyed` | `true` | copied into `mapArray`'s options (`keyed: props.keyed`), read as above |
//! | `Show` | `keyed` | `false` | `const keyed = props.keyed`, for its truth only (client and server); but the compiler's `lowerShow` reads its presence ([`Restates::UnlessLowered`]) |
//!
//! Every reader above reads the options object through `options?.`, a `!= null` guard, or a
//! default parameter (`options = {}`), and copies it only by spreading it (`{ user: true,
//! ...options }`), so an options object whose only option restates its default is the same as
//! no options argument. The one option read by presence (`"loadingValue" in options`) is not
//! listed: `loadingValue: undefined` is a real first value. `Match`'s props are not listed
//! (`Match` returns its props: whatever holds the value may test `keyed`'s presence), nor any
//! option whose default is `undefined` (`equals: undefined` restates `isEqual`, but a value
//! of `undefined` is rarely written to restate anything, and a spread before it would make it
//! override a value).
//!
//! # Who else can tell
//!
//! The table says how Solid reads an option. Two more things can tell a value from its
//! absence, and [`restated`] (options) and the props facts (`ComponentProps::sole`) refuse
//! both:
//!
//! - **The object's other properties.** A getter or setter runs with the options object as
//!   `this` (`createEffect` spreads its options, the others read them by name: `get defer() {
//!   return Object.hasOwn(this, "schedule") }`), and so does a function Solid calls on the
//!   object (the server's `mapArray` and `Repeat` call `options.fallback()`). So every other
//!   property must be one whose value can observe no receiver ([`Observes`]): written
//!   `key: value` with a literal, a template or an arrow function (which has no `this` of its
//!   own). A spread, a `__proto__` entry, a key whose name is not known or a second definition
//!   of the option refuse too. An options object written anywhere but in the call (a name, a
//!   conditional, an assertion) is not read at all.
//! - **`Object.prototype`.** An options object without the option, a props object without the
//!   prop and the `{}` a server build defaults its options to all inherit from it: a `keyed`
//!   or `lazy` defined there is what the runtime reads once the own one is gone. Like every
//!   fact here ([`crate::calls`], [`crate::values`]), the table rests on the realm's built-ins
//!   being intact, which no module can prove of its program. A checker declines where the
//!   module itself may write `Object.prototype` ([`crate::intrinsics::Builtin::ObjectProto`]).
//!
//! The values are booleans written as one of [`literal`]'s forms: what TypeScript 7.0.2 gives
//! the literal type of the default (`keyed?: true`, `defer?: boolean`) and what reads, calls and
//! writes nothing. Any other value restates a default only on the caller's proof
//! ([`restated`]'s `folds`): the constants fold it to the default, and evaluating it runs no user
//! code and completes (the effects oracle, [`crate::effects`]), so removing it removes nothing
//! that runs.
//!
//! The other properties' test ([`Observes::Receiver`]) is not an effects question, and the
//! effects oracle does not replace it: every other property is evaluated whether or not the
//! option is there, before Solid sees the object, and nothing it runs can reach the object
//! being built. What can tell is the value it leaves: a function with a `this` of its own that
//! Solid calls on the object. Evaluating a binding that holds one (`fallback: fb`) runs no code,
//! so an answer of "pure" would keep a report the server's `mapArray` disproves; and a template
//! whose substitution runs `toString` leaves a string, which no call can be made on.
//!
//! The table is held to Solid 2.0.4 by `solid_equiv/tests/no_restated_default_options.rs`: each
//! entry restated and left out, run in the DOM, SSR and hydration (the client hydrating its
//! server's HTML), behave the same, and the options read by presence or not listed differ.

use oxc_ast::ast::{Expression, ObjectExpression, ObjectPropertyKind, UnaryOperator};
use rustc_hash::FxHashMap;

use crate::calls::{SolidComponent, SolidPrimitive};
use crate::values::{Incomplete, KeyKind, KeyName, Keys, Unkeyed};

/// What a restated default does to the build, beyond the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restates {
    /// Nothing: the runtime is all that reads it.
    Always,
    /// `lowerShow` reads the prop's presence: a `<Show>` with it stays a component, without it
    /// the compiler may rewrite it into the ternary it renders (`ShowFacts::lowered_without`),
    /// which changes the output. The default is restated only where the lowering's verdict is
    /// the same without it.
    UnlessLowered,
}

/// One option's (or prop's) default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Default {
    pub name: &'static str,
    pub value: bool,
    pub restates: Restates,
}

const fn option(name: &'static str, value: bool) -> Default {
    Default {
        name,
        value,
        restates: Restates::Always,
    }
}

const SIGNAL: &[Default] = &[option("ownedWrite", false)];
const MEMO: &[Default] = &[
    option("lazy", false),
    option("sync", false),
    option("transparent", false),
];
const EFFECT: &[Default] = &[
    option("defer", false),
    option("schedule", false),
    option("sync", false),
    option("transparent", false),
];
const MAP_ARRAY: &[Default] = &[option("keyed", true)];
const FOR: &[Default] = &[option("keyed", true)];
const SHOW: &[Default] = &[Default {
    name: "keyed",
    value: false,
    restates: Restates::UnlessLowered,
}];

/// A primitive's options argument and the defaults it restates ([`SolidPrimitive::defaults`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// The options argument's index.
    pub argument: usize,
    pub defaults: &'static [Default],
}

impl Options {
    /// The default of `name`.
    pub fn of(self, name: &str) -> Option<Default> {
        self.defaults
            .iter()
            .find(|default| default.name == name)
            .copied()
    }
}

impl SolidPrimitive {
    /// Its options argument and the options whose default a value restates (the module
    /// documentation's table); `None` for a primitive with none listed.
    pub fn defaults(self) -> Option<Options> {
        use SolidPrimitive::*;
        let (argument, defaults) = match self {
            CreateSignal | CreateOptimistic => (1, SIGNAL),
            CreateMemo => (1, MEMO),
            CreateEffect | CreateRenderEffect => (2, EFFECT),
            MapArray => (2, MAP_ARRAY),
            _ => return None,
        };
        Some(Options { argument, defaults })
    }
}

impl SolidComponent {
    /// The default of its prop `name` (the module documentation's table); `None` for a prop
    /// with none listed.
    pub fn default_of(self, name: &str) -> Option<Default> {
        let defaults = match self {
            SolidComponent::For => FOR,
            SolidComponent::Show => SHOW,
            _ => return None,
        };
        defaults
            .iter()
            .find(|default| default.name == name)
            .copied()
    }
}

/// Every option and prop name the table lists: a cheap first test before any fact is asked.
pub const NAMES: [&str; 7] = [
    "ownedWrite",
    "lazy",
    "sync",
    "transparent",
    "defer",
    "schedule",
    "keyed",
];

/// The boolean `expression` is written as, when it is one of the forms TypeScript 7.0.2 gives
/// that boolean's literal type and that reads, calls and writes nothing: a boolean literal,
/// that literal `as const`, or `!0`/`!1`, in any parentheses. Nothing wider: an assertion to
/// another type (`true as boolean`), `satisfies`, a postfix `!`, `??`, `&&`/`||`, other unary
/// operators, a comparison, a conditional or a template each have a TypeScript diagnostic of
/// their own on some value or operand (TS2769, TS1360, TS2304, TS2869, TS2871-TS2873:
/// rev-facts-pr28 B2, sol-facts-pr28 #1), or widen the type.
pub fn literal(expression: &Expression<'_>) -> Option<bool> {
    match expression.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::TSAsExpression(assertion)
            if assertion.type_annotation.is_const_type_reference() =>
        {
            match assertion.expression.without_parentheses() {
                Expression::BooleanLiteral(literal) => Some(literal.value),
                _ => None,
            }
        }
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::LogicalNot => {
            match unary.argument.without_parentheses() {
                Expression::NumericLiteral(number) => match number.raw.as_deref() {
                    Some("0") => Some(true),
                    Some("1") => Some(false),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// One restated option of an options object ([`restated`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restated {
    /// The property's index in the object literal.
    pub property: usize,
    pub default: Default,
    pub written: Written,
}

/// How a restated value is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// One of [`literal`]'s forms: TypeScript accepts it wherever it restates the default.
    Literal,
    /// Another form the caller proved (`folds`): what TypeScript says of it is not known.
    Folded,
}

/// Why no option of an options object is proven to equal its absence ([`restated`]): what
/// could tell the difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observes {
    /// The object may have keys its literal does not list (a spread, a `__proto__` entry): a
    /// second writer of the option, or a prototype that supplies it.
    Incomplete(Incomplete),
    /// A key whose name is not known: it may be the option's.
    Unkeyed(Unkeyed),
    /// A getter or a setter beside the option: it runs with the options object as `this`.
    Accessor,
    /// A property whose value may be a function with a `this` of its own (a method, a
    /// shorthand, anything but a literal, a template or an arrow function): Solid may call it
    /// on the options object.
    Receiver,
}

/// The options of `object`, an options object literal written as the options argument of a
/// primitive's call, whose value restates the default and whose removal nothing can observe
/// (the module documentation, "Who else can tell"), in source order; `keys` is the object's
/// ([`crate::values::keys`]). `Err` with the first reason when the object's other properties
/// may observe it. An option is listed when it is defined once, as `name: value` (not
/// computed, not a shorthand), with the default written as one of [`literal`]'s forms
/// ([`Written::Literal`]), or as a value `folds(value, default)` proves is that boolean,
/// evaluated with no user code run ([`Written::Folded`]: asked only of a listed option's
/// value that is not a literal form, once each, and only while no earlier property refused;
/// such a value is a primitive, so it observes no receiver either). One pass over the
/// properties and one hash lookup per key.
pub fn restated(
    object: &ObjectExpression<'_>,
    options: Options,
    keys: &Keys,
    mut folds: impl FnMut(&Expression<'_>, bool) -> bool,
) -> Result<Vec<Restated>, Observes> {
    if let Some(incomplete) = keys.incomplete {
        return Err(Observes::Incomplete(incomplete));
    }
    // Without a spread or `__proto__`, every property defines one key: the same index.
    debug_assert_eq!(keys.list.len(), object.properties.len());
    let mut defined: FxHashMap<&str, u32> = FxHashMap::default();
    let mut candidates = Vec::new();
    for (index, (key, property)) in keys.list.iter().zip(&object.properties).enumerate() {
        solid_kernel::work::tick();
        let name = match &key.name {
            KeyName::Known(name) => name.as_str(),
            KeyName::Unknown(why) => return Err(Observes::Unkeyed(*why)),
        };
        *defined.entry(name).or_default() += 1;
        let value = match (key.kind, property) {
            (KeyKind::Getter | KeyKind::Setter, _) => return Err(Observes::Accessor),
            (KeyKind::Value, ObjectPropertyKind::ObjectProperty(property)) => &property.value,
            _ => return Err(Observes::Receiver),
        };
        let restates = (!key.computed)
            .then(|| options.of(name))
            .flatten()
            .and_then(|default| match literal(value) {
                Some(stated) => (stated == default.value).then_some((default, Written::Literal)),
                None => folds(value, default.value).then_some((default, Written::Folded)),
            });
        match restates {
            Some((default, written)) => candidates.push((name, index, default, written)),
            None if receiver_blind(value) => {}
            None => return Err(Observes::Receiver),
        }
    }
    Ok(candidates
        .into_iter()
        .filter(|(name, ..)| defined[name] == 1)
        .map(|(_, property, default, written)| Restated {
            property,
            default,
            written,
        })
        .collect())
}

/// Whether `value` can be nothing that reads a `this` it is called on: a literal, a template
/// (always a string) or an arrow function (its `this` is the enclosing code's), under any
/// parentheses and type syntax.
fn receiver_blind(value: &Expression<'_>) -> bool {
    match value.get_inner_expression() {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::ArrowFunctionExpression(_) => true,
        // `!0`, `-1`, `void 0`: a primitive whatever the operand.
        Expression::UnaryExpression(unary) => unary.operator != UnaryOperator::Delete,
        _ => false,
    }
}
