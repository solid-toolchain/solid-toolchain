//! Constants, folded once (FACTS.md fact C): what an expression's value is at compile time, as
//! JavaScript computes it. One walk of the module translates every `const` initializer into a
//! small owned form (the foldable shapes only: the facts keep no reference into the tree), and
//! one fold answers each `const` once, by symbol, failures included; a question about an
//! expression folds that expression over those answers and keeps the answer of each of its
//! nodes, by node.
//! Computed on demand (no `Needs` flag: the JSX transform does not read it; `solid_check`'s
//! `CheckCx::values` builds it for the first rule that asks).
//!
//! An answer ([`Value`]) is one of:
//!
//! - [`Value::Known`]: whenever the expression produces a value, it is this one;
//! - [`Value::OneOf`]: whenever it produces a value, it is one of these (two to
//!   [`MAX_ONE_OF`], none the same: `c ? "a" : "b"` with `c` not known);
//! - [`Value::Dynamic`]: not known at compile time, with the kind of code it comes from
//!   ([`Source`]: a parameter, a call, a member read...). It says where the value comes from,
//!   not that it varies: `const x = f()` may well always be `1`;
//! - [`Value::Unknown`]: the facts do not say (the module is opaque, a read may run before its
//!   binding is initialized, a value too large to keep, an operation not folded exactly).
//!
//! A rule that needs a value is silent on anything but `Known` (or `OneOf`, when every member
//! decides it the same way).
//!
//! # The confident core
//!
//! `Known` and `OneOf` are exact: the value JavaScript computes, with its coercions, in a realm
//! whose built-ins are intact (code that replaces `Object.prototype` or `Number.prototype`
//! members is out of scope; the global `undefined`, `NaN` and `Infinity` are not writable).
//! What folds:
//!
//! - **The module is an ES module** with no `eval` (any reference of that name: a direct eval may
//!   reach any binding) and strict code (a module always is; a classic script, which shares its
//!   top-level bindings with every other script of the realm, never is). Otherwise the module
//!   is **opaque** ([`Values::opaque`]) and every answer is `Unknown`. A file with no `import`
//!   and no `export` may be a classic script ([`crate::script::is_script`]): opaque, even when
//!   only a top-level `await` or `import.meta` makes it a module (conservative), unless Solid's
//!   JSX transform compiles it into one ([`crate::script::compiled_module`]: a native element,
//!   no `with`, no function a sloppy block also binds in its function, nothing the script grammar
//!   reads apart from the module grammar). A module
//!   nested deeper than [`MAX_DEPTH`] is opaque too: the walk stops descending there, so it
//!   cannot overflow the stack of a small thread where the parser did not.
//! - **Primitives**: `undefined`, `null`, booleans, numbers and strings (a string holding a lone
//!   surrogate, which no Rust string holds, is `Unknown`; a `BigInt` is `Unknown`). Literals,
//!   template literals (their cooked text), and the global `undefined`, `NaN` and `Infinity`
//!   when no binding of the module shadows them. A string literal longer than [`MAX_TEXT`]
//!   bytes, like a longer computed string, is `Unknown`. (The parser accepts a few escapes
//!   strict code rejects, such as `"\8"`, and the facts fold them: such a module never runs.)
//! - **Operators on primitives**, with JavaScript's coercions: unary `!`, `-`, `+`, `~`,
//!   `typeof`, `void`; binary `+` (string concatenation when either side is a string, number
//!   formatting as `Number::toString`), `-`, `*`, `/`, `%`, `**` (`x ** 0` is `1` and a `NaN`
//!   operand gives `NaN`, whatever the other side; otherwise only when both sides are integers
//!   and every step of the product is an exact integer: `Math.pow` is not correctly rounded and
//!   engines differ), the bitwise and shift operators, `==`, `!=`, `===`, `!==`,
//!   `<`, `>`, `<=`, `>=` (strings by UTF-16 code units; a string's number as `StringToNumber`
//!   reads it); `&&`, `||`, `??` and `?:` (the side the known operand selects; both sides when
//!   it is not known: `OneOf`); the comma operator (its last operand); `x = v` (`v`); a string's
//!   `.length` (UTF-16 code units). An operation whose result is a boolean whatever its
//!   operands (`!x`, a comparison, `in`, `instanceof`, `delete`) is `OneOf(false, true)` when it
//!   is not known.
//! - **Arrays of known items** (FACTS2 P): an array literal written in place, at most
//!   [`MAX_ITEMS`] elements, every element a primitive the facts know (a hole is `undefined`;
//!   no spread), is [`Const::Array`] (one per combination of its elements' candidates, at most
//!   [`MAX_ONE_OF`]). On it, with the realm's built-ins: `.join(separator)` (`,` by default;
//!   `null` and `undefined` items print nothing), `.filter(Boolean)` (the unshadowed global:
//!   its truthy items), `.length`, and its conversion to a primitive (`Array.prototype.toString`,
//!   its `join(",")`) wherever an operator, a template or `String` converts it. An array read
//!   through a binding is an object the facts know nothing else about (another module, a method
//!   or an alias may have changed its items): only one written where it is used is known.
//! - **`String(value)`** of the unshadowed global (`""` with no argument) and **`.trim()`** of a
//!   string (JavaScript's white space and line terminators, [`js_space`]). Any other call, and
//!   one of these on a value it is not the built-in for (`.trim()` of a number, `.join` of an
//!   object), is `Dynamic(Source::Call)`: a call whose return the facts do not know is never "a
//!   string".
//! - **Result leaves** ([`Values::leaves`]): which operands of `&&`, `||`, `??`, `?:` and the
//!   comma operator can be the result, with the kinds of values each can be it as
//!   ([`Admits`]), when a side is not known.
//! - **Objects** are not values the facts hold (`Dynamic(Source::Object)`), but the facts know
//!   an object literal, an array literal, a function, a class or a regular expression is an
//!   object: truthy, `typeof` `"object"` or `"function"`, never `===` a primitive, never
//!   nullish. An operation that would convert one to a primitive (`{} + ""`, a template
//!   substitution, `{} == 1`) calls user-visible methods: `Dynamic(Source::Object)`.
//! - **Type syntax is transparent**: `x as T`, `x as const`, `<T>x`, `x!`, `x satisfies T`,
//!   `f<T>`, parentheses.
//! - **`const` bindings** ([`Values::binding`]): a `const` (not `using`, not `declare`) bound to a
//!   plain identifier with an initializer, declared once, never written, outside any TypeScript
//!   namespace (whose members are properties of an object other code may write): its
//!   initializer's answer, folded once. A read of such a binding either throws (its temporal
//!   dead zone) or sees exactly that value, so a read answers it, with one exception: a read
//!   that runs before the declaration in its own function is `Unknown` (it can only throw):
//!   written before the declarator ends with no function or arrow between them (`const a = a`,
//!   `use(x); const x = 1`), or reading a `const` declared directly in a `switch` case (a jump
//!   to a later case skips its initialization). A read inside a function or arrow may run
//!   before or after the declaration; when it produces a value it is the folded one.
//! - **Imports** are `Dynamic(Source::Import)`, unless an [`Outside`] answers for the import:
//!   a project host answers an exported constant from the module summaries (D8's `const`
//!   lines, [`Exported`]: an exported `const` of the exporting module whose value its own
//!   facts fold to a primitive), and a read answers it as a read of a local `const` does
//!   ([`Values::binding`]). The mode facts ([`crate::modes`]) answer Solid's `isServer` per
//!   build through it.
//! - **Globals** the module does not declare are `Dynamic(Source::Global)`, unless an
//!   [`Outside`] says what the build fixes for one ([`Global`]): absent (`typeof` gives
//!   `"undefined"`, and a read that produces a value does not exist: it throws) or an object
//!   (`typeof` gives `"object"`, truthy). The mode facts bind `window` and `document` in the
//!   client build through it.
//! - **Two member reads** an [`Outside`] may answer, with no optional link: a flag of
//!   [`META_ENV`] (`import.meta.env.SSR`, [`Outside::meta_env`]) and a member of
//!   [`NAMESPACE_MEMBERS`] of a namespace import (`web.isServer`, [`Outside::member`]): the
//!   mode facts answer them per build where the host attests it. A module that writes through
//!   `import.meta`, deletes through it, or hands out `import.meta` or `import.meta.env` (Vite's
//!   dev server gives each module an object) has its flags unanswered.
//!
//! Everything else is `Dynamic` with its [`Source`]: a `let`, a `var`, a parameter, any other
//! binding; `this`; a member read, a call, `new`, a tagged template, `await`, `yield`; JSX
//! (Solid may compile a fragment to a string); a compound assignment or an update.
//!
//! # Cost
//!
//! The module's `const`s are translated in one walk (a chain of binary or logical operators is
//! walked along its left operands; other nesting recurses, at most [`MAX_DEPTH`] deep) and
//! folded once each, iteratively: an explicit stack, with no recursion on the depth of an
//! expression or the length of an alias chain (a read of a later declaration folds it first).
//! A question about an expression translates the parts not answered yet (a part already
//! answered is read from memory, not walked), folds each translated node once, in order, and
//! keeps every node's answer by node: the branches a decided condition or operator does not
//! take are folded too (as their own answers), so asking about an expression and then about
//! its parts, or about the parts first, costs no more than asking about it once. The folds
//! stop at functions, objects and calls, so asking about every expression of the module is
//! linear in the module. Values are bounded, so each operation costs at most that bound: a
//! string longer than [`MAX_TEXT`] bytes (a literal, or computed at compile time) is
//! `Unknown`, and `OneOf` holds at most [`MAX_ONE_OF`] values, beyond which it widens to
//! `Dynamic(Source::Choice)`. A string is held in at most about 130 pieces whatever it is
//! made of (see below), so reading one (to compare it, convert it, count its `length` or hand
//! it out) costs its length, as for a string in one piece.
//!
//! Memory is linear in the module too, whatever is asked and in whatever order: a kept answer
//! (each `const`'s, each asked node's) costs bytes in proportion to its own expression's
//! nodes, never a copy of its text. A computed string longer than a few hundred bytes shares
//! the strings it is made of (`const k = big + "y"` holds a node pointing at `big`'s text and
//! at `"y"`, not 8 KiB of new text); only small pieces that meet are copied into one, a
//! hundred-odd bytes at most per operation, so a string grown one character at a time stays
//! at most about 130 pieces (a tree as deep), not one per character. Every string the facts hold is made of the
//! module's own literals and quasis, a number's or a keyword's short text, those small copies
//! and join nodes (one or two per `+` or template substitution). What is kept and the peak
//! while answering stay linear in the source: about four bytes per byte on real modules, up
//! to about four hundred on adversarial ones (`S + 1` repeated, `S` a 255-byte computed
//! string: rev4-pr39); an expression with no string at all peaks at about a hundred. An answer handed out
//! ([`Value`]) holds its text in one string, at most [`MAX_ONE_OF`] × [`MAX_TEXT`] bytes,
//! which the caller owns (the facts keep the last few they made, so asking again about the
//! same string does not copy it again).
//!
//! # Not the compiler's folding
//!
//! The JSX transform folds attribute values and children as Babel's `path.evaluate()` does
//! ([`crate::static_value`], [`crate::bindings::StaticValues`], `solid_plan::confident`): its
//! answers decide the emitted code and must match the legacy compiler's byte for byte, quirks
//! included (Babel reads `NaN` and `Infinity` without looking for a shadowing binding, and does
//! not fold `1 + true`). That is a different question (what the compiler inlines), so those
//! folders stay where they are and the render facts (`solid_plan::effective`) keep reporting
//! the compiler's own folding (`WriteValue::Folded`). The seam is the expression a write
//! leaves dynamic (`WriteValue::Dynamic { source: Some(ExprRef(node)) }`): a rule asks this
//! fact about that expression, keyed by the same node.

use std::cell::RefCell;
use std::sync::Arc;

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::{Import, Imports};
use crate::static_value::format_number;

/// The longest string, in UTF-8 bytes, the facts hold (a literal, or the result of an
/// operation); a longer one is [`Value::Unknown`].
pub const MAX_TEXT: usize = 8 * 1024;

/// The most values a [`Value::OneOf`] holds.
pub const MAX_ONE_OF: usize = 4;

/// The longest array the facts hold ([`Const::Array`]); a longer one is an object.
pub const MAX_ITEMS: usize = 64;

/// The deepest nesting the walk descends ([`crate::depth`]), in oxc AST nodes (a chain of
/// binary or logical operators counts one level, walked along its left operands): a module
/// nested deeper is opaque, so finding the facts recurses at most about this deep whatever
/// the module. Written code stays far below it (32 levels at most in the corpus).
pub const MAX_DEPTH: usize = 1_024;

/// A primitive value known at compile time. Equality is `Object.is`: `NaN` is itself, `0` and
/// `-0` differ.
#[derive(Clone, Debug)]
pub enum Const {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Arc<str>),
    /// An array of known primitives (a hole is `Undefined`), at most [`MAX_ITEMS`] long:
    /// written in place (an array literal, its `.filter(Boolean)`), never read through a
    /// binding (another module or a method may change it). Compared by its items.
    Array(Arc<[Const]>),
}

impl Const {
    /// JavaScript's `ToBoolean`.
    pub fn truthy(&self) -> bool {
        match self {
            Const::Undefined | Const::Null => false,
            Const::Bool(value) => *value,
            Const::Number(value) => *value != 0.0 && !value.is_nan(),
            Const::String(value) => !value.is_empty(),
            Const::Array(_) => true,
        }
    }

    /// `null` or `undefined`.
    pub fn nullish(&self) -> bool {
        matches!(self, Const::Undefined | Const::Null)
    }

    /// JavaScript's `typeof`.
    pub fn type_of(&self) -> &'static str {
        match self {
            Const::Undefined => "undefined",
            Const::Null => "object",
            Const::Bool(_) => "boolean",
            Const::Number(_) => "number",
            Const::String(_) => "string",
            Const::Array(_) => "object",
        }
    }

    /// JavaScript's `ToString` (`String(value)`): an array's is its items joined by `,`
    /// (`null` and `undefined` as nothing).
    pub fn to_js_string(&self) -> String {
        match self {
            Const::Undefined => "undefined".to_owned(),
            Const::Null => "null".to_owned(),
            Const::Bool(value) => value.to_string(),
            Const::Number(value) => format_number(*value),
            Const::String(value) => value.to_string(),
            Const::Array(items) => items
                .iter()
                .map(|item| match item {
                    Const::Undefined | Const::Null => String::new(),
                    item => item.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// JavaScript's `===` (IsStrictlyEqual): `NaN` is not itself, `0` and `-0` are equal, and an
    /// array (a new object wherever it is written in place) equals nothing.
    pub fn strictly_equals(&self, other: &Const) -> bool {
        match (self, other) {
            (Const::Number(a), Const::Number(b)) => a == b,
            (Const::Array(_), _) | (_, Const::Array(_)) => false,
            (a, b) => a == b,
        }
    }

    /// The string, when this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Const::String(value) => Some(value),
            _ => None,
        }
    }
}

impl PartialEq for Const {
    /// SameValue: `Object.is`.
    fn eq(&self, other: &Const) -> bool {
        match (self, other) {
            (Const::Number(a), Const::Number(b)) => {
                (a.is_nan() && b.is_nan())
                    || (a == b && a.is_sign_negative() == b.is_sign_negative())
            }
            (Const::Undefined, Const::Undefined) | (Const::Null, Const::Null) => true,
            (Const::Bool(a), Const::Bool(b)) => a == b,
            (Const::String(a), Const::String(b)) => a == b,
            (Const::Array(a), Const::Array(b)) => a == b,
            _ => false,
        }
    }
}

/// Where a value not known at compile time comes from (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A function's parameter.
    Parameter,
    /// A binding whose value the facts do not follow: a `let`, a `var`, a destructured or
    /// written `const`, a class, an enum, a catch parameter.
    Binding,
    /// An import (no [`Outside`] answered for it).
    Import,
    /// A global: a name no binding of the module declares. (Inside a TypeScript `namespace`
    /// block, a bare read of a member another block of the same namespace exports is one too,
    /// though TypeScript emits a property read of the namespace object for it.)
    Global,
    /// `this`.
    This,
    /// A member read (`a.b`, `a[b]`, `a?.b`, `#x`).
    Member,
    /// A call, `new`, a tagged template, `import()`.
    Call,
    /// `await`.
    Await,
    /// `yield`.
    Yield,
    /// A compound assignment (`a += b`) or an update (`a++`).
    Assignment,
    /// An object: an object or array literal, a function, a class, a regular expression; or an
    /// operation that converts one to a primitive.
    Object,
    /// JSX.
    Jsx,
    /// More than [`MAX_ONE_OF`] values a condition the facts do not decide chooses from.
    Choice,
    /// `import.meta`, `new.target`.
    Meta,
    /// Several of the above.
    Mixed,
}

impl Source {
    fn merge(self, other: Source) -> Source {
        if self == other { self } else { Source::Mixed }
    }
}

/// An expression's value at compile time (see the module documentation).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Known(Const),
    /// Two to [`MAX_ONE_OF`] values, none the same (`Object.is`), in no promised order.
    OneOf(Box<[Const]>),
    Dynamic(Source),
    Unknown,
}

impl Value {
    /// The value, when known.
    pub fn known(&self) -> Option<&Const> {
        match self {
            Value::Known(value) => Some(value),
            _ => None,
        }
    }

    /// The values the expression may produce, when the facts know them all (`Known` or
    /// `OneOf`).
    pub fn candidates(&self) -> Option<&[Const]> {
        match self {
            Value::Known(value) => Some(std::slice::from_ref(value)),
            Value::OneOf(values) => Some(values),
            _ => None,
        }
    }

    /// Whether the value is truthy, when every candidate agrees.
    pub fn truthy(&self) -> Option<bool> {
        let candidates = self.candidates()?;
        let first = candidates.first()?.truthy();
        candidates
            .iter()
            .all(|value| value.truthy() == first)
            .then_some(first)
    }

    /// The source of a value not known at compile time.
    pub fn source(&self) -> Option<Source> {
        match self {
            Value::Dynamic(source) => Some(*source),
            _ => None,
        }
    }
}

/// Which kinds of values a result leaf ([`Values::leaves`]) can be the result as: a set of the
/// classes JavaScript's `ToBoolean` and `??` tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Admits(u16);

impl Admits {
    pub const UNDEFINED: Admits = Admits(1);
    pub const NULL: Admits = Admits(1 << 1);
    pub const FALSE: Admits = Admits(1 << 2);
    pub const TRUE: Admits = Admits(1 << 3);
    /// `0`, `-0`, `NaN`.
    pub const ZERO: Admits = Admits(1 << 4);
    /// Any other number.
    pub const NUMBER: Admits = Admits(1 << 5);
    pub const EMPTY: Admits = Admits(1 << 6);
    /// A non-empty string.
    pub const TEXT: Admits = Admits(1 << 7);
    /// An object, a function, a symbol, a `BigInt` (not told apart).
    pub const OTHER: Admits = Admits(1 << 8);
    pub const ALL: Admits = Admits((1 << 9) - 1);
    pub const NULLISH: Admits = Admits(Self::UNDEFINED.0 | Self::NULL.0);
    pub const FALSY: Admits =
        Admits(Self::NULLISH.0 | Self::FALSE.0 | Self::ZERO.0 | Self::EMPTY.0);
    pub const TRUTHY: Admits = Admits(Self::ALL.0 & !Self::FALSY.0);

