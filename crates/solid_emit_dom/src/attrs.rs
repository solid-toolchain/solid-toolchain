//! Attributes: the DOM attribute planning, what the template carries, and what is written at
//! runtime (once, in the root's effect, as an event handler or as a ref).

use oxc_span::{SPAN, Span};
use solid_plan::effective::dom::{
    self as plan, DomAttrOptions, PlanValue, Planned, PlannedAttribute, Synthesized, kept,
};
use solid_plan::{AttrSlot, Confident, Element, ObjectKey, RefKind};

use crate::html::*;
use crate::lower::Lowering;
use crate::{
    AttrValue, Declaration, DeclarationInit, DomEmitter, EffectCall, EffectSlot, EventCall,
    EventForm, Label, Operation, RefCall, Refusal, SpreadCall, Walk, WriteCall, WriteShape,
};
pub(crate) use solid_html::{State, dom_with_state};
pub(crate) use solid_plan::effective::dom::{Disposition, slot_source};

impl DomEmitter<'_> {
    pub(crate) fn attr_options(&self) -> DomAttrOptions {
        DomAttrOptions {
            hydratable: self.options.hydratable,
            dev: self.options.dev,
            inline_styles: self.options.inline_styles,
        }
    }

    /// The DOM attribute planning ([`plan::plan_attributes`]), and a textarea's literal default
    /// value as the markup that replaces its children.
    fn plan_attributes<'p>(
        &self,
        element: &'p Element,
        skip_xmlns: bool,
    ) -> Result<(Vec<PlannedAttribute<'p>>, Option<String>), Refusal> {
        let Planned {
            attributes,
            content,
            ..
        } = plan::plan_attributes(element, skip_xmlns, self.attr_options())?;
        Ok((
            attributes,
            content.map(|content| textarea_content(&content)),
        ))
    }

    fn disposition(&self, plan: &PlannedAttribute<'_>, tag: &str) -> Disposition {
        plan::disposition(plan, tag, self.attr_options())
    }

    fn append_inline(&self, html: &mut String, key: &str, value: Option<String>) {
        match value {
            None => append_bare_attribute(html, key, self.options.omit_attribute_spacing),
            Some(value) => append_attribute(
                html,
                key,
                &value,
                self.options.omit_quotes,
                self.options.omit_attribute_spacing,
            ),
        }
    }

    /// The attributes of an element inlined into its parent's template, and a textarea's
    /// content from its default value; `None` when one is written at runtime (the element then
    /// needs its own reference).
    pub(crate) fn static_attributes(
        &self,
        element: &Element,
        html: &mut String,
    ) -> Result<Option<Option<String>>, Refusal> {
        let (plans, content) = self.plan_attributes(element, false)?;
        let mut pending = Vec::with_capacity(plans.len());
        for plan in &plans {
            match self.disposition(plan, &element.tag) {
                Disposition::Skip => {}
                Disposition::Inline(value) => pending.push((&plan.key, value)),
                Disposition::Runtime => return Ok(None),
            }
        }
        for (key, value) in pending {
            self.append_inline(html, key, value);
        }
        Ok(Some(content))
    }

    /// Babel's `setAttr`: how one write compiles ([`plan::write_shape`]).
    #[allow(clippy::too_many_arguments)]
    fn write_shape(
        &self,
        key: &str,
        tag: &str,
        dynamic: bool,
        literal: bool,
        checkable: bool,
        synthesized: Synthesized,
        assigns_identifier: bool,
    ) -> WriteShape {
        plan::write_shape(
            key,
            tag,
            dynamic,
            literal,
            checkable,
            synthesized,
            assigns_identifier,
            self.attr_options(),
        )
    }
}

