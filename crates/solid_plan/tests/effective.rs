//! The render facts (`solid_plan::effective`): what each native element writes per mode, read
//! from the attribute planning the emitters lay it out with.

use oxc_allocator::Allocator;
use oxc_syntax::node::NodeId;
use solid_kernel::Document;
use solid_plan::effective::dom::WriteShape;
use solid_plan::effective::ssr::WriteForm;
use solid_plan::effective::{
    ContentKey, ContentWriter, Effective, Fate, Mode, ModeOptions, Omission, RenderFacts, Renderer,
    Verdict, WritePath, WriteValue,
};
use solid_plan::{Confident, PlanNode, Plans, build};
use solid_semantic::{AnalysisOptions, Facts, Needs, analyze};

struct Planned {
    plans: Plans,
    facts: Facts,
}

fn plan_of(source: &str) -> Planned {
    planned_with(source, false)
}

fn planned_with(source: &str, universal: bool) -> Planned {
    let allocator = Allocator::default();
    let mut module = solid_syntax::parse(&allocator, &Document::new(source, "t.tsx")).unwrap();
    solid_syntax::normalize_jsx_attribute_values(&allocator, &mut module.program);
    let built_ins: Vec<String> = ["For", "Show"].iter().map(|n| (*n).to_owned()).collect();
    let options = AnalysisOptions {
        wrap_conditionals: true,
        built_ins: &built_ins,
        lower_show: Some("solid-js"),
        memo_wrapper: true,
        universal,
        ..AnalysisOptions::default()
    };
    let facts = analyze(
        &module,
        Needs::STATIC_VALUES | Needs::JSX | Needs::BUILTIN_SHADOWING | Needs::SHOW,
        &options,
    );
    let plans = build(&module, &facts, &options).unwrap();
    Planned { plans, facts }
}

/// The native elements with tag `tag`, in source order.
fn nodes(plans: &Plans, tag: &str) -> Vec<NodeId> {
    fn walk(node: &PlanNode, tag: &str, found: &mut Vec<(u32, NodeId)>) {
        match node {
            PlanNode::Element(element) => {
                if element.tag == tag {
                    found.push((element.span.start, element.node));
                }
                for child in &element.children {
                    walk(child, tag, found);
                }
            }
            PlanNode::Component(component) => {
                for child in &component.children {
                    if let solid_plan::ComponentChild::Node(node) = child {
                        walk(node, tag, found);
                    }
                }
            }
            PlanNode::Fragment(fragment) => {
                for child in &fragment.children {
                    if let solid_plan::FragmentChild::Node(node) = child {
                        walk(node, tag, found);
                    }
                }
            }
            PlanNode::Text { .. } | PlanNode::Insert(_) | PlanNode::Foreign(_) => {}
        }
    }
    let mut found = Vec::new();
    for root in plans.roots.values() {
        walk(&root.node, tag, &mut found);
    }
    found.sort_unstable_by_key(|(start, _)| *start);
    found.dedup();
    found.into_iter().map(|(_, node)| node).collect()
}

/// The fact of the first `tag` element in `mode`.
fn fact(planned: &Planned, tag: &str, mode: Mode) -> Effective {
    let facts = RenderFacts::new(ModeOptions::default());
    let node = nodes(&planned.plans, tag)[0];
    facts
        .effective(&planned.plans, node, mode)
        .expect("a planned element")
        .clone()
}

fn fates(effective: &Effective) -> Vec<(&str, Fate)> {
    effective
        .attributes
        .iter()
        .map(|attribute| (attribute.name.as_str(), attribute.fate))
        .collect()
}

fn paths(effective: &Effective, index: usize) -> Vec<(&str, &WritePath)> {
    effective.attributes[index]
        .writes
        .iter()
        .map(|write| (write.target.as_str(), &write.path))
        .collect()
}