    pub fn and(self, other: Admits) -> Admits {
        Admits(self.0 & other.0)
    }

    pub fn without(self, other: Admits) -> Admits {
        Admits(self.0 & !other.0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, other: Admits) -> bool {
        self.0 & other.0 == other.0
    }

    /// The class `value` is in.
    pub fn of(value: &Const) -> Admits {
        match value {
            Const::Undefined => Admits::UNDEFINED,
            Const::Null => Admits::NULL,
            Const::Bool(false) => Admits::FALSE,
            Const::Bool(true) => Admits::TRUE,
            Const::Number(value) if *value == 0.0 || value.is_nan() => Admits::ZERO,
            Const::Number(_) => Admits::NUMBER,
            Const::String(text) if text.is_empty() => Admits::EMPTY,
            Const::String(_) => Admits::TEXT,
            Const::Array(_) => Admits::OTHER,
        }
    }
}

/// An operand that can be the result of a value ([`Values::leaves`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Leaf {
    pub node: NodeId,
    pub span: oxc_span::Span,
    /// The kinds of values it is the result as (the logical operators around it select the
    /// others away).
    pub admits: Admits,
    /// Its value, its candidates narrowed to `admits`.
    pub value: Value,
}

/// The own string keys an object literal creates, property by property in source order
/// ([`Keys`]): an identifier's, a string's or a number's name as JavaScript writes the key (`1e3`
/// is `"1000"`), a computed key's when `value` (the constants' answer for the key's expression,
/// [`Values::of`]: asked only for a computed key, so an object of static keys needs no constants)
/// knows it (`ToPropertyKey` of a primitive or of an array of primitives, with the realm's
/// built-ins), else [`KeyName::Unknown`] with its reason ([`Unkeyed`]).
/// A spread copies keys the facts do not list, and `__proto__: value` (not computed, not
/// shorthand) sets the object's prototype, whose enumerable keys a `for…in` reads too: either
/// makes the list incomplete ([`Keys::incomplete`]), and `__proto__` is no key of the list.
///
/// The list is the object's **definitions**, in source order, not its enumeration: a key
/// written twice is listed twice (the object keeps the last definition's value, at the first
/// one's position), and `Object.keys` orders integer keys first (`{ z: 0, 2: 0, 1: 0 }`
/// enumerates `1, 2, z` where the list is `z, 2, 1`). A consumer that needs the last
/// definition of a name or the enumeration order derives it from the list in one pass.
/// `incomplete == None` says nothing adds keys beside the definitions; it does not say every
/// definition's name is known ([`KeyName::Unknown`]).
///
/// Not kept: linear in the object's properties, one question per computed key.
pub fn keys(
    object: &ObjectExpression<'_>,
    mut value: impl FnMut(&Expression<'_>) -> Value,
) -> Keys {
    let mut keys = Keys {
        list: Vec::with_capacity(object.properties.len()),
        incomplete: None,
    };
    for property in &object.properties {
        solid_kernel::work::tick();
        let (key, kind, span, literal) = match property {
            ObjectPropertyKind::SpreadProperty(_) => {
                keys.incomplete.get_or_insert(Incomplete::Spread);
                continue;
            }
            ObjectPropertyKind::ObjectProperty(property) => (
                &property.key,
                if property.shorthand {
                    KeyKind::Shorthand
                } else {
                    KeyKind::Value
                },
                property.span,
                if property.shorthand {
                    None
                } else {
                    literal_text(&property.value)
                },
            ),
            ObjectPropertyKind::MethodProperty(method) => (
                &method.key,
                match method.kind {
                    ObjectMethodKind::Method => KeyKind::Method,
                    ObjectMethodKind::Get => KeyKind::Getter,
                    ObjectMethodKind::Set => KeyKind::Setter,
                },
                method.span,
                None,
            ),
        };
        // The `Expression` variants are the computed keys.
        let computed = key.as_expression();
        let name = match key {
            PropertyKey::StaticIdentifier(identifier) => {
                KeyName::Known(identifier.name.as_str().to_owned())
            }
            PropertyKey::StaticStringLiteral(literal) => match literal.value.as_str() {
                Some(text) => KeyName::Known(text.to_owned()),
                None => KeyName::Unknown(Unkeyed::Surrogate),
            },
            PropertyKey::StaticNumericLiteral(number) => {
                KeyName::Known(format_number(number.value))
            }
            PropertyKey::StaticBigIntLiteral(_) => KeyName::Unknown(Unkeyed::BigInt),
            PropertyKey::PrivateIdentifier(_) => KeyName::Unknown(Unkeyed::Private),
            _ => match computed.map(&mut value).as_ref().and_then(Value::known) {
                Some(value) => KeyName::Known(value.to_js_string()),
                None => KeyName::Unknown(Unkeyed::Computed),
            },
        };
        if kind == KeyKind::Value
            && computed.is_none()
            && matches!(&name, KeyName::Known(name) if name == "__proto__")
        {
            keys.incomplete.get_or_insert(Incomplete::Proto);
            continue;
        }
        keys.list.push(Key {
            name,
            kind,
            computed: computed.is_some(),
            span: oxc_span::GetSpan::span(key),
            property: span,
            literal,
        });
    }
    keys
}

/// Where the text of a value written as a literal is, in the source: inside the quotes of a
/// string, inside the backticks of a template with no substitution, a number as written.
fn literal_text(value: &Expression<'_>) -> Option<oxc_span::Span> {
    match value.without_parentheses() {
        Expression::StringLiteral(literal) => Some(oxc_span::Span::new(
            literal.span.start + 1,
            literal.span.end - 1,
        )),
        Expression::NumericLiteral(literal) => Some(literal.span),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => Some(
            oxc_span::Span::new(template.span.start + 1, template.span.end - 1),
        ),
        _ => None,
    }
}

/// An object literal's own keys ([`keys`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// One per property that creates a key, in source order.
    pub list: Vec<Key>,
    /// Why the object may have enumerable keys `list` does not hold; `None` when it holds
    /// them all.
    pub incomplete: Option<Incomplete>,
}

/// One key of [`Keys`].
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub name: KeyName,
    pub kind: KeyKind,
    /// Written in brackets (`[k]`).
    pub computed: bool,
    /// The key as written (inside the brackets for a computed one).
    pub span: oxc_span::Span,
    /// The whole property.
    pub property: oxc_span::Span,
    /// Where the value's text is when the property's value is written as a literal (a string:
    /// inside its quotes; a template with no substitution: inside its backticks; a number: as
    /// written), as the source spells it: an escape is still an escape there, so a consumer
    /// that reads the text reads it as the value only where it holds no backslash. `None` for
    /// any other value, a shorthand, a method or an accessor.
    pub literal: Option<oxc_span::Span>,
}

/// A key's name, as `Object.keys` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyName {
    Known(String),
    Unknown(Unkeyed),
}

/// Why [`KeyName::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unkeyed {
    /// A computed key the constants do not fold to a primitive.
    Computed,
    /// A `BigInt` literal key (its decimal text is not computed here).
    BigInt,
    /// A string with a lone surrogate (no Rust string holds it).
    Surrogate,
    /// A private name (`#x`): a syntax error in an object literal.
    Private,
}

/// How a property defines its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// `key: value`.
    Value,
    /// `key` (`{ key }`).
    Shorthand,
    /// `key() {}`.
    Method,
    /// `get key() {}`.
    Getter,
    /// `set key(v) {}`.
    Setter,
}

/// Why an object literal may have keys [`Keys::list`] does not hold (the first one met).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Incomplete {
    /// `...source`.
    Spread,
    /// `__proto__: value`: the prototype's enumerable keys.
    Proto,
}

/// Answers for what the module reads from outside itself: its imported bindings (the seam for
/// constants the module summaries, D8, would carry, and for `isServer` per build) and the
/// globals a build fixes. An answer must hold for every evaluation of the module in the build
/// it is given for (an exported `const`, never written, of a folded value).
pub trait Outside {
    /// The value `import` (never a namespace import) holds.
    fn import(&self, import: &Import) -> Option<Value>;

    /// What the global `name` (read where no binding of the module declares it) holds in the
    /// build; `None`: not known.
    fn global(&self, _name: &str) -> Option<Global> {
        None
    }

    /// What `import.meta.env.<name>` holds in the build, for a `name` of [`META_ENV`] (the
    /// bundler replaces each read with its value); `None`: not known.
    fn meta_env(&self, _name: &str) -> Option<Value> {
        None
    }

    /// What the member `name` (one of [`NAMESPACE_MEMBERS`]) of the namespace import `import`
    /// holds in the build; `None`: not known.
    fn member(&self, _import: &Import, _name: &str) -> Option<Value> {
        None
    }

    /// Whether `import` (never a namespace import) is `isServer` of
    /// [`crate::modes::IS_SERVER_MODULE`] that another module re-exports as it is: a value
    /// that differs per build, which [`Outside::import`] cannot answer.
    fn reexports_is_server(&self, _import: &Import) -> bool {
        false
    }
}

/// The flags of `import.meta.env` an [`Outside`] is asked for ([`Outside::meta_env`]).
pub const META_ENV: [&str; 3] = ["SSR", "DEV", "PROD"];

/// The namespace members an [`Outside`] is asked for ([`Outside::member`]).
pub const NAMESPACE_MEMBERS: [&str; 1] = ["isServer"];

/// The key an answered member is kept under among the answered globals: `import.meta.env.NAME`,
/// or `<symbol>.NAME` for a namespace import's member. No identifier holds a `.`, so no global
/// shares one.
fn member_key(namespace: Option<SymbolId>, name: &str) -> String {
    match namespace {
        None => format!("import.meta.env.{name}"),
        Some(symbol) => format!("{}.{name}", symbol.index()),
    }
}

/// What a module summary (D8) proves of one export, as a project host hands it to an importer
/// ([`crate::host::Host::ask_import`]).
///
/// For a constant, the proof is the exporting module's: the export is a `const` declared at its top level
/// (never `let`, `var`, `declare`, a namespace member or a declaration file's), and a `const`
/// is never written (an assignment throws), so every read an importer makes either throws
/// (the export's temporal dead zone, an import cycle) or sees the value its initializer
/// produced, once. The host proves the other half: the import resolves to that declaration
/// through the resolver it runs (no `export *` collision, no cycle, no unsure step).
#[derive(Clone, Debug, PartialEq)]
pub enum Exported {
    /// A primitive the exporting module's constants fold its initializer to ([`Value::Known`];
    /// never an array: an exported object may be changed by any importer).
    Constant(Const),
    /// A read of the build's environment (`import.meta.env.MODE`,
    /// [`crate::origins::environment_read`]): the same at every read of one build, not known
    /// at compile time ([`crate::origins::Origins::environment`]'s import counterpart).
    Environment,
    /// `isServer` of [`crate::modes::IS_SERVER_MODULE`], re-exported as it is (`export {
    /// isServer } from "@solidjs/web"`, through named re-exports only): `false` in the client
    /// build and `true` in the server build, as the import itself ([`Outside::reexports_is_server`]).
    IsServer,
    /// An export of one of Solid's packages, re-exported as it is through named re-exports
    /// (renamed or not), under the name it has there: the import is Solid's own function or
    /// object (`setReadWatch`, `OBSERVE`), whatever this module calls it.
    Solid(String),
    /// A component that inserts these props in place ([`crate::in_place`], #134): the
    /// exporting module's proof, by that rule with its own functions only (a tag there that
    /// names an import proves nothing). An importer's tag that names it, with no spread,
    /// under Solid's JSX transform, hands it those props to insert where the compiler inserts
    /// a child. Sorted.
    InPlace(Vec<String>),
}

/// What a global holds in a build ([`Outside::global`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Global {
    /// Not defined: `typeof` gives `"undefined"`; a plain read throws, so whenever it produces
    /// a value (never) that value is `undefined`.
    Absent,
    /// Defined, and an object that is not a function: `typeof` gives `"object"`, truthy.
    Object,
}

/// The module's constants (see the module documentation).
#[derive(Debug, Default)]
pub struct Values {
    opaque: bool,
    /// Folded as the module Solid's compile makes of a possible classic script
    /// ([`Values::compiled`]).
    compiled: bool,
    /// The candidate `const`s, folded, by symbol (failures included).
    bindings: FxHashMap<SymbolId, Fold>,
    /// The reads of a `const` that run before its declaration in their own function.
    early: FxHashSet<ReferenceId>,
    /// The parameters' symbols.
    parameters: FxHashSet<SymbolId>,
    /// Imports an [`Outside`] answered for.
    imported: FxHashMap<SymbolId, Fold>,
    /// The candidate `const`s whose initializer is a text written in place that the facts do
    /// not hold ([`Values::long_text`]).
    long_texts: FxHashSet<SymbolId>,
    /// Globals an [`Outside`] answered for, by name, and the members it answered for
    /// ([`member_key`]).
    globals: FxHashMap<String, Fold>,
    /// Answers given, by node: every node of every expression asked (its parts included).
    asked: RefCell<FxHashMap<NodeId, Fold>>,
    /// The candidate `const`s whose answer relies on the realm's built-ins
    /// ([`Values::relies_on_builtins`]).
    builtin_bindings: FxHashSet<SymbolId>,
    /// The asked nodes whose answer does.
    builtin_asked: RefCell<FxHashSet<NodeId>>,
    /// The computed strings last handed out, in one string each.
    handed: RefCell<Handed>,
    /// The known start of each candidate `const` whose value is not a known string, by
    /// symbol ([`Values::prefix`]): folded once while finding, only when an initializer whose
    /// value is not a known string is a template or a `+` (otherwise empty). Only the starts
    /// are kept, never the initializers' translation.
    const_starts: FxHashMap<SymbolId, Text>,
    /// The known starts given, by node (`None`: none), for every node of every expression a
    /// [`Values::prefix`] question translated.
    started: RefCell<FxHashMap<NodeId, Option<Text>>>,
}

impl Values {
    /// Whether an [`Outside`] answered for any import or global of the module: without one,
    /// these are the constants of the module alone, the same as found with no `outside`.
    ///
    /// `false` whenever folding is off ([`Values::opaque`]: a direct `eval`, sloppy mode, a
    /// possible classic script, a module past [`MAX_DEPTH`], [`Values::unknown`]): an opaque
    /// result keeps no outside answer. [`Values::find`] may still have asked the outside for
    /// globals before it found the module opaque, but drops what it heard; imports are never
    /// asked then. That keeps the claim: whether a module is opaque depends on its text alone,
    /// never on an outside, so the constants found with no `outside` are opaque too, and every
    /// answer of both is `Unknown`.
    pub fn answered_outside(&self) -> bool {
        !self.imported.is_empty() || !self.globals.is_empty()
    }