impl<'p> Lowering<'_, '_, '_, '_, '_, 'p> {
    /// The attributes of an element with its own reference: the template's, then its runtime
    /// writes in legacy's order (event handlers, last first; writes; refs; the element claim).
    /// Returns whether a dynamic `textContent` needs a placeholder text node, and a textarea's
    /// content from its default value.
    pub(crate) fn element_attributes(
        &mut self,
        element: &'p Element,
        element_id: &str,
        skip_xmlns: bool,
        html: &mut String,
    ) -> Result<(bool, Option<String>), Refusal> {
        let emitter = self.emitter;
        if let Some(spread) = &element.spread {
            self.spread(element, spread, element_id);
            return Ok((false, None));
        }
        let (plans, content) = emitter.plan_attributes(element, skip_xmlns)?;
        // An attribute's value the planning or the template drops is dropped with the roots in
        // it; those written keep theirs.
        for slot in &element.attrs {
            slot_source(slot, &mut |node| self.drop_source(node));
        }
        let slots_before = self.effect_slots.len();
        let mut writes = Vec::new();
        let mut events = Vec::new();
        let mut refs = Vec::new();
        let mut placeholder = false;
        for plan in &plans {
            // Explicit JSX children win over `textContent`.
            if element.flags.has_jsx_children && plan.key == "textContent" {
                continue;
            }
            match emitter.disposition(plan, &element.tag) {
                Disposition::Skip => {}
                Disposition::Inline(value) => emitter.append_inline(html, &plan.key, value),
                Disposition::Runtime => {
                    plan.value.sources(&mut |node| self.keep_source(node));
                    self.runtime_attribute(
                        plan,
                        element,
                        element_id,
                        &mut writes,
                        &mut events,
                        &mut refs,
                        &mut placeholder,
                    )?;
                }
            }
        }
        // Each event group is unshifted, so the last comes first.
        events.reverse();
        let mut operations = events;
        operations.extend(writes);
        operations.extend(refs);
        if element.flags.claim_target {
            if self.effect_slots.len() > slots_before {
                self.claims.push(element_id.to_owned());
            } else {
                operations.push(Operation::ClaimElement {
                    element: element_id.to_owned(),
                });
                self.request("claimElement");
            }
        }
        self.operations.extend(operations);
        Ok((placeholder, content))
    }

    #[allow(clippy::too_many_arguments)]
    fn runtime_attribute(
        &mut self,
        plan: &PlannedAttribute<'_>,
        element: &Element,
        element_id: &str,
        writes: &mut Vec<Operation<'p>>,
        events: &mut Vec<Operation<'p>>,
        refs: &mut Vec<Operation<'p>>,
        placeholder: &mut bool,
    ) -> Result<(), Refusal> {
        let options = self.emitter.options;
        let span = plan.span;
        let tag = element.tag.as_str();
        let (written, literal, dynamic) = match &plan.value {
            PlanValue::None => (WrittenValue::of(AttrValue::True), false, false),
            PlanValue::Literal(text) => {
                (WrittenValue::of(AttrValue::Text(text.clone())), true, false)
            }
            PlanValue::Folded(folded, source, written) => {
                let literal = matches!(folded, Confident::Str(_) | Confident::Num(_));
                let value = if *written {
                    AttrValue::Source(*source)
                } else {
                    AttrValue::Folded((*folded).clone(), *source)
                };
                (WrittenValue::of(value), literal, false)
            }
            PlanValue::Slot(AttrSlot::Ref(shape)) => {
                let operation = self.ref_operation(shape, element_id);
                refs.push(operation);
                return Ok(());
            }
            PlanValue::Slot(AttrSlot::Event { handler, .. }) => {
                let solid_plan::PlanExpr::Source(value) = &handler.value else {
                    unreachable!("handlers come from source");
                };
                // The elements after a bound handler's data are dropped.
                if let Some(extra) = handler.bound.and_then(|bound| bound.extra) {
                    self.cx
                        .layout
                        .dropped
                        .push_tail(self.cx.extents, extra, value.0);
                }
                let event = plan.key[2..].to_ascii_lowercase();
                let strict = |plain: bool| options.dev && !plain;
                let delegated =
                    plan::delegates(&event, options.delegate_events, options.delegated_events);
                let form = if delegated {
                    // The server-rendered DOM may have seen the event before hydration.
                    if options.hydratable {
                        self.replay_events = true;
                    }
                    if !self.cx.layout.delegated_events.contains(&event) {
                        self.cx.layout.delegated_events.push(event.clone());
                    }
                    self.request("delegateEvents");
                    match handler.bound {
                        Some(bound) => EventForm::DelegatedBound {
                            strict: strict(bound.handler_plain),
                            data: bound.data_plain.map(strict),
                        },
                        None if handler.resolvable => EventForm::Delegated,
                        None => {
                            self.request("addEvent");
                            EventForm::DelegatedHelper {
                                strict: strict(handler.plain),
                            }
                        }
                    }
                } else {
                    match handler.bound {
                        Some(bound) => EventForm::ListenerBound {
                            data: bound.data_plain.is_some(),
                            strict: bound.data_plain.is_none() && strict(bound.handler_plain),
                        },
                        None if handler.resolvable => EventForm::Listener,
                        None => {
                            self.request("addEvent");
                            EventForm::Helper {
                                strict: strict(handler.plain),
                            }
                        }
                    }
                };
                let wraps = match form {
                    EventForm::DelegatedBound { strict, data } => strict || data == Some(true),
                    EventForm::DelegatedHelper { strict }
                    | EventForm::ListenerBound { strict, .. }
                    | EventForm::Helper { strict } => strict,
                    EventForm::Delegated | EventForm::Listener => false,
                };
                if wraps {
                    self.request("strictHandler");
                }
                events.push(Operation::Event(EventCall {
                    span,
                    element: element_id.to_owned(),
                    event,
                    value: *value,
                    form,
                }));
                return Ok(());
            }
            PlanValue::Slot(AttrSlot::Inline { .. } | AttrSlot::Children(_)) => {
                unreachable!("inline slots plan as values, children attributes not at all")
            }
            PlanValue::Slot(AttrSlot::Write {
                value,
                dynamic,
                confident,
                fresh,
                called_function,
                ..
            }) => {
                let solid_plan::PlanExpr::Source(value) = value else {
                    unreachable!("writes come from source");
                };
                let class_or_style = plan.key == "class" || plan.key == "style";
                let dynamic = options.effect_wrapper.is_some()
                    && !plan.marked
                    && (*dynamic || (class_or_style && !confident));
                let value = WrittenValue {
                    value: AttrValue::Source(*value),
                    fresh: *fresh,
                    called: *called_function,
                    ..WrittenValue::default()
                };
                (value, false, dynamic)
            }
            PlanValue::Object { .. } | PlanValue::Part { .. } | PlanValue::NoInline(_) => {
                let class_or_style = plan.key == "class" || plan.key == "style";
                let (value, dynamic, confident) = written_value(&plan.value, span);
                let dynamic = options.effect_wrapper.is_some()
                    && !plan.marked
                    && (dynamic || (class_or_style && !confident));
                (value, false, dynamic)
            }
        };
        let checkable = element.flags.maybe_checkable;
        let synthesized = plan.synthesized;
        if dynamic {
            let target = if plan.key == "textContent" {
                // The template gets a single-space text node the effect writes into.
                let text = self.cx.names.fresh("_el$");
                self.declarations.push(Declaration {
                    name: text.clone(),
                    span,
                    init: DeclarationInit::Walk(Walk {
                        span,
                        base: element_id.to_owned(),
                        first_child: true,
                        siblings: 0,
                        check: None,
                    }),
                });
                *placeholder = true;
                text
            } else {
                element_id.to_owned()
            };
            let shape = self.emitter.write_shape(
                &plan.key,
                tag,
                true,
                false,
                checkable,
                synthesized,
                false,
            );
            self.request_write(&shape);
            let read_shallow = (plan.key == "class" || plan.key == "style") && !written.fresh;
            if read_shallow {
                self.request("readShallow");
            }
            // A class toggle reads `!!value` unless the value is a unary expression.
            let negate = synthesized == Synthesized::ClassProperty && !written.unary;
            self.effect_slots.push(EffectSlot {
                span,
                offset: plan.offset,
                element: target,
                tag: tag.to_owned(),
                key: plan.key.clone(),
                value: written.value,
                negate,
                shape,
                read_shallow,
                stateful: dom_with_state(tag, plan.key.trim_start_matches("prop:"))
                    == Some(State::Stateful),
                called_function: written.called && !negate,
            });
            return Ok(());
        }
        let shape = self.emitter.write_shape(
            &plan.key,
            tag,
            false,
            literal,
            checkable,
            synthesized,
            written.assigns_identifier,
        );
        self.request_write(&shape);
        writes.push(Operation::Write(WriteCall {
            span,
            element: element_id.to_owned(),
            shape,
            value: written.value,
        }));
        Ok(())
    }

    /// A ref, applied to the element after its writes (or its spread).
    fn ref_operation(&mut self, shape: &solid_plan::RefShape, element_id: &str) -> Operation<'p> {
        let solid_plan::PlanExpr::Source(value) = &shape.value else {
            unreachable!("refs come from source");
        };
        let ref_id = (shape.kind != RefKind::Callable).then(|| self.cx.names.fresh("_ref$"));
        let temp_ids = match shape.kind {
            RefKind::AssignableOnce { computed } => {
                solid_props::target_temp_ids(computed, |base| self.cx.names.fresh(base))
            }
            RefKind::Callable | RefKind::Assignable | RefKind::Other => Vec::new(),
        };
        self.request("ref");
        Operation::Ref(RefCall {
            span: shape.span,
            element: element_id.to_owned(),
            value: *value,
            kind: shape.kind,
            ref_id,
            temp_ids,
        })
    }

    /// An element with a spread: every attribute but `ref` goes into the props `spread`
    /// applies, and the refs follow. Nothing goes on the template, and nothing is claimed (the
    /// runtime claims after its first application).
    fn spread(&mut self, element: &'p Element, spread: &'p solid_plan::Spread, element_id: &str) {
        let options = self.emitter.options;
        self.request("spread");
        // The props may hold delegated events.
        if options.hydratable {
            self.replay_events = true;
        }
        let keys = spread
            .entries
            .iter()
            .filter_map(|entry| match entry {
                solid_plan::SpreadEntry::Prop { name, .. } => {
                    Some(plan::spread_key(&element.tag, name).to_owned())
                }
                solid_plan::SpreadEntry::Source { .. } | solid_plan::SpreadEntry::Key { .. } => {
                    None
                }
            })
            .collect();
        let label = options.binding_names.then(|| Label {
            name: element.tag.clone(),
            loc: options
                .location_base
                .map(|base| self.loc(base, spread.offset)),
        });
        self.operations.push(Operation::Spread(SpreadCall {
            element: element_id.to_owned(),
            spread,
            keys,
            wrap_style: !options.inline_styles,
            skip_children: element.flags.has_jsx_children,
            label,
        }));
        for slot in &element.attrs {
            if let AttrSlot::Ref(shape) = slot {
                let operation = self.ref_operation(shape, element_id);
                self.operations.push(operation);
            }
        }
    }

    fn request_write(&mut self, shape: &WriteShape) {
        let helper = match shape {
            WriteShape::Style => "style",
            WriteShape::ClassName => "className",
            WriteShape::SetProperty(_) => "setProperty",
            WriteShape::Stateful { .. } => "setStatefulProperty",
            WriteShape::SetAttributeNs { .. } => "setAttributeNS",
            WriteShape::SetAttribute(_) => "setAttribute",
            WriteShape::StyleProperty { .. } => "setStyleProperty",
            WriteShape::Data | WriteShape::Member { .. } | WriteShape::ClassToggle { .. } => {
                return;
            }
        };
        self.request(helper);
    }

    /// The root's one effect, after its children: claims at its tail under the owner captured
    /// at creation.
    pub(crate) fn effect(&mut self) {
        let owner = (!self.claims.is_empty()).then(|| {
            let owner = self.cx.names.fresh("_o$");
            self.declarations.push(Declaration {
                name: owner.clone(),
                span: SPAN,
                init: DeclarationInit::Owner,
            });
            self.request("getOwner");
            owner
        });
        if self.effect_slots.is_empty() {
            return;
        }
        let options = self.emitter.options;
        let effect = options
            .effect_wrapper
            .expect("dynamic slots need an effect");
        self.request_as("effect", effect);
        if !self.claims.is_empty() {
            self.request("claimElement");
        }
        let slots = std::mem::take(&mut self.effect_slots);
        if slots.len() > 1 && slots.iter().any(|slot| slot.stateful) {
            self.request("heldRead");
        }
        let label = options.binding_names.then(|| Label {
            name: slots
                .iter()
                .map(|slot| {
                    let key = slot
                        .key
                        .strip_prefix("prop:")
                        .filter(|local| dom_with_state(&slot.tag, local).is_some());
                    format!("{}.{}", slot.tag, key.unwrap_or(&slot.key))
                })
                .collect::<Vec<_>>()
                .join(", "),
            loc: options
                .location_base
                .map(|base| self.loc(base, slots[0].offset)),
        });
        self.operations.push(Operation::Effect(EffectCall {
            span: slots[0].span,
            local: format!("_${effect}"),
            slots,
            claims: std::mem::take(&mut self.claims),
            owner,
            label,
        }));
    }
}