#[test]
fn a_later_attribute_of_the_same_name_shadows_an_earlier_one() {
    let planned = plan_of(r#"const v = <a href="/one" title="t" href={url()} />;"#);
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        let effective = fact(&planned, "a", mode);
        assert_eq!(
            fates(&effective),
            [
                ("href", Fate::ShadowedBy(2)),
                ("title", Fate::Final),
                ("href", Fate::Final)
            ],
            "{mode:?}"
        );
        assert!(effective.attributes[0].writes.is_empty());
        assert_eq!(
            effective
                .writers_of("href")
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            [2]
        );
    }
    // The universal renderer receives every prop.
    let effective = fact(&planned, "a", Mode::Universal);
    assert_eq!(effective.renderer, Renderer::Universal);
    assert!(
        effective
            .attributes
            .iter()
            .all(|attribute| attribute.is_final())
    );
}

#[test]
fn spread_order_decides_what_a_later_source_may_override() {
    let planned = plan_of(r#"const v = <a href="/x" {...props} title="t" title={t()} />;"#);
    let effective = fact(&planned, "a", Mode::Dom);
    assert!(effective.spread);
    assert_eq!(
        fates(&effective),
        [
            ("href", Fate::MaybeOverridden),
            ("...", Fate::Final),
            ("title", Fate::ShadowedBy(3)),
            ("title", Fate::Final),
        ]
    );
    assert!(effective.maybe_overridden(0));
    assert_eq!(effective.content.writer, ContentWriter::Spread);
    // On the server a spread's events and `prop:` are left out.
    let planned = plan_of(r#"const v = <div {...p} onClick={go} prop:value={x} id="i" />;"#);
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("...", Fate::Final),
            ("onClick", Fate::Omitted(Omission::ServerEvent)),
            ("prop:value", Fate::Omitted(Omission::ClientProperty)),
            ("id", Fate::Final),
        ]
    );
    let dom = fact(&planned, "div", Mode::Dom);
    assert!(dom.attributes.iter().all(|attribute| attribute.is_final()));
}