    /// The constants of `program` (with its `scoping` and `imports`). `outside`, when given,
    /// answers for imported bindings and globals. `solid_jsx`: Solid's JSX transform compiles
    /// the module ([`crate::script::compiled_module`]).
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        outside: Option<&dyn Outside>,
        solid_jsx: bool,
    ) -> Values {
        let strict = scoping
            .scope_flags(scoping.root_scope_id())
            .is_strict_mode();
        let mut globals = FxHashMap::default();
        if let Some(hook) = outside {
            for name in scoping.root_unresolved_references().keys() {
                let name = name.as_str();
                if let Some(global) = hook.global(name) {
                    globals.insert(name.to_owned(), Fold::global(global));
                }
            }
            // The members an outside answers, kept with the globals ([`member_key`]).
            if program.source_text.contains("import.meta") {
                for name in META_ENV {
                    if let Some(value) = hook.meta_env(name) {
                        globals.insert(member_key(None, name), Fold::from_value(value));
                    }
                }
            }
            for (symbol, import) in imports.iter() {
                if import.is_namespace() {
                    for name in NAMESPACE_MEMBERS {
                        if let Some(value) = hook.member(import, name) {
                            globals.insert(member_key(Some(symbol), name), Fold::from_value(value));
                        }
                    }
                }
            }
        }
        let mut walk = Walk::new(scoping, &globals);
        walk.visit_program(program);
        // A module that writes `import.meta.env` or hands it (or `import.meta`) out reads its
        // flags from an object it may have changed (Vite's dev server gives the module one): the
        // flags are not answered, and the walk that translated with them is redone without.
        if walk.meta.exposed()
            && META_ENV
                .iter()
                .any(|name| globals.contains_key(&member_key(None, name)))
        {
            drop(walk);
            for name in META_ENV {
                globals.remove(&member_key(None, name));
            }
            walk = Walk::new(scoping, &globals);
            walk.visit_program(program);
        }
        // A module Solid's transform compiles is one, and strict, whatever its text says.
        let compiled = crate::script::is_script(program)
            && crate::script::compiled_module(
                solid_jsx,
                walk.native,
                walk.script_only || crate::script::read_apart(program, scoping),
            );
        if walk.eval || walk.deeper || !(compiled || (strict && !crate::script::is_script(program)))
        {
            return Values {
                opaque: true,
                ..Values::default()
            };
        }
        let mut values = Values {
            opaque: false,
            compiled,
            bindings: FxHashMap::default(),
            early: walk.early,
            parameters: walk.parameters,
            imported: FxHashMap::default(),
            long_texts: std::mem::take(&mut walk.long_texts),
            globals: FxHashMap::default(),
            asked: RefCell::default(),
            builtin_bindings: FxHashSet::default(),
            builtin_asked: RefCell::default(),
            handed: RefCell::default(),
            const_starts: FxHashMap::default(),
            started: RefCell::default(),
        };
        if let Some(hook) = outside {
            for (symbol, import) in imports.iter() {
                if !import.is_namespace()
                    && let Some(value) = hook.import(import)
                {
                    values.imported.insert(symbol, Fold::from_value(value));
                }
            }
        }
        let mut bindings: FxHashMap<SymbolId, Fold> = walk
            .switched
            .iter()
            .map(|symbol| (*symbol, Fold::Unknown))
            .collect();
        let roots: FxHashMap<SymbolId, u32> = walk.roots.iter().copied().collect();
        let mut engine = Engine {
            ir: &walk.ir,
            imported: &values.imported,
            bindings: &mut bindings,
            roots: &roots,
            pending: FxHashSet::default(),
        };
        for (symbol, root) in &walk.roots {
            if !engine.folded(*symbol) {
                engine.run(*root, Some(*symbol));
            }
        }
        values.bindings = bindings;
        // Only a module that writes one of the built-in operations in a `const` pays this.
        if walk.builtins {
            values.builtin_bindings = builtin_bindings(&walk.ir, &walk.roots);
        }
        // The initializers' known starts are folded only where one may have a start the value
        // does not give (a template or a `+` whose value is not a known string).
        let starts = walk.roots.iter().any(|(symbol, root)| {
            matches!(
                walk.ir[*root as usize],
                Node::Template(..) | Node::Binary(BinaryOperator::Addition, ..)
            ) && values
                .bindings
                .get(symbol)
                .is_none_or(|fold| known_strings(fold).is_none())
        });
        if starts {
            values.const_starts =
                const_starts(&walk.ir, &walk.roots, &values.imported, &values.bindings);
        }
        values.globals = globals;
        values
    }

    /// The facts of an opaque module, found without walking it: for a host that does not walk
    /// a module (one too deep for it, say), every answer `Unknown`.
    pub fn unknown() -> Values {
        Values {
            opaque: true,
            ..Values::default()
        }
    }

    /// The module is opaque (see the module documentation): every answer is `Unknown`.
    pub fn opaque(&self) -> bool {
        self.opaque
    }

    /// Whether these constants fold a possible classic script ([`crate::script::is_script`]) as
    /// the module Solid's compile makes of it ([`crate::script::compiled_module`]): found with no
    /// `solid_jsx`, as a pass of the compile finds them, they are opaque.
    pub fn compiled(&self) -> bool {
        self.compiled
    }

    /// The value of `expression`, an expression of the module the facts were found on (with
    /// the same `scoping`). Kept by node, with the answer of each of its parts: asking again,
    /// or asking about a part, answers from memory.
    pub fn of(&self, scoping: &Scoping, expression: &Expression<'_>) -> Value {
        if self.opaque {
            return Value::Unknown;
        }
        let node = expression.node_id();
        if let Some(value) = self.asked.borrow().get(&node) {
            return value.clone().into_value(&mut self.handed.borrow_mut());
        }
        let mut ir = Vec::new();
        let asked = self.asked.borrow();
        let builtin_asked = self.builtin_asked.borrow();
        let mut translate = Translate {
            scoping,
            globals: &self.globals,
            early: &self.early,
            parameters: &self.parameters,
            ir: &mut ir,
            asked: Some(&asked),
            names: Vec::new(),
            builtins: Builtins {
                asked: Some(&builtin_asked),
                bindings: Some(&self.builtin_bindings),
                ..Builtins::default()
            },
            started: None,
            hits: Vec::new(),
        };
        let root = translate.expression(expression);
        let names = translate.names;
        let (found, leaves) = (translate.builtins.found, translate.builtins.leaves);
        drop(asked);
        drop(builtin_asked);
        let folds = fold_all(&ir, &self.imported, &self.bindings);
        if found {
            let relies = relies(&ir, &leaves, |symbol| {
                self.builtin_bindings.contains(&symbol)
            });
            let mut builtin_asked = self.builtin_asked.borrow_mut();
            for (index, node) in &names {
                if relies[*index as usize] {
                    builtin_asked.insert(*node);
                }
            }
        }
        let mut asked = self.asked.borrow_mut();
        for (index, node) in names {
            asked.insert(node, folds[index as usize].clone());
        }
        folds[root as usize]
            .clone()
            .into_value(&mut self.handed.borrow_mut())
    }

    /// The known start of every string `expression` produces (FACTS2 P, known starts): `Some(p)`
    /// when, whenever it produces a value, that value is a string starting with `p`; the whole
    /// string when the constants know it ([`Values::of`]: `Known`, or the longest common start
    /// of a `OneOf` of strings). `None` when it may produce something that is not a string, or
    /// no start is known. What gives a start beyond the value's own:
    ///
    /// - a template literal: its first quasi, then each substitution the constants know (a
    ///   primitive, as `ToString` writes it) and the quasi after it, up to the first
    ///   substitution they do not know (whose own known start, when it has one, is appended
    ///   last): `` `javascript:${code}` `` starts with `javascript:`;
    /// - `a + b` with `a` a string of known start (`a + b` is then `a` followed by `b`'s
    ///   `ToString`): `a`'s start, or, when the constants know `a` whole, `a` followed by
    ///   `b`'s known start; with `a` a primitive the constants know and `b` a string of known
    ///   start, `a`'s `ToString` followed by `b`'s start;
    /// - a read of a candidate `const` whose initializer has one (declared before the read's
    ///   own declaration in the module's walk order; a later one has none).
    ///
    /// Nothing else (a conditional or logical operator whose sides are not both known
    /// strings, a call, a member read) has a start beyond its value's: the result leaves
    /// ([`Values::leaves`]) are the operands it may produce, each with its own start. A start
    /// is at most [`MAX_TEXT`] bytes (a longer one is cut at the last part that fits). The
    /// premise is the constants' own (the module documentation): an ES module, no `eval`.
    ///
    /// Kept by node, every part of the expression included, the same whichever is asked first;
    /// one fold of the expression's untranslated parts, and one pass over them in order (a
    /// part's start from its operands'), so asking about every expression of the module is
    /// linear in the module, as for [`Values::of`].
    pub fn prefix(&self, scoping: &Scoping, expression: &Expression<'_>) -> Option<Arc<str>> {
        if self.opaque {
            return None;
        }
        let node = expression.node_id();
        if let Some(start) = self.started.borrow().get(&node) {
            let start = start
                .clone()
                .or_else(|| self.asked.borrow().get(&node).and_then(fold_start));
            return start.map(|text| text.into_arc(&mut self.handed.borrow_mut()));
        }
        let mut ir = Vec::new();
        let asked = self.asked.borrow();
        let started = self.started.borrow();
        let builtin_asked = self.builtin_asked.borrow();
        let mut translate = Translate {
            scoping,
            globals: &self.globals,
            early: &self.early,
            parameters: &self.parameters,
            ir: &mut ir,
            asked: Some(&asked),
            names: Vec::new(),
            builtins: Builtins {
                asked: Some(&builtin_asked),
                bindings: Some(&self.builtin_bindings),
                ..Builtins::default()
            },
            started: Some(&started),
            hits: Vec::new(),
        };
        let root = translate.expression(expression);
        let names = translate.names;
        let hits = translate.hits;
        let (found, leaves) = (translate.builtins.found, translate.builtins.leaves);
        drop(asked);
        drop(builtin_asked);
        let folds = fold_all(&ir, &self.imported, &self.bindings);
        // The starts the parts answered by an earlier question carry.
        let mut known: FxHashMap<u32, Text> = FxHashMap::default();
        for (index, node) in &hits {
            if let Some(Some(start)) = started.get(node) {
                known.insert(*index, start.clone());
            }
        }
        drop(started);
        let starts = starts_all(&ir, &folds, &known, &self.const_starts);
        if found {
            let relies = relies(&ir, &leaves, |symbol| {
                self.builtin_bindings.contains(&symbol)
            });
            let mut builtin_asked = self.builtin_asked.borrow_mut();
            for (index, node) in &names {
                if relies[*index as usize] {
                    builtin_asked.insert(*node);
                }
            }
        }
        let mut asked = self.asked.borrow_mut();
        let mut started = self.started.borrow_mut();
        for (index, node) in names {
            asked.insert(node, folds[index as usize].clone());
            started.insert(node, starts[index as usize].clone());
        }
        starts[root as usize]
            .clone()
            .or_else(|| fold_start(&folds[root as usize]))
            .map(|text| text.into_arc(&mut self.handed.borrow_mut()))
    }

    /// Whether the answer [`Values::of`] gave for `expression` (asked before; a part of an
    /// expression asked is) holds only while the realm's built-ins are intact: it folds, or
    /// reads a `const` that folds, a call of the global `String`, `.join()`, `.filter(Boolean)`
    /// or `.trim()`, or an array's conversion to a primitive (`Array.prototype.toString`) by
    /// an operator or a template. A program may replace those, so a reader that needs a proof
    /// (the mode facts' `Never`) does not take such an answer; operators on primitives, `typeof`,
    /// `!`, a string's or an array's `length` and the three globals nobody can write do not
    /// rely on them. Conservative: `true` when any part of the expression does, taken or not.
    pub fn relies_on_builtins(&self, expression: &Expression<'_>) -> bool {
        self.builtin_asked.borrow().contains(&expression.node_id())
    }

    /// The kinds of values `expression` can be ([`Admits`]; `value` is its [`Values::of`]): its
    /// candidates' when the constants know them all; a string's (`EMPTY` and `TEXT`) when it
    /// produces a string whenever it produces a value ([`Values::prefix`]: a template, a `+`
    /// from a string of known start, a `const` bound to one), only `TEXT` when that known
    /// start is not empty (`` `javascript:${code}` `` is never falsy, never nullish); else any.
    /// A start that rests on a built-in a program may replace ([`Values::relies_on_builtins`]:
    /// `String(1) + x` is a number when `String` returns one) gives nothing. Only a template, a
    /// `+` or a name asks for a start (nothing else has one beyond its value's), so a member
    /// read or a call costs nothing more; the starts are kept by node.
    pub fn kinds(&self, scoping: &Scoping, expression: &Expression<'_>, value: &Value) -> Admits {
        if let Some(candidates) = value.candidates()
            && !candidates.is_empty()
        {
            return candidates.iter().fold(Admits(0), |kinds, value| {
                Admits(kinds.0 | Admits::of(value).0)
            });
        }
        let mut inner = expression;
        loop {
            inner = match inner {
                Expression::ParenthesizedExpression(wrapped) => &wrapped.expression,
                Expression::TSAsExpression(wrapped) => &wrapped.expression,
                Expression::TSSatisfiesExpression(wrapped) => &wrapped.expression,
                Expression::TSNonNullExpression(wrapped) => &wrapped.expression,
                Expression::TSTypeAssertion(wrapped) => &wrapped.expression,
                _ => break,
            };
        }
        let started = match inner {
            Expression::TemplateLiteral(_) | Expression::Identifier(_) => true,
            Expression::BinaryExpression(binary) => binary.operator == BinaryOperator::Addition,
            _ => false,
        };
        if !started {
            return Admits::ALL;
        }
        let Some(start) = self.prefix(scoping, expression) else {
            return Admits::ALL;
        };
        if self.relies_on_builtins(expression) {
            return Admits::ALL;
        }
        if start.is_empty() {
            Admits(Admits::EMPTY.0 | Admits::TEXT.0)
        } else {
            Admits::TEXT
        }
    }

    /// The operands that can be `expression`'s result (FACTS2 P, result leaves), in source
    /// order: through `&&`, `||`, `??`, `?:`, the comma operator, parentheses and TypeScript
    /// wrappers, each leaf with the kinds of values it can be the result as ([`Admits`]: the
    /// left operand of `&&` only when falsy, of `||` only when truthy, of `??` only when not
    /// nullish; nested operators narrow further) and its value narrowed to them. A leaf none of
    /// whose kinds ([`Values::kinds`]) is selected is dropped (`(read() && "on") && ""`: `"on"`
    /// is never the result; `` `javascript:${code}` && "/" ``: a string of known non-empty
    /// start is never falsy); a branch or right operand the constants decide is never
    /// evaluated is left out (a test or a left operand decided by its kinds included), and so
    /// is a left operand they decide is never the result. One walk of the operator spine (an
    /// explicit stack); each leaf's value is [`Values::of`]'s, kept by node.
    pub fn leaves(&self, scoping: &Scoping, expression: &Expression<'_>) -> Vec<Leaf> {
        let mut leaves = Vec::new();
        self.each_leaf(scoping, expression, |_, leaf| leaves.push(leaf));
        leaves
    }

    /// [`Values::leaves`], each leaf handed to `found` with its expression (in source order), so
    /// a fact that asks more of a leaf than its value (closed data behind a member read:
    /// [`crate::written`]) reads it without walking the operators again.
    pub fn each_leaf<'e, 'a>(
        &self,
        scoping: &Scoping,
        expression: &'e Expression<'a>,
        mut found: impl FnMut(&'e Expression<'a>, Leaf),
    ) {
        let mut pending: Vec<(&'e Expression<'a>, Admits)> = vec![(expression, Admits::ALL)];
        while let Some((expression, admits)) = pending.pop() {
            solid_kernel::work::tick();
            if admits.is_empty() {
                continue;
            }
            match expression {
                Expression::ParenthesizedExpression(inner) => {
                    pending.push((&inner.expression, admits));
                }
                Expression::TSAsExpression(inner) => pending.push((&inner.expression, admits)),
                Expression::TSSatisfiesExpression(inner) => {
                    pending.push((&inner.expression, admits));
                }
                Expression::TSNonNullExpression(inner) => {
                    pending.push((&inner.expression, admits));
                }
                Expression::TSTypeAssertion(inner) => pending.push((&inner.expression, admits)),
                Expression::SequenceExpression(sequence) => {
                    if let Some(last) = sequence.expressions.last() {
                        pending.push((last, admits));
                    }
                }
                Expression::LogicalExpression(logical) => {
                    let left = self.of(scoping, &logical.left);
                    let left = self.kinds(scoping, &logical.left, &left);
                    // The right operand runs when the left may be of a kind that selects it.
                    let (kept, selects) = match logical.operator {
                        LogicalOperator::And => (Admits::FALSY, Admits::TRUTHY),
                        LogicalOperator::Or => (Admits::TRUTHY, Admits::FALSY),
                        LogicalOperator::Coalesce => {
                            (Admits::ALL.without(Admits::NULLISH), Admits::NULLISH)
                        }
                    };
                    let right = !left.and(selects).is_empty();
                    // Right first on the stack: the left is popped (and listed) first.
                    if right {
                        pending.push((&logical.right, admits));
                    }
                    pending.push((&logical.left, admits.and(kept)));
                }
                Expression::ConditionalExpression(conditional) => {
                    let test = self.of(scoping, &conditional.test);
                    let test = self.kinds(scoping, &conditional.test, &test);
                    let truthy = if test.and(Admits::FALSY).is_empty() {
                        Some(true)
                    } else if test.and(Admits::TRUTHY).is_empty() {
                        Some(false)
                    } else {
                        None
                    };
                    match truthy {
                        Some(true) => pending.push((&conditional.consequent, admits)),
                        Some(false) => pending.push((&conditional.alternate, admits)),
                        None => {
                            pending.push((&conditional.alternate, admits));
                            pending.push((&conditional.consequent, admits));
                        }
                    }
                }
                leaf => {
                    let value = self.of(scoping, leaf);
                    // Never the result when it can be none of those kinds (a string of known
                    // non-empty start as `&&`'s left operand); asked only where an operator
                    // selected some kinds away.
                    if value.candidates().is_none()
                        && admits != Admits::ALL
                        && admits.and(self.kinds(scoping, leaf, &value)).is_empty()
                    {
                        continue;
                    }
                    let value = match value.candidates() {
                        Some(candidates) => {
                            let kept: Vec<Const> = candidates
                                .iter()
                                .filter(|value| admits.contains(Admits::of(value)))
                                .cloned()
                                .collect();
                            match kept.len() {
                                0 => continue,
                                1 => Value::Known(kept.into_iter().next().expect("one")),
                                _ => Value::OneOf(kept.into_boxed_slice()),
                            }
                        }
                        None => value,
                    };
                    found(
                        leaf,
                        Leaf {
                            node: leaf.node_id(),
                            span: oxc_span::GetSpan::span(leaf),
                            admits,
                            value,
                        },
                    );
                }
            }
        }
    }

    /// The value of a JSX attribute value or child expression; `Unknown` for an empty one.
    pub fn of_jsx(&self, scoping: &Scoping, expression: &JSXExpression<'_>) -> Value {
        match expression.as_expression() {
            Some(expression) => self.of(scoping, expression),
            None => Value::Unknown,
        }
    }

    /// The value a JSX attribute passes: a string written as one (`title="a &amp; b"`) is its
    /// text with its character references decoded as the JSX transform decodes them
    /// ([`crate::entities`]), at most [`MAX_TEXT`] bytes; an expression in braces is
    /// [`Values::of`]'s answer (kept by node); JSX is `Dynamic(Source::Jsx)`; an empty
    /// container is `Unknown`. An opaque module answers `Unknown`, as for any question.
    pub fn of_attribute(&self, scoping: &Scoping, value: &JSXAttributeValue<'_>) -> Value {
        if self.opaque {
            return Value::Unknown;
        }
        match value {
            JSXAttributeValue::StringLiteral(literal) => match literal.value.as_str() {
                Some(text) if text.contains('&') => {
                    let decoded = crate::entities::decode_jsx_attribute_entities(text);
                    if decoded.len() <= MAX_TEXT {
                        Value::Known(Const::String(Arc::from(decoded)))
                    } else {
                        Value::Unknown
                    }
                }
                Some(text) if text.len() <= MAX_TEXT => {
                    Value::Known(Const::String(Arc::from(text)))
                }
                _ => Value::Unknown,
            },
            JSXAttributeValue::ExpressionContainer(container) => {
                self.of_jsx(scoping, &container.expression)
            }
            JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_) => {
                Value::Dynamic(Source::Jsx)
            }
        }
    }

    /// The value a candidate `const` holds once initialized (see the module documentation), or
    /// an import an [`Outside`] answered for (an exported `const` of another module: the same
    /// proof, made there); `None` for any other binding.
    pub fn binding(&self, symbol: SymbolId) -> Option<Value> {
        if self.opaque {
            return None;
        }
        self.bindings
            .get(&symbol)
            .or_else(|| self.imported.get(&symbol))
            .map(|fold| decay(fold.clone()).into_value(&mut self.handed.borrow_mut()))
    }

    /// Whether `symbol` is a candidate `const` (see the module documentation) whose initializer
    /// is a text written in place that the facts do not hold ([`is_long_text`]): a read answers
    /// `Unknown`, but a read that produces a value produces that text, which the module writes.
    /// `false` in an opaque module.
    pub fn long_text(&self, symbol: SymbolId) -> bool {
        !self.opaque && self.long_texts.contains(&symbol)
    }
}

/// Whether `expression` is a string literal, or a template with no substitution, that the facts
/// do not hold (longer than [`MAX_TEXT`], or no well-formed string: a lone surrogate), through
/// parentheses and TypeScript wrappers: a text the module writes whose value is `Unknown`.
fn is_long_text(expression: &Expression<'_>) -> bool {
    let unheld = |text: Option<&str>| text.is_none_or(|text| text.len() > MAX_TEXT);
    let mut current = expression;
    loop {
        current = match current {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::StringLiteral(literal) => return unheld(literal.value.as_str()),
            Expression::TemplateLiteral(template) => {
                return match template.quasis.as_slice() {
                    [quasi] if template.expressions.is_empty() => {
                        unheld(quasi.value.cooked.and_then(|text| text.as_str()))
                    }
                    _ => false,
                };
            }
            _ => return false,
        };
    }
}

// ---------------------------------------------------------------------------------------------
// The walk: candidate `const`s (their initializers translated), early reads, parameters,
// opacity.

