//! `solid/no-restated-default-options`: an option or prop passed the value Solid 2.0.4 uses
//! when it is left out (eslint-plugin-solid's rule of the same name, which reads `<For keyed>`
//! and `<Show keyed={false}>`), with a fix removing it.
//!
//! What the defaults are, and that a value restates one, is a fact: Solid 2.0.4's table
//! (`solid_semantic::defaults`, held to each of its builds by `solid_equiv`): `ownedWrite: false`
//! on `createSignal`/`createOptimistic`; `lazy`, `sync`, `transparent: false` on `createMemo`;
//! `defer`, `schedule`, `sync`, `transparent: false` on `createEffect`/`createRenderEffect`;
//! `keyed: true` on `mapArray`; `keyed` on `<For>` (`true`) and `<Show>` (`false`). The rule
//! reports one where every part of the decision is a fact:
//!
//! - **Identity** (`CheckCx::calls`, built with `CheckCx::solid_host`): the call is an
//!   identified primitive call (`Calls::primitive`, `PrimitiveCall::identified`: the callee is
//!   the import binding itself, from a Solid module, or a chain of `const` aliases of it read
//!   where each holds its value, `const memo = createMemo`; with no spread argument), the
//!   element a proven Solid component (`Calls::component`: a value import of `For`/`Show` from
//!   `solid-js` or `@solidjs/web` under any local name, or a namespace member). Neither is proven where a bundler alias the
//!   host forwarded may apply to a Solid specifier (a string or regular expression that can
//!   match one, a custom resolver: sol-pr28-r2 P1). An unbound built-in is left alone: the
//!   compiler imports it from the configured `moduleName`, which the facts do not carry
//!   (gate-pr28: a custom renderer's `For` may read `keyed` as it likes).
//! - **Value** (`defaults::literal`): the default boolean, written as a boolean literal, the
//!   literal `as const`, or `!0`/`!1`, in any parentheses (a bare JSX attribute is `true`). Each
//!   reads, calls and writes nothing, so removing it removes no effect, and TypeScript 7.0.2
//!   accepts each where it restates the default. Nothing wider (an assertion to another type,
//!   `satisfies`, a comparison, `??`, ...: TypeScript reports those itself, rev-facts-pr28 B2,
//!   sol-facts-pr28 #1).
//! - **Who else supplies it, and who can tell**: for a prop, the component's props
//!   (`Render::component_props`: it is the one entry of its name, with no spread before or
//!   after it, gate-pr28; a `__proto__` prop is an own prop since #55, and a module naming it
//!   names a prototype, below, sol-facts-pr28 #2); for an option, the
//!   options fact (`defaults::restated` over `CheckCx::keys`): the object literal is the
//!   options argument itself, with no spread, no `__proto__`, every key's name known, the
//!   option defined once as `name: value`, and no other property that could observe the
//!   object (a getter, a setter, a method, a value that may be a function Solid calls on it:
//!   sol-pr28-r2 P1). For both, the module names no prototype
//!   (`CheckCx::standard_prototypes`): a `keyed` defined on `Object.prototype` is what the
//!   runtime reads once the own one is gone (sol-pr28-r2 P2). That another module leaves
//!   `Object.prototype` alone is the premise every fact rests on.
//! - **`<Show>`'s lowering** (`CheckCx::show_lowering`, `ShowFacts::lowered_without`): only where
//!   `lowerShow`'s verdict is the same without `keyed` (`Restates::UnlessLowered`): with it on,
//!   its production default, removing `keyed` may turn the element into the ternary it renders,
//!   which changes the output (an escaped accessor stops throwing once stale; hydration keys
//!   move: sol-pr28 P1). Unknown is silent.
//! - **TypeScript** (`CheckCx::report_unless_rejected`): the forms above are accepted; where the
//!   type layer answers, nothing is reported on a span TypeScript reports TS2322, TS2353 or
//!   TS2769 at.
//!
//! The fix is the comments fact's removal (`fix::remove_attribute`, `fix::remove_property`,
//! `fix::remove_argument`): the attribute, or the property with its comma, or the whole options
//! argument when the option is its only property (`createMemo(fn, { lazy: false })` becomes
//! `createMemo(fn)`: every build reads the options through `options?.`). A comment that means
//! something inside the removed text (`/* @jsxImportSource … */`, `@refresh`) refuses the fix
//! (rev2-facts-pr28 B3); the report stays.
//!
//! Not reported: `<Match>` (it returns its props, so whatever holds the value may see whether
//! `keyed` is there, sol-pr28 P1), options read by presence (`loadingValue: undefined`),
//! defaults of `undefined`, an options object reached through a name, a spread of either kind,
//! an options object with an accessor, a method or a value that is not a literal, a template
//! or an arrow function, a module that names a prototype, another module's `For`/`Show`, an
//! unbound built-in, a `<Show>` whose lowering is unknown.
//!
//! Cost: one pass over each element's attributes and each call's object-literal arguments for
//! the trigger (a listed name with a literal value); only then are the facts asked: the call
//! graph (once per module, the host's aliases read once with it), a hash lookup per candidate,
//! the object's keys and the options fact (one pass each), the prototype evidence (one search
//! of the source per module), the `<Show>` lowering (once per module) and, last, for a prop, the render facts (the module
//! planned once, on the first candidate that reaches it).

use oxc_ast::ast::{
    Argument, CallExpression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement,
    ObjectExpression, ObjectPropertyKind,
};
use solid_kernel::Suggestion;
use solid_plan::effective::Sole;
use solid_semantic::Needs;
use solid_semantic::defaults::{self, Restates};

