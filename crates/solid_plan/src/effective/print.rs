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
//! a token is one the array and object forms treat apart (`quirky`: `undefined`, and every name
//! a plain object inherits from `Object.prototype`, [`INHERITED`]: the client's `className`
//! asks `value[key]` of the new class object before it removes a name it applied, and
//! `value.toString` is a function whatever the object holds, so such a class, once added, is
//! never removed), and whether a token is a canonical array index (`indexed`: `Object.keys`
//! lists those first, ascending, wherever they were written). Linear in the text.
//!
//! # A class array against the same text ([`class_item`], [`class_array`])
//!
//! Two questions a rule comparing a class string with a class array asks, answered here so no
//! rule models the runtime itself:
//!
//! - [`class_item`]: the class tokens, in order and with their repeats, that a value prints
//!   converted to a string, when the class array holding that one value prints the same
//!   sequence on a fresh client and on the server, and every token is one the array form's
//!   later writes handle as the string's do (clean, not quirky, not indexed).
//! - [`class_array`]: whether a class array of such items leaves, after any sequence of
//!   writes, exactly its current tokens in item order (the previous write's difference, above:
//!   kept names stay where they were, new names are appended), on a fresh client and, when
//!   asked, on a hydrating one.
//!
//! A hydrating client keeps the server's attribute and records the *client's* first value as
//! what it applied, so a class only the server's value held is never removed by an array (a
//! string's next write replaces the attribute). Whether the server's value and the client's
//! first value are the same is no fact here: [`class_array`] answers a hydrating client only
//! for the shapes where the difference cannot show.
//!
//! # Style declarations ([`style_declarations`])
//!
//! Question: which declarations does a `style` string set, the same whichever way Solid 2.0.4
//! writes it? A string reaches the element in one of three ways: in the markup (the DOM
//! template or the server's static markup, after the emitters' normalization,
//! `solid_html::normalize_attribute_value`: every white space run one space, the `\r` dropped,
//! the space after each `;` and `:` dropped), through the client's `cssText` (`style(node,
//! string)`: as written), or in the server's runtime markup (`ssrStyle`: as written). The
//! answer, [`StyleText::Declarations`], is a list of declarations (name, value) such that, on
//! an element nothing else styles, `style.setProperty(name, value)` for each in order (what
//! Solid 2.0.4 does with an object literal of those keys: `style()`'s loop on the client,
//! `name:value` joined by `;` on the server and in the template) sets what the string sets, in
//! each of the three ways: the CSS parser reads them alike.
//!
//! The confident core is a flat list of plain declarations, whatever their values mean: a
//! declaration CSS drops (an invalid value, an unknown name) is dropped by `setProperty` too.
//! Each declaration is `name: value`, split at its first `:`; the name a plain CSS identifier
//! (ASCII letters, digits, `-`, `_`; not starting with a digit or `-` and a digit; `--` and a
//! name for a custom property), the value trimmed of CSS white space. The name is ASCII
//! lower-cased (CSS and `setProperty` ignore its case) unless it is a custom property's, whose
//! case is its own. Every other value keeps its text with each run of white space one space (a
//! run is one white space token to CSS). A declaration with an empty value is left out (the
//! parser drops it, and `setProperty` with `""` removes nothing on a fresh element), and so is
//! an empty part (`;;`). Anything else is [`StyleText::Unknown`] with its reason
//! ([`Undeclared`]): a comment, a quote or a backslash (CSS strings, escapes and comments, which
//! the normalization rewrites inside); `!` (a priority, which no object value carries); a
//! brace, a `;` inside parentheses or brackets, unbalanced or crossed ones (`[a)`); a part with no `:` or an
//! invalid name; a carriage return, a control character, white space other than ASCII (a
//! no-break space, which the normalization makes a space and CSS does not read as one), or a
//! `:` and white space inside a value (`url(a: b)` is a bad URL as written, a URL normalized);
//! in a custom property's value, white space other than single spaces (its text is its value:
//! the normalization changes it); an empty custom property (`--x:;` holds an empty value, which
//! `setProperty` cannot write); a name twice (CSS keeps the last valid one, an object the last
//! one).
//!
//! The attribute's text is part of the answer too. A selector (`[style="color:red;"]`), a
//! `getAttribute` or the hydrated DOM reads the text the server wrote, not its declarations, so
//! the list is given only when the object literal of it prints the very text the string
//! prints, byte for byte: the server writes a string normalized
//! (`solid_html::normalize_attribute_value`) and an object as `name:value` joined by `;`
//! (`ssrStyleProperties`; the DOM's template holds the same text, a string's trailing `;`
//! trimmed). So a trailing or doubled `;`, a standard property's empty declaration, an
//! uppercase letter in a standard name, white space before a name, a `:` or a `;`
//! ([`Undeclared::Respelled`]) have no list: their declarations are the same, their text is
//! not. Linear in the text: one pass, one hash lookup per declaration.
//!
//! # Style names and values ([`style_name`], [`plain_style_value`])
//!
//! Question: which CSS property does a style object's key name? Solid 2.0.4 gives the key, as
//! written, to two readers: `style.setProperty(key, value)` (a dynamic value on the client),
//! which takes a custom property's name as it is and matches any other name, ASCII
//! lower-cased, against the properties, with no trimming, no escapes and no comments; and the
//! CSS parser, on the text `key:value` (the DOM's template, the server's markup), which trims
//! white space, resolves escapes (`font\2d size` is `font-size`) and skips comments. The two
//! agree on a plain identifier only (ASCII letters, digits, `-` and `_`, as a property name
//! starts): [`StyleName::Property`] (its lower-cased spelling) or [`StyleName::Custom`]. Any
//! other key is [`StyleName::Unknown`] with its reason ([`Unnamed::Spelling`]): the parser may
//! read a property where `setProperty` reads none (`" coLor "`, `"\63olor"`), so nothing is
//! known of what it writes. Which names are properties, and which properties alias or contain
//! one another (`grid-gap` is `gap`, `font` sets `line-height`), is the engine's data, not this
//! fact's.
//!
//! [`plain_style_value`]: whether a value's text, written after `name:` in the markup, stays
//! inside its own declaration whatever follows: ASCII letters, digits, spaces and `.,%#+-_`
//! only (no `;`, bracket, quote, backslash, `/` or `!`, which may end the declaration, open a
//! block or a comment that swallows the next ones, or begin another declaration).

