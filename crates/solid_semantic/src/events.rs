//! Event handlers on native elements: how Solid 2 binds an attribute named like one, and what
//! its value is known to be. For `solid/event-handlers` (`solid_check`), from the compiler's own
//! rules, never from a list of names alone:
//!
//! - [`binding`]: the compiler's event rule ([`crate::jsx::is_event_name`]: `on` and an
//!   upper-case letter) and the runtime's, which is the same (`@solidjs/web`'s `assignProp`, for
//!   a spread's props): such a name is a listener for the event `name[2..]` lowercased
//!   ([`Binding::Listener`], `addEvent(el, "click", ...)`, delegated or not); any other name,
//!   `onclick` included, is written as an attribute ([`Binding::Attribute`]: `setAttribute(el,
//!   "onclick", value)`, a function's source text in the DOM and in the server's HTML).
//! - [`attribute_path`]: whether the element's attributes reach the runtime as one spread's props
//!   ([`AttributePath::Spread`]: any `{...spread}` on the element, the render plan's rule) or are
//!   planned one by one ([`AttributePath::Planned`]: a value the compiler folds is written into
//!   the template as an attribute, whatever its name).
//! - [`Value`]: what an attribute's value is known to be from the tree and the value origins:
//!   a function (a `function` or arrow written there, a binding [`Origins`] knows holds a function
//!   of its own), Solid's bound form `[handler, data]` of one, a constant that is truthy at run
//!   time (a non-empty string, a non-zero number, `true`, a bare attribute), or unknown.
//! - [`HANDLERS`]: the handler names Solid 2.0.4's JSX types declare (`@solidjs/web`'s
//!   `EventHandlersElement` and `EventHandlersWindow`, and the media, video and SVG animation
//!   elements' own: `onEncrypted`, `onWaitingForKey`, `onEnterPictureInPicture`,
//!   `onLeavePictureInPicture`, `onBegin`, `onEnd`, `onRepeat`), the spelling a rename writes: any
//!   spelling with an upper-case third letter binds the same event; the declared one is the one
//!   TypeScript and readers know. [`declared_handler`].
//! - [`ReactSpelling`]: React's handler names Solid 2 binds to an event no browser fires:
//!   `onDoubleClick` (the event `doubleclick`; the DOM's is `dblclick`) and the capture-phase
//!   suffix (`onClickCapture`: the event `clickcapture`; Solid 2 has no capture-phase prop),
//!   decided by the event Solid binds not being a declared one while its React meaning is.

use oxc_ast::ast::*;
use oxc_semantic::Scoping;

use crate::jsx::is_event_name;
use crate::origins::{Holds, Origins};

/// How the DOM output binds an attribute named `name` on a native element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// A listener for `event` (`name[2..]`, lowercased).
    Listener { event: String },
    /// Written as an attribute under `name`.
    Attribute,
}

/// How Solid 2 binds `name` on a native element (see the module documentation).
pub fn binding(name: &str) -> Binding {
    if is_event_name(name) {
        Binding::Listener {
            event: name[2..].to_ascii_lowercase(),
        }
    } else {
        Binding::Attribute
    }
}

/// Whether `name` is written like an event handler without being one: `on` and a lower-case
/// ASCII letter (`onclick`, `onfoo`). Such an attribute is written as an attribute.
pub fn is_lowercase_handler_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 2 && bytes[0] == b'o' && bytes[1] == b'n' && bytes[2].is_ascii_lowercase()
}

/// How an element's attributes reach the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributePath {
    /// One by one, as the render plan lays them out: a folded value is a template attribute.
    Planned,
    /// As the props of one spread (`spread(el, [..., { onClick: v }])`): every attribute but
    /// `ref`, bound at run time by the runtime's own event rule.
    Spread,
}

/// The path of `element`'s attributes: [`AttributePath::Spread`] when any attribute is a spread
/// (the render plan's rule).
pub fn attribute_path(element: &JSXOpeningElement<'_>) -> AttributePath {
    if element
        .attributes
        .iter()
        .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)))
    {
        AttributePath::Spread
    } else {
        AttributePath::Planned
    }
}

/// What an attribute's value is known to be (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    /// A function.
    Function,
    /// `[handler, data]` with a function first: Solid's bound handler.
    Bound,
    /// A constant that is truthy at run time: a non-empty string, a non-zero number, `true`.
    Truthy,
    Unknown,
}

