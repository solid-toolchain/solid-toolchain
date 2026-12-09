//! `solid/style-prop`: a native element's `style` (eslint-plugin-solid's rule of the same name),
//! narrowed to what is proven wrong for Solid 2.0.4.
//!
//! Solid 2.0.4 writes a style object property by property, the name as written: on the client
//! `style.setProperty(name, value)` (or the template's `style` text, for the values the compiler
//! knows), on the server `name:value` in the markup. Neither renames `fontSize` nor adds `px`.
//! `setProperty` lowercases a name and CSS compares names ignoring ASCII case, so `COLOR` is
//! `color`; `fontSize` is `fontsize`, which no property is, and the declaration does nothing.
//! The rule reports:
//!
//! - a key written in camelCase (an ASCII uppercase letter after a lowercase letter or a digit)
//!   whose lowercase spelling is no CSS property ([`properties::PROPERTIES`]): CSS names are
//!   lowercase words joined by `-`, so a camelCase name is never one. When its kebab-case
//!   spelling is a property, `Use font-size instead of fontSize.`, with a rename where it is
//!   proven to add that one declaration and change no other (below); otherwise `fontSize is
//!   not a valid CSS property.` A name with no camelCase hump (`colour`, `-moz-new-thing`,
//!   `Anchor`) is not reported: it may be a property the data does not know yet. Custom
//!   properties (`--x`) are anyone's. Only a key that is a plain identifier is judged
//!   (`StyleName::Property`): `" coLor "` and `"\63oLor"` are `color` to the CSS parser, which
//!   reads the markup, and nothing to `setProperty`, so nothing is said of them;
//! - a string written in place (`style="color: red"`, a string or a template in braces): the
//!   object form, the plugin's default (`allowString: false`). Solid writes a string correctly
//!   (`cssText`, or the markup), so this one is a style report. Its fix (`{{"color":"red"}}`)
//!   is made from the string's declarations, and only where the object prints the very text
//!   the string prints in the markup (`style="color:red;"` keeps its `;` on the server, the
//!   object has none: a `[style="color:red;"]` selector would stop matching).
//!
//! # The rename
//!
//! `fontSize` to `"font-size"` adds the declaration `font-size` and must change nothing else.
//! It is offered only where that is proven from the style object's facts
//! ([`CheckCx::style_object`]):
//!
//! - the object's definitions are all known (no spread, no `__proto__`, every key named);
//! - the renamed key has one definition (`{ fontSize: "10px", get fontSize() {} }` keeps the
//!   getter's value: renaming the first would revive `10px`);
//! - every other definition is inert: a custom property or another camelCase key that is no
//!   property (it writes nothing, like the renamed one), with a plain literal value. Any other
//!   key may already write the destination: through CSS syntax (`"font-size "`), through an
//!   alias (`gap` beside `gridGap`, `word-wrap` beside `overflowWrap`) or a shorthand (`font`
//!   beside `lineHeight`), which only the engine's tables tell apart, or through its value's
//!   text (`"1px;font-size:30px"` in the markup). The rename would then replace a declaration
//!   that works: no fix.
//!
//! Not reported (false negatives by design): numbers on lengths (`width: 10`: a quirks-mode
//! document takes them); a string reached through a name or a condition (`style={S}`); a
//! component's `style`; a `style` a later spread may replace, or one the plan does not order
//! against another spelling; a universal renderer's elements, and every element where the
//! host does not know the output mode; a key in a getter, a method or a setter; a computed key
//! the constants do not know; what TypeScript reports itself, or may (a key it rejects with
//! TS2353 or TS2561: asked, and silent without an answer in a file it may check).
//!
//! # Facts
//!
//! - **Render facts and writers** (`CheckCx::render`, `solid_plan::effective`): the element is
//!   a native element the server writes (or, where the server drops it, the DOM: JSX in an
//!   event handler), not a universal renderer's; its style sink's writers
//!   (`Writers::of(Sink::Style)`) have a winner, the attribute the plan leaves last, which is
//!   the `style` attribute reported; and none of the reasons that it may not remain:
//!   `SPREAD_AFTER` (a later spread may replace it), `REPEATED`/`ALIAS` (another spelling the
//!   plan does not order), `REFUSED`, `UNIVERSAL`, `UNPLANNED`, in either mode that writes the
//!   element (the reasons of both are joined). The string's fix also requires
//!   no spread at all (`SPREAD_BEFORE`): each spread update re-applies the style, a string as
//!   `cssText`, which wipes declarations a `ref` or a library set, where an object writes only
//!   its own keys (rev-facts-pr25 B1); nor the two causes of `MARKUP` that touch the element's
//!   own family (C8: the writers' reasons per cause, in the modes that keep them):
//!   `MARKUP_ATTRIBUTE` on the server, where the object is written at run time
//!   (`ssrStyleProperties`) and the string is static text, and JSX in an attribute value of
//!   the family, which the server writes raw inside the quotes while it is static, is
//!   stringified (`[object Object]`) once it is not (the fix check's fuzzing found it); and
//!   `MARKUP_FOREIGN`, where the parser does not build the family as written. Raw
//!   server HTML elsewhere in the module (`MARKUP_RAW`: an `innerHTML`, a `<script>`, a
//!   `<Dynamic>`) does not refuse it (#69 item 4): the fix holds only where the two forms
//!   print the same bytes in the server's markup (the printed text, below), so whatever that
//!   HTML does to the parse of the markup around the element, it does to both alike, and the
//!   writers prove the attribute is the element's only writer of its style in each mode.
//! - **Host render configuration** (`CheckCx::render_config`): the host knows the DOM's
//!   renderer (or the server's HTML) lays out the element (`RenderConfig::dom_tag`); an unknown
//!   output mode may be a universal renderer's, which may give these names a meaning.
//! - **Style objects** (`CheckCx::style_object`, kept by the object's node): the object
//!   literal's definitions (`solid_semantic::values::keys`: each key as JavaScript names it,
//!   `1e3` is `1000`, a computed key's when the constants know it, its kind, and whether a
//!   spread or `__proto__` may add others), and for each one the CSS property it names for
//!   both `setProperty` and the CSS parser (`print::style_name`, unknown for a key that is no
//!   plain identifier), whether it is the key's only definition, and whether its value is a
//!   plain literal.
//! - **Constants** (`CheckCx::attribute_value`, `solid_semantic::values`): a string attribute's
//!   text, character references decoded as the transform decodes them (an opaque module, a
//!   classic script maybe, knows none: no fix).
//! - **Printed text** (`solid_plan::effective::print::style_declarations`): the declarations a
//!   style string sets, the same in the markup (normalized), through `cssText` and in the
//!   server's runtime markup, where the object literal of them prints the string's own text,
//!   or why there is no such list (a comment, `!important`, a quote, an empty custom property,
//!   a name twice, white space the normalization changes, a text the object would respell...).
//! - **Comments** (`CheckCx::comment_meaning`): the string's fix replaces the attribute's value;
//!   a comment inside it refuses the fix.
//! - **TypeScript** (`CheckCx::report_where_accepted`, `Ask::Rejected`): a key report only where
//!   TypeScript does not report TS2353 or TS2561 starting on the property (a file it does not
//!   check reports at once; elsewhere the type layer is asked, and nothing without an answer).
//!   Solid's `JSX.CSSProperties` is csstype's `PropertiesHyphen` with a `` `-${string}` ``
//!   index signature, so it rejects a camelCase key in an object literal unless it starts with
//!   `-`. A fix in a file TypeScript may check (`TypeScope` not `Unchecked`) writes only what
//!   csstype's types take with any string ([`properties::TYPED`], [`properties::KEYWORDS_ONLY`]),
//!   or is offered only where the edited file type-checks: a string's declaration of a
//!   property whose type takes only keywords (`position: fixed`) makes its object form a
//!   [`Suggestion::verified`] fix (research 2.3, T1; #69 item 2), which the host's type layer
//!   checks on the edited text (`Ask::Verify`): withheld where TypeScript reports a new error
//!   (`position: fixd`), with no type layer, or without an answer. The type decides only that
//!   the fix type-checks; what it renders is the printed text's proof above.
//!
//! What is a CSS property is data, not a fact: one sorted table generated by
//! `scripts/style-properties.mjs` from known-css-properties, mdn-data and csstype.
//!
//! # Cost
//!
//! One pass over the element's attributes for the trigger: a `style` written as a string, or as
//! an object literal one of whose keys the rule reports (the style object fact, one pass over
//! the object and one hash lookup per key, kept by node; the constants are built only for a
//! computed key). Only then are the render facts asked (the module planned on first use,
//! without `Needs::PLANS`): one hash lookup per mode for the style sink's writers. Then one
//! count of the object's definitions that are not inert (the rename's proof: one pass, then
//! constant work per report), or a string's declarations in one pass (at most
//! `print::MAX_STYLE_TEXT` bytes). Linear in the element; nothing per candidate walks the
//! module. The scaling gate's catalog holds the rule's shapes (`siblings/style-keys`,
//! `style-repeated-keys`, `style-inert-keys`, `style-computed-keys`, `style-declarations`,
//! `style-spreads`, `style-elements`, and `size/long-style`), its `check`
//! workload with the DOM's output mode so the rule runs past its premise.
//!
//! Options, the plugin's `allowString` (`false`, the default: a string written in place is
//! reported; `true`: it is not, neither the string attribute nor a string or a template in
//! braces). An absent option is `false`; a value that is not a boolean is an error. The
//! camelCase key report does not read it: such a key writes nothing whatever the options.
//! [`RULES`] runs the default; [`StyleProp::with_options`] gives the instance for other options
//! (the project host's configuration picks it from `solid-check.json` or the LSP settings).
//! The plugin's `styleProps` (which props are style props, `["style"]` by default) is not read:
//! the rule always judges a native element's `style`, since a camelCase key there writes no
//! declaration in Solid 2.0.4 (its runtime twin in `solid_equiv/tests/style_prop.rs`), whatever
//! other prop a project names, so `styleProps: ["css"]` would only hide real bugs.
//!
//! [`RULES`]: crate::RULES