use crate::fix::{self, PlainComments};
use crate::{Check, CheckCx, Visits};

pub struct NoRestatedDefaultOptions;

/// What TypeScript reports on a prop or property of the wrong type: TS2322 (not assignable),
/// TS2353 (an object literal's unknown property), TS2769 (no overload matches, elaborated on the
/// prop or property).
const REJECTED: [u32; 3] = [2322, 2353, 2769];

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoRestatedDefaultOptions, crate::Presets::strict(2));

impl Check for NoRestatedDefaultOptions {
    fn rule(&self) -> &'static str {
        "solid/no-restated-default-options"
    }

    fn description(&self) -> &'static str {
        "An option or prop passed its Solid 2.0.4 default (`<For keyed>`, `createMemo(fn, { lazy: false })`)"
    }

    fn needs(&self) -> Needs {
        // `CheckCx::render` plans the module on first use, for a candidate prop only.
        Needs::JSX | Needs::TYPES
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            calls: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        // Cheap first: an attribute with a listed name and a literal value.
        let mut candidates = opening
            .attributes
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let JSXAttributeItem::Attribute(attribute) = item else {
                    return None;
                };
                let JSXAttributeName::Identifier(name) = &attribute.name else {
                    return None;
                };
                if !defaults::NAMES.contains(&name.name.as_str()) {
                    return None;
                }
                let stated = match &attribute.value {
                    None => true,
                    Some(JSXAttributeValue::ExpressionContainer(container)) => {
                        defaults::literal(container.expression.as_expression()?)?
                    }
                    Some(_) => return None,
                };
                Some((index, attribute, name.name.as_str(), stated))
            })
            .peekable();
        if candidates.peek().is_none() {
            return;
        }
        let node = element.node_id();
        let Some(component) = cx.calls().component(node) else {
            return;
        };
        if cx.standard_prototypes().is_err() {
            return;
        }
        for (index, attribute, name, stated) in candidates {
            let Some(default) = component.default_of(name) else {
                continue;
            };
            if stated != default.value {
                continue;
            }
            if default.restates == Restates::UnlessLowered {
                let Ok(lowering) = cx.show_lowering() else {
                    return;
                };
                if lowering.lowered_without(node, attribute.span, name) != Some(false) {
                    continue;
                }
            }
            // Last, the props: the module planned once, for a candidate only.
            let Some(props) = cx.render().and_then(|render| render.component_props(node)) else {
                return;
            };
            if !matches!(props.sole(name), Sole::Yes(_)) {
                continue;
            }
            let fix =
                fix::remove_attribute(cx.module, &opening.attributes, index, PlainComments::Drop)
                    .edits()
                    .map(|edits| Suggestion::new(format!("Remove the `{name}` prop"), edits));
            let diagnostic = cx.diagnostic(
                attribute.span,
                format!(
                    "Passing `{}` restates the default for `<{}>`; omit it.",
                    cx.text(&**attribute),
                    cx.text(&opening.name)
                ),
                fix.into_iter().collect(),
            );
            cx.report_unless_rejected(&REJECTED, attribute.span, diagnostic);
        }
    }

    fn call(&self, cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
        // Cheap first: an object literal argument with a listed name and a literal value
        // (any argument: which one holds the options is the primitive's).
        let triggered = call.arguments.iter().any(
            |argument| matches!(argument, Argument::ObjectExpression(object) if may_restate(object)),
        );
        if !triggered {
            return;
        }
        // The options are found by their index as written: no spread before them.
        if call.arguments.iter().any(Argument::is_spread) {
            return;
        }
        let Some(primitive) = cx
            .calls()
            .primitive(call.node_id())
            .filter(|primitive| primitive.identified())
            .map(|primitive| primitive.primitive)
        else {
            return;
        };
        let Some(options) = primitive.defaults() else {
            return;
        };
        let argument = options.argument;
        let Some(Argument::ObjectExpression(object)) = call.arguments.get(argument) else {
            return;
        };
        if cx.standard_prototypes().is_err() {
            return;
        }
        let keys = cx.keys(object);
        let Ok(restated) = defaults::restated(object, options, &keys) else {
            return;
        };
        let alone = object.properties.len() == 1 && argument + 1 == call.arguments.len();
        for restated in restated {
            let Some(ObjectPropertyKind::ObjectProperty(property)) =
                object.properties.get(restated.property)
            else {
                continue;
            };
            let name = restated.default.name;
            let removal = if alone {
                fix::remove_argument(cx.module, &call.arguments, argument, PlainComments::Drop)
            } else {
                fix::remove_property(
                    cx.module,
                    &object.properties,
                    restated.property,
                    PlainComments::Drop,
                )
            };
            let fix = removal
                .edits()
                .map(|edits| Suggestion::new(format!("Remove the `{name}` option"), edits));
            let diagnostic = cx.diagnostic(
                property.span,
                format!(
                    "Passing `{}` restates the default for `{}`; omit it.",
                    cx.text(&**property),
                    primitive.name()
                ),
                fix.into_iter().collect(),
            );
            cx.report_unless_rejected(&REJECTED, property.span, diagnostic);
        }
    }
}

/// Whether `object` has a property of a listed name ([`defaults::NAMES`]) whose value is a
/// literal boolean ([`defaults::literal`]): the trigger, before any fact is asked.
fn may_restate(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().any(|property| {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return false;
        };
        property
            .key
            .static_name()
            .is_some_and(|name| defaults::NAMES.iter().any(|listed| name == *listed))
            && defaults::literal(&property.value).is_some()
    })
}