struct Walk<'s> {
    scoping: &'s Scoping,
    /// The globals an [`Outside`] answered for, and the members ([`member_key`]).
    globals: &'s FxHashMap<String, Fold>,
    /// How the module uses `import.meta`.
    meta: MetaUse,
    eval: bool,
    /// The scopes of the functions and arrows the walk is in, innermost last (the module's
    /// first).
    functions: Vec<ScopeId>,
    /// TypeScript namespaces the walk is in.
    namespaces: u32,
    /// Candidate `const`s declared directly in a `switch` case.
    switched: FxHashSet<SymbolId>,
    /// Where each `const`'s declarator ends, once the walk is past it.
    ended: FxHashMap<SymbolId, u32>,
    early: FxHashSet<ReferenceId>,
    parameters: FxHashSet<SymbolId>,
    /// The candidates' initializers, translated.
    ir: Vec<Node>,
    /// Each candidate's initializer in `ir`, in source order.
    roots: Vec<(SymbolId, u32)>,
    /// The candidates whose initializer is a text the facts do not hold ([`is_long_text`]).
    long_texts: FxHashSet<SymbolId>,
    /// An initializer holds an operation that relies on the realm's built-ins.
    builtins: bool,
    /// How deep the walk is (nodes entered, and the chains walked).
    depth: usize,
    /// The module is deeper than [`MAX_DEPTH`]: the walk descends no further.
    deeper: bool,
    /// A native element (`<div>`, not a component's tag): [`crate::script::compiled_module`].
    native: bool,
    /// A `with` statement, or a plain function declared in a block of sloppy code, which Annex B
    /// also binds in its function: the scopes differ from the module's
    /// ([`crate::script::compiled_module`]'s `script_only`).
    script_only: bool,
}

/// Whether the walk stops descending ([`Walk::deeper`]).
fn stop(walk: &mut Walk<'_>) -> bool {
    walk.deeper
}

/// How a module uses `import.meta`: whether each `import.meta.env.NAME` it reads is the value
/// the bundler gives it ([`Outside::meta_env`]), the object never written nor handed out.
#[derive(Default)]
struct MetaUse {
    /// `import.meta` read anywhere.
    metas: u32,
    /// `import.meta` read as the object of a static member (`import.meta.url`).
    members: u32,
    /// `import.meta.env` read anywhere.
    envs: u32,
    /// `import.meta.env` read as the object of a member (`import.meta.env.SSR`, `[name]`).
    env_members: u32,
    /// How many write targets and `delete` operands the walk is in.
    writing: u32,
    /// `import.meta` read in a write target or a `delete` operand.
    written: bool,
}

impl MetaUse {
    /// Whether the module may change what one of its `import.meta.env.NAME` reads gives: it
    /// writes or deletes through `import.meta`, or hands out `import.meta` (an alias, an
    /// argument, a computed member, a cast) or `import.meta.env` (but as a member's object).
    fn exposed(&self) -> bool {
        self.written || self.metas > self.members || self.envs > self.env_members
    }
}

/// Whether `expression` is `import.meta.env`.
fn is_import_meta_env(expression: &Expression<'_>) -> bool {
    matches!(expression, Expression::StaticMemberExpression(env)
        if env.property.name == "env"
            && matches!(env.object, Expression::ImportMeta(_)))
}

impl<'s> Walk<'s> {
    fn new(scoping: &'s Scoping, globals: &'s FxHashMap<String, Fold>) -> Self {
        Walk {
            scoping,
            globals,
            meta: MetaUse::default(),
            eval: false,
            functions: vec![scoping.root_scope_id()],
            namespaces: 0,
            switched: FxHashSet::default(),
            ended: FxHashMap::default(),
            early: FxHashSet::default(),
            parameters: FxHashSet::default(),
            ir: Vec::new(),
            roots: Vec::new(),
            long_texts: FxHashSet::default(),
            builtins: false,
            depth: 0,
            deeper: false,
            native: false,
            script_only: false,
        }
    }
}

