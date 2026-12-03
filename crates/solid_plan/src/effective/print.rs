//! Printed text and tokens (FACTS2 P): what string a value puts in a sink in a mode, and which
//! class tokens that string holds.
//!
//! Question: for a value the constants know ([`Value::Known`], [`Value::OneOf`],
//! `solid_semantic::values`), what does Solid 2.0.4's runtime leave in the attribute when the
//! compiler writes it to this sink in this mode? Answer: [`Printed`]: [`Printed::Text`] (the
//! attribute holds this text, as `getAttribute` reads it: escaping is the serializer's and the
//! parser undoes it), [`Printed::Absent`] (no attribute), [`Printed::OneOf`] (one of these, a
//! `None` for absent), or [`Printed::Unknown`] with the reason ([`Unprinted`]).
//!
//! # The table ([`print`])
//!
//! From `@solidjs/web` 2.0.4: the client's `className`, `setAttribute` and `style`
//! (`dist/web.js`), the server's `ssrClassName`, `ssrAttribute`, `ssrStyle` and `escape`
//! (`dist/server.js`), as this compiler's SSR output calls them (`effective::ssr::write_form`:
//! a dynamic `class` or `style` is `v == null ? "" : ssrAttribute(key, ssrClassName(v))`).
//!
//! | Sink, mode | `null`, `undefined` | `false` | `true` | number | string | array |
//! | --- | --- | --- | --- | --- | --- | --- |
//! | `class`, DOM | absent | absent | absent | its text | itself | tokens |
//! | `class`, SSR | absent | `""` | `""` | its text | itself | tokens |
//! | attribute, both | absent | absent | `""` | its text | itself | `join(",")` |
//! | `style`, DOM | absent | absent | unknown | unknown | unknown (`cssText` re-serializes) | unknown |
//! | `style`, SSR | absent | `""` | unknown | `""` for `0`, else unknown | itself | unknown |
//!
//! "Tokens": an array's class list as the runtime builds it (`classListToObject`): each item
//! that is no boolean and is truthy or `0` names a key (its text), each kept once, in
//! `Object.keys` order (integer keys ascending first, then insertion order), `__proto__`
//! dropped (it sets the prototype of the runtime's plain object instead of a key) and
//! `undefined` skipped, joined by a space (the `DOMTokenList`'s serialization, `ssrClassName`'s
//! join). The client's `classListToObject` then splits each key on JavaScript's `\s` after a
//! JavaScript `trim` (empty names dropped); the server's keeps each key whole, so a key with a
//! space prints differently on each side (`[" c "]`: `c` on the client, ` c ` on the server).
//! A hydrating client keeps the server's attribute: [`Mode::DomHydratable`] answers only where
//! the client's and the server's text agree. The universal renderer's text is its own
//! ([`Unprinted::Mode`]); the content, a class token, a style property, a listener or a ref
//! have no row ([`Unprinted::Sink`]): a rule asks the render facts for those.
//!
//! Two things the table's rows alone do not decide, each `Unknown` with its reason:
//!
//! - **The parser** ([`Unprinted::Parsed`]). The server's text reaches the attribute through
//!   the HTML parser, which is not the inverse of `escape`: its input stream turns a carriage
//!   return (alone or before a line feed) into a line feed, and its tokenizer turns a NUL into
//!   U+FFFD. A text holding either is not what a server-rendered attribute holds (nor what a
//!   hydrating client keeps); the fresh client's `setAttribute` keeps both.
//! - **The previous write** ([`Unprinted::Previous`]). The client's `className` applies an
//!   array as a difference against what it applied before: it removes the names gone and adds
//!   the new ones through the `classList`, so the names kept stay where they were (`["b"]`
//!   then `["a", "b"]` leaves `b a`), and removing the last one leaves an empty attribute, not
//!   an absent one (so does `true` after an array). A value with one candidate is written once
//!   to a fresh attribute; a choice ([`Value::OneOf`]) that holds an array beside another array
//!   or `true` depends on the order of its writes. Every other step (to or from a string,
//!   `null`, `undefined`, `false`) starts from a removed or replaced attribute.
//!
//! The confident core is the table's rows; anything else is `Unknown` with its reason. The
//! premise is a write at run time: the caller asks for a value the render facts leave dynamic
//! (`WriteValue::Dynamic`) on this sink (`WritePath`). A value the compiler folds into the
//! markup is the render facts' own answer (`WriteValue::Folded`, `Fate::Final`): the emitters
//! normalize a static `class` or `style` (`solid_html::normalize_attribute_value`: white space,
//! an NBSP included, collapsed; `true` as an empty attribute), which this table does not
//! model.
//!
//! # Tokens ([`tokens`])
//!
//! A text's class tokens as HTML splits them (on the five ASCII white space characters), and
//! whether JavaScript would split it the same (`clean`: no other Unicode space, no control
//! character: what the array and object class forms split on is JavaScript's `\s`), and whether
//! a token is one the array and object forms treat apart (`quirky`: `undefined`, `__proto__`,
//! `constructor`). Linear in the text.