//!
//! # Markup or text ([`markup_text`])
//!
//! Question: for a constant written to a native element's content as HTML (`innerHTML`), does
//! it leave what the same constant written as text (`textContent`) leaves, in every mode? Solid
//! 2.0.4 writes `innerHTML` as the property on the client (the HTML fragment parser, in the
//! element's context) and raw into the server's markup; `textContent` as the property and
//! escaped (`escape`) into the markup, a falsy one as a space on a hydratable server. The answer
//! is [`MarkupText::Text`] when both leave one text node holding the constant's text: a string
//! with no `<` and no `&` (the tokenizer's only ways out of text, a tag and a character
//! reference), no carriage return and no NUL (the parser's input stream rewrites them, the
//! property keeps them), not empty; or a number that is not `0` or `NaN` (falsy: a space on a
//! hydratable server); written in an element whose content the parser reads as ordinary
//! content ([`ordinary_content`]: not raw or escapable raw text, `<script>`, `<style>`,
//! `<textarea>`, `<title>`...; not where text is foster-parented or dropped, `<table>`, its
//! sections and rows, `<colgroup>`, `<select>`, `<frameset>`; not `<template>`, whose
//! `innerHTML` is its inert content and `textContent` its own children; not a document shell's
//! `<html>`/`<head>`; not a void element, whose content the server drops; not a custom
//! element, whose definition may give either property its own setter).
//! [`MarkupText::Markup`] for a string with `<` or `&` (whether the parser reads a tag in
//! `a < b` is not decided: the plugin's "is HTML" heuristic is not used);
//! [`MarkupText::Unknown`] with the reason otherwise ([`Unmarked`]). Linear in the text.
//!
//! # What the JSX children print ([`children_markup`])
//!
//! Question: what markup do an element's JSX children write, when it is the same text in every
//! mode and the parser reads it back as those children? The answer is
//! [`ChildrenMarkup::Markup`] with that text for children that are only
//!
//! - JSX text with no `<`, `&`, carriage return or NUL (as [`markup_text`]'s text),
//! - expressions that render nothing (`{null}`, `{false}`, `{true}`, a `children={null}`
//!   promoted among them: [`Insert::nothing`](crate::Insert::nothing)), which print no text
//!   (a hydratable server may mark their place with comments, which no content written as
//!   `innerHTML` holds), and expressions the compiler folds into the markup
//!   ([`InsertKind::Static`](crate::InsertKind::Static) holding a string: `{"x"}`, a `const`
//!   of text, `children="x"`; not a number such as `{0}`, whose text JavaScript computes),
//!   which print their text as JSX text does, and
//! - elements of a short list of phrasing tags with no parsing rule of their own
//!   ([`PLAIN_PHRASING`]: `span`, `b`, `i`, `em`, `strong`...; not `a`, `button`, `p` or any
//!   block, which close or move one another; not a void, raw text, table, form, foreign or
//!   custom element), written with no attribute, no spread and no removed form, whose own
//!   children are only such text (one level: the fact is asked per element and must stay
//!   linear in the module),
//!
//! so the text is the serialization of the tree the DOM builds from the JSX (`<b>x</b>` for
//! `<b>x</b>`; the empty string for no child that renders), balanced, and the fragment parser
//! in an element of ordinary content ([`ordinary_content`], the asker's to check) builds that
//! same tree from it: an `innerHTML` holding exactly this text leaves what the children leave
//! (`solid_equiv/tests/no_innerhtml.rs` holds it to Solid 2.0.4 in the DOM, on the server and
//! hydrating). Anything else is [`ChildrenMarkup::Unknown`] with the first reason
//! ([`Unserialized`]): any other expression (whatever it folds to: the facts do not say what it
//! prints),
//! a component, a fragment, another element, text the parser may not read as written, more
//! text than [`MAX_CHILDREN_MARKUP`]. Linear in the children and their own children.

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