impl Walk<'_> {
    /// The symbol `declarator` binds, when it is a candidate (see the module documentation).
    fn candidate(
        &self,
        kind: VariableDeclarationKind,
        declarator: &VariableDeclarator<'_>,
    ) -> Option<SymbolId> {
        if kind != VariableDeclarationKind::Const || self.namespaces > 0 {
            return None;
        }
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            return None;
        };
        declarator.init.as_ref()?;
        let symbol = id.symbol_id.get()?;
        let written = self
            .scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write());
        (!written && self.scoping.symbol_redeclarations(symbol).is_empty()).then_some(symbol)
    }

    /// One level deeper: past [`MAX_DEPTH`], the walk stops descending.
    fn descend(&mut self) {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.deeper = true;
        }
    }

    fn enter_function(&mut self, scope: Option<ScopeId>) {
        let scope = scope.unwrap_or_else(|| *self.functions.last().expect("the module's scope"));
        self.functions.push(scope);
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        // The scaling gate's work counter (`solid_kernel::work`).
        solid_kernel::work::tick();
        self.descend();
        match kind {
            AstKind::JSXElement(element) => {
                self.native |= !crate::jsx::is_component_tag(&element.opening_element.name);
            }
            AstKind::WithStatement(_) => self.script_only = true,
            _ => {}
        }
    }

    fn leave_node(&mut self, _: AstKind<'a>) {
        self.depth -= 1;
    }

    crate::depth::pruned!(stop);

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.deeper {
            return;
        }
        // A chain of binary or logical operators, along its left operands, without recursing
        // on its length.
        let mut rights = Vec::new();
        let mut current = expression;
        loop {
            match current {
                Expression::BinaryExpression(binary) => {
                    rights.push(&binary.right);
                    current = &binary.left;
                }
                Expression::LogicalExpression(logical) => {
                    rights.push(&logical.right);
                    current = &logical.left;
                }
                _ => break,
            }
        }
        if rights.is_empty() {
            walk::walk_expression(self, current);
            return;
        }
        // A level of its own: its right operands are walked from here, and a chain nested in
        // a right operand recurses.
        self.descend();
        walk::walk_expression(self, current);
        while let Some(right) = rights.pop() {
            self.visit_expression(right);
        }
        self.depth -= 1;
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if identifier.name == "eval" {
            self.eval = true;
        }
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let Some(symbol) = self.scoping.get_reference(reference).symbol_id() else {
            return;
        };
        if !self.scoping.symbol_flags(symbol).is_const_variable() {
            return;
        }
        let before = self
            .ended
            .get(&symbol)
            .is_none_or(|end| *end > identifier.span.start);
        if !before {
            return;
        }
        // Read before its declarator ends: early unless a function or arrow lies between.
        let function = *self.functions.last().expect("the module's scope");
        let declared = self.scoping.symbol_scope_id(symbol);
        if declared == function || self.scoping.scope_is_descendant_of(declared, function) {
            self.early.insert(reference);
        }
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        walk::walk_variable_declaration(self, declaration);
        if declaration.declare {
            return;
        }
        for declarator in &declaration.declarations {
            if let Some(symbol) = self.candidate(declaration.kind, declarator)
                && !self.switched.contains(&symbol)
                && let Some(init) = &declarator.init
            {
                let mut translate = Translate {
                    scoping: self.scoping,
                    globals: self.globals,
                    early: &self.early,
                    parameters: &self.parameters,
                    ir: &mut self.ir,
                    asked: None,
                    names: Vec::new(),
                    builtins: Builtins::default(),
                    started: None,
                    hits: Vec::new(),
                };
                let root = translate.expression(init);
                self.builtins |= translate.builtins.found;
                self.roots.push((symbol, root));
                if is_long_text(init) {
                    self.long_texts.insert(symbol);
                }
            }
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        walk::walk_variable_declarator(self, declarator);
        // A later declarator of the same declaration may read these.
        bound(&declarator.id, |id| {
            if let Some(symbol) = id.symbol_id.get() {
                self.ended.insert(symbol, declarator.span.end);
            }
        });
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        for statement in &case.consequent {
            if let Statement::VariableDeclaration(declaration) = statement {
                for declarator in &declaration.declarations {
                    if let Some(symbol) = self.candidate(declaration.kind, declarator) {
                        self.switched.insert(symbol);
                    }
                }
            }
        }
        walk::walk_switch_case(self, case);
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        self.namespaces += 1;
        walk::walk_ts_module_block(self, block);
        self.namespaces -= 1;
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        let patterns = parameters
            .items
            .iter()
            .map(|parameter| &parameter.pattern)
            .chain(parameters.rest.as_ref().map(|rest| &rest.rest.argument));
        for pattern in patterns {
            bound(pattern, |id| {
                if let Some(symbol) = id.symbol_id.get() {
                    self.parameters.insert(symbol);
                }
            });
        }
        walk::walk_formal_parameters(self, parameters);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        // Annex B (B.3.2): a plain function declared in a block of sloppy code is also a `var`
        // of its function.
        if function.r#type == FunctionType::FunctionDeclaration
            && !function.r#async
            && !function.generator
            && let Some(declared) = function
                .scope_id
                .get()
                .and_then(|scope| self.scoping.scope_parent_id(scope))
        {
            let flags = self.scoping.scope_flags(declared);
            self.script_only |= !flags.is_var() && !flags.is_strict_mode();
        }
        self.enter_function(function.scope_id.get());
        walk::walk_function(self, function, flags);
        self.functions.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter_function(arrow.scope_id.get());
        walk::walk_arrow_function_expression(self, arrow);
        self.functions.pop();
    }

    fn visit_import_meta(&mut self, meta: &ImportMeta) {
        self.meta.metas += 1;
        self.meta.written |= self.meta.writing > 0;
        walk::walk_import_meta(self, meta);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        match &member.object {
            Expression::ImportMeta(_) => {
                self.meta.members += 1;
                if member.property.name == "env" {
                    self.meta.envs += 1;
                }
            }
            object if is_import_meta_env(object) => self.meta.env_members += 1,
            _ => {}
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if is_import_meta_env(&member.object) {
            self.meta.env_members += 1;
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.meta.writing += 1;
        walk::walk_simple_assignment_target(self, target);
        self.meta.writing -= 1;
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        let delete = unary.operator == UnaryOperator::Delete;
        self.meta.writing += u32::from(delete);
        walk::walk_unary_expression(self, unary);
        self.meta.writing -= u32::from(delete);
    }
}

/// Each identifier `pattern` binds, handed to `each`, without recursing on the pattern's depth
/// (unlike oxc's `get_binding_identifiers`: the walk reads a pattern before it walks it).
fn bound<'p, 'a>(pattern: &'p BindingPattern<'a>, mut each: impl FnMut(&'p BindingIdentifier<'a>)) {
    let mut patterns = vec![pattern];
    while let Some(pattern) = patterns.pop() {
        match pattern {
            BindingPattern::BindingIdentifier(id) => each(id),
            BindingPattern::AssignmentPattern(assignment) => patterns.push(&assignment.left),
            BindingPattern::ObjectPattern(object) => {
                patterns.extend(object.properties.iter().map(|property| &property.value));
                patterns.extend(object.rest.as_ref().map(|rest| &rest.argument));
            }
            BindingPattern::ArrayPattern(array) => {
                patterns.extend(
                    array
                        .elements
                        .iter()
                        .filter_map(ArrayPatternElement::as_binding_pattern),
                );
                patterns.extend(array.rest.as_ref().map(|rest| &rest.argument));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The translation: an expression's foldable shape, owned, with its reads resolved.

/// A node of a translated expression; children are indices into the same `Vec`.
#[derive(Debug)]
enum Node {
    Value(Fold),
    /// A read of a `const` (its fold decides: a candidate's value, or a binding not followed).
    Binding(SymbolId),
    /// A read of an import.
    Import(SymbolId),
    Unary(UnaryOperator, u32),
    Binary(BinaryOperator, u32, u32),
    Logical(LogicalOperator, u32, u32),
    Conditional(u32, u32, u32),
    /// Cooked quasis (`None`: no cooked text) and substitutions.
    Template(Box<[Option<Text>]>, Box<[u32]>),
    Length(u32),
    /// An array literal's elements (a hole is an `undefined` node).
    Array(Box<[u32]>),
    /// `array.join(separator?)`.
    Join(u32, Option<u32>),
    /// `array.filter(Boolean)`.
    Filter(u32),
    /// `String(value?)`.
    String(Option<u32>),
    /// `string.trim()`.
    Trim(u32),
}

struct Translate<'t> {
    scoping: &'t Scoping,
    /// The globals an [`Outside`] answered for, and the members ([`member_key`]).
    globals: &'t FxHashMap<String, Fold>,
    early: &'t FxHashSet<ReferenceId>,
    parameters: &'t FxHashSet<SymbolId>,
    ir: &'t mut Vec<Node>,
    /// What of the translation relies on the realm's built-ins.
    builtins: Builtins<'t>,
    /// Answers already given, by node (while answering a question): a part already answered
    /// is not translated again.
    asked: Option<&'t FxHashMap<NodeId, Fold>>,
    /// The node of each expression translated, by its index in `ir` (while answering).
    names: Vec<(u32, NodeId)>,
    /// While answering a [`Values::prefix`] question: the starts given, by node. A part is then
    /// answered from memory only when both its value and its start are kept.
    started: Option<&'t FxHashMap<NodeId, Option<Text>>>,
    /// The parts answered from memory, by their index in `ir` (while answering a
    /// [`Values::prefix`] question).
    hits: Vec<(u32, NodeId)>,
}

/// A step of the translation's explicit stack.
enum Step<'e, 'a> {
    Enter(&'e Expression<'a>),
    /// Names the last node translated with an expression's node (while answering).
    Name(NodeId),
    /// Pops the children's indices and pushes the node.
    Exit(Shape<'e, 'a>),
}

enum Shape<'e, 'a> {
    Unary(UnaryOperator),
    Binary(BinaryOperator),
    Logical(LogicalOperator),
    Conditional,
    Template(&'e TemplateLiteral<'a>),
    Length,
    /// Which elements are holes.
    Array(Box<[bool]>),
    Join(bool),
    Filter,
    String(bool),
    Trim,
}

impl Translate<'_> {
    /// Translates `root`; its node's index.
    fn expression(&mut self, root: &Expression<'_>) -> u32 {
        let mut work = vec![Step::Enter(root)];
        let mut done: Vec<u32> = Vec::new();
        while let Some(step) = work.pop() {
            solid_kernel::work::tick();
            match step {
                Step::Enter(expression) => {
                    let Some(asked) = self.asked else {
                        if let Some(node) = self.enter(expression, &mut work) {
                            done.push(self.push(node));
                        }
                        continue;
                    };
                    let id = expression.node_id();
                    if let Some(value) = asked
                        .get(&id)
                        .filter(|_| self.started.is_none_or(|started| started.contains_key(&id)))
                    {
                        let index = self.push(Node::Value(value.clone()));
                        if self.started.is_some() {
                            self.hits.push((index, id));
                        }
                        if self
                            .builtins
                            .asked
                            .is_some_and(|relied| relied.contains(&id))
                        {
                            self.builtins.found = true;
                            self.builtins.leaves.push(index);
                        }
                        done.push(index);
                        continue;
                    }
                    // Named once its node is translated (below a compound's children, or
                    // after the expression a transparent one stands for).
                    work.push(Step::Name(id));
                    if let Some(node) = self.enter(expression, &mut work) {
                        work.pop();
                        let index = self.push(node);
                        done.push(index);
                        self.names.push((index, id));
                    }
                }
                Step::Name(id) => {
                    let index = *done.last().expect("a translated node");
                    self.names.push((index, id));
                }
                Step::Exit(shape) => {
                    let node = match shape {
                        Shape::Unary(operator) => Node::Unary(operator, pop_index(&mut done)),
                        Shape::Binary(operator) => {
                            let right = pop_index(&mut done);
                            Node::Binary(operator, pop_index(&mut done), right)
                        }
                        Shape::Logical(operator) => {
                            let right = pop_index(&mut done);
                            Node::Logical(operator, pop_index(&mut done), right)
                        }
                        Shape::Conditional => {
                            let alternate = pop_index(&mut done);
                            let consequent = pop_index(&mut done);
                            Node::Conditional(pop_index(&mut done), consequent, alternate)
                        }
                        Shape::Template(template) => {
                            let at = done.len() - template.expressions.len();
                            let substitutions = done.split_off(at).into_boxed_slice();
                            let quasis = template
                                .quasis
                                .iter()
                                .map(|quasi| {
                                    quasi
                                        .value
                                        .cooked
                                        .and_then(|text| text.as_str())
                                        .filter(|text| text.len() <= MAX_TEXT)
                                        .map(Text::from)
                                })
                                .collect();
                            Node::Template(quasis, substitutions)
                        }
                        Shape::Length => Node::Length(pop_index(&mut done)),
                        Shape::Array(holes) => {
                            let written = holes.iter().filter(|hole| !**hole).count();
                            let mut values = done.split_off(done.len() - written).into_iter();
                            let elements = holes
                                .iter()
                                .map(|hole| {
                                    if *hole {
                                        self.push(Node::Value(Fold::prim(Prim::Undefined)))
                                    } else {
                                        values.next().expect("a translated element")
                                    }
                                })
                                .collect();
                            Node::Array(elements)
                        }
                        Shape::Join(separator) => {
                            let separator = separator.then(|| pop_index(&mut done));
                            Node::Join(pop_index(&mut done), separator)
                        }
                        Shape::Filter => Node::Filter(pop_index(&mut done)),
                        Shape::String(argument) => {
                            Node::String(argument.then(|| pop_index(&mut done)))
                        }
                        Shape::Trim => Node::Trim(pop_index(&mut done)),
                    };
                    done.push(self.push(node));
                }
            }
        }
        done.pop()
            .unwrap_or_else(|| self.push(Node::Value(Fold::Unknown)))
    }

    fn push(&mut self, node: Node) -> u32 {
        // What may be an array written in place, where an operator would convert it.
        let array = |at: &u32| match &self.ir[*at as usize] {
            Node::Array(_) | Node::Logical(..) | Node::Conditional(..) => true,
            Node::Value(value) => value
                .items()
                .is_some_and(|items| items.iter().any(|item| matches!(item, Item::Array(_)))),
            _ => false,
        };
        match &node {
            Node::Join(..) | Node::Filter(_) | Node::String(_) | Node::Trim(_) => {
                self.builtins.found = true;
            }
            Node::Unary(_, operand) if array(operand) => self.builtins.found = true,
            Node::Binary(_, left, right) if array(left) || array(right) => {
                self.builtins.found = true;
            }
            Node::Template(_, substitutions) if substitutions.iter().any(array) => {
                self.builtins.found = true;
            }
            Node::Binding(symbol)
                if self
                    .builtins
                    .bindings
                    .is_some_and(|relied| relied.contains(symbol)) =>
            {
                self.builtins.found = true;
            }
            _ => {}
        }
        self.ir.push(node);
        (self.ir.len() - 1) as u32
    }

    /// A leaf's node, or `None` after scheduling a compound expression's children.
    fn enter<'e, 'a>(
        &self,
        expression: &'e Expression<'a>,
        work: &mut Vec<Step<'e, 'a>>,
    ) -> Option<Node> {
        let mut children = |shape: Shape<'e, 'a>, children: &[&'e Expression<'a>]| {
            work.push(Step::Exit(shape));
            for child in children.iter().rev() {
                work.push(Step::Enter(child));
            }
            None
        };
        let value = match expression {
            // A literal longer than the bound is not kept (as a computed string is not): each
            // operation on it would cost its length.
            Expression::StringLiteral(literal) => match literal.value.as_str() {
                Some(text) if text.len() <= MAX_TEXT => {
                    // The bytes copied (a literal past the bound is never copied).
                    solid_kernel::work::add(text.len());
                    Fold::prim(Prim::String(text.into()))
                }
                _ => Fold::Unknown,
            },
            Expression::NumericLiteral(literal) => Fold::prim(Prim::Number(literal.value)),
            Expression::BooleanLiteral(literal) => Fold::prim(Prim::Bool(literal.value)),
            Expression::NullLiteral(_) => Fold::prim(Prim::Null),
            Expression::BigIntLiteral(_) | Expression::V8IntrinsicExpression(_) => Fold::Unknown,
            Expression::ArrayExpression(array)
                if array.elements.len() <= MAX_ITEMS
                    && !array.elements.iter().any(|element| {
                        matches!(element, ArrayExpressionElement::SpreadElement(_))
                    }) =>
            {
                let holes: Box<[bool]> = array
                    .elements
                    .iter()
                    .map(|element| matches!(element, ArrayExpressionElement::Elision(_)))
                    .collect();
                let elements: Vec<&Expression<'a>> = array
                    .elements
                    .iter()
                    .filter_map(|element| element.as_expression())
                    .collect();
                return children(Shape::Array(holes), &elements);
            }
            Expression::RegExpLiteral(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_) => Fold::One(Item::Object { function: false }),
            Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::ClassExpression(_) => Fold::One(Item::Object { function: true }),
            Expression::TemplateLiteral(template) => {
                let substitutions: Vec<&Expression<'a>> = template.expressions.iter().collect();
                return children(Shape::Template(template), &substitutions);
            }
            Expression::Identifier(identifier) => return Some(self.identifier(identifier)),
            Expression::ParenthesizedExpression(inner) => {
                work.push(Step::Enter(&inner.expression));
                return None;
            }
            Expression::TSAsExpression(inner) => {
                work.push(Step::Enter(&inner.expression));
                return None;
            }
            Expression::TSSatisfiesExpression(inner) => {
                work.push(Step::Enter(&inner.expression));
                return None;
            }
            Expression::TSTypeAssertion(inner) => {
                work.push(Step::Enter(&inner.expression));
                return None;
            }
            Expression::TSNonNullExpression(inner) => {
                work.push(Step::Enter(&inner.expression));
                return None;
            }
            Expression::TSInstantiationExpression(inner) => {
                work.push(Step::Enter(&inner.expression));
                return None;
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                // `void x` is `undefined` whatever `x` is; `delete` gives a boolean.
                UnaryOperator::Void => Fold::prim(Prim::Undefined),
                UnaryOperator::Delete => Fold::boolean(),
                operator => return children(Shape::Unary(operator), &[&unary.argument]),
            },
            Expression::BinaryExpression(binary) => match binary.operator {
                BinaryOperator::In | BinaryOperator::Instanceof => Fold::boolean(),
                operator => {
                    return children(Shape::Binary(operator), &[&binary.left, &binary.right]);
                }
            },
            Expression::PrivateInExpression(_) => Fold::boolean(),
            Expression::LogicalExpression(logical) => {
                return children(
                    Shape::Logical(logical.operator),
                    &[&logical.left, &logical.right],
                );
            }
            Expression::ConditionalExpression(conditional) => {
                return children(
                    Shape::Conditional,
                    &[
                        &conditional.test,
                        &conditional.consequent,
                        &conditional.alternate,
                    ],
                );
            }
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => {
                    work.push(Step::Enter(last));
                    return None;
                }
                None => Fold::Unknown,
            },
            Expression::AssignmentExpression(assignment) => {
                if assignment.operator == AssignmentOperator::Assign {
                    work.push(Step::Enter(&assignment.right));
                    return None;
                }
                Fold::Dynamic(Source::Assignment)
            }
            Expression::UpdateExpression(_) => Fold::Dynamic(Source::Assignment),
            Expression::StaticMemberExpression(member) if member.property.name == "length" => {
                return children(Shape::Length, &[&member.object]);
            }
            Expression::StaticMemberExpression(member) => self
                .answered_member(member)
                .unwrap_or(Fold::Dynamic(Source::Member)),
            Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::Super(_) => Fold::Dynamic(Source::Member),
            Expression::ChainExpression(chain) => Fold::Dynamic(match chain.expression {
                ChainElement::CallExpression(_) => Source::Call,
                _ => Source::Member,
            }),
            Expression::CallExpression(call) => match self.call(call) {
                Some((shape, parts)) => return children(shape, &parts),
                None => Fold::Dynamic(Source::Call),
            },
            Expression::NewExpression(_)
            | Expression::TaggedTemplateExpression(_)
            | Expression::ImportExpression(_) => Fold::Dynamic(Source::Call),
            Expression::AwaitExpression(_) => Fold::Dynamic(Source::Await),
            Expression::YieldExpression(_) => Fold::Dynamic(Source::Yield),
            Expression::ThisExpression(_) => Fold::Dynamic(Source::This),
            Expression::ImportMeta(_) | Expression::NewTarget(_) => Fold::Dynamic(Source::Meta),
            Expression::JSXElement(_) | Expression::JSXFragment(_) => Fold::Dynamic(Source::Jsx),
        };
        Some(Node::Value(value))
    }

    /// A call the facts fold, with its parts: `.join(separator?)`, `.filter(Boolean)` and
    /// `.trim()` of anything (each folds on what its receiver is), `String(value?)` of the
    /// unshadowed global. No optional call, no spread argument.
    fn call<'e, 'a>(
        &self,
        call: &'e CallExpression<'a>,
    ) -> Option<(Shape<'e, 'a>, Vec<&'e Expression<'a>>)> {
        if call.optional
            || call
                .arguments
                .iter()
                .any(|argument| matches!(argument, Argument::SpreadElement(_)))
        {
            return None;
        }
        let global = |identifier: &IdentifierReference<'_>| {
            identifier.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
        };
        let arguments: Vec<&'e Expression<'a>> = call
            .arguments
            .iter()
            .filter_map(|argument| argument.as_expression())
            .collect();
        match &call.callee {
            Expression::StaticMemberExpression(member) if !member.optional => {
                let object = &member.object;
                match (member.property.name.as_str(), arguments.as_slice()) {
                    ("join", []) => Some((Shape::Join(false), vec![object])),
                    ("join", [separator]) => Some((Shape::Join(true), vec![object, separator])),
                    ("filter", [Expression::Identifier(boolean)])
                        if boolean.name == "Boolean" && global(boolean) =>
                    {
                        Some((Shape::Filter, vec![object]))
                    }
                    ("trim", []) => Some((Shape::Trim, vec![object])),
                    _ => None,
                }
            }
            Expression::Identifier(callee) if callee.name == "String" && global(callee) => {
                match arguments.as_slice() {
                    [] => Some((Shape::String(false), Vec::new())),
                    [value] => Some((Shape::String(true), vec![value])),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The answer an [`Outside`] gave for `member` ([`Outside::meta_env`],
    /// [`Outside::member`]): `import.meta.env.NAME`, or `ns.NAME` of a namespace import, with
    /// no optional link.
    fn answered_member(&self, member: &StaticMemberExpression<'_>) -> Option<Fold> {
        if member.optional || self.globals.is_empty() {
            return None;
        }
        let namespace = match &member.object {
            Expression::StaticMemberExpression(env)
                if !env.optional
                    && env.property.name == "env"
                    && matches!(env.object, Expression::ImportMeta(_)) =>
            {
                None
            }
            Expression::Identifier(identifier) => {
                let reference = identifier.reference_id.get()?;
                let symbol = self.scoping.get_reference(reference).symbol_id()?;
                if !self.scoping.symbol_flags(symbol).is_import() {
                    return None;
                }
                Some(symbol)
            }
            _ => return None,
        };
        self.globals
            .get(&member_key(namespace, &member.property.name))
            .cloned()
    }

    fn identifier(&self, identifier: &IdentifierReference<'_>) -> Node {
        let Some(reference) = identifier.reference_id.get() else {
            return Node::Value(Fold::Unknown);
        };
        let Some(symbol) = self.scoping.get_reference(reference).symbol_id() else {
            // A global: the three the realm does not let anyone write fold, and those the
            // build fixes ([`Outside::global`]).
            return Node::Value(match identifier.name.as_str() {
                "undefined" => Fold::prim(Prim::Undefined),
                "NaN" => Fold::prim(Prim::Number(f64::NAN)),
                "Infinity" => Fold::prim(Prim::Number(f64::INFINITY)),
                name => self
                    .globals
                    .get(name)
                    .cloned()
                    .unwrap_or(Fold::Dynamic(Source::Global)),
            });
        };
        if self.early.contains(&reference) {
            return Node::Value(Fold::Unknown);
        }
        let flags = self.scoping.symbol_flags(symbol);
        if flags.is_const_variable() {
            Node::Binding(symbol)
        } else if flags.is_import() {
            Node::Import(symbol)
        } else if self.parameters.contains(&symbol) {
            Node::Value(Fold::Dynamic(Source::Parameter))
        } else {
            Node::Value(Fold::Dynamic(Source::Binding))
        }
    }
}

/// What a translation holds that may rely on the realm's built-ins
/// ([`Values::relies_on_builtins`]): found while translating, so a translation without any
/// pays nothing more.
#[derive(Default)]
struct Builtins<'t> {
    /// The asked nodes whose answer relies on them (a question's translation).
    asked: Option<&'t FxHashSet<NodeId>>,
    /// The `const`s whose answer does (a question's translation).
    bindings: Option<&'t FxHashSet<SymbolId>>,
    /// The translation holds one of the folded calls, an operator on what may be an array, or
    /// a read of an answer that relies on them: [`relies`] then says which nodes do.
    found: bool,
    /// The translated nodes that stand for an asked node relying on them.
    leaves: Vec<u32>,
}

/// For each node of `ir` (children before parents), whether its answer relies on the realm's
/// built-ins: it is one of the folded calls, an operator or a template converting what may be
/// an array, one of `leaves`, a read of a `const` `binding` says does, or it has such a part.
fn relies(ir: &[Node], leaves: &[u32], binding: impl Fn(SymbolId) -> bool) -> Vec<bool> {
    let mut relies = vec![false; ir.len()];
    // Whether the node's value may be an array written in place.
    let mut array = vec![false; ir.len()];
    for leaf in leaves {
        relies[*leaf as usize] = true;
    }
    for (index, node) in ir.iter().enumerate() {
        let (part, converts, is_array) = {
            let relied = |at: &u32| relies[*at as usize];
            let arrays = |at: &u32| array[*at as usize];
            match node {
                Node::Value(value) => (
                    false,
                    false,
                    value.items().is_some_and(|items| {
                        items.iter().any(|item| matches!(item, Item::Array(_)))
                    }),
                ),
                Node::Binding(symbol) => (binding(*symbol), false, false),
                Node::Import(_) => (false, false, false),
                // `!` and `typeof` convert nothing.
                Node::Unary(operator, operand) => (
                    relied(operand),
                    arrays(operand)
                        && !matches!(operator, UnaryOperator::LogicalNot | UnaryOperator::Typeof),
                    false,
                ),
                Node::Binary(_, left, right) => (
                    relied(left) || relied(right),
                    arrays(left) || arrays(right),
                    false,
                ),
                Node::Logical(_, left, right) => (
                    relied(left) || relied(right),
                    false,
                    arrays(left) || arrays(right),
                ),
                Node::Conditional(test, consequent, alternate) => (
                    relied(test) || relied(consequent) || relied(alternate),
                    false,
                    arrays(consequent) || arrays(alternate),
                ),
                Node::Template(_, substitutions) => (
                    substitutions.iter().any(relied),
                    substitutions.iter().any(arrays),
                    false,
                ),
                Node::Length(object) => (relied(object), false, false),
                Node::Array(elements) => (elements.iter().any(relied), false, true),
                Node::Join(..) | Node::Filter(_) | Node::String(_) | Node::Trim(_) => {
                    (true, false, false)
                }
            }
        };
        relies[index] |= part || converts;
        array[index] = is_array;
    }
    relies
}

/// The candidate `const`s whose answer relies on the realm's built-ins: its initializer does
/// ([`relies`]), or reads one that does (through any chain of them, each `const` entered once).
/// `roots` are in the order translated: a `const`'s initializer is the nodes after the
/// previous root, up to its own.
fn builtin_bindings(ir: &[Node], roots: &[(SymbolId, u32)]) -> FxHashSet<SymbolId> {
    let own = relies(ir, &[], |_| false);
    let mut found: FxHashSet<SymbolId> = FxHashSet::default();
    // Who reads each `const`.
    let mut readers: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
    let mut work: Vec<SymbolId> = Vec::new();
    let mut start = 0usize;
    for (symbol, root) in roots {
        let end = *root as usize + 1;
        if own[*root as usize] && found.insert(*symbol) {
            work.push(*symbol);
        }
        for node in &ir[start.min(end)..end] {
            solid_kernel::work::tick();
            if let Node::Binding(read) = node {
                readers.entry(*read).or_default().push(*symbol);
            }
        }
        start = end;
    }
    while let Some(symbol) = work.pop() {
        solid_kernel::work::tick();
        for reader in readers.get(&symbol).map_or(&[][..], Vec::as_slice) {
            if found.insert(*reader) {
                work.push(*reader);
            }
        }
    }
    found
}

fn pop_index(done: &mut Vec<u32>) -> u32 {
    done.pop().expect("a translated child")
}

// ---------------------------------------------------------------------------------------------
// The fold.

/// A primitive while folding: [`Const`], with a string held as a [`Text`] (shared pieces). One
/// variant for every string, literal or computed, so no operation can tell them apart by shape.
#[derive(Clone, Debug)]
enum Prim {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Text),
}

impl Prim {
    fn from_const(value: Const) -> Prim {
        match value {
            Const::Undefined => Prim::Undefined,
            Const::Null => Prim::Null,
            Const::Bool(value) => Prim::Bool(value),
            Const::Number(value) => Prim::Number(value),
            Const::String(text) => Prim::String(Text::Leaf(text)),
            // Not a primitive: [`Item::from_const`] keeps arrays.
            Const::Array(_) => Prim::Undefined,
        }
    }

    #[inline]
    fn into_const(self, handed: &mut Handed) -> Const {
        match self {
            Prim::Undefined => Const::Undefined,
            Prim::Null => Const::Null,
            Prim::Bool(value) => Const::Bool(value),
            Prim::Number(value) => Const::Number(value),
            Prim::String(Text::Leaf(text)) => Const::String(text),
            Prim::String(Text::Join(join)) => Const::String(handed.flat(join)),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Prim::Undefined | Prim::Null => false,
            Prim::Bool(value) => *value,
            Prim::Number(value) => *value != 0.0 && !value.is_nan(),
            Prim::String(text) => text.len() > 0,
        }
    }

    fn nullish(&self) -> bool {
        matches!(self, Prim::Undefined | Prim::Null)
    }

    fn type_of(&self) -> &'static str {
        match self {
            Prim::Undefined => "undefined",
            Prim::Null => "object",
            Prim::Bool(_) => "boolean",
            Prim::Number(_) => "number",
            Prim::String(_) => "string",
        }
    }

    fn is_string(&self) -> bool {
        matches!(self, Prim::String(_))
    }

    /// JavaScript's `ToString`.
    fn to_part(&self) -> Part {
        match self {
            Prim::String(text) => Part::Text(text.clone()),
            Prim::Undefined => Part::Str("undefined".into()),
            Prim::Null => Part::Str("null".into()),
            Prim::Bool(value) => Part::Str(if *value { "true" } else { "false" }.into()),
            Prim::Number(value) => Part::Str(format_number(*value).into()),
        }
    }
}

// A string is one variant: `Prim` keeps `Const`'s size.
const _: () = assert!(std::mem::size_of::<Prim>() <= 24);

/// A part of a string being made ([`Text::concat`]): a kept string, or a primitive's short
/// `ToString`.
enum Part {
    Text(Text),
    Str(std::borrow::Cow<'static, str>),
}

impl Part {
    fn len(&self) -> usize {
        match self {
            Part::Text(text) => text.len(),
            Part::Str(text) => text.len(),
        }
    }

    fn into_text(self) -> Text {
        match self {
            Part::Text(text) => text,
            Part::Str(text) => Text::from(&*text),
        }
    }
}

impl PartialEq for Prim {
    /// SameValue: `Object.is`.
    fn eq(&self, other: &Prim) -> bool {
        match (self, other) {
            (Prim::Number(a), Prim::Number(b)) => {
                (a.is_nan() && b.is_nan())
                    || (a == b && a.is_sign_negative() == b.is_sign_negative())
            }
            (Prim::Undefined, Prim::Undefined) | (Prim::Null, Prim::Null) => true,
            (Prim::Bool(a), Prim::Bool(b)) => a == b,
            (Prim::String(a), Prim::String(b)) => a == b,
            _ => false,
        }
    }
}

/// Two neighbouring pieces of a computed string that fit in this many bytes together are
/// copied into one.
const CHUNK: usize = 128;

/// A computed string of at most this many bytes is one piece, copied (as cheap as a node),
/// when the copy is [`cheap`].
const SHORT: usize = 256;

/// The bytes a copy may take beyond twice the new ones ([`cheap`]).
const FREE: usize = 32;

/// Whether copying two pieces of `a` and `b` bytes into one costs at most what is new: the
/// longer is at most [`FREE`] bytes longer than the shorter, so the copy is at most twice the
/// shorter's bytes and [`FREE`] more. A string grown one short part at a time (a `+` chain of
/// constants, each prefix kept by node) then copies a bounded number of bytes per part, not
/// its whole prefix again (#87); the parts it is made of stay longer than [`FREE`] together.
fn cheap(a: usize, b: usize) -> bool {
    a.max(b) <= a.min(b) + FREE
}

/// A string the fold holds, at most [`MAX_TEXT`] bytes: one piece of text, or several
/// ([`Join`]). A computed string longer than [`SHORT`], or one whose copy is not [`cheap`],
/// shares the strings it is made of (a rope), so an answer costs a node and at most twice the
/// new bytes and [`FREE`] more of copied text, not a copy of its text: `const k = big + "y"`
/// adds a few dozen bytes, however long `big` is.
///
/// No two neighbouring pieces of a join are copied into one: they do not fit in one [`CHUNK`]
/// together, or the copy is not [`cheap`] (joining two strings merges the two pieces that meet
/// when both hold, and only those two are new neighbours); either way they hold more than
/// [`FREE`] bytes together, so a string has at most `2 × len / FREE + 1` pieces (513): reading
/// it ([`Text::pieces`]),
/// comparing it or copying it out costs its length plus that many pieces, within the
/// per-operation bound, however many parts it was made of.
#[derive(Clone)]
enum Text {
    Leaf(Arc<str>),
    Join(Arc<Join>),
}

/// Two pieces or more, none empty: the first and last at hand (an append or a prepend merges
/// with them without touching the rest), the ones between as a tree.
struct Join {
    /// UTF-8 bytes.
    len: usize,
    first: Arc<str>,
    middle: Option<Tree>,
    last: Arc<str>,
}

/// The middle pieces of a [`Join`], in order. As deep as it has pieces at most (about 510),
/// so it is walked and dropped recursively without risk.
#[derive(Clone)]
enum Tree {
    Piece(Arc<str>),
    Pair(Arc<(Tree, Tree)>),
}

impl Tree {
    fn piece(self) -> Arc<str> {
        match self {
            Tree::Piece(piece) => piece,
            Tree::Pair(_) => unreachable!("an end of a join is a piece"),
        }
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Text {
        Text::Leaf(text.into())
    }
}

/// The pieces of a [`Text`], in order.
struct Pieces<'t> {
    first: Option<&'t str>,
    middle: Trees<'t>,
    last: Option<&'t str>,
}

impl<'t> Iterator for Pieces<'t> {
    type Item = &'t str;

    fn next(&mut self) -> Option<&'t str> {
        solid_kernel::work::tick();
        if let Some(first) = self.first.take() {
            return Some(first);
        }
        while let Some(tree) = self.middle.pop() {
            match tree {
                Tree::Piece(piece) => return Some(piece),
                Tree::Pair(pair) => {
                    self.middle.push(&pair.1);
                    self.middle.push(&pair.0);
                }
            }
        }
        self.last.take()
    }
}

/// The subtrees [`Pieces`] has yet to read: a stack, on the stack while it is shallow (a
/// comparison allocates nothing).
struct Trees<'t> {
    shallow: [Option<&'t Tree>; Trees::SHALLOW],
    len: usize,
    deep: Vec<&'t Tree>,
}

impl<'t> Trees<'t> {
    const SHALLOW: usize = 16;

    fn new(tree: Option<&'t Tree>) -> Trees<'t> {
        let mut trees = Trees {
            shallow: [None; Trees::SHALLOW],
            len: 0,
            deep: Vec::new(),
        };
        if let Some(tree) = tree {
            trees.push(tree);
        }
        trees
    }

    fn push(&mut self, tree: &'t Tree) {
        if self.len < Trees::SHALLOW {
            self.shallow[self.len] = Some(tree);
            self.len += 1;
        } else {
            self.deep.push(tree);
        }
    }

    fn pop(&mut self) -> Option<&'t Tree> {
        if let Some(tree) = self.deep.pop() {
            return Some(tree);
        }
        self.len = self.len.checked_sub(1)?;
        self.shallow[self.len].take()
    }
}

impl Text {
    fn len(&self) -> usize {
        match self {
            Text::Leaf(text) => text.len(),
            Text::Join(join) => join.len,
        }
    }

    fn pieces(&self) -> Pieces<'_> {
        match self {
            Text::Leaf(leaf) => Pieces {
                first: Some(leaf),
                middle: Trees::new(None),
                last: None,
            },
            Text::Join(join) => Pieces {
                first: Some(&join.first),
                middle: Trees::new(join.middle.as_ref()),
                last: Some(&join.last),
            },
        }
    }

    /// The first piece, the pieces between (a join's), and the last piece when there are two
    /// or more.
    fn ends(&self) -> (&Arc<str>, Option<&Tree>, Option<&Arc<str>>) {
        match self {
            Text::Leaf(leaf) => (leaf, None, None),
            Text::Join(join) => (&join.first, join.middle.as_ref(), Some(&join.last)),
        }
    }

    /// JavaScript's `length`: UTF-16 code units.
    fn units(&self) -> usize {
        // A character is one unit, two from four UTF-8 bytes up: count the bytes that start
        // one, and those that start a long one again.
        self.pieces()
            .flat_map(str::bytes)
            .map(|byte| usize::from(byte & 0xC0 != 0x80) + usize::from(byte >= 0xF0))
            .sum()
    }

    /// The parts, in order; `None` beyond [`MAX_TEXT`].
    fn concat<const N: usize>(parts: [Part; N]) -> Option<Text> {
        let len: usize = parts.iter().map(Part::len).sum();
        let longest = parts.iter().map(Part::len).max().unwrap_or(0);
        if len > MAX_TEXT {
            return None;
        }
        let mut parts = parts.into_iter().filter(|part| part.len() > 0);
        let Some(first) = parts.next() else {
            return Some(Text::from(""));
        };
        if len == first.len() {
            return Some(first.into_text());
        }
        if len <= SHORT && cheap(longest, len - longest) {
            solid_kernel::work::add(len);
            let mut text = String::with_capacity(len);
            for part in std::iter::once(first).chain(parts) {
                match part {
                    Part::Text(part) => part.write(&mut text),
                    Part::Str(part) => text.push_str(&part),
                }
            }
            return Some(Text::Leaf(text.into()));
        }
        Some(parts.fold(first.into_text(), |text, part| {
            Text::join(&text, &part.into_text())
        }))
    }

    /// `left` then `right`, both non-empty, at most [`MAX_TEXT`] bytes together: one piece up
    /// to [`SHORT`] bytes when the copy is [`cheap`], otherwise a node, the two pieces that
    /// meet merged when they fit in a [`CHUNK`] and the copy is cheap (the pieces stay few,
    /// see [`Text`]).
    fn join(left: &Text, right: &Text) -> Text {
        let len = left.len() + right.len();
        solid_kernel::work::tick();
        if len <= SHORT && cheap(left.len(), right.len()) {
            let mut text = String::with_capacity(len);
            left.write(&mut text);
            right.write(&mut text);
            return Text::Leaf(text.into());
        }
        let (left_first, left_middle, left_last) = left.ends();
        let (right_first, right_middle, right_last) = right.ends();
        // The pieces that meet.
        let (a, b) = (left_last.unwrap_or(left_first), right_first);
        let (meet, meet_next) = if a.len() + b.len() <= CHUNK && cheap(a.len(), b.len()) {
            solid_kernel::work::add(a.len() + b.len());
            let mut text = String::with_capacity(a.len() + b.len());
            text.push_str(a);
            text.push_str(b);
            (text.into(), None)
        } else {
            (a.clone(), Some(b.clone()))
        };
        // Every piece in order, the middles as subtrees; at least two (two single pieces whose
        // copy is cheap and fits in a chunk were copied above).
        let mut segments = [
            left_last.map(|_| Tree::Piece(left_first.clone())),
            left_middle.cloned(),
            Some(Tree::Piece(meet)),
            meet_next.map(Tree::Piece),
            right_middle.cloned(),
            right_last.map(|last| Tree::Piece(last.clone())),
        ]
        .into_iter()
        .flatten();
        let first = segments.next().expect("a first piece").piece();
        let last = segments.next_back().expect("a last piece").piece();
        let middle = segments.reduce(|left, right| Tree::Pair(Arc::new((left, right))));
        Text::Join(Arc::new(Join {
            len,
            first,
            middle,
            last,
        }))
    }

    /// Appends the characters to `out`.
    fn write(&self, out: &mut String) {
        for piece in self.pieces() {
            solid_kernel::work::add(piece.len());
            out.push_str(piece);
        }
    }

    /// The characters, in one string (shared when the text is one piece).
    /// The text in one string, through `handed` for a join.
    fn into_arc(self, handed: &mut Handed) -> Arc<str> {
        match self {
            Text::Leaf(text) => text,
            Text::Join(join) => handed.flat(join),
        }
    }

    fn flat(&self) -> Arc<str> {
        match self {
            Text::Leaf(leaf) => leaf.clone(),
            Text::Join(join) => {
                let mut text = String::with_capacity(join.len);
                self.write(&mut text);
                text.into()
            }
        }
    }

    /// `StringToNumber`, read piece by piece: only the text between the leading and trailing
    /// white space is copied, and none once a character no numeric literal holds is met.
    fn to_number(&self) -> Option<f64> {
        // At most one read of the text.
        solid_kernel::work::add(self.len());
        let Text::Join(_) = self else {
            return string_to_number(&self.flat());
        };
        // A numeric literal holds only ASCII letters, digits, signs and points, and starts with
        // a digit, a sign, a point or `Infinity`'s `I`.
        let literal = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.');
        let mut core = String::new();
        let mut ended = false;
        for piece in self.pieces() {
            let mut rest = piece;
            if core.is_empty() {
                rest = rest.trim_start_matches(is_js_whitespace);
                match rest.as_bytes().first() {
                    None => continue,
                    Some(byte)
                        if byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.' | b'I') => {}
                    Some(_) => return Some(f64::NAN),
                }
            }
            if !ended {
                let end = rest
                    .bytes()
                    .position(|byte| !literal(byte))
                    .unwrap_or(rest.len());
                core.push_str(&rest[..end]);
                rest = &rest[end..];
                ended = !rest.is_empty();
            }
            if !rest.trim_start_matches(is_js_whitespace).is_empty() {
                return Some(f64::NAN);
            }
        }
        string_to_number(&core)
    }

    /// The text before `other`'s in UTF-16 code unit order.
    fn less(&self, other: &Text) -> bool {
        let Some((x, y)) = self.mismatch(other) else {
            return self.len() < other.len();
        };
        let at = first_difference(x.as_bytes(), y.as_bytes());
        // The bytes before are the same, so both characters start at the same place, and so
        // are their code units: these characters decide.
        let start = (0..=at)
            .rev()
            .find(|at| x.is_char_boundary(*at))
            .expect("a character starts");
        let (a, b) = (x[start..].chars().next(), y[start..].chars().next());
        let (Some(a), Some(b)) = (a, b) else {
            unreachable!("a character differs");
        };
        a.encode_utf16(&mut [0; 2]) < b.encode_utf16(&mut [0; 2])
    }

    /// Where the texts first differ, read piece by piece (no copy): two pieces' rests, at the
    /// same place in each text, whose first `min(len)` bytes differ; `None` when one text
    /// starts with the other.
    fn mismatch<'t>(&'t self, other: &'t Text) -> Option<(&'t str, &'t str)> {
        let (mut a, mut b) = (self.pieces(), other.pieces());
        let (mut x, mut y) = ("", "");
        loop {
            if x.is_empty() {
                x = a.next()?;
                continue;
            }
            if y.is_empty() {
                y = b.next()?;
                continue;
            }
            let n = x.len().min(y.len());
            solid_kernel::work::add(n);
            if x.as_bytes()[..n] != y.as_bytes()[..n] {
                return Some((x, y));
            }
            // A piece ends at `n` on one side, so a character does on both (the bytes before
            // are the same and each piece is whole characters).
            (x, y) = (&x[n..], &y[n..]);
        }
    }
}

/// The first index where `a` and `b` differ (they do, within the shorter), comparing blocks
/// first.
fn first_difference(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 32;
    let block = a
        .chunks(BLOCK)
        .zip(b.chunks(BLOCK))
        .position(|(p, q)| p[..p.len().min(q.len())] != q[..p.len().min(q.len())])
        .expect("a block differs");
    let start = block * BLOCK;
    start
        + a[start..]
            .iter()
            .zip(&b[start..])
            .position(|(p, q)| p != q)
            .expect("a byte differs")
}

impl PartialEq for Text {
    /// The same characters, read piece by piece up to the first difference (no copy).
    fn eq(&self, other: &Text) -> bool {
        match (self, other) {
            (Text::Leaf(a), Text::Leaf(b)) => {
                solid_kernel::work::add(a.len().min(b.len()));
                a == b
            }
            (Text::Join(a), Text::Join(b)) if Arc::ptr_eq(a, b) => true,
            _ => self.len() == other.len() && self.mismatch(other).is_none(),
        }
    }
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.flat().fmt(f)
    }
}