mod properties;

use oxc_ast::ast::{
    Expression, JSXAttribute, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement,
    JSXElementName,
};
use std::rc::Rc;

use oxc_span::GetSpan;
use solid_kernel::{Edit, Span, Suggestion};
use solid_plan::effective::print::{StyleName, StyleText, style_declarations};
use solid_plan::effective::{Mode, Reasons, Renderer, Sink};
use solid_semantic::Needs;
use solid_semantic::values::{Key, KeyKind, KeyName};
use solid_syntax::comments::Meaning;

use crate::cx::{StyleEntry, StyleObject, StyleValue};
use crate::types::TypeScope;
use crate::{Check, CheckCx, Visits};

pub struct StyleProp {
    /// The plugin's `allowString`: a string written in place is not reported.
    pub allow_string: bool,
}

/// The instance under `allowString: true`, `'static` like the rules.
static ALLOW_STRING: StyleProp = StyleProp { allow_string: true };

impl StyleProp {
    /// The plugin's default: `{ allowString: false }` (strings reported).
    pub const DEFAULT: StyleProp = StyleProp {
        allow_string: false,
    };

    /// The rule under the plugin's `allowString` (`None` when not given: the default, `false`).
    pub fn with_options(allow_string: Option<bool>) -> &'static StyleProp {
        match allow_string {
            Some(true) => &ALLOW_STRING,
            None | Some(false) => &StyleProp::DEFAULT,
        }
    }
}