#[test]
fn prop_and_attribute_forms_are_distinct_targets_per_mode() {
    // The compiler-order case: the property write is not shadowed by the attribute.
    let planned =
        plan_of(r#"const v = <a href={(() => "/safe")()} prop:href="javascript:void 0" />;"#);
    let dom = fact(&planned, "a", Mode::Dom);
    assert_eq!(
        fates(&dom),
        [("href", Fate::Final), ("prop:href", Fate::Final)]
    );
    assert!(matches!(
        paths(&dom, 1)[..],
        [(
            "prop:href",
            WritePath::Dom {
                shape: WriteShape::Member { .. },
                effect: false
            }
        )]
    ));
    assert_eq!(
        dom.attributes[1].writes[0].value,
        WriteValue::Text("javascript:void 0".to_owned())
    );
    let ssr = fact(&planned, "a", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("href", Fate::Final),
            ("prop:href", Fate::Omitted(Omission::ClientProperty))
        ]
    );
    // Names are case-sensitive: `HREF` and `href` are two writes.
    let planned = plan_of(r#"const v = <a HREF="/a" href="/b" />;"#);
    let dom = fact(&planned, "a", Mode::Dom);
    assert_eq!(fates(&dom), [("HREF", Fate::Final), ("href", Fate::Final)]);
    // A namespaced attribute goes through `setAttributeNS` when written at runtime.
    let planned = plan_of(r#"const v = <svg><use xlink:href={ref()} /></svg>;"#);
    let dom = fact(&planned, "use", Mode::Dom);
    assert!(matches!(
        paths(&dom, 0)[..],
        [(
            "xlink:href",
            WritePath::Dom {
                shape: WriteShape::SetAttributeNs { .. },
                ..
            }
        )]
    ));
}

#[test]
fn stateful_properties_are_renamed_before_the_dedupe() {
    let planned = plan_of(r#"const v = <input value={v()} defaultValue="b" />;"#);
    let dom = fact(&planned, "input", Mode::Dom);
    assert_eq!(dom.attributes[0].writes[0].target, "prop:value");
    assert_eq!(dom.attributes[1].writes[0].target, "value");
    assert_eq!(dom.attributes[1].writes[0].path, WritePath::Template);
    // On the server every default is its attribute, whatever it is.
    let planned = plan_of(r#"const v = <input defaultValue={v()} />;"#);
    let ssr = fact(&planned, "input", Mode::Ssr);
    assert_eq!(ssr.attributes[0].writes[0].target, "value");
    let dom = fact(&planned, "input", Mode::Dom);
    assert_eq!(dom.attributes[0].writes[0].target, "prop:defaultValue");
    // A hydrating client writes a stateful property through `setProperty`.
    let planned = plan_of(r#"const v = <input checked={on()} />;"#);
    let hydrating = fact(&planned, "input", Mode::DomHydratable);
    assert!(matches!(
        paths(&hydrating, 0)[..],
        [(
            _,
            WritePath::Dom {
                shape: WriteShape::SetProperty(_),
                effect: true
            }
        )]
    ));
}

#[test]
fn class_and_style_merge_split_and_overwrite() {
    let planned = plan_of(r#"const v = <div class="a" class={cls()} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(
        fates(&dom),
        [("class", Fate::ShadowedBy(1)), ("class", Fate::Final)]
    );
    assert!(matches!(
        paths(&dom, 1)[..],
        [(
            "class",
            WritePath::Dom {
                shape: WriteShape::ClassName,
                effect: true
            }
        )]
    ));
    // A class array splits into its static classes and a toggle per key.
    let planned = plan_of(r#"const v = <div class={["a b", { c: on() }]} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    let writes = paths(&dom, 0);
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], ("class", &WritePath::Template));
    assert!(matches!(
        writes[1],
        (
            "class:c",
            WritePath::Dom {
                shape: WriteShape::ClassToggle { .. },
                ..
            }
        )
    ));
    // The server writes the array whole.
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert!(matches!(
        paths(&ssr, 0)[..],
        [(
            "class",
            WritePath::Server {
                form: WriteForm::Nullable { class: true },
                ..
            }
        )]
    ));
    // Static styles merge into one `style`; a style object splits by property.
    let planned =
        plan_of(r#"const v = <div style="color: red" style={{ width: w(), height: "1px" }} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, Fate::ShadowedBy(1));
    assert!(matches!(
        paths(&dom, 1)[..],
        [(
            "style:width",
            WritePath::Dom {
                shape: WriteShape::StyleProperty { .. },
                ..
            }
        )]
    ));
    assert_eq!(dom.merged.len(), 1);
    assert_eq!(
        dom.merged[0].value,
        WriteValue::Text("height:1px".to_owned())
    );
    // A class object whose every property folds to false writes nothing.
    let planned = plan_of(r#"const v = <div class={{ a: false, b: 0 }} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, Fate::Omitted(Omission::Empty));
}

#[test]
fn children_attribute_and_jsx_children() {
    // JSX children win over a `children` attribute.
    let planned = plan_of(r#"const v = <div children="a">b</div>;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(
            effective.attributes[0].fate,
            Fate::Omitted(Omission::BesideJsxChildren),
            "{mode:?}"
        );
        assert_eq!(effective.content.writer, ContentWriter::Children);
        assert_eq!(effective.content.children, [0]);
    }
    // Without JSX children the last `children` is the content.
    let planned = plan_of(r#"const v = <div children="a" children={b()} />;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(
            fates(&effective),
            [("children", Fate::ShadowedBy(1)), ("children", Fate::Final)],
            "{mode:?}"
        );
        assert_eq!(
            effective.content.writer,
            ContentWriter::Attribute {
                index: 1,
                key: ContentKey::Children
            }
        );
    }
}

#[test]
fn comment_only_children_render_nothing() {
    let planned = plan_of(r#"const v = <div>{/* nothing */}</div>;"#);
    for mode in Mode::ALL {
        let effective = fact(&planned, "div", mode);
        assert!(effective.content.children.is_empty(), "{mode:?}");
        assert_eq!(effective.content.writer, ContentWriter::None, "{mode:?}");
    }
}

#[test]
fn inner_html_and_children_per_mode() {
    let planned = plan_of(r#"const v = <div innerHTML={html()}><b /></div>;"#);
    // The DOM writes the property and renders the children: both write the content.
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, Fate::Final);
    assert_eq!(
        dom.content.writer,
        ContentWriter::Attribute {
            index: 0,
            key: ContentKey::InnerHtml
        }
    );
    assert_eq!(dom.content.children, [0]);
    // The server renders the children, unescaped, and drops the property.
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(
        ssr.attributes[0].fate,
        Fate::Omitted(Omission::BesideJsxChildren)
    );
    assert_eq!(ssr.content.writer, ContentWriter::Children);
    assert!(ssr.content.raw);
    // Without children the last child property is the content on the server.
    let planned = plan_of(r#"const v = <div textContent="a" innerHTML={h()} />;"#);
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("textContent", Fate::ShadowedBy(1)),
            ("innerHTML", Fate::Final)
        ]
    );
    // The DOM writes both, in order.
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.content.writers, [0, 1]);
    // `textContent` beside JSX children is dropped on the DOM.
    let planned = plan_of(r#"const v = <p textContent={t()}>x</p>;"#);
    let dom = fact(&planned, "p", Mode::Dom);
    assert_eq!(
        dom.attributes[0].fate,
        Fate::Omitted(Omission::BesideJsxChildren)
    );
}

#[test]
fn a_textarea_value_replaces_its_children() {
    let planned = plan_of(r#"const v = <textarea value="a">b</textarea>;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "textarea", mode);
        assert_eq!(
            effective.content.writer,
            ContentWriter::Attribute {
                index: 0,
                key: ContentKey::TextareaValue
            },
            "{mode:?}"
        );
        assert!(effective.content.children.is_empty());
    }
}

#[test]
fn jsx_the_server_drops_does_not_render() {
    let planned = plan_of(
        r#"const v = <div onClick={() => show(<b />)} prop:x={<i />} title={<u />}>x</div>;"#,
    );
    let facts = RenderFacts::new(ModeOptions::default());
    let [b] = nodes(&planned.plans, "b")[..] else {
        panic!()
    };
    let [i] = nodes(&planned.plans, "i")[..] else {
        panic!()
    };
    let [u] = nodes(&planned.plans, "u")[..] else {
        panic!()
    };
    for mode in [Mode::Dom, Mode::DomHydratable, Mode::Universal] {
        assert!(facts.rendered(&planned.plans, b, mode), "{mode:?}");
        assert!(facts.rendered(&planned.plans, i, mode), "{mode:?}");
    }
    for mode in [Mode::Ssr, Mode::SsrHydratable] {
        assert!(!facts.rendered(&planned.plans, b, mode), "{mode:?}");
        assert!(!facts.rendered(&planned.plans, i, mode), "{mode:?}");
        assert!(facts.rendered(&planned.plans, u, mode), "{mode:?}");
    }
    // A shadowed attribute's JSX is never built either.
    let planned = plan_of(r#"const v = <div title={<b />} title="t" />;"#);
    let b = nodes(&planned.plans, "b")[0];
    for mode in Mode::ALL {
        let rendered = facts_for(&planned).rendered(&planned.plans, b, mode);
        assert_eq!(rendered, mode == Mode::Universal, "{mode:?}");
    }
}

fn facts_for(_: &Planned) -> RenderFacts {
    RenderFacts::new(ModeOptions::default())
}

#[test]
fn events_per_mode() {
    let planned = plan_of(r#"const v = <button onClick={go} onScroll={s} />;"#);
    let dom = fact(&planned, "button", Mode::Dom);
    assert_eq!(
        paths(&dom, 0)[..],
        [("click", &WritePath::Listener { delegated: true })]
    );
    assert_eq!(
        paths(&dom, 1)[..],
        [("scroll", &WritePath::Listener { delegated: false })]
    );
    let ssr = fact(&planned, "button", Mode::Ssr);
    assert!(
        ssr.attributes
            .iter()
            .all(|attribute| attribute.fate == Fate::Omitted(Omission::ServerEvent))
    );
}

#[test]
fn universal_elements_take_every_attribute_as_a_prop() {
    let planned = planned_with(
        r#"const v = <view title="a" title={t()} classList={x} />;"#,
        true,
    );
    let facts = RenderFacts::new(ModeOptions::default());
    let node = nodes(&planned.plans, "view")[0];
    for mode in Mode::ALL {
        let effective = facts.effective(&planned.plans, node, mode).unwrap();
        assert_eq!(effective.renderer, Renderer::Universal, "{mode:?}");
        assert_eq!(effective.attributes.len(), 3);
        assert!(matches!(
            effective.attributes[1].writes[0].path,
            WritePath::Prop { effect: true }
        ));
        // A removed form is planned as written: no verdict.
        assert!(facts.verdicts(&planned.plans, node, mode).is_empty());
    }
}

#[test]
fn removed_attributes_are_every_one_the_web_transforms_refuse() {
    let planned = plan_of(r#"const v = <div classList={{ a: 1 }} title="t" on:click={f} />;"#);
    let facts = RenderFacts::new(ModeOptions::default());
    let node = nodes(&planned.plans, "div")[0];
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        let verdicts = facts.verdicts(&planned.plans, node, mode);
        let keys: Vec<_> = verdicts
            .iter()
            .map(|verdict| match verdict {
                Verdict::RemovedAttribute(removed) => removed.key.as_str(),
                Verdict::OptionValueJsx(_) => "",
            })
            .collect();
        assert_eq!(keys, ["classList", "on:click"], "{mode:?}");
        assert_eq!(verdicts[0].code(), "solid/removed-attribute");
    }
    assert!(
        facts
            .verdicts(&planned.plans, node, Mode::Universal)
            .is_empty()
    );
}

#[test]
fn server_markers_and_identity() {
    let planned = plan_of(r#"const v = <div $ServerOnly $key="k" id={id()} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[1].fate, Fate::Omitted(Omission::Key));
    let hydrating = fact(&planned, "div", Mode::DomHydratable);
    assert_eq!(
        hydrating.attributes[0].fate,
        Fate::Omitted(Omission::ServerOnly)
    );
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(ssr.attributes[0].fate, Fate::Omitted(Omission::ServerOnly));
    assert_eq!(ssr.attributes[1].writes[0].target, "_key");
    assert!(matches!(
        paths(&ssr, 2)[..],
        [(
            "id",
            WritePath::Server {
                form: WriteForm::Escaped,
                hoisted: true
            }
        )]
    ));
}

#[test]
fn folded_values_and_false() {
    let planned = plan_of(r#"const v = <div hidden={false} tabindex={1 + 1} draggable={true} />;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(
            effective.attributes[0].fate,
            Fate::Omitted(Omission::False),
            "{mode:?}"
        );
        assert_eq!(
            effective.attributes[1].writes[0].value,
            WriteValue::Folded(Confident::Num(2.0))
        );
        assert_eq!(effective.attributes[2].writes[0].path, WritePath::Template);
    }
}

#[test]
fn a_bound_select_value_is_read_into_its_state_on_the_server() {
    let planned =
        plan_of(r#"const v = <select value="a" value={v()}><option value="a" /></select>;"#);
    let ssr = fact(&planned, "select", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [("value", Fate::ShadowedBy(1)), ("value", Fate::Final)]
    );
    assert_eq!(paths(&ssr, 1)[..], [("value", &WritePath::Selection)]);
    let dom = fact(&planned, "select", Mode::Dom);
    assert!(matches!(
        paths(&dom, 1)[..],
        [(
            "value",
            WritePath::Dom {
                shape: WriteShape::SetProperty(_),
                ..
            }
        )]
    ));
}

#[test]
fn lower_show_eligibility_with_and_without_an_attribute() {
    let source = r#"import { Show } from "solid-js";
        const a = <div><Show when={on()} keyed={false}>x</Show></div>;
        const b = <div><Show when={on()} fallback={<i />}>y</Show></div>;"#;
    let planned = plan_of(source);
    // Find the two `<Show>` elements by their attribute spans in the source.
    let keyed = source.find("keyed={false}").unwrap() as u32;
    let fallback = source.find("fallback={<i />}").unwrap() as u32;
    let blocked: Vec<_> = planned
        .facts
        .show()
        .blocked_elements()
        .map(|(node, blockers)| (node, blockers.to_vec()))
        .collect();
    assert_eq!(blocked.len(), 1);
    let (keyed_show, blockers) = &blocked[0];
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].start, keyed);
    assert!(planned.facts.show().get(*keyed_show).is_none());
    assert!(
        planned
            .facts
            .show()
            .lowered_without(*keyed_show, blockers[0], "keyed")
    );
    let (lowered_show, lowering) = planned.facts.show().lowered_elements().next().unwrap();
    assert!(lowering.fallback.is_some());
    let fallback_span = oxc_span::Span::new(fallback, fallback + "fallback={<i />}".len() as u32);
    assert!(
        planned
            .facts
            .show()
            .lowered_without(lowered_show, fallback_span, "fallback")
    );
    assert!(
        !planned
            .facts
            .show()
            .lowered_without(lowered_show, fallback_span, "when")
    );
}

#[test]
fn a_promoted_children_attribute_renders_its_jsx_on_the_server() {
    let planned = plan_of(r#"const v = <div children={on() ? <b /> : text} />;"#);
    let facts = RenderFacts::new(ModeOptions::default());
    let b = nodes(&planned.plans, "b")[0];
    for mode in Mode::ALL {
        assert!(facts.rendered(&planned.plans, b, mode), "{mode:?}");
    }
    // A textarea's literal value replaces a promoted `children` (and the JSX in it).
    let planned = plan_of(r#"const v = <textarea value="v" children={<s />} />;"#);
    let dom = fact(&planned, "textarea", Mode::Dom);
    assert_eq!(
        dom.attributes[1].fate,
        Fate::Omitted(Omission::ReplacedByTextareaValue)
    );
    let s = nodes(&planned.plans, "s")[0];
    assert!(!facts_for(&planned).rendered(&planned.plans, s, Mode::Dom));
}

#[test]
fn spread_refs_and_keys_per_mode() {
    let planned = plan_of(r#"const v = <li $key={id} {...p} ref={el} ref={make()} />;"#);
    let dom = fact(&planned, "li", Mode::Dom);
    assert_eq!(
        fates(&dom),
        [
            ("$key", Fate::Omitted(Omission::Key)),
            ("...", Fate::Final),
            ("ref", Fate::Final),
            ("ref", Fate::Final),
        ]
    );
    let ssr = fact(&planned, "li", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("$key", Fate::MaybeOverridden),
            ("...", Fate::Final),
            ("ref", Fate::Omitted(Omission::ServerRef)),
            ("ref", Fate::Final),
        ]
    );
}

#[test]
fn nullish_values_are_known() {
    let planned = plan_of(r#"const v = <button title={undefined} textContent={null} />;"#);
    let ssr = fact(&planned, "button", Mode::Ssr);
    assert_eq!(ssr.attributes[0].writes[0].value, WriteValue::Nullish);
}