use std::sync::Arc;

use rustc_hash::FxHashSet;
use solid_semantic::values::{Const, Value, js_space};

use super::{Mode, Sink};

/// What a value prints in a sink ([`print`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Printed {
    Text(Arc<str>),
    Absent,
    /// Two to four outcomes (a `None` is absent), none the same.
    OneOf(Box<[Option<Arc<str>>]>),
    Unknown(Unprinted),
}

/// Why [`Printed::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unprinted {
    /// The value is not known at compile time.
    Value,
    /// The runtime re-serializes it (a style string through `cssText`).
    Normalized,
    /// The HTML parser changes the server's text (a carriage return, a NUL).
    Parsed,
    /// The client's class list keeps what the previous write of another candidate left.
    Previous,
    /// No row of the table for this value in this sink.
    Form,
    /// The client and the server print it differently, and a hydrating client keeps the
    /// server's; or the universal renderer's own.
    Mode,
    /// No row for this sink.
    Sink,
}

/// What Solid 2.0.4 prints for `value` written to `sink` in `mode` (see the module
/// documentation).
pub fn print(sink: &Sink, mode: Mode, value: &Value) -> Printed {
    let Some(candidates) = value.candidates() else {
        return Printed::Unknown(Unprinted::Value);
    };
    let client = matches!(mode, Mode::Dom | Mode::DomHydratable);
    if client && *sink == Sink::Class && candidates.len() > 1 {
        let arrays = candidates
            .iter()
            .filter(|candidate| matches!(candidate, Const::Array(_)))
            .count();
        let whole = candidates
            .iter()
            .any(|candidate| matches!(candidate, Const::Bool(true)));
        if arrays > 1 || (arrays == 1 && whole) {
            return Printed::Unknown(Unprinted::Previous);
        }
    }
    // The server's text as the parser hands it to the attribute.
    let served = |candidate: &Const| match one(sink, true, candidate) {
        Ok(Some(text)) if text.contains(['\r', '\0']) => Err(Unprinted::Parsed),
        outcome => outcome,
    };
    let mut outcomes: Vec<Option<Arc<str>>> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let outcome = match mode {
            Mode::Dom => one(sink, false, candidate),
            Mode::Ssr | Mode::SsrHydratable => served(candidate),
            Mode::DomHydratable => match (one(sink, false, candidate), served(candidate)) {
                (Ok(client), Ok(server)) if client == server => Ok(client),
                (Err(reason), _) | (_, Err(reason)) if reason != Unprinted::Form => Err(reason),
                _ => Err(Unprinted::Mode),
            },
            Mode::Universal => Err(Unprinted::Mode),
        };
        match outcome {
            Ok(outcome) => {
                if !outcomes.contains(&outcome) {
                    outcomes.push(outcome);
                }
            }
            Err(reason) => return Printed::Unknown(reason),
        }
    }
    match outcomes.len() {
        1 => match outcomes.pop().expect("one outcome") {
            Some(text) => Printed::Text(text),
            None => Printed::Absent,
        },
        _ => Printed::OneOf(outcomes.into_boxed_slice()),
    }
}