const STRING_STYLE: &str = "Use an object for the style prop instead of a string.";

/// What TypeScript reports on an object literal key Solid's `CSSProperties` does not declare:
/// TS2353 ("may only specify known properties"), TS2561 (the same, "did you mean").
const REJECTED_KEY: [u32; 2] = [2353, 2561];

/// The writers' reasons a `style` attribute may not be what the element keeps.
fn not_kept() -> Reasons {
    Reasons::SPREAD_AFTER
        | Reasons::REPEATED
        | Reasons::ALIAS
        | Reasons::REFUSED
        | Reasons::UNIVERSAL
        | Reasons::UNPLANNED
}

/// The property's flags, when `name` (lowercase) is a property.
fn property(name: &str) -> Option<u8> {
    properties::PROPERTIES
        .binary_search_by(|(key, _)| (*key).cmp(name))
        .ok()
        .map(|index| properties::PROPERTIES[index].1)
}

fn known(name: &str) -> bool {
    property(name).is_some()
}

fn typed(name: &str) -> bool {
    property(name).is_some_and(|flags| flags & properties::TYPED != 0)
}

/// What TypeScript takes for `name` (lowercase) in a style object literal with a string value.
fn takes_any_string(name: &str) -> bool {
    match property(name) {
        Some(flags) if flags & properties::TYPED != 0 => flags & properties::KEYWORDS_ONLY == 0,
        // The index signature: `string | number | undefined`.
        _ => name.starts_with('-'),
    }
}