/// `key` as a canonical array index (`0`, `7`, `42`; below 2^32 - 1), when it is one.
fn array_index(key: &str) -> Option<u32> {
    let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
    if !canonical || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

/// `Object.keys` order of a plain object's own string keys: array indexes ascending, then the
/// others in insertion order.
fn object_keys(keys: Vec<String>) -> Vec<String> {
    let index = array_index;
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
    /// A token the array and object class forms treat apart: `undefined`, or a name a plain
    /// object inherits ([`INHERITED`]).
    pub quirky: bool,
    /// A token that is a canonical array index (`0`, `7`, `42`; below 2^32 - 1): `Object.keys`
    /// lists it before every other key, so an array form prints it first.
    pub indexed: bool,
}

/// The names every plain object inherits from `Object.prototype` (ECMAScript 2024, Annex B's
/// accessors included): `({})[name]` is truthy for each, so the client's `className`, which
/// reads `value[key]` of its class object to decide whether a name it applied is still wanted,
/// never removes one (and `__proto__` as a key sets the prototype instead). Sorted.
pub const INHERITED: [&str; 12] = [
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "__proto__",
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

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
        .any(|token| token == "undefined" || INHERITED.binary_search(&token.as_str()).is_ok());
    let indexed = list.iter().any(|token| array_index(token).is_some());
    Tokens {
        list,
        clean,
        quirky,
        indexed,
    }
}

/// What a `style` string sets ([`style_declarations`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleText {
    /// The declarations, in order, no name twice (see the module documentation).
    Declarations(Vec<Declaration>),
    Unknown(Undeclared),
}

/// One declaration of a [`StyleText`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    /// ASCII lower-cased, or as written for a custom property (`--x`).
    pub name: String,
    /// Trimmed, every run of white space one space (a custom property's: as written).
    pub value: String,
}

impl Declaration {
    /// A custom property (`--x`).
    pub fn custom(&self) -> bool {
        self.name.starts_with("--")
    }
}

/// The longest `style` text [`style_declarations`] reads, in bytes; a longer one is
/// [`Undeclared::Long`]. Far above any written style (the corpus's longest is under 300 bytes),
/// and below the smallest text the scaling gate's size shapes write (8,192 characters), so an
/// answer's cost is bounded by it and the same at every size past it.
pub const MAX_STYLE_TEXT: usize = 4 * 1024;

/// Why [`StyleText::Unknown`] (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undeclared {
    /// Longer than [`MAX_STYLE_TEXT`].
    Long,
    /// A comment, a quote or a backslash.
    Token,
    /// `!`: a priority.
    Priority,
    /// A brace, a `;` inside parentheses or brackets, or unbalanced ones.
    Structure,
    /// A part with no `:`, or a name that is no plain identifier.
    Name,
    /// What the markup's normalization changes and CSS reads differently: a carriage return, a
    /// control character, white space other than ASCII, a `:` and white space inside a value,
    /// white space other than single spaces in a custom property's value.
    Rewritten,
    /// A custom property with an empty value.
    EmptyCustom,
    /// One name twice.
    Repeated,
    /// The declarations are plain, but the object literal of them prints another text than
    /// the string does (a trailing or doubled `;`, an empty declaration, an uppercase letter
    /// in a standard name, white space before a name, a `:` or a `;`): what reads the
    /// attribute's text (a selector, `getAttribute`) would see the difference.
    Respelled,
}

/// CSS white space after preprocessing (no `\r`: see [`Undeclared::Rewritten`]).
fn css_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{C}')
}

/// A plain CSS identifier as a property name: a custom property's (`--` and at least one more
/// character) or a standard one (an optional `-`, then a letter or `_`), of ASCII letters,
/// digits, `-` and `_`.
fn plain_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let body = |bytes: &[u8]| {
        bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    if let Some(rest) = name.strip_prefix("--") {
        return !rest.is_empty() && body(rest.as_bytes());
    }
    let start = usize::from(bytes.first() == Some(&b'-'));
    matches!(bytes.get(start), Some(byte) if byte.is_ascii_alphabetic() || *byte == b'_')
        && body(bytes)
}