/// The joins last handed out ([`Value`]), with their text in one string: a caller asking again
/// about a computed string, or about several expressions that read one `const` holding it,
/// gets it without a copy. A few at most (bounded memory); the text is the same either way.
#[derive(Default)]
struct Handed(Vec<(Arc<Join>, Arc<str>)>);

impl Handed {
    const KEPT: usize = 4;

    fn flat(&mut self, join: Arc<Join>) -> Arc<str> {
        if let Some((_, text)) = self.0.iter().find(|(kept, _)| Arc::ptr_eq(kept, &join)) {
            return text.clone();
        }
        let text = Text::Join(join.clone()).flat();
        if self.0.len() == Handed::KEPT {
            self.0.remove(0);
        }
        self.0.push((join, text.clone()));
        text
    }
}

impl std::fmt::Debug for Handed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Handed").field(&self.0.len()).finish()
    }
}

/// A value while folding: one item, a few, or not known.
#[derive(Clone, Debug)]
enum Fold {
    One(Item),
    /// Two to [`MAX_ONE_OF`] items, none the same.
    Many(Vec<Item>),
    Dynamic(Source),
    Unknown,
}

/// A value the fold holds: a primitive, an array of primitives written in place
/// ([`Const::Array`]), or an object it knows nothing else about.
#[derive(Clone, Debug)]
enum Item {
    Prim(Prim),
    Array(Arc<[Prim]>),
    Object { function: bool },
}

impl Item {
    fn from_const(value: Const) -> Item {
        match value {
            Const::Array(items) => Item::Array(
                items
                    .iter()
                    .cloned()
                    .map(Prim::from_const)
                    .collect::<Vec<_>>()
                    .into(),
            ),
            value => Item::Prim(Prim::from_const(value)),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Item::Prim(value) => value.truthy(),
            Item::Array(_) | Item::Object { .. } => true,
        }
    }

    /// JavaScript's `ToPrimitive` with the realm's built-ins: a primitive is itself, an array
    /// of primitives its `join(",")` (`Array.prototype.toString`); `None` for any other object
    /// (its own `valueOf` or `toString` may run) or a text past [`MAX_TEXT`].
    fn to_primitive(&self) -> Option<Prim> {
        match self {
            Item::Prim(value) => Some(value.clone()),
            Item::Array(items) => join_items(items, &Part::Str(",".into())).map(Prim::String),
            Item::Object { .. } => None,
        }
    }

    fn nullish(&self) -> bool {
        matches!(self, Item::Prim(value) if value.nullish())
    }

    fn same(&self, other: &Item) -> bool {
        match (self, other) {
            (Item::Prim(a), Item::Prim(b)) => a == b,
            (Item::Object { function: a }, Item::Object { function: b }) => a == b,
            (Item::Array(a), Item::Array(b)) => a == b,
            _ => false,
        }
    }
}

/// What an operation on items gives.
enum Out {
    Item(Item),
    Dynamic(Source),
    Unknown,
    /// The operation throws on this item: it gives no value.
    Throws,
}

impl From<Prim> for Out {
    fn from(value: Prim) -> Self {
        Out::Item(Item::Prim(value))
    }
}

impl Fold {
    fn prim(value: Prim) -> Fold {
        Fold::One(Item::Prim(value))
    }

    /// What a global the build fixes holds ([`Global`]).
    fn global(global: Global) -> Fold {
        match global {
            Global::Absent => Fold::prim(Prim::Undefined),
            Global::Object => Fold::One(Item::Object { function: false }),
        }
    }

    fn boolean() -> Fold {
        Fold::Many(vec![
            Item::Prim(Prim::Bool(false)),
            Item::Prim(Prim::Bool(true)),
        ])
    }

    /// Whether every item is truthy (`Some(true)`) or every one falsy (`Some(false)`).
    fn truthy(&self) -> Option<bool> {
        let items = self.items()?;
        let first = items.first()?.truthy();
        items
            .iter()
            .all(|item| item.truthy() == first)
            .then_some(first)
    }

    fn items(&self) -> Option<&[Item]> {
        match self {
            Fold::One(item) => Some(std::slice::from_ref(item)),
            Fold::Many(items) => Some(items),
            _ => None,
        }
    }

    fn from_value(value: Value) -> Fold {
        match value {
            Value::Known(value) => Fold::One(Item::from_const(value)),
            Value::OneOf(values) => {
                let mut fold = Fold::Unknown;
                for (index, value) in values.into_vec().into_iter().enumerate() {
                    let value = Fold::One(Item::from_const(value));
                    fold = if index == 0 { value } else { fold.union(value) };
                }
                fold
            }
            Value::Dynamic(source) => Fold::Dynamic(source),
            Value::Unknown => Fold::Unknown,
        }
    }

    fn into_value(self, handed: &mut Handed) -> Value {
        let mut prim = |item: Item| match item {
            Item::Prim(value) => Some(value.into_const(handed)),
            Item::Array(items) => Some(Const::Array(
                items
                    .iter()
                    .map(|item| item.clone().into_const(handed))
                    .collect::<Vec<_>>()
                    .into(),
            )),
            Item::Object { .. } => None,
        };
        match self {
            Fold::One(item) => prim(item).map_or(Value::Dynamic(Source::Object), Value::Known),
            Fold::Many(items) => items
                .into_iter()
                .map(prim)
                .collect::<Option<Vec<_>>>()
                .map_or(Value::Dynamic(Source::Object), |values| {
                    Value::OneOf(values.into_boxed_slice())
                }),
            Fold::Dynamic(source) => Value::Dynamic(source),
            Fold::Unknown => Value::Unknown,
        }
    }

    /// The value is one of `self`'s or one of `other`'s.
    fn union(self, other: Fold) -> Fold {
        match (self, other) {
            (Fold::Unknown, _) | (_, Fold::Unknown) => Fold::Unknown,
            (Fold::Dynamic(a), Fold::Dynamic(b)) => Fold::Dynamic(a.merge(b)),
            (Fold::Dynamic(source), _) | (_, Fold::Dynamic(source)) => Fold::Dynamic(source),
            (left, right) => {
                let mut items = match left {
                    Fold::One(item) => vec![item],
                    Fold::Many(items) => items,
                    _ => unreachable!(),
                };
                for item in right.items().expect("items").iter() {
                    if !items.iter().any(|known| known.same(item)) {
                        items.push(item.clone());
                    }
                }
                Fold::collect(items)
            }
        }
    }

    fn collect(mut items: Vec<Item>) -> Fold {
        match items.len() {
            0 => Fold::Unknown,
            1 => Fold::One(items.pop().expect("one item")),
            n if n <= MAX_ONE_OF => Fold::Many(items),
            _ => Fold::Dynamic(Source::Choice),
        }
    }

    /// `op` over each item.
    fn map(self, op: impl Fn(&Item) -> Out) -> Fold {
        match self {
            Fold::Dynamic(source) => Fold::Dynamic(source),
            Fold::Unknown => Fold::Unknown,
            Fold::One(item) => match op(&item) {
                Out::Item(item) => Fold::One(item),
                Out::Dynamic(source) => Fold::Dynamic(source),
                Out::Unknown | Out::Throws => Fold::Unknown,
            },
            Fold::Many(items) => Fold::outcomes(items.iter().map(op)),
        }
    }

    /// `op` over each pair of items.
    fn map2(left: Fold, right: Fold, op: impl Fn(&Item, &Item) -> Out) -> Fold {
        match (left, right) {
            (Fold::Unknown, _) | (_, Fold::Unknown) => Fold::Unknown,
            (Fold::Dynamic(a), Fold::Dynamic(b)) => Fold::Dynamic(a.merge(b)),
            (Fold::Dynamic(source), _) | (_, Fold::Dynamic(source)) => Fold::Dynamic(source),
            (left, right) => {
                let (left, right) = (left.items().expect("items"), right.items().expect("items"));
                Fold::outcomes(
                    left.iter()
                        .flat_map(|a| right.iter().map(move |b| (a, b)))
                        .map(|(a, b)| op(a, b)),
                )
            }
        }
    }