/// An ASCII uppercase letter right after a lowercase letter or a digit: a camelCase name.
fn camel_case(name: &str) -> bool {
    name.as_bytes().windows(2).any(|pair| {
        pair[1].is_ascii_uppercase() && (pair[0].is_ascii_lowercase() || pair[0].is_ascii_digit())
    })
}

/// The kebab-case spelling of a camelCase name: `-` and the lowercase letter for each ASCII
/// uppercase one (`WebkitTransform` is `-webkit-transform`).
fn kebab_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// A `style` attribute's value the rule may report on, as written.
enum Written {
    /// A string literal, or a template literal (`whole`: with no substitution, so a fix that
    /// replaces it deletes no code).
    String { whole: bool },
    /// An object literal, what it writes ([`CheckCx::style_object`]), and whether one of its
    /// keys is reportable (a camelCase name no CSS property spells).
    Object {
        style: Rc<StyleObject>,
        reportable: bool,
    },
}

impl Written {
    /// Whether the rule may report on it: a string (unless strings are allowed), or an object
    /// with a reportable key.
    fn reported(&self, allow_string: bool) -> bool {
        match self {
            Written::String { .. } => !allow_string,
            Written::Object { reportable, .. } => *reportable,
        }
    }
}

/// A key that writes nothing, by its names: a plain identifier (the property `setProperty` and
/// the CSS parser both read: `lowercase`), camelCase, whose lowercase spelling no CSS property
/// is. The name as JavaScript has it.
fn dead_name<'k>(key: &'k Key, entry: &StyleEntry) -> Option<&'k str> {
    let (KeyName::Known(name), StyleName::Property(lowercase)) = (&key.name, &entry.name) else {
        return None;
    };
    (camel_case(name) && !known(lowercase)).then_some(name)
}

/// A key the rule reports: a value or a shorthand whose key writes nothing ([`dead_name`]).
fn reported_key<'k>(key: &'k Key, entry: &StyleEntry) -> Option<&'k str> {
    matches!(key.kind, KeyKind::Value | KeyKind::Shorthand)
        .then(|| dead_name(key, entry))
        .flatten()
}

/// A definition that writes no declaration a rename could replace, whatever the engine's
/// aliases and shorthands are: a custom property or a key that writes nothing, with a plain
/// literal value (its text stays inside its declaration in the markup).
fn inert(key: &Key, entry: &StyleEntry) -> bool {
    entry.value == StyleValue::Plain
        && (entry.name == StyleName::Custom || dead_name(key, entry).is_some())
}