/// The declarations `text` (a `style` string, before any normalization) sets (see the module
/// documentation). Linear in the text.
pub fn style_declarations(text: &str) -> StyleText {
    if text.len() > MAX_STYLE_TEXT {
        return StyleText::Unknown(Undeclared::Long);
    }
    let mut parts: Vec<&str> = Vec::new();
    // The closers of the open parentheses and brackets, innermost last.
    let mut open: Vec<char> = Vec::new();
    let mut start = 0;
    for (index, c) in text.char_indices() {
        match c {
            '"' | '\'' | '\\' => return StyleText::Unknown(Undeclared::Token),
            '/' if text[index + 1..].starts_with('*') => {
                return StyleText::Unknown(Undeclared::Token);
            }
            '!' => return StyleText::Unknown(Undeclared::Priority),
            '{' | '}' => return StyleText::Unknown(Undeclared::Structure),
            '(' => open.push(')'),
            '[' => open.push(']'),
            ')' | ']' => {
                if open.pop() != Some(c) {
                    return StyleText::Unknown(Undeclared::Structure);
                }
            }
            ';' if !open.is_empty() => return StyleText::Unknown(Undeclared::Structure),
            ';' => {
                parts.push(&text[start..index]);
                start = index + 1;
            }
            '\r' => return StyleText::Unknown(Undeclared::Rewritten),
            c if c.is_control() && !css_space(c) => {
                return StyleText::Unknown(Undeclared::Rewritten);
            }
            c if c.is_whitespace() && !c.is_ascii() => {
                return StyleText::Unknown(Undeclared::Rewritten);
            }
            _ => {}
        }
    }
    if !open.is_empty() {
        return StyleText::Unknown(Undeclared::Structure);
    }
    parts.push(&text[start..]);
    let mut declarations = Vec::new();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    for part in parts {
        solid_kernel::work::tick();
        let part = part.trim_matches(css_space);
        if part.is_empty() {
            continue;
        }
        let Some((name, value)) = part.split_once(':') else {
            return StyleText::Unknown(Undeclared::Name);
        };
        let name = name.trim_matches(css_space);
        let value = value.trim_matches(css_space);
        if !plain_name(name) {
            return StyleText::Unknown(Undeclared::Name);
        }
        let custom = name.starts_with("--");
        // `url(a: b)` is a bad URL; normalized, `url(a:b)` is one.
        let colon_space = value
            .match_indices(':')
            .any(|(at, _)| value[at + 1..].starts_with(css_space));
        if colon_space {
            return StyleText::Unknown(Undeclared::Rewritten);
        }
        let name = if custom {
            if value.is_empty() {
                return StyleText::Unknown(Undeclared::EmptyCustom);
            }
            // Its text is its value: the normalization's collapsing changes it.
            if value.contains("  ") || value.contains(['\t', '\n', '\u{C}']) {
                return StyleText::Unknown(Undeclared::Rewritten);
            }
            name.to_owned()
        } else {
            if value.is_empty() {
                continue;
            }
            name.to_ascii_lowercase()
        };
        if !seen.insert(name.clone()) {
            return StyleText::Unknown(Undeclared::Repeated);
        }
        let value = if custom {
            value.to_owned()
        } else {
            let mut collapsed = String::with_capacity(value.len());
            let mut space = false;
            for c in value.chars() {
                if css_space(c) {
                    space = true;
                } else {
                    if space {
                        collapsed.push(' ');
                    }
                    space = false;
                    collapsed.push(c);
                }
            }
            collapsed
        };
        declarations.push(Declaration { name, value });
    }
    // The object literal's text (`name:value` joined by `;`) against the string's, as the
    // server's markup holds it (the DOM's template trims a trailing `;` more, which an equal
    // text does not have).
    let written = solid_html::normalize_attribute_value("style", text);
    let mut rest = written.as_str();
    for (index, declaration) in declarations.iter().enumerate() {
        let same = (index == 0 || strip(&mut rest, ";"))
            && strip(&mut rest, &declaration.name)
            && strip(&mut rest, ":")
            && strip(&mut rest, &declaration.value);
        if !same {
            return StyleText::Unknown(Undeclared::Respelled);
        }
    }
    if !rest.is_empty() {
        return StyleText::Unknown(Undeclared::Respelled);
    }
    StyleText::Declarations(declarations)
}

/// Whether `rest` starts with `prefix`, which it then leaves behind.
fn strip(rest: &mut &str, prefix: &str) -> bool {
    match rest.strip_prefix(prefix) {
        Some(after) => {
            *rest = after;
            true
        }
        None => false,
    }
}

/// The CSS property a style object's key names ([`style_name`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleName {
    /// A standard property's name, ASCII lower-cased: what `setProperty` and the CSS parser
    /// both look up. Whether it is a property is the engine's data.
    Property(String),
    /// A custom property (`--x`), its name as written.
    Custom,
    Unknown(Unnamed),
}

/// Why [`StyleName::Unknown`] (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unnamed {
    /// Not a plain identifier: white space, an escape, a comment, a character outside ASCII
    /// letters, digits, `-` and `_`. `setProperty` and the CSS parser may read different names.
    Spelling,
    /// The key itself is not known (a computed key the constants do not fold).
    Key,
}

/// The CSS property the style object key `key` names, in every way Solid 2.0.4 writes it (see
/// the module documentation). Linear in the key.
pub fn style_name(key: &str) -> StyleName {
    if !plain_name(key) {
        return StyleName::Unknown(Unnamed::Spelling);
    }
    if key.starts_with("--") {
        StyleName::Custom
    } else {
        StyleName::Property(key.to_ascii_lowercase())
    }
}

/// Whether `text`, a style value as the markup holds it after `name:`, stays inside its own
/// declaration (see the module documentation). Linear in the text.
pub fn plain_style_value(text: &str) -> bool {
    text.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(byte, b' ' | b'.' | b',' | b'%' | b'#' | b'+' | b'-' | b'_')
    })
}

/// The class tokens `value` prints when it is converted to a string (a template's part, a `+`
/// operand, a join's item), in order and with their repeats, when a class array holding that
/// one value prints the same sequence on a fresh client and on the server (Solid 2.0.4's
/// `className` and `ssrClassName`), and every token is one the array form's later writes
/// handle as a string's do: split the same by JavaScript ([`Tokens::clean`]), removed when it
/// is gone (not [`Tokens::quirky`]), kept in its place (not [`Tokens::indexed`]). `None`
/// otherwise: an array (a string prints its commas), `true` or `false` (a string prints the
/// word), a repeated token (the array keeps one), `undefined`, an inherited name, a number
/// that is an index. Linear in the text.
pub fn class_item(value: &Const) -> Option<Vec<String>> {
    if matches!(value, Const::Array(_)) {
        return None;
    }
    let string = tokens(&value.to_js_string());
    if !string.clean || string.quirky || string.indexed {
        return None;
    }
    let array = Value::Known(Const::Array(vec![value.clone()].into()));
    for mode in [Mode::Dom, Mode::Ssr] {
        let same = match print(&Sink::Class, mode, &array) {
            Printed::Text(text) => tokens(&text).list == string.list,
            Printed::Absent => string.list.is_empty(),
            _ => false,
        };
        if !same {
            return None;
        }
    }
    Some(string.list)
}

/// What a class array's writes leave ([`class_array`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassArray {
    /// The tokens the items before the last printing one always print.
    pub fixed: usize,
    /// The different token sequences the last printing item prints (an empty one counts).
    pub outcomes: usize,
}

