//! What a `style` object literal writes (FACTS2 P, the style sink's row for an object):
//! [`CheckCx::style_object`].
//!
//! Question: for an object literal given to a native element's `style`, which CSS property does
//! each of its definitions name, is that definition the only one of its key, and can its value's
//! text leave its own declaration? Answer: [`StyleObject`], one [`StyleEntry`] per definition of
//! the keys fact ([`solid_semantic::values::keys`], whose list it holds), computed once per
//! object and kept by the object's node, so no consumer derives it again.
//!
//! Confident core, each `Unknown` with its reason:
//!
//! - **name** ([`solid_plan::effective::print::style_name`]): the property both
//!   `style.setProperty` and the CSS parser read for the key, known for a plain identifier only;
//!   a key with white space, an escape or any other character is `Unknown(Spelling)` (the two
//!   readers may disagree: `" coLor "` is `color` in the markup and nothing for `setProperty`),
//!   a key the keys fact does not name is `Unknown(Key)`.
//! - **once**: no other definition of the object has the same key, as JavaScript names it. A key
//!   defined twice keeps its last definition's value (a getter's included), so an edit of an
//!   earlier definition's name revives a value the object had dropped. `false` for every entry
//!   when any definition's name is unknown (it may be any key).
//! - **value** ([`StyleValue`]): `Plain` when the value is written as a literal whose text stays
//!   inside its declaration in the markup ([`solid_plan::effective::print::plain_style_value`]);
//!   else `Unknown`: not a literal (`Dynamic`: the server writes `name:value` with whatever text
//!   the value holds at run time, a `;` and another declaration included), or a literal whose
//!   text may leave its declaration (`Text`).
//!
//! Which names are CSS properties is data the consumer holds, not this fact.
//!
//! Cost: one pass over the object's properties (the keys fact), one hash lookup per definition
//! for `once`, one pass over each literal's text. One map entry per object asked about.

use std::cell::RefCell;
use std::rc::Rc;

use oxc_ast::ast::ObjectExpression;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_plan::effective::print::{StyleName, Unnamed, plain_style_value, style_name};
use solid_semantic::values::{KeyName, Keys};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    objects: RefCell<FxHashMap<NodeId, Rc<StyleObject>>>,
}

/// What a `style` object literal writes ([`CheckCx::style_object`]).
#[derive(Debug)]
pub struct StyleObject {
    /// The object's definitions ([`solid_semantic::values::keys`]).
    pub keys: Keys,
    /// One per definition of [`Keys::list`], in its order.
    pub entries: Vec<StyleEntry>,
}

/// One definition of a [`StyleObject`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleEntry {
    /// The CSS property the key names, in every way Solid writes it.
    pub name: StyleName,
    /// Whether this is the only definition of its key in the object.
    pub once: bool,
    pub value: StyleValue,
}

/// Whether a definition's value stays inside its own declaration in the markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleValue {
    /// A literal whose text cannot end its declaration or begin another.
    Plain,
    Unknown(Unvalued),
}

/// Why [`StyleValue::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unvalued {
    /// Not written as a literal: its text is the run's.
    Dynamic,
    /// A literal with a character that may leave the declaration (`;`, a bracket, a quote, a
    /// backslash, `/`, `!`...).
    Text,
}

impl CheckCx<'_, '_> {
    /// What the object literal `object` writes as a `style` (see the module documentation),
    /// computed on first use and kept by the object's node.
    pub fn style_object(&self, object: &ObjectExpression<'_>) -> Rc<StyleObject> {
        let node = object.node_id();
        if let Some(found) = self.shared.styles.objects.borrow().get(&node) {
            return Rc::clone(found);
        }
        let keys = self.keys(object);
        let source = self.source();
        // How many definitions each known key has; any unknown key may be any of them.
        let mut counts: FxHashMap<&str, u32> = FxHashMap::default();
        let mut all_known = true;
        for key in &keys.list {
            match &key.name {
                KeyName::Known(name) => *counts.entry(name.as_str()).or_default() += 1,
                KeyName::Unknown(_) => all_known = false,
            }
        }
        let entries = keys
            .list
            .iter()
            .map(|key| {
                solid_kernel::work::tick();
                let (name, once) = match &key.name {
                    KeyName::Known(name) => (
                        style_name(name),
                        all_known && counts.get(name.as_str()) == Some(&1),
                    ),
                    KeyName::Unknown(_) => (StyleName::Unknown(Unnamed::Key), false),
                };
                let value = match key.literal {
                    None => StyleValue::Unknown(Unvalued::Dynamic),
                    Some(span) => {
                        let text = &source[span.start as usize..span.end as usize];
                        if plain_style_value(text) {
                            StyleValue::Plain
                        } else {
                            StyleValue::Unknown(Unvalued::Text)
                        }
                    }
                };
                StyleEntry { name, once, value }
            })
            .collect();
        drop(counts);
        let found = Rc::new(StyleObject { keys, entries });
        self.shared
            .styles
            .objects
            .borrow_mut()
            .insert(node, Rc::clone(&found));
        found
    }
}