/// `item` when it is a `style` attribute with a value the rule may report on.
fn candidate<'e, 'a>(
    cx: &CheckCx<'_, '_>,
    item: &'e JSXAttributeItem<'a>,
) -> Option<(&'e JSXAttribute<'a>, Written)> {
    let JSXAttributeItem::Attribute(attribute) = item else {
        return None;
    };
    if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "style") {
        return None;
    }
    let written = match attribute.value.as_ref()? {
        JSXAttributeValue::StringLiteral(_) => Written::String { whole: true },
        JSXAttributeValue::ExpressionContainer(container) => {
            match container.expression.as_expression()?.without_parentheses() {
                Expression::StringLiteral(_) => Written::String { whole: true },
                Expression::TemplateLiteral(template) => Written::String {
                    whole: template.expressions.is_empty(),
                },
                Expression::ObjectExpression(object) => {
                    let style = cx.style_object(object);
                    let reportable = style
                        .keys
                        .list
                        .iter()
                        .zip(&style.entries)
                        .any(|(key, entry)| reported_key(key, entry).is_some());
                    Written::Object { style, reportable }
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    Some((attribute, written))
}

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&StyleProp::DEFAULT, crate::Presets::all(1))
        .with_options(&["allowString"]);

impl Check for StyleProp {
    fn rule(&self) -> &'static str {
        "solid/style-prop"
    }

    fn options(&self) -> String {
        format!("allowString: {}", self.allow_string)
    }

    fn description(&self) -> &'static str {
        "A native element's `style`: camelCase keys, which name no CSS property, and strings"
    }

    fn needs(&self) -> Needs {
        // `CheckCx::render` plans the module on first use, for a candidate only.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        let JSXElementName::Identifier(tag) = &opening.name else {
            return;
        };
        // The trigger, in one pass: a `style` written as a string, or as an object literal with
        // a reportable key (the keys fact, read once here): only then are the render facts
        // asked (and the module planned).
        let mut candidates: Vec<(&JSXAttribute<'_>, Written)> = opening
            .attributes
            .iter()
            .filter_map(|item| candidate(cx, item))
            .collect();
        if !candidates
            .iter()
            .any(|(_, written)| written.reported(self.allow_string))
        {
            return;
        }
        // Only where the host knows the DOM's renderer (or the server's HTML) writes the
        // element: a universal renderer may give these names a meaning, and an unknown output
        // mode may be one.
        if cx.render_config().dom_tag(&tag.name) != Some(true) {
            return;
        }
        let Some(render) = cx.render() else {
            return;
        };
        let node = element.node_id();
        // The modes that write the element: the server's and the DOM's (the server drops an
        // event handler and the JSX in it). The first one's layout names the attribute written;
        // every one's reasons count, so a decision holds in each.
        let mut written: Option<(&solid_plan::effective::Effective, Option<usize>)> = None;
        let mut reasons = Reasons::NONE;
        for mode in [Mode::Ssr, Mode::Dom] {
            if render.emitted(node, mode) == Some(false) {
                continue;
            }
            let (Some(effective), Some(writers)) =
                (render.effective(node, mode), render.writers(node, mode))
            else {
                return;
            };
            if effective.renderer == Renderer::Universal {
                return;
            }
            let style = writers.of(&Sink::Style);
            reasons |= style.reasons;
            written.get_or_insert((effective, style.winner));
        }
        let Some((effective, winner)) = written else {
            return;
        };
        if reasons.intersects(not_kept()) {
            return;
        }
        // The attribute the plan leaves last in the style sink: the one written.
        let Some(winner) = winner else {
            return;
        };
        let kept = &effective.attributes[winner];
        if kept.name != "style" {
            return;
        }
        let Some(index) = candidates
            .iter()
            .position(|(attribute, _)| attribute.span == kept.span)
        else {
            return;
        };
        let (attribute, written) = candidates.swap_remove(index);
        // The string's object form is written apart from the markup on the server (a runtime
        // `ssrStyleProperties`, where the string is static text): not where JSX in an attribute
        // value of the family, written raw inside the quotes while static, is stringified once
        // dynamic (`MARKUP_ATTRIBUTE`), nor where the parser does not build the family as
        // written (`MARKUP_FOREIGN`). Raw server HTML elsewhere in the module
        // (`MARKUP_RAW`) parses the same around both forms, which print the same bytes. Nor
        // beside a spread.
        let unfixable = reasons.intersects(
            Reasons::SPREAD_BEFORE
                | Reasons::SPREAD_AFTER
                | Reasons::MARKUP_ATTRIBUTE
                | Reasons::MARKUP_FOREIGN,
        );
        match written {
            Written::String { .. } if self.allow_string => {}
            Written::String { whole } => string(cx, attribute, whole && !unfixable),
            Written::Object {
                style,
                reportable: true,
            } => object_style(cx, &style),
            Written::Object { .. } => {}
        }
    }
}

/// A style string: reported; its fix, the object form, when `fixable` (written whole, no spread
/// on the element) and its declarations are plain.
fn string(cx: &mut CheckCx<'_, '_>, attribute: &JSXAttribute<'_>, fixable: bool) {
    let fix = fixable
        .then_some(attribute.value.as_ref())
        .flatten()
        .and_then(|value| {
            // The fix replaces the value: a comment in it would go with it.
            if cx.comment_meaning(value.span()) != Meaning::None {
                return None;
            }
            let text = cx.attribute_value(value);
            let text = text.known()?.as_str()?;
            let (object, verify) = object_text(text, may_be_checked(cx))?;
            let fix = Suggestion::new(
                "Write the style as an object",
                vec![Edit::new(value.span(), format!("{{{object}}}"))],
            );
            Some(if verify { fix.verified() } else { fix })
        });
    cx.report(attribute.span, STRING_STYLE, fix.into_iter().collect());
}