impl Value {
    /// The value of a JSX attribute (`None`: a bare attribute, `true`).
    pub fn of_attribute(
        value: Option<&JSXAttributeValue<'_>>,
        scoping: &Scoping,
        origins: &Origins,
    ) -> Value {
        match value {
            None => Value::Truthy,
            Some(JSXAttributeValue::StringLiteral(literal)) => {
                if literal.value.is_empty() {
                    Value::Unknown
                } else {
                    Value::Truthy
                }
            }
            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                match container.expression.as_expression() {
                    Some(expression) => Value::of(expression, scoping, origins),
                    None => Value::Unknown,
                }
            }
            Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => Value::Unknown,
        }
    }

    /// The value of an expression.
    pub fn of(expression: &Expression<'_>, scoping: &Scoping, origins: &Origins) -> Value {
        match without_types(expression) {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                Value::Function
            }
            Expression::Identifier(identifier) => identifier
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
                .filter(|symbol| origins.holds(*symbol) == Some(Holds::Function))
                .map_or(Value::Unknown, |_| Value::Function),
            Expression::ArrayExpression(array) => match array.elements.first() {
                Some(first)
                    if first.as_expression().is_some_and(|handler| {
                        Value::of(handler, scoping, origins) == Value::Function
                    }) =>
                {
                    Value::Bound
                }
                _ => Value::Unknown,
            },
            Expression::StringLiteral(literal) if !literal.value.is_empty() => Value::Truthy,
            Expression::TemplateLiteral(template)
                if template.expressions.is_empty()
                    && template.quasis.iter().any(|quasi| {
                        quasi.value.cooked.is_some_and(|cooked| !cooked.is_empty())
                    }) =>
            {
                Value::Truthy
            }
            Expression::NumericLiteral(literal)
                if literal.value != 0.0 && !literal.value.is_nan() =>
            {
                Value::Truthy
            }
            Expression::BooleanLiteral(literal) if literal.value => Value::Truthy,
            _ => Value::Unknown,
        }
    }

    /// A function, or Solid's bound form of one: what only a listener can use.
    pub fn is_handler(self) -> bool {
        matches!(self, Value::Function | Value::Bound)
    }
}