/// A runtime value and what its expression is, for how it is read.
#[derive(Default)]
struct WrittenValue {
    value: AttrValue,
    /// A literal that cannot hold a proxy (no `readShallow`).
    fresh: bool,
    /// A zero-argument call of a function expression.
    called: bool,
    /// A unary expression.
    unary: bool,
    /// `name = value`.
    assigns_identifier: bool,
}

impl WrittenValue {
    fn of(value: AttrValue) -> Self {
        Self {
            value,
            ..Self::default()
        }
    }
}

/// The value an object, a split property or a wrapped style writes, whether it reads something
/// reactive, and whether it evaluates at compile time.
fn written_value(value: &PlanValue<'_>, span: Span) -> (WrittenValue, bool, bool) {
    match value {
        PlanValue::Object {
            slot,
            object,
            container,
            keep,
        } => {
            let AttrSlot::Write { dynamic, .. } = slot else {
                unreachable!("objects are writes");
            };
            // What is left of an object reads what its properties read.
            let mut dynamic = keep.is_none() && *dynamic;
            let mut confident = true;
            let mut folds = Vec::new();
            for index in kept(object, keep) {
                let property = &object.properties[index as usize];
                let (key_confident, key_dynamic) = match property.key {
                    ObjectKey::Spread => (false, true),
                    ObjectKey::Computed { confident, dynamic } => (confident, dynamic),
                    ObjectKey::Static { .. } | ObjectKey::Unnamed { .. } => (true, false),
                };
                confident &= key_confident && property.evaluated.is_some();
                dynamic |= keep.is_some() && (key_dynamic || property.dynamic);
                if let Some(fold) = &property.fold {
                    folds.push((index, fold.clone()));
                }
            }
            let value = AttrValue::Object {
                source: *container,
                keep: keep.clone(),
                folds,
            };
            let written = WrittenValue {
                value,
                fresh: true,
                ..WrittenValue::default()
            };
            (written, dynamic, confident)
        }
        PlanValue::Part {
            property,
            container,
        } => {
            let written = WrittenValue {
                value: AttrValue::Part {
                    container: *container,
                    value: property.value,
                    fold: property.fold.clone(),
                },
                fresh: false,
                called: property.called_function && property.fold.is_none(),
                unary: property.unary && property.fold.is_none(),
                assigns_identifier: property.assigns_identifier && property.fold.is_none(),
            };
            (written, property.dynamic, property.evaluated.is_some())
        }
        PlanValue::NoInline(inner) => {
            let inner = match &**inner {
                PlanValue::Literal(text) => AttrValue::Text(text.clone()),
                PlanValue::Folded(_, source, true) => AttrValue::Source(*source),
                PlanValue::Folded(folded, source, false) => {
                    AttrValue::Folded((*folded).clone(), *source)
                }
                PlanValue::Slot(AttrSlot::Write {
                    value: solid_plan::PlanExpr::Source(source),
                    ..
                }) => AttrValue::Source(*source),
                inner @ PlanValue::Object { .. } => written_value(inner, span).0.value,
                PlanValue::None
                | PlanValue::Slot(_)
                | PlanValue::Part { .. }
                | PlanValue::NoInline(_) => unreachable!("a style value"),
            };
            // The arrow called in place reads as a call: dynamic, never confident.
            let written = WrittenValue {
                value: AttrValue::NoInline(Box::new(inner), span),
                called: true,
                ..WrittenValue::default()
            };
            (written, true, false)
        }
        PlanValue::None | PlanValue::Literal(_) | PlanValue::Folded(..) | PlanValue::Slot(_) => {
            unreachable!("planned values only")
        }
    }
}