/// Whether TypeScript may check the file (`TypeScope` not `Unchecked`): a fix there writes only
/// what csstype's types take.
fn may_be_checked(cx: &CheckCx<'_, '_>) -> bool {
    cx.type_scope() != TypeScope::Unchecked
}

/// The object literal (`{"font-size":"10px"}`) of a style string's declarations
/// ([`style_declarations`]), when there is one (every declaration's name a known property or a
/// custom one, at least one declaration), and whether it must be verified: in a file TypeScript
/// may check (`checked`), a name whose type does not take any string (csstype's keywords only)
/// may reject the value, which only TypeScript tells ([`Suggestion::verified`]).
fn object_text(text: &str, checked: bool) -> Option<(String, bool)> {
    let StyleText::Declarations(declarations) = style_declarations(text) else {
        return None;
    };
    if declarations.is_empty() {
        return None;
    }
    let mut out = String::from("{");
    let mut verify = false;
    for (index, declaration) in declarations.iter().enumerate() {
        if !declaration.custom() && !known(&declaration.name) {
            return None;
        }
        verify |= checked && !declaration.custom() && !takes_any_string(&declaration.name);
        if index > 0 {
            out.push(',');
        }
        out.push_str(&crate::rules::quote(&declaration.name));
        out.push(':');
        out.push_str(&crate::rules::quote(&declaration.value));
    }
    out.push('}');
    Some((out, verify))
}

/// A style object's camelCase keys.
fn object_style(cx: &mut CheckCx<'_, '_>, style: &StyleObject) {
    let keys = &style.keys;
    // The rename's proof (the module documentation, "The rename"): every definition known, and
    // every one but the renamed key inert. Counted once; then constant work per report.
    let complete = keys.incomplete.is_none();
    let lively = keys
        .list
        .iter()
        .zip(&style.entries)
        .filter(|(key, entry)| !inert(key, entry))
        .count();
    let checked = may_be_checked(cx);
    for (key, entry) in keys.list.iter().zip(&style.entries) {
        let Some(name) = reported_key(key, entry) else {
            continue;
        };
        let kebab = kebab_case(name);
        // TypeScript reports an undeclared key at the property's start (a computed key's `[`).
        let property = Span::new(key.property.start, key.span.end);
        if !known(&kebab) {
            let diagnostic = cx.diagnostic(
                key.span,
                format!("{name} is not a valid CSS property."),
                Vec::new(),
            );
            cx.report_where_accepted(&REJECTED_KEY, property, diagnostic);
            continue;
        }
        // The renamed key itself may hold any value (it wrote nothing; its declaration is the
        // one the fix adds). In a checked file the renamed key leaves the index signature for
        // its declared type, which may not take the value.
        let others_inert = lively == usize::from(!inert(key, entry));
        let fix = (complete
            && entry.once
            && others_inert
            && !key.computed
            && !(checked && typed(&kebab)))
        .then(|| {
            let edit = if key.kind == KeyKind::Shorthand {
                Edit::new(
                    key.property,
                    format!("{}: {name}", crate::rules::quote(&kebab)),
                )
            } else {
                Edit::new(key.span, crate::rules::quote(&kebab))
            };
            Suggestion::new(format!("Rename to \"{kebab}\""), vec![edit])
        });
        let diagnostic = cx.diagnostic(
            key.span,
            format!("Use {kebab} instead of {name}."),
            fix.into_iter().collect(),
        );
        cx.report_where_accepted(&REJECTED_KEY, property, diagnostic);
    }
}

#[cfg(test)]
mod tests {
    use super::properties::{KEYWORDS_ONLY, PROPERTIES, TYPED};

    #[test]
    fn the_table_is_sorted_lowercase_and_consistent() {
        assert!(PROPERTIES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (name, flags) in PROPERTIES {
            assert_eq!(name, name.to_ascii_lowercase(), "{name}");
            assert!(!name.starts_with("--"), "{name}");
            // Keywords only is a property of a declared type.
            assert!(flags & KEYWORDS_ONLY == 0 || flags & TYPED != 0, "{name}");
            assert_eq!(flags & !(TYPED | KEYWORDS_ONLY), 0, "{name}");
        }
    }
}