/// Whether a class array, written again and again to one client element with any of its
/// items' outcomes, always leaves exactly the tokens of its current items, in item order; and
/// then its shape ([`ClassArray`]). `items`: per item, in order, the token sequence of each of
/// its outcomes, each as [`class_item`] answers it (the premise: no repeat inside one, nothing
/// quirky or indexed). `hydrates`: the element may be server markup a hydrating client adopts
/// (`false` only where the host says nothing hydrates).
///
/// The client's `className` applies an array as a difference against the previous one
/// ([`Unprinted::Previous`]): a name still wanted stays where it is, a name gone is removed, a
/// new name is appended. So the attribute keeps item order after every write exactly when no
/// write appends a name that belongs before one that stays, which this answers by a
/// sufficient shape (any two joint outcomes may follow each other; no correlation between
/// items is assumed):
///
/// - no token is printed by two items, nor by two different outcomes of one (a name both the
///   old and the new value hold stays put while the others move around it);
/// - every item before the last one that may print a token prints one sequence, whatever its
///   outcome (a name it adds would be appended after the later items' names).
///
/// The last printing item's outcomes are then disjoint sequences after a fixed prefix: each
/// write removes one and appends another, in its own order.
///
/// A hydrating client keeps the server's attribute and records its *own* first value as what
/// it applied. Where the two differ (state the server and the client compute differently: an
/// environment test, storage), a string's next changed write replaces the attribute, while the
/// array's removes only the names of the client's values: a class only the server's value held
/// stays for good. With at most two outcomes of the last item this cannot show: the first
/// value that differs from the client's first is the server's, whose names the attribute
/// already holds in place (adding them again changes nothing), and from there each write
/// removes exactly what the previous one held. So under `hydrates` a third outcome is declined.
///
/// `None` when not proven; an array that never prints a token is `fixed: 0, outcomes: 1`.
/// Linear in the tokens.
pub fn class_array<'t>(
    items: impl IntoIterator<Item = &'t [Vec<String>]>,
    hydrates: bool,
) -> Option<ClassArray> {
    let items: Vec<&[Vec<String>]> = items.into_iter().collect();
    let Some(last) = items
        .iter()
        .rposition(|outcomes| outcomes.iter().any(|tokens| !tokens.is_empty()))
    else {
        return Some(ClassArray {
            fixed: 0,
            outcomes: 1,
        });
    };
    let mut seen: FxHashSet<&str> = FxHashSet::default();
    let mut sequences: FxHashSet<&[String]> = FxHashSet::default();
    let mut fixed = 0;
    for (index, outcomes) in items[..=last].iter().enumerate() {
        let first = outcomes.first()?;
        if index < last && outcomes.iter().any(|tokens| tokens != first) {
            return None;
        }
        sequences.clear();
        for tokens in outcomes.iter() {
            // The same sequence again is the same outcome.
            if !sequences.insert(tokens.as_slice()) {
                continue;
            }
            for token in tokens {
                if !seen.insert(token.as_str()) {
                    return None;
                }
            }
        }
        if index < last {
            fixed += first.len();
        }
    }
    if hydrates && sequences.len() > 2 {
        return None;
    }
    Some(ClassArray {
        fixed,
        outcomes: sequences.len(),
    })
}

/// Whether a constant written as `innerHTML` leaves what it leaves as `textContent`
/// ([`markup_text`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkupText {
    /// One text node holding the constant's text, the same written either way, in every mode.
    Text,
    /// A string holding `<` or `&`: the parser may read a tag or a character reference.
    Markup,
    Unknown(Unmarked),
}

/// Why [`MarkupText::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unmarked {
    /// Not a string or a number.
    Form,
    /// Falsy (`""`, `0`, `NaN`): a hydratable server writes a falsy `textContent` as a space.
    Falsy,
    /// A carriage return or a NUL, which the parser rewrites.
    Parsed,
    /// An element whose content the parser does not read as ordinary content, or whose setters
    /// may be its own.
    Context,
}

/// Whether the parser reads a `tag`'s content as ordinary content: text stays where it is
/// written, as one text node, and a balanced phrasing subtree is built as written (see the
/// module documentation, "Markup or text"). Not raw or escapable raw text, not a void or
/// custom element, not a table part, `<select>`, `<frameset>`, `<template>` or a document
/// shell's `<html>`/`<head>`.
pub fn ordinary_content(tag: &str) -> bool {
    !super::fact::raw_text(tag)
        && !solid_html::is_void_element(tag)
        && !tag.contains('-')
        && !super::fact::one_of(
            tag,
            &[
                "table", "thead", "tbody", "tfoot", "tr", "colgroup", "select", "frameset",
                "template", "html", "head",
            ],
        )
}

/// Whether `value`, written as `innerHTML` in a `tag`, leaves what it leaves as `textContent`
/// (see the module documentation).
pub fn markup_text(tag: &str, value: &Const) -> MarkupText {
    let ordinary = ordinary_content(tag);
    let outcome = match value {
        Const::String(text) if text.contains(['<', '&']) => return MarkupText::Markup,
        Const::String(text) if text.is_empty() => MarkupText::Unknown(Unmarked::Falsy),
        Const::String(text) if text.contains(['\r', '\0']) => MarkupText::Unknown(Unmarked::Parsed),
        Const::String(_) => MarkupText::Text,
        Const::Number(number) if *number == 0.0 || number.is_nan() => {
            MarkupText::Unknown(Unmarked::Falsy)
        }
        Const::Number(_) => MarkupText::Text,
        _ => MarkupText::Unknown(Unmarked::Form),
    };
    match outcome {
        MarkupText::Text if !ordinary => MarkupText::Unknown(Unmarked::Context),
        outcome => outcome,
    }
}