/// The markup of a textarea's literal default value, which Babel makes its one child (a string
/// as JSX text: escaped, then trimmed as JSX text; a number or string folded as a static
/// expression), dropping its children (a promoted `children` attribute too: the roots in them
/// are never lowered). A bare or boolean value is a boolean child, which renders nothing.
fn textarea_content(value: &PlannedAttribute<'_>) -> String {
    match &value.value {
        PlanValue::Literal(text) => {
            escape_text(&solid_plan::text::trim_jsx_text(&escape_text_value(text)))
        }
        PlanValue::Folded(Confident::Str(text), ..) => escape_text_value(text),
        PlanValue::Folded(Confident::Num(number), ..) => {
            escape_text_value(&solid_semantic::static_value::format_number(*number))
        }
        PlanValue::None | PlanValue::Folded(Confident::Bool(_), ..) => String::new(),
        PlanValue::Slot(_)
        | PlanValue::Object { .. }
        | PlanValue::Part { .. }
        | PlanValue::NoInline(_) => {
            unreachable!("the planning refuses a textarea value not folded")
        }
    }
}

/// Babel's `getNumberedId`: short keys for a shared effect's values, skipping reserved words.
pub(crate) fn numbered_id(mut number: usize) -> String {
    const CHARS: &[u8] = b"etaoinshrdlucwmfygpbTAOISWCBvkxjqzPHFMDRELNGUKVYJQZX_$";
    const RESERVED: &[&str] = &[
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "function",
        "if",
        "import",
        "in",
        "instanceof",
        "new",
        "null",
        "return",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
        "let",
        "static",
        "implements",
        "interface",
        "package",
        "private",
        "protected",
        "public",
        "await",
    ];
    let mut reserved: Vec<usize> = RESERVED
        .iter()
        .filter_map(|word| {
            let mut value = 0usize;
            for byte in word.bytes() {
                let index = CHARS.iter().position(|candidate| *candidate == byte)?;
                value = value * CHARS.len() + index;
            }
            Some(value)
        })
        .collect();
    reserved.sort_unstable();
    for index in reserved {
        if index <= number {
            number += 1;
        } else {
            break;
        }
    }
    let mut out = Vec::new();
    loop {
        out.insert(0, CHARS[number % CHARS.len()]);
        number /= CHARS.len();
        if number == 0 {
            break;
        }
    }
    String::from_utf8(out).expect("numbered ids are ASCII")
}