/// `expression` without parentheses and TypeScript's value-preserving wrappers.
fn without_types<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// The handler names Solid 2.0.4's JSX types declare (`@solidjs/web` `types/jsx.d.ts`:
/// `EventHandlersElement` and `EventHandlersWindow`, 136, and 7 from the media, video and SVG
/// animation interfaces: `onEncrypted`, `onWaitingForKey`, `onEnterPictureInPicture`,
/// `onLeavePictureInPicture`, `onBegin`, `onEnd`, `onRepeat`), sorted by their lower-case
/// spelling, which is unique. The table ignores the element: a spread's `onEnd` counts as
/// declared on any element (a miss only, never a false report).
pub const HANDLERS: [&str; 143] = [
    "onAbort",
    "onAfterPrint",
    "onAnimationCancel",
    "onAnimationEnd",
    "onAnimationIteration",
    "onAnimationStart",
    "onAuxClick",
    "onBeforeCopy",
    "onBeforeCut",
    "onBeforeInput",
    "onBeforeMatch",
    "onBeforePaste",
    "onBeforePrint",
    "onBeforeToggle",
    "onBeforeUnload",
    "onBeforeXRSelect",
    "onBegin",
    "onBlur",
    "onCancel",
    "onCanPlay",
    "onCanPlayThrough",
    "onChange",
    "onClick",
    "onClose",
    "onCommand",
    "onCompositionEnd",
    "onCompositionStart",
    "onCompositionUpdate",
    "onContentVisibilityAutoStateChange",
    "onContextLost",
    "onContextMenu",
    "onContextRestored",
    "onCopy",
    "onCueChange",
    "onCut",
    "onDblClick",
    "onDeviceMotion",
    "onDeviceOrientation",
    "onDeviceOrientationAbsolute",
    "onDrag",
    "onDragEnd",
    "onDragEnter",
    "onDragExit",
    "onDragLeave",
    "onDragOver",
    "onDragStart",
    "onDrop",
    "onDurationChange",
    "onEmptied",
    "onEncrypted",
    "onEnd",
    "onEnded",
    "onEnterPictureInPicture",
    "onError",
    "onFocus",
    "onFocusIn",
    "onFocusOut",
    "onFormData",
    "onFullscreenChange",
    "onFullscreenError",
    "onGamepadConnected",
    "onGamepadDisconnected",
    "onGotPointerCapture",
    "onHashchange",
    "onInput",
    "onInvalid",
    "onKeyDown",
    "onKeyPress",
    "onKeyUp",
    "onLanguageChange",
    "onLeavePictureInPicture",
    "onLoad",
    "onLoadedData",
    "onLoadedMetadata",
    "onLoadStart",
    "onLostPointerCapture",
    "onMessage",
    "onMessageError",
    "onMouseDown",
    "onMouseEnter",
    "onMouseLeave",
    "onMouseMove",
    "onMouseOut",
    "onMouseOver",
    "onMouseUp",
    "onOffline",
    "onOnline",
    "onOrientationChange",
    "onPageHide",
    "onPageReveal",
    "onPageShow",
    "onPageSwap",
    "onPaste",
    "onPause",
    "onPlay",
    "onPlaying",
    "onPointerCancel",
    "onPointerDown",
    "onPointerEnter",
    "onPointerLeave",
    "onPointerMove",
    "onPointerOut",
    "onPointerOver",
    "onPointerRawUpdate",
    "onPointerUp",
    "onPopstate",
    "onProgress",
    "onRateChange",
    "onRejectionHandled",
    "onRepeat",
    "onReset",
    "onResize",
    "onScroll",
    "onScrollEnd",
    "onScrollSnapChange",
    "onScrollSnapChanging",
    "onSecurityPolicyViolation",
    "onSeeked",
    "onSeeking",
    "onSelect",
    "onSelectionChange",
    "onSelectStart",
    "onSlotChange",
    "onStalled",
    "onStorage",
    "onSubmit",
    "onSuspend",
    "onTimeUpdate",
    "onToggle",
    "onTouchCancel",
    "onTouchEnd",
    "onTouchMove",
    "onTouchStart",
    "onTransitionCancel",
    "onTransitionEnd",
    "onTransitionRun",
    "onTransitionStart",
    "onUnhandledRejection",
    "onUnload",
    "onVolumeChange",
    "onWaiting",
    "onWaitingForKey",
    "onWheel",
];

/// The declared handler name for `event` (lower-case: `"click"` → `"onClick"`), if Solid's JSX
/// types declare one.
pub fn declared_handler(event: &str) -> Option<&'static str> {
    HANDLERS
        .binary_search_by(|handler| {
            let lower = handler[2..].bytes().map(|byte| byte.to_ascii_lowercase());
            lower.cmp(event.bytes())
        })
        .ok()
        .map(|index| HANDLERS[index])
}

/// The name a handler for `event` is written with: the declared spelling, else `on` and the
/// event with its first letter upper-cased (`onFoobar`). Either binds `event`.
pub fn handler_name(event: &str) -> String {
    match declared_handler(event) {
        Some(declared) => declared.to_owned(),
        None => {
            let mut name = String::with_capacity(event.len() + 2);
            name.push_str("on");
            let mut chars = event.chars();
            if let Some(first) = chars.next() {
                name.push(first.to_ascii_uppercase());
                name.push_str(chars.as_str());
            }
            name
        }
    }
}

/// A React handler name Solid 2 binds to an event no browser fires (see the module
/// documentation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReactSpelling {
    /// `onDoubleClick`: React's name for `dblclick`; Solid listens for `doubleclick`.
    DoubleClick,
    /// `on<Event>Capture`: React's capture-phase handler for `event`; Solid listens for
    /// `<event>capture`.
    Capture { event: String },
}

/// The React spelling `event` (the event a handler name binds, lower-case) is, if any.
pub fn react_spelling(event: &str) -> Option<ReactSpelling> {
    if declared_handler(event).is_some() {
        return None;
    }
    if event == "doubleclick" {
        return Some(ReactSpelling::DoubleClick);
    }
    let base = event.strip_suffix("capture")?;
    declared_handler(base).map(|_| ReactSpelling::Capture {
        event: base.to_owned(),
    })
}