    fn outcomes(outcomes: impl Iterator<Item = Out>) -> Fold {
        let mut items: Vec<Item> = Vec::new();
        let mut dynamic: Option<Source> = None;
        for outcome in outcomes {
            match outcome {
                Out::Unknown => return Fold::Unknown,
                Out::Throws => {}
                Out::Dynamic(source) => {
                    dynamic = Some(dynamic.map_or(source, |known| known.merge(source)))
                }
                Out::Item(item) => {
                    if !items.iter().any(|known| known.same(&item)) {
                        items.push(item);
                    }
                }
            }
        }
        match dynamic {
            Some(source) => Fold::Dynamic(source),
            None => Fold::collect(items),
        }
    }
}

/// A step of the fold's explicit stack.
enum Task {
    Fold(u32),
    /// Pops the initializer's answer, keeps it for the binding, and pushes it back.
    Store(SymbolId),
    Unary(UnaryOperator),
    Binary(BinaryOperator),
    /// Pops the left operand; folds the right one if any left item lets it through.
    Logical(LogicalOperator, u32),
    /// Pops the right operand and joins it with what the left one kept.
    Join(Option<Fold>),
    /// Pops the test; folds the branch(es) it selects.
    Conditional(u32, u32),
    /// Pops two answers and pushes their union.
    Union,
    /// Pops a template's substitutions and pushes its text.
    Template(u32),
    /// Pops a member's object and pushes its `length`.
    Length,
    /// Pops an array literal's elements and pushes the array.
    Array(u32),
    /// Pops a `join`'s receiver (and separator) and pushes the text.
    Joined(bool),
    /// Pops a `filter(Boolean)`'s receiver.
    Filter,
    /// Pops `String`'s argument, if any.
    String(bool),
    /// Pops a `trim`'s receiver.
    Trim,
}

/// The fold of the module's `const`s, each initializer once (a read of a `const` not yet
/// folded folds its initializer first).
struct Engine<'t> {
    ir: &'t [Node],
    imported: &'t FxHashMap<SymbolId, Fold>,
    bindings: &'t mut FxHashMap<SymbolId, Fold>,
    /// Each candidate's initializer in `ir`.
    roots: &'t FxHashMap<SymbolId, u32>,
    /// Bindings whose initializer is being folded (a cycle answers `Unknown`).
    pending: FxHashSet<SymbolId>,
}

impl Engine<'_> {
    fn folded(&self, symbol: SymbolId) -> bool {
        self.bindings.contains_key(&symbol)
    }

    /// Folds the node `root` (the initializer of `binding`, kept in the table, when given).
    fn run(&mut self, root: u32, binding: Option<SymbolId>) -> Fold {
        let mut tasks: Vec<Task> = Vec::new();
        let mut stack: Vec<Fold> = Vec::new();
        if let Some(symbol) = binding {
            self.begin(symbol);
            tasks.push(Task::Store(symbol));
        }
        tasks.push(Task::Fold(root));
        while let Some(task) = tasks.pop() {
            solid_kernel::work::tick();
            match task {
                Task::Fold(node) => self.step(node, &mut tasks, &mut stack),
                Task::Store(symbol) => {
                    let value = stack.last().cloned().unwrap_or(Fold::Unknown);
                    self.pending.remove(&symbol);
                    self.bindings.insert(symbol, value);
                }
                Task::Unary(operator) => {
                    let operand = pop(&mut stack);
                    stack.push(unary(operator, operand));
                }
                Task::Binary(operator) => {
                    let right = pop(&mut stack);
                    let left = pop(&mut stack);
                    stack.push(binary(operator, left, right));
                }
                Task::Logical(operator, right) => {
                    let left = pop(&mut stack);
                    match logical(operator, left) {
                        Ok(value) => stack.push(value),
                        Err(kept) => {
                            tasks.push(Task::Join(kept));
                            tasks.push(Task::Fold(right));
                        }
                    }
                }
                Task::Join(kept) => {
                    let right = pop(&mut stack);
                    stack.push(match kept {
                        Some(kept) => kept.union(right),
                        None => right,
                    });
                }
                Task::Conditional(consequent, alternate) => {
                    let test = pop(&mut stack);
                    match test.truthy() {
                        Some(true) => tasks.push(Task::Fold(consequent)),
                        Some(false) => tasks.push(Task::Fold(alternate)),
                        None => {
                            tasks.push(Task::Union);
                            tasks.push(Task::Fold(alternate));
                            tasks.push(Task::Fold(consequent));
                        }
                    }
                }
                Task::Union => {
                    let right = pop(&mut stack);
                    let left = pop(&mut stack);
                    stack.push(left.union(right));
                }
                Task::Template(node) => {
                    let Node::Template(quasis, substitutions) = &self.ir[node as usize] else {
                        unreachable!("a template node")
                    };
                    let at = stack.len() - substitutions.len();
                    let values = stack.split_off(at);
                    stack.push(template(quasis, values));
                }
                Task::Length => {
                    let object = pop(&mut stack);
                    stack.push(length(object));
                }
                Task::Array(node) => {
                    let Node::Array(elements) = &self.ir[node as usize] else {
                        unreachable!("an array node")
                    };
                    let at = stack.len() - elements.len();
                    let values = stack.split_off(at);
                    stack.push(array(values));
                }
                Task::Joined(separator) => {
                    let separator = separator.then(|| pop(&mut stack));
                    let object = pop(&mut stack);
                    stack.push(join(object, separator));
                }
                Task::Filter => {
                    let object = pop(&mut stack);
                    stack.push(filter_boolean(object));
                }
                Task::String(argument) => {
                    let value = argument.then(|| pop(&mut stack));
                    stack.push(string(value));
                }
                Task::Trim => {
                    let object = pop(&mut stack);
                    stack.push(trim(object));
                }
            }
        }
        stack.pop().unwrap_or(Fold::Unknown)
    }

    fn begin(&mut self, symbol: SymbolId) {
        self.pending.insert(symbol);
    }

    /// Schedules the fold of `node`, or pushes its answer.
    fn step(&mut self, node: u32, tasks: &mut Vec<Task>, stack: &mut Vec<Fold>) {
        let value = match &self.ir[node as usize] {
            Node::Value(value) => value.clone(),
            Node::Binding(symbol) => match self.binding(*symbol) {
                Ok(value) => decay(value),
                Err(root) => {
                    self.begin(*symbol);
                    tasks.push(Task::Store(*symbol));
                    tasks.push(Task::Fold(root));
                    return;
                }
            },
            Node::Import(symbol) => self
                .imported
                .get(symbol)
                .cloned()
                .unwrap_or(Fold::Dynamic(Source::Import)),
            Node::Unary(operator, operand) => {
                tasks.push(Task::Unary(*operator));
                tasks.push(Task::Fold(*operand));
                return;
            }
            Node::Binary(operator, left, right) => {
                tasks.push(Task::Binary(*operator));
                tasks.push(Task::Fold(*right));
                tasks.push(Task::Fold(*left));
                return;
            }
            Node::Logical(operator, left, right) => {
                tasks.push(Task::Logical(*operator, *right));
                tasks.push(Task::Fold(*left));
                return;
            }
            Node::Conditional(test, consequent, alternate) => {
                tasks.push(Task::Conditional(*consequent, *alternate));
                tasks.push(Task::Fold(*test));
                return;
            }
            Node::Template(_, substitutions) => {
                tasks.push(Task::Template(node));
                for substitution in substitutions.iter().rev() {
                    tasks.push(Task::Fold(*substitution));
                }
                return;
            }
            Node::Length(object) => {
                tasks.push(Task::Length);
                tasks.push(Task::Fold(*object));
                return;
            }
            Node::Array(elements) => {
                tasks.push(Task::Array(node));
                for element in elements.iter().rev() {
                    tasks.push(Task::Fold(*element));
                }
                return;
            }
            Node::Join(object, separator) => {
                tasks.push(Task::Joined(separator.is_some()));
                if let Some(separator) = separator {
                    tasks.push(Task::Fold(*separator));
                }
                tasks.push(Task::Fold(*object));
                return;
            }
            Node::Filter(object) => {
                tasks.push(Task::Filter);
                tasks.push(Task::Fold(*object));
                return;
            }
            Node::String(value) => {
                tasks.push(Task::String(value.is_some()));
                if let Some(value) = value {
                    tasks.push(Task::Fold(*value));
                }
                return;
            }
            Node::Trim(object) => {
                tasks.push(Task::Trim);
                tasks.push(Task::Fold(*object));
                return;
            }
        };
        stack.push(value);
    }

    /// A `const`'s answer, or (`Err`) its initializer to fold first.
    fn binding(&self, symbol: SymbolId) -> Result<Fold, u32> {
        if let Some(value) = self.bindings.get(&symbol) {
            return Ok(value.clone());
        }
        if self.pending.contains(&symbol) {
            return Ok(Fold::Unknown);
        }
        match self.roots.get(&symbol) {
            Some(root) => Err(*root),
            None => Ok(Fold::Dynamic(Source::Binding)),
        }
    }
}

/// The strings a fold holds, when every one of its items is a string.
fn known_strings(fold: &Fold) -> Option<Vec<&Text>> {
    fold.items()?
        .iter()
        .map(|item| match item {
            Item::Prim(Prim::String(text)) => Some(text),
            _ => None,
        })
        .collect()
}

/// The longest start every one of `texts` shares (at a character boundary).
fn common_start(texts: &[&Text]) -> Text {
    let mut first = String::new();
    texts[0].write(&mut first);
    let mut end = first.len();
    let mut other = String::new();
    for text in &texts[1..] {
        other.clear();
        text.write(&mut other);
        let (a, b) = (&first.as_bytes()[..end], other.as_bytes());
        let shared = a.len().min(b.len());
        // One may start with the other (`first_difference` needs them to differ).
        end = if a[..shared] == b[..shared] {
            shared
        } else {
            first_difference(a, b)
        };
    }
    while !first.is_char_boundary(end) {
        end -= 1;
    }
    Text::from(&first[..end])
}

/// The start a fold alone gives: the whole string, or the common start of a few.
fn fold_start(fold: &Fold) -> Option<Text> {
    let texts = known_strings(fold)?;
    match texts.as_slice() {
        [one] => Some((*one).clone()),
        _ => Some(common_start(&texts)),
    }
}

/// The parts, in order, cut at the last that fits in [`MAX_TEXT`].
fn start_concat(parts: Vec<Part>) -> Text {
    let mut text = Text::from("");
    for part in parts {
        match Text::concat([Part::Text(text.clone()), part]) {
            Some(longer) => text = longer,
            None => break,
        }
    }
    text
}

/// The known start of `node`, the `index`-th of a translation, beyond what its fold gives
/// ([`fold_start`]), from its operands' folds and starts (before it: an operand's start is its
/// entry in `starts`, else its fold's) and the candidate `const`s' (`binding`):
/// [`Values::prefix`]. `None` where the fold gives it, or nothing does.
fn start_of(
    node: &Node,
    index: usize,
    folds: &[Fold],
    starts: &[Option<Text>],
    binding: impl Fn(SymbolId) -> Option<Text>,
) -> Option<Text> {
    if known_strings(&folds[index]).is_some() {
        return None;
    }
    let whole = |at: u32| match &folds[at as usize] {
        Fold::One(Item::Prim(Prim::String(text))) => Some(text.clone()),
        _ => None,
    };
    let start = |at: u32| {
        starts[at as usize]
            .clone()
            .or_else(|| fold_start(&folds[at as usize]))
    };
    match node {
        Node::Binding(symbol) => binding(*symbol),
        Node::Binary(BinaryOperator::Addition, left, right) => {
            let right_start = start(*right);
            if let Some(left_text) = whole(*left) {
                // A string followed by `right`'s `ToString`.
                let mut parts = vec![Part::Text(left_text)];
                parts.extend(right_start.map(Part::Text));
                return Some(start_concat(parts));
            }
            if let Some(left_start) = start(*left) {
                return Some(left_start);
            }
            // A primitive followed by a string.
            match (&folds[*left as usize], right_start) {
                (Fold::One(Item::Prim(prim)), Some(right_start)) => {
                    Some(start_concat(vec![prim.to_part(), Part::Text(right_start)]))
                }
                _ => None,
            }
        }
        Node::Template(quasis, substitutions) => {
            let mut parts = vec![Part::Text(quasis.first()?.clone()?)];
            for (substitution, quasi) in substitutions.iter().zip(quasis.iter().skip(1)) {
                match &folds[*substitution as usize] {
                    Fold::One(Item::Prim(prim)) => parts.push(prim.to_part()),
                    _ => {
                        parts.extend(start(*substitution).map(Part::Text));
                        break;
                    }
                }
                match quasi {
                    Some(quasi) => parts.push(Part::Text(quasi.clone())),
                    None => break,
                }
            }
            Some(start_concat(parts))
        }
        _ => None,
    }
}

/// The candidate `const`s' known starts ([`Values::prefix`]), by symbol: one fold of their
/// initializers and one pass over them in order.
fn const_starts(
    ir: &[Node],
    roots: &[(SymbolId, u32)],
    imported: &FxHashMap<SymbolId, Fold>,
    bindings: &FxHashMap<SymbolId, Fold>,
) -> FxHashMap<SymbolId, Text> {
    let folds = fold_all(ir, imported, bindings);
    let roots: FxHashMap<u32, SymbolId> = roots
        .iter()
        .map(|(symbol, root)| (*root, *symbol))
        .collect();
    let mut found: FxHashMap<SymbolId, Text> = FxHashMap::default();
    let mut starts: Vec<Option<Text>> = Vec::with_capacity(ir.len());
    for (index, node) in ir.iter().enumerate() {
        solid_kernel::work::tick();
        let start = start_of(node, index, &folds, &starts, |symbol| {
            found.get(&symbol).cloned()
        });
        if let Some(symbol) = roots.get(&(index as u32))
            && let Some(start) = &start
        {
            found.insert(*symbol, start.clone());
        }
        starts.push(start);
    }
    found
}

/// Every node's known start in a question's `ir` ([`Values::prefix`]), in order: a part
/// answered from memory (`known`, by index) keeps its start.
fn starts_all(
    ir: &[Node],
    folds: &[Fold],
    known: &FxHashMap<u32, Text>,
    bindings: &FxHashMap<SymbolId, Text>,
) -> Vec<Option<Text>> {
    let mut starts: Vec<Option<Text>> = Vec::with_capacity(ir.len());
    for (index, node) in ir.iter().enumerate() {
        solid_kernel::work::tick();
        let start = match known.get(&(index as u32)) {
            Some(start) => Some(start.clone()),
            None => start_of(node, index, folds, &starts, |symbol| {
                bindings.get(&symbol).cloned()
            }),
        };
        starts.push(start);
    }
    starts
}

fn pop(stack: &mut Vec<Fold>) -> Fold {
    stack.pop().unwrap_or(Fold::Unknown)
}

/// Folds every node of a question's `ir` once, in order (a node's children come before it),
/// over the finished `const` table: each part's answer, the branches a decided condition or
/// operator does not take included (an answer of their own, with the same cost bound).
fn fold_all(
    ir: &[Node],
    imported: &FxHashMap<SymbolId, Fold>,
    bindings: &FxHashMap<SymbolId, Fold>,
) -> Vec<Fold> {
    let mut folds: Vec<Fold> = Vec::with_capacity(ir.len());
    for node in ir {
        solid_kernel::work::tick();
        let at = |index: &u32| folds[*index as usize].clone();
        let value = match node {
            Node::Value(value) => value.clone(),
            Node::Binding(symbol) => decay(
                bindings
                    .get(symbol)
                    .cloned()
                    .unwrap_or(Fold::Dynamic(Source::Binding)),
            ),
            Node::Import(symbol) => imported
                .get(symbol)
                .cloned()
                .unwrap_or(Fold::Dynamic(Source::Import)),
            Node::Unary(operator, operand) => unary(*operator, at(operand)),
            Node::Binary(operator, left, right) => binary(*operator, at(left), at(right)),
            Node::Logical(operator, left, right) => match logical(*operator, at(left)) {
                Ok(value) => value,
                Err(Some(kept)) => kept.union(at(right)),
                Err(None) => at(right),
            },
            Node::Conditional(test, consequent, alternate) => {
                match folds[*test as usize].truthy() {
                    Some(true) => at(consequent),
                    Some(false) => at(alternate),
                    None => at(consequent).union(at(alternate)),
                }
            }
            Node::Template(quasis, substitutions) => {
                template(quasis, substitutions.iter().map(at).collect())
            }
            Node::Length(object) => length(at(object)),
            Node::Array(elements) => array(elements.iter().map(at).collect()),
            Node::Join(object, separator) => join(at(object), separator.as_ref().map(at)),
            Node::Filter(object) => filter_boolean(at(object)),
            Node::String(value) => string(value.as_ref().map(at)),
            Node::Trim(object) => trim(at(object)),
        };
        folds.push(value);
    }
    folds
}

/// A member `length` of each item.
fn length(object: Fold) -> Fold {
    object.map(|item| match item {
        Item::Prim(Prim::String(text)) => Prim::Number(text.units() as f64).into(),
        Item::Array(items) => Prim::Number(items.len() as f64).into(),
        // `undefined.length` throws: no value.
        Item::Prim(Prim::Undefined | Prim::Null) => Out::Throws,
        _ => Out::Dynamic(Source::Member),
    })
}

/// `Array.prototype.join` over primitives: `null` and `undefined` as nothing, the others'
/// `ToString`, `separator` between; `None` past [`MAX_TEXT`]. One text grown item by item
/// (each step bounded by the text's length, which is bounded).
fn join_items(items: &[Prim], separator: &Part) -> Option<Text> {
    let separator = match separator {
        Part::Text(text) => Part::Text(text.clone()),
        Part::Str(text) => Part::Str(text.clone()),
    };
    let part = |item: &Prim| match item {
        Prim::Undefined | Prim::Null => Part::Str("".into()),
        item => item.to_part(),
    };
    let mut text = Text::from("");
    for (index, item) in items.iter().enumerate() {
        let sep = if index == 0 {
            Part::Str("".into())
        } else {
            match &separator {
                Part::Text(text) => Part::Text(text.clone()),
                Part::Str(text) => Part::Str(text.clone()),
            }
        };
        text = Text::concat([Part::Text(text), sep, part(item)])?;
    }
    Some(text)
}

/// An array literal's value from its elements' (a hole is `undefined`): an array of
/// primitives for each combination, at most [`MAX_ONE_OF`] of them; any element that may be
/// an object, or not known, leaves an object the facts know nothing else about.
fn array(elements: Vec<Fold>) -> Fold {
    let object = Fold::One(Item::Object { function: false });
    let mut combinations: Vec<Vec<Prim>> = vec![Vec::with_capacity(elements.len())];
    for element in elements {
        let Some(items) = element.items() else {
            return object;
        };
        let mut next = Vec::with_capacity(combinations.len() * items.len());
        for combination in &combinations {
            for item in items {
                let Item::Prim(value) = item else {
                    return object;
                };
                let mut grown = combination.clone();
                grown.push(value.clone());
                next.push(grown);
            }
        }
        if next.len() > MAX_ONE_OF {
            return object;
        }
        combinations = next;
    }
    Fold::collect(
        combinations
            .into_iter()
            .map(|items| Item::Array(items.into()))
            .collect(),
    )
}