/// What an element's JSX children print ([`children_markup`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildrenMarkup {
    /// The markup the children write in every mode, which the parser reads back as them (the
    /// empty string: no child renders).
    Markup(Box<str>),
    Unknown(Unserialized),
}

/// Why [`ChildrenMarkup::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unserialized {
    /// The element has no content property: the question is not answered for it.
    Unasked,
    /// An expression that may render something, a component or a fragment among the children.
    Dynamic,
    /// An element that is no plain phrasing element written bare, or one holding more than text.
    Element,
    /// Text the parser may not read as written (`<`, `&`, a carriage return, a NUL).
    Text,
    /// More than [`MAX_CHILDREN_MARKUP`] bytes.
    Long,
}

/// The most markup [`children_markup`] answers with: the constants hold no longer text
/// (`solid_semantic::values::MAX_TEXT`), so none could be compared with it.
pub const MAX_CHILDREN_MARKUP: usize = solid_semantic::values::MAX_TEXT;

/// The phrasing elements with no parsing rule of their own (no implied end tag, no scope they
/// close, no content model the tree builder enforces): balanced, they are built as written
/// wherever text is.
pub const PLAIN_PHRASING: [&str; 21] = [
    "abbr", "b", "bdi", "bdo", "cite", "code", "data", "dfn", "em", "i", "kbd", "mark", "q", "s",
    "samp", "small", "span", "strong", "sub", "sup", "var",
];

/// The elements [`content_differs`] answers for: ordinary flow and phrasing containers whose
/// content the parser builds as written, with no rule of its own for their first newline
/// (`pre`, `textarea`, `listing` drop it), their content model (`select`, `option`,
/// `optgroup`, `datalist`, a table part, `ruby`), their nesting (`a`, `button`, `form`,
/// `p` inside phrasing) or their text (raw text, a void element). `p` is kept: its content in
/// the grammar is plain phrasing, which closes none of it.
const DIFFERS_IN: [&str; 15] = [
    "div", "p", "section", "article", "aside", "header", "footer", "main", "nav", "h1", "h2", "h3",
    "h4", "h5", "h6",
];

/// Whether `value`, written as `innerHTML` in a `tag`, leaves other content than `markup`
/// leaves ([`children_markup`]'s answer for the same element), proven
/// ([`ChildrenMarkup`]'s grammar on both sides): the property's text (`null` clears the
/// content, `undefined` prints `undefined`, a string as it is; not a number, whose text
/// JavaScript computes) and `markup` are each text with no `<`, `&`, carriage return, NUL or
/// byte order mark and bare [`PLAIN_PHRASING`] elements holding only such text, written
/// exactly as [`children_markup`] writes them (lower case, no white space inside a tag, every
/// element closed), in an element of [`DIFFERS_IN`] or [`PLAIN_PHRASING`]; the verdict is the
/// content oracle's (`solid_html::content::same_tree`: both parsed in the element, the trees
/// compared). The fragment parser builds those as written, in that element and in the server's
/// markup where the element is, and the text is that tree's only spelling in the grammar, so
/// the oracle answers there exactly as the texts' equality would, never `Unknown`. `None` for
/// anything else (a boolean, a number, an array, any other markup, another element): no
/// answer. Where the element itself is (inside a `<select>`, which drops tags) and who else
/// writes its content (a `ref`) are the caller's to rule out. Linear in the texts (the grammar
/// first, then two parses of at most `MAX_TEXT` bytes).
pub fn content_differs(tag: &str, value: &Const, markup: &str) -> Option<bool> {
    if !DIFFERS_IN.contains(&tag) && !PLAIN_PHRASING.contains(&tag) {
        return None;
    }
    let text = match value {
        Const::Null => "",
        Const::Undefined => "undefined",
        Const::String(text) => &**text,
        Const::Number(_) | Const::Bool(_) | Const::Array(_) => return None,
    };
    if !(plain_markup(text) && plain_markup(markup)) {
        return None;
    }
    match solid_html::content::same_tree(solid_html::content::Context::html(tag), text, markup) {
        solid_html::content::Tree::Same => Some(false),
        solid_html::content::Tree::Differs => Some(true),
        solid_html::content::Tree::Unknown(_) => None,
    }
}

/// Whether `text` is in [`children_markup`]'s grammar ([`content_differs`]): text with no `<`,
/// `&`, carriage return, NUL or byte order mark, and `<tag>` text `</tag>` for a tag of
/// [`PLAIN_PHRASING`], no deeper. At most [`MAX_CHILDREN_MARKUP`] bytes. One pass.
fn plain_markup(text: &str) -> bool {
    if text.len() > MAX_CHILDREN_MARKUP {
        return false;
    }
    let mut open: Option<&str> = None;
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&', '\r', '\0', '\u{feff}']) {
        solid_kernel::work::tick();
        if !rest[at..].starts_with('<') {
            return false;
        }
        let tag = &rest[at + 1..];
        let (closing, tag) = match tag.strip_prefix('/') {
            Some(tag) => (true, tag),
            None => (false, tag),
        };
        let Some(end) = tag.find('>') else {
            return false;
        };
        let name = &tag[..end];
        if !PLAIN_PHRASING.contains(&name) {
            return false;
        }
        match (closing, open) {
            (false, None) => open = Some(name),
            (true, Some(current)) if current == name => open = None,
            _ => return false,
        }
        rest = &tag[end + 1..];
    }
    open.is_none()
}