/// One value's print: `Ok(None)` absent.
fn one(sink: &Sink, server: bool, value: &Const) -> Result<Option<Arc<str>>, Unprinted> {
    let text = |text: String| Ok(Some(Arc::<str>::from(text)));
    match sink {
        Sink::Class => match value {
            Const::Undefined | Const::Null => Ok(None),
            Const::Bool(_) if server => text(String::new()),
            Const::Bool(_) => Ok(None),
            Const::Number(_) | Const::String(_) => text(value.to_js_string()),
            Const::Array(items) => {
                let tokens = class_list(items, server);
                if tokens.is_empty() && !server {
                    Ok(None)
                } else {
                    text(tokens.join(" "))
                }
            }
        },
        Sink::Attribute(_) => match value {
            Const::Undefined | Const::Null | Const::Bool(false) => Ok(None),
            Const::Bool(true) => text(String::new()),
            value => text(value.to_js_string()),
        },
        Sink::Style => match value {
            Const::Undefined | Const::Null => Ok(None),
            Const::Bool(false) if server => text(String::new()),
            Const::Bool(false) => Ok(None),
            Const::Number(number) if server && (*number == 0.0 || number.is_nan()) => {
                text(String::new())
            }
            Const::String(value) if server && value.is_empty() => text(String::new()),
            Const::String(value) if server => text(value.to_string()),
            Const::String(value) if value.is_empty() => Ok(None),
            Const::String(_) => Err(Unprinted::Normalized),
            _ => Err(Unprinted::Form),
        },
        _ => Err(Unprinted::Sink),
    }
}

/// An array's class names as the runtime builds them (`flattenClassList`,
/// `classListToObject`, then `className`'s and `ssrClassName`'s skips): see the module
/// documentation. The server's `classListToObject` keeps each key whole (no `trim`, no split).
fn class_list(items: &[Const], server: bool) -> Vec<String> {
    // The flattened keys, once each, in insertion order (`seen`: one lookup per key, however
    // many names one item holds).
    let mut keys: Vec<String> = Vec::new();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    let mut add = |keys: &mut Vec<String>, key: String| {
        // `result["__proto__"] = true` sets the prototype (ignored for a primitive).
        if key != "__proto__" && seen.insert(key.clone()) {
            keys.push(key);
        }
    };
    for item in items {
        let named = match item {
            Const::Bool(_) => false,
            Const::Number(number) => *number == 0.0 || item.truthy(),
            item => item.truthy(),
        };
        if named {
            add(&mut keys, item.to_js_string());
        }
    }
    if server {
        return object_keys(keys)
            .into_iter()
            .filter(|key| key != "undefined")
            .collect();
    }
    let mut names: Vec<String> = Vec::new();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    let mut add = |names: &mut Vec<String>, name: String| {
        if name != "__proto__" && seen.insert(name.clone()) {
            names.push(name);
        }
    };
    for key in object_keys(keys) {
        for name in key.trim_matches(js_space).split(js_space) {
            if !name.is_empty() {
                add(&mut names, name.to_owned());
            }
        }
    }
    object_keys(names)
        .into_iter()
        .filter(|name| name != "undefined")
        .collect()
}

/// `Object.keys` order of a plain object's own string keys: array indexes ascending, then the
/// others in insertion order.
fn object_keys(keys: Vec<String>) -> Vec<String> {
    let index = |key: &str| -> Option<u32> {
        let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
        if !canonical || !key.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
    };
    let (mut indexes, others): (Vec<String>, Vec<String>) =
        keys.into_iter().partition(|key| index(key).is_some());
    indexes.sort_by_key(|key| index(key));
    indexes.extend(others);
    indexes
}

/// A text's class tokens ([`tokens`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    /// As HTML splits it (on ASCII white space), in order, repeats kept.
    pub list: Vec<String>,
    /// JavaScript's `\s` splits it the same: no other Unicode space, no control character.
    pub clean: bool,
    /// A token the array and object class forms treat apart: `undefined`, `__proto__`,
    /// `constructor`.
    pub quirky: bool,
}

/// HTML's white space: tab, line feed, form feed, carriage return, space.
pub fn html_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{C}' | '\r' | ' ')
}

/// `text`'s class tokens (see the module documentation). Linear in the text.
pub fn tokens(text: &str) -> Tokens {
    let clean = !text
        .chars()
        .any(|c| (js_space(c) && !html_space(c)) || (c.is_control() && !html_space(c)));
    let list: Vec<String> = text
        .split(html_space)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect();
    let quirky = list
        .iter()
        .any(|token| matches!(token.as_str(), "undefined" | "__proto__" | "constructor"));
    Tokens {
        list,
        clean,
        quirky,
    }
}