/// An array read through a binding is an object the facts know nothing else about: another
/// module, a method or an alias may have changed its items since it was written.
fn decay(fold: Fold) -> Fold {
    let decayed = |item: Item| match item {
        Item::Array(_) => Item::Object { function: false },
        item => item,
    };
    match fold {
        Fold::One(item) => Fold::One(decayed(item)),
        Fold::Many(items) => {
            let mut kept: Vec<Item> = Vec::with_capacity(items.len());
            for item in items.into_iter().map(decayed) {
                if !kept.iter().any(|known| known.same(&item)) {
                    kept.push(item);
                }
            }
            Fold::collect(kept)
        }
        fold => fold,
    }
}

/// `array.join(separator)` (`,` when there is none, or it is `undefined`).
fn join(array: Fold, separator: Option<Fold>) -> Fold {
    let separator = separator.unwrap_or(Fold::prim(Prim::Undefined));
    Fold::map2(array, separator, |array, separator| {
        let Item::Array(items) = array else {
            return Out::Dynamic(Source::Call);
        };
        let separator = match separator {
            Item::Prim(Prim::Undefined) => Part::Str(",".into()),
            item => match item.to_primitive() {
                Some(value) => value.to_part(),
                None => return Out::Dynamic(Source::Call),
            },
        };
        match join_items(items, &separator) {
            Some(text) => Prim::String(text).into(),
            None => Out::Unknown,
        }
    })
}

/// `array.filter(Boolean)` (the unshadowed global): its truthy items.
fn filter_boolean(array: Fold) -> Fold {
    array.map(|item| match item {
        Item::Array(items) => Out::Item(Item::Array(
            items
                .iter()
                .filter(|item| item.truthy())
                .cloned()
                .collect::<Vec<_>>()
                .into(),
        )),
        _ => Out::Dynamic(Source::Call),
    })
}

/// `String(value)` (the unshadowed global; `String()` is `""`).
fn string(value: Option<Fold>) -> Fold {
    let Some(value) = value else {
        return Fold::prim(Prim::String(Text::from("")));
    };
    value.map(|item| match item.to_primitive() {
        Some(value) => match value.to_part() {
            Part::Text(text) => Prim::String(text).into(),
            Part::Str(text) => Prim::String(Text::from(&*text)).into(),
        },
        None if matches!(item, Item::Object { .. }) => Out::Dynamic(Source::Call),
        None => Out::Unknown,
    })
}

/// JavaScript's white space and line terminators (`String.prototype.trim`'s, and `\s`).
pub fn js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'
            | '\u{A}'
            | '\u{B}'
            | '\u{C}'
            | '\u{D}'
            | '\u{20}'
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `string.trim()`.
fn trim(value: Fold) -> Fold {
    value.map(|item| match item {
        Item::Prim(Prim::String(text)) => {
            let flat = text.flat();
            let trimmed = flat.trim_matches(js_space);
            if trimmed.len() == flat.len() {
                Prim::String(text.clone()).into()
            } else {
                Prim::String(Text::from(trimmed)).into()
            }
        }
        // `trim` of anything else is no string method (or a user one).
        _ => Out::Dynamic(Source::Call),
    })
}

// ---------------------------------------------------------------------------------------------
// JavaScript's operations on primitives.

fn unary(operator: UnaryOperator, operand: Fold) -> Fold {
    match operator {
        UnaryOperator::LogicalNot => {
            if operand.items().is_none() {
                return Fold::boolean();
            }
            operand.map(|item| Prim::Bool(!item.truthy()).into())
        }
        UnaryOperator::Typeof => operand.map(|item| {
            let name = match item {
                Item::Prim(value) => value.type_of(),
                Item::Object { function: true } => "function",
                Item::Array(_) | Item::Object { function: false } => "object",
            };
            Prim::String(name.into()).into()
        }),
        UnaryOperator::UnaryNegation => operand.map(|item| match number(item) {
            Num::Known(value) => Prim::Number(-value).into(),
            Num::Other(out) => out,
        }),
        UnaryOperator::UnaryPlus => operand.map(|item| match number(item) {
            Num::Known(value) => Prim::Number(value).into(),
            Num::Other(out) => out,
        }),
        UnaryOperator::BitwiseNot => operand.map(|item| match number(item) {
            Num::Known(value) => Prim::Number(f64::from(!to_int32(value))).into(),
            Num::Other(out) => out,
        }),
        UnaryOperator::Void => Fold::prim(Prim::Undefined),
        UnaryOperator::Delete => Fold::boolean(),
    }
}

/// A primitive's number, or what to answer instead.
enum Num {
    Known(f64),
    Other(Out),
}

fn number(item: &Item) -> Num {
    match item {
        Item::Prim(value) => match to_number(value) {
            Some(number) => Num::Known(number),
            None => Num::Other(Out::Unknown),
        },
        // An array's is its text's number.
        Item::Array(_) => match item.to_primitive().as_ref().and_then(to_number) {
            Some(number) => Num::Known(number),
            None => Num::Other(Out::Unknown),
        },
        // `ToPrimitive` calls the object's `valueOf`/`toString`.
        Item::Object { .. } => Num::Other(Out::Dynamic(Source::Object)),
    }
}

fn binary(operator: BinaryOperator, left: Fold, right: Fold) -> Fold {
    use BinaryOperator as B;
    match operator {
        B::Equality
        | B::Inequality
        | B::StrictEquality
        | B::StrictInequality
        | B::LessThan
        | B::GreaterThan
        | B::LessEqualThan
        | B::GreaterEqualThan => {
            let folded = Fold::map2(left, right, |a, b| match compare(operator, a, b) {
                Some(result) => Prim::Bool(result).into(),
                None => Out::Unknown,
            });
            // A comparison gives a boolean whatever its operands are.
            match folded {
                Fold::One(_) | Fold::Many(_) => folded,
                _ => Fold::boolean(),
            }
        }
        B::Addition => Fold::map2(left, right, |a, b| {
            match (a.to_primitive(), b.to_primitive()) {
                (Some(a), Some(b)) => {
                    let (a, b) = (&a, &b);
                    if a.is_string() || b.is_string() {
                        concat([a.to_part(), b.to_part()])
                    } else {
                        match (to_number(a), to_number(b)) {
                            (Some(a), Some(b)) => Prim::Number(a + b).into(),
                            _ => Out::Unknown,
                        }
                    }
                }
                _ if matches!(a, Item::Object { .. }) || matches!(b, Item::Object { .. }) => {
                    Out::Dynamic(Source::Object)
                }
                _ => Out::Unknown,
            }
        }),
        _ => Fold::map2(left, right, |a, b| {
            let (a, b) = match (number(a), number(b)) {
                (Num::Known(a), Num::Known(b)) => (a, b),
                (Num::Other(out), _) | (_, Num::Other(out)) => return out,
            };
            match arithmetic(operator, a, b) {
                Some(value) => Prim::Number(value).into(),
                None => Out::Unknown,
            }
        }),
    }
}

fn arithmetic(operator: BinaryOperator, a: f64, b: f64) -> Option<f64> {
    use BinaryOperator as B;
    Some(match operator {
        B::Subtraction => a - b,
        B::Multiplication => a * b,
        B::Division => a / b,
        B::Remainder => a % b,
        B::Exponential => return power(a, b),
        B::BitwiseOR => f64::from(to_int32(a) | to_int32(b)),
        B::BitwiseAnd => f64::from(to_int32(a) & to_int32(b)),
        B::BitwiseXOR => f64::from(to_int32(a) ^ to_int32(b)),
        B::ShiftLeft => f64::from(to_int32(a).wrapping_shl(to_uint32(b) & 31)),
        B::ShiftRight => f64::from(to_int32(a) >> (to_uint32(b) & 31)),
        B::ShiftRightZeroFill => f64::from(to_uint32(a) >> (to_uint32(b) & 31)),
        _ => return None,
    })
}

/// `a ** b`, only where the result is exact (see the module documentation).
fn power(base: f64, exponent: f64) -> Option<f64> {
    if exponent == 0.0 {
        return Some(1.0);
    }
    if base.is_nan() || exponent.is_nan() {
        return Some(f64::NAN);
    }
    if base.fract() != 0.0
        || !base.is_finite()
        || exponent.fract() != 0.0
        || !(1.0..=1100.0).contains(&exponent)
    {
        return None;
    }
    const EXACT: f64 = 9_007_199_254_740_992.0; // 2^53
    let mut result = 1.0_f64;
    for _ in 0..exponent as u32 {
        result *= base;
        if result.abs() > EXACT {
            return None;
        }
        if result == 0.0 && base != 0.0 {
            return None;
        }
    }
    Some(result)
}

/// `a <op> b` for an equality or relational operator; `None` when not decided.
fn compare(operator: BinaryOperator, a: &Item, b: &Item) -> Option<bool> {
    use BinaryOperator as B;
    match operator {
        B::StrictEquality => strict_equal(a, b),
        B::StrictInequality => strict_equal(a, b).map(|equal| !equal),
        B::Equality => loose_equal(a, b),
        B::Inequality => loose_equal(a, b).map(|equal| !equal),
        _ => {
            let (Item::Prim(_) | Item::Array(_), Item::Prim(_) | Item::Array(_)) = (a, b) else {
                return None;
            };
            let (a, b) = (&a.to_primitive()?, &b.to_primitive()?);
            // `undefined` (a NaN on either side) compares false.
            Some(match operator {
                B::LessThan => less(a, b)? == Some(true),
                B::GreaterThan => less(b, a)? == Some(true),
                B::LessEqualThan => less(b, a)? == Some(false),
                B::GreaterEqualThan => less(a, b)? == Some(false),
                _ => return None,
            })
        }
    }
}

fn strict_equal(a: &Item, b: &Item) -> Option<bool> {
    match (a, b) {
        (Item::Prim(a), Item::Prim(b)) => Some(strict_prim(a, b)),
        (Item::Prim(_), _) | (_, Item::Prim(_)) => Some(false),
        // Two objects: identity is not known.
        _ => None,
    }
}

/// IsStrictlyEqual on primitives: numbers by IEEE equality (`NaN` is not itself, `0` is `-0`).
fn strict_prim(a: &Prim, b: &Prim) -> bool {
    match (a, b) {
        (Prim::Number(a), Prim::Number(b)) => a == b,
        _ => a == b,
    }
}

fn loose_equal(a: &Item, b: &Item) -> Option<bool> {
    match (a, b) {
        (Item::Prim(a), Item::Prim(b)) => loose_prim(a, b),
        (Item::Array(_), Item::Prim(other)) | (Item::Prim(other), Item::Array(_)) => {
            if other.nullish() {
                return Some(false);
            }
            let array = if let Item::Array(_) = a { a } else { b };
            loose_prim(&array.to_primitive()?, other)
        }
        (Item::Object { .. }, Item::Prim(other)) | (Item::Prim(other), Item::Object { .. }) => {
            // An object is never loosely equal to `null` or `undefined`; anything else calls
            // its `ToPrimitive`.
            other.nullish().then_some(false)
        }
        _ => None,
    }
}

/// IsLooselyEqual on primitives (ECMA-262 §7.2.14).
fn loose_prim(a: &Prim, b: &Prim) -> Option<bool> {
    use Prim as C;
    Some(match (a, b) {
        (C::Undefined | C::Null, C::Undefined | C::Null) => true,
        (C::Undefined | C::Null, _) | (_, C::Undefined | C::Null) => false,
        (C::Number(_), C::Number(_)) | (C::String(_), C::String(_)) | (C::Bool(_), C::Bool(_)) => {
            strict_prim(a, b)
        }
        _ => to_number(a)? == to_number(b)?,
    })
}

/// IsLessThan on primitives: `Some(None)` is `undefined` (a NaN); `None` when not decided.
fn less(a: &Prim, b: &Prim) -> Option<Option<bool>> {
    if let (Prim::String(a), Prim::String(b)) = (a, b) {
        return Some(Some(a.less(b)));
    }
    let (a, b) = (to_number(a)?, to_number(b)?);
    if a.is_nan() || b.is_nan() {
        return Some(None);
    }
    Some(Some(a < b))
}

fn concat<const N: usize>(parts: [Part; N]) -> Out {
    match Text::concat(parts) {
        Some(text) => Prim::String(text).into(),
        None => Out::Unknown,
    }
}

fn template(quasis: &[Option<Text>], substitutions: Vec<Fold>) -> Fold {
    let Some(Some(first)) = quasis.first() else {
        return Fold::Unknown;
    };
    let mut text = Fold::prim(Prim::String(first.clone()));
    for (substitution, quasi) in substitutions.into_iter().zip(quasis.iter().skip(1)) {
        let Some(quasi) = quasi else {
            return Fold::Unknown;
        };
        text = Fold::map2(text, substitution, |head, item| {
            match (head, item.to_primitive()) {
                (Item::Prim(head), Some(value)) if head.is_string() => {
                    concat([head.to_part(), value.to_part(), Part::Text(quasi.clone())])
                }
                (_, Some(_)) => Out::Unknown,
                // A substitution's `ToString` calls the object's methods.
                _ => Out::Dynamic(Source::Object),
            }
        });
    }
    text
}

/// What `&&`, `||` or `??` gives once its left operand is folded: the answer, or (`Err`) the
/// part of the left operand it keeps when the right one must be folded too.
fn logical(operator: LogicalOperator, left: Fold) -> Result<Fold, Option<Fold>> {
    let selects_right = |item: &Item| match operator {
        LogicalOperator::And => item.truthy(),
        LogicalOperator::Or => !item.truthy(),
        LogicalOperator::Coalesce => item.nullish(),
    };
    match left {
        Fold::Unknown => Ok(Fold::Unknown),
        Fold::Dynamic(_) => Err(Some(left)),
        Fold::One(item) => {
            if selects_right(&item) {
                Err(None)
            } else {
                Ok(Fold::One(item))
            }
        }
        Fold::Many(items) => {
            let right = items.iter().any(selects_right);
            let kept: Vec<Item> = items
                .into_iter()
                .filter(|item| !selects_right(item))
                .collect();
            let kept = (!kept.is_empty()).then(|| Fold::collect(kept));
            if right {
                Err(kept)
            } else {
                Ok(kept.unwrap_or(Fold::Unknown))
            }
        }
    }
}

/// JavaScript's `ToNumber` on a primitive; `None` when the facts do not compute it exactly.
fn to_number(value: &Prim) -> Option<f64> {
    Some(match value {
        Prim::Undefined => f64::NAN,
        Prim::Null => 0.0,
        Prim::Bool(value) => f64::from(u8::from(*value)),
        Prim::Number(value) => *value,
        Prim::String(text) => return text.to_number(),
    })
}

/// `StringToNumber` (ECMA-262 §7.1.4.1.1); `None` for a non-decimal literal too large to convert
/// exactly here.
fn string_to_number(text: &str) -> Option<f64> {
    let text = text.trim_matches(is_js_whitespace);
    if text.is_empty() {
        return Some(0.0);
    }
    match text {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    let radix = match text.get(..2) {
        Some("0x" | "0X") => Some(16),
        Some("0o" | "0O") => Some(8),
        Some("0b" | "0B") => Some(2),
        _ => None,
    };
    if let Some(radix) = radix {
        let digits = &text[2..];
        if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
            return Some(f64::NAN);
        }
        let value = u64::from_str_radix(digits, radix).ok()?;
        // Exact only up to 2^53.
        return (value <= 1 << 53).then_some(value as f64);
    }
    if !decimal_literal(text) {
        return Some(f64::NAN);
    }
    text.parse::<f64>().ok()
}

/// `StrDecimalLiteral` without `Infinity`:
/// `[+-]? (digits [. digits?] | . digits) ([eE] [+-]? digits)?`.
fn decimal_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        at += 1;
    }
    let digits = |at: &mut usize| {
        let start = *at;
        while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        *at - start
    };
    let integer = digits(&mut at);
    let mut fraction = 0;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        fraction = digits(&mut at);
    }
    if integer == 0 && fraction == 0 {
        return false;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return false;
        }
    }
    at == bytes.len()
}

/// `StrWhiteSpaceChar`: WhiteSpace and LineTerminator.
fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{B}' | '\u{C}' | ' ' | '\u{A0}' | '\u{FEFF}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\n'
                | '\r'
                | '\u{2028}'
                | '\u{2029}'
    )
}

fn to_int32(value: f64) -> i32 {
    to_uint32(value) as i32
}

fn to_uint32(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    let modulo = value.trunc() % 4_294_967_296.0;
    let modulo = if modulo < 0.0 {
        modulo + 4_294_967_296.0
    } else {
        modulo
    };
    modulo as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string built from parts, any way, reads as the same string in one piece.
    #[test]
    fn pieces_read_as_one_string() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            state.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };
        let alphabet = [
            "x", "y", " ", "1", "0", ".", "e", "é", "😀", "\u{FFFF}", "\u{E000}", "\u{A0}", "中",
            "-", "+", "I",
        ];
        let lengths = [
            0, 1, 2, 3, 30, 63, 64, 100, 127, 128, 129, 200, 255, 256, 257, 600,
        ];
        let mut texts: Vec<(Text, String)> = vec![(Text::from(""), String::new())];
        for round in 0..4_000 {
            let (left, right) = if next() % 3 == 0 {
                // A new string, from characters.
                let length = lengths[(next() % lengths.len() as u64) as usize];
                let mut text = String::new();
                while text.len() < length {
                    text.push_str(alphabet[(next() % alphabet.len() as u64) as usize]);
                }
                (texts[0].clone(), (Text::from(text.as_str()), text))
            } else {
                let pick = |at: u64| texts[(at % texts.len() as u64) as usize].clone();
                (pick(next()), pick(next()))
            };
            let parts = [Part::Text(left.0.clone()), Part::Text(right.0.clone())];
            let Some(text) = Text::concat(parts) else {
                assert!(left.1.len() + right.1.len() > MAX_TEXT);
                continue;
            };
            let flat = format!("{}{}", left.1, right.1);
            assert_eq!(&*text.flat(), flat, "round {round}");
            let pieces = text.pieces().count();
            assert!(pieces <= 2 * flat.len() / FREE + 1, "{pieces} pieces");
            let one = Text::from(flat.as_str());
            assert_eq!(text.units(), flat.encode_utf16().count());
            assert_eq!(
                text.to_number().map(f64::to_bits),
                string_to_number(&flat).map(f64::to_bits),
                "{flat:?}"
            );
            assert!(text == one && one == text);
            for (other, other_flat) in texts.iter().rev().take(8) {
                assert_eq!(text == *other, flat == *other_flat);
                assert_eq!(
                    text.less(other),
                    flat.encode_utf16().lt(other_flat.encode_utf16())
                );
                assert_eq!(
                    other.less(&text),
                    other_flat.encode_utf16().lt(flat.encode_utf16())
                );
            }
            texts.push((text, flat));
        }
    }
}