/// What `children` (an element's planned JSX children) print (see the module documentation).
pub fn children_markup(children: &[crate::PlanNode]) -> ChildrenMarkup {
    use crate::PlanNode;
    fn text(out: &mut String, value: &str) -> Result<(), Unserialized> {
        if value.contains(['<', '&', '\r', '\0']) {
            return Err(Unserialized::Text);
        }
        if out.len() + value.len() > MAX_CHILDREN_MARKUP {
            return Err(Unserialized::Long);
        }
        out.push_str(value);
        Ok(())
    }
    // An expression child: nothing for one that renders nothing, its text for a string the
    // compiler folds into the markup (`InsertKind::Static`: the template's text, the server's
    // text), unknown for any other (a number: its text is JavaScript's, not computed here).
    fn folded(out: &mut String, insert: &crate::Insert) -> Result<(), Unserialized> {
        if insert.nothing {
            return Ok(());
        }
        match (&insert.kind, &insert.folded) {
            (crate::InsertKind::Static, Some(crate::StaticValue::String(value)))
                if !insert.spread =>
            {
                text(out, value)
            }
            _ => Err(Unserialized::Dynamic),
        }
    }
    let mut out = String::new();
    let mut print = || -> Result<(), Unserialized> {
        for child in children {
            solid_kernel::work::tick();
            match child {
                PlanNode::Text { value, .. } => text(&mut out, value)?,
                PlanNode::Insert(insert) => folded(&mut out, insert)?,
                PlanNode::Element(element) => {
                    let plain = PLAIN_PHRASING.contains(&element.tag.as_str())
                        && !element.universal
                        && element.attrs.is_empty()
                        && element.spread.is_none()
                        && element.removed.is_empty();
                    if !plain {
                        return Err(Unserialized::Element);
                    }
                    if out.len() + 2 * element.tag.len() + 5 > MAX_CHILDREN_MARKUP {
                        return Err(Unserialized::Long);
                    }
                    out.push('<');
                    out.push_str(&element.tag);
                    out.push('>');
                    for inner in &element.children {
                        solid_kernel::work::tick();
                        match inner {
                            PlanNode::Text { value, .. } => text(&mut out, value)?,
                            PlanNode::Insert(insert) => folded(&mut out, insert)?,
                            PlanNode::Element(_) => return Err(Unserialized::Element),
                            _ => return Err(Unserialized::Dynamic),
                        }
                    }
                    out.push_str("</");
                    out.push_str(&element.tag);
                    out.push('>');
                }
                _ => return Err(Unserialized::Dynamic),
            }
        }
        Ok(())
    };
    match print() {
        Ok(()) => ChildrenMarkup::Markup(out.into_boxed_str()),
        Err(reason) => ChildrenMarkup::Unknown(reason),
    }
}

/// The markup a client's template writes for an element `host`'s JSX children when every one
/// is static ([`super::Writers::static_children`]): text and strings the compiler folds into
/// the markup (`InsertKind::Static`), with no `<`, `&`, carriage return or NUL, and native
/// elements with no attribute, spread or removed form, not universal, of a phrasing tag the
/// parser keeps where written (`span`, `b`, `em`, `code`, `br`, `img`, ...; [`STATIC_PHRASING`])
/// or a `div` or `p` where no `p` is open around it in button scope (the host, an ancestor
/// within the children, or, where `p_open`, one around the host: [`super::fact::p_open_in`];
/// a `<div>` or `<p>` start tag closes it, review 3 of lane B, B5), holding the same, at any depth (`<tag>` … `</tag>`, a void
/// element's start tag alone). Written into the template, they are what the element holds
/// once cloned, before any property its code writes, and the parser keeps every one inside
/// it. `None` for anything else: an expression, even one that renders nothing (the compiler
/// emits its `insert`, which runs after the element's property writes), a component, a
/// fragment, an attribute, another tag (one whose start tag closes or moves an open element:
/// `a`, `li`, a heading, a table part, `option`, a ruby part, ...), or past
/// [`MAX_CHILDREN_MARKUP`] bytes. Linear in the children.
pub fn static_children(host: &str, children: &[crate::PlanNode], p_open: bool) -> Option<String> {
    use crate::PlanNode;
    fn text(out: &mut String, value: &str) -> Option<()> {
        if value.contains(['<', '&', '\r', '\0']) || out.len() + value.len() > MAX_CHILDREN_MARKUP {
            return None;
        }
        out.push_str(value);
        Some(())
    }
    fn nodes(out: &mut String, children: &[PlanNode], in_p: bool) -> Option<()> {
        for child in children {
            solid_kernel::work::tick();
            match child {
                PlanNode::Text { value, .. } => text(out, value)?,
                PlanNode::Insert(insert) => match (&insert.kind, &insert.folded) {
                    (crate::InsertKind::Static, Some(crate::StaticValue::String(value)))
                        if !insert.spread && !insert.nothing =>
                    {
                        text(out, value)?;
                    }
                    _ => return None,
                },
                PlanNode::Element(element) => {
                    let tag = element.tag.as_str();
                    let kept =
                        STATIC_PHRASING.contains(&tag) || (!in_p && matches!(tag, "div" | "p"));
                    let plain = kept
                        && !element.universal
                        && element.attrs.is_empty()
                        && element.spread.is_none()
                        && element.removed.is_empty();
                    if !plain || out.len() + 2 * tag.len() + 5 > MAX_CHILDREN_MARKUP {
                        return None;
                    }
                    out.push('<');
                    out.push_str(tag);
                    out.push('>');
                    if solid_html::is_void_element(tag) {
                        if !element.children.is_empty() {
                            return None;
                        }
                        continue;
                    }
                    nodes(out, &element.children, in_p || tag == "p")?;
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
                _ => return None,
            }
        }
        Some(())
    }
    let mut out = String::new();
    nodes(&mut out, children, super::fact::p_open_in(host, p_open))?;
    Some(out)
}

/// The phrasing tags [`static_children`] takes anywhere: the parser keeps each where written
/// inside any ordinary element, an open `p` included (no start tag of them closes or moves an
/// open element; JSX nests them as written, so no formatting element is misnested), and none
/// has a content model the parser treats specially.
pub const STATIC_PHRASING: [&str; 29] = [
    "span", "b", "i", "em", "strong", "code", "small", "sub", "sup", "u", "s", "mark", "abbr",
    "cite", "q", "kbd", "samp", "var", "time", "data", "br", "wbr", "img", "bdi", "bdo", "dfn",
    "ins", "del", "label",
];

/// What a `<textarea>`'s content is written as (review 3 of lane B, F1): the fresh client's
/// template text and the server's markup after the start tag, as each compiler writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextareaText {
    /// The DOM template's text (`solid_emit_dom`): JSX text as written (entities kept, `<`
    /// escaped), a folded insert or a literal default value escaped (`&` and `<`).
    pub template: String,
    /// The server's markup, where it is known to write the same characters: JSX text as
    /// written, a literal default value escaped as the template's; a folded insert only where
    /// escaping changes nothing (the server writes it raw). `None` otherwise.
    pub server: Option<String>,
    /// The text is a folded string default value (`defaultValue={"…"}`) that
    /// `@solidjs/babel-plugin` 2.0.3 writes otherwise (review 4 of lane B, R4-B1): it collapses
    /// such a value's whitespace as JSX text's (dom-expressions' `trimWhitespace`: `\r`
    /// dropped, lines joined, each run of JavaScript's `\s` one space), in both modes, where this
    /// compiler and the native `@solidjs/compiler` keep it raw. Read only under a compiler
    /// known to keep it ([`babel_collapses`]).
    pub compiler_dependent: bool,
}

/// Whether `@solidjs/babel-plugin`'s whitespace collapse changes `text`: it holds a character
/// of JavaScript's `\s` other than a space, or two in a row.
pub fn babel_collapses(text: &str) -> bool {
    let space = |c: char| {
        matches!(
            c,
            '\t' | '\n'
                | '\u{b}'
                | '\u{c}'
                | '\r'
                | ' '
                | '\u{a0}'
                | '\u{1680}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        ) || ('\u{2000}'..='\u{200a}').contains(&c)
    };
    let mut previous = false;
    for c in text.chars() {
        let is = space(c);
        if is && (c != ' ' || previous) {
            return true;
        }
        previous = is;
    }
    false
}

/// A `<textarea>`'s [`TextareaText`]: from the promoted default value (a write of
/// `ContentKey::TextareaValue`, which replaces the children: a string literal, a folded string
/// or number), else from its JSX children, each JSX text or a folded static insert (no
/// element, component, fragment, spread, or expression the compiler leaves to `insert`).
/// `None` for anything else.
pub fn textarea_text(
    element: &crate::Element,
    effective: &super::Effective,
) -> Option<TextareaText> {
    use super::fact::{ContentKey, WritePath, WriteValue};
    use crate::PlanNode;
    use solid_html::escape_text_value;
    let escape_text = |text: &str| text.replace('<', "&lt;");
    let default = effective.attributes.iter().find_map(|attribute| {
        attribute
            .writes
            .iter()
            .find(|write| matches!(write.path, WritePath::Content(ContentKey::TextareaValue)))
    });
    if let Some(write) = default {
        let mut compiler_dependent = false;
        let text = match &write.value {
            WriteValue::Text(text) => {
                escape_text(&crate::text::trim_jsx_text(&escape_text_value(text)))
            }
            WriteValue::Folded(crate::Confident::Str(text)) => {
                compiler_dependent = babel_collapses(text);
                escape_text_value(text)
            }
            WriteValue::Folded(crate::Confident::Num(number)) => {
                escape_text_value(&solid_semantic::static_value::format_number(*number))
            }
            _ => return None,
        };
        return Some(TextareaText {
            server: Some(text.clone()),
            template: text,
            compiler_dependent,
        });
    }
    let mut template = String::new();
    let mut server = Some(String::new());
    for child in &element.children {
        solid_kernel::work::tick();
        match child {
            PlanNode::Text { value, .. } => {
                template.push_str(&escape_text(value));
                if let Some(server) = &mut server {
                    server.push_str(value);
                }
            }
            PlanNode::Insert(insert) if !insert.spread && !insert.nothing => {
                let value = insert.folded.clone()?.into_text();
                let escaped = escape_text_value(&value);
                if escaped != value {
                    server = None;
                }
                if let Some(server) = &mut server {
                    server.push_str(&value);
                }
                template.push_str(&escaped);
            }
            _ => return None,
        }
        if template.len() > MAX_CHILDREN_MARKUP {
            return None;
        }
    }
    Some(TextareaText {
        template,
        server,
        compiler_dependent: false,
    })
}
