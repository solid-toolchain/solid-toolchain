//! The render facts (`solid_plan::effective`): what each native element writes per mode, read
//! from the attribute planning the emitters lay it out with.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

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
    /// Every JSX element's start and node.
    elements: Vec<(u32, NodeId)>,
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
    struct Elements(Vec<(u32, NodeId)>);
    impl<'a> oxc_ast_visit::Visit<'a> for Elements {
        fn visit_jsx_element(&mut self, element: &oxc_ast::ast::JSXElement<'a>) {
            self.0.push((element.span.start, element.node_id()));
            oxc_ast_visit::walk::walk_jsx_element(self, element);
        }
    }
    let mut elements = Elements(Vec::new());
    oxc_ast_visit::Visit::visit_program(&mut elements, &module.program);
    Planned {
        plans,
        facts,
        elements: elements.0,
    }
}

/// The native elements with tag `tag`, in source order.
fn nodes(plans: &Plans, tag: &str) -> Vec<NodeId> {
    fn walk(node: &PlanNode, tag: &str, found: &mut Vec<(u32, NodeId)>) {
        match node {
            PlanNode::Element(element) => {
                if element.tag.eq_ignore_ascii_case(tag) {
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
    let facts = RenderFacts::new(&planned.plans, ModeOptions::default());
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
fn a_repeated_attribute_is_unknown_and_its_dropped_value_unevaluated() {
    // The emitters keep the last `href` and drop the first one's value: outside the confident
    // core (one writer per sink), the fates are unknown; what is evaluated is still known.
    let planned = plan_of(r#"const v = <a href="/one" title="t" href={url()} />;"#);
    for mode in [Mode::Dom, Mode::Ssr, Mode::SsrHydratable] {
        let effective = fact(&planned, "a", mode);
        assert_eq!(
            fates(&effective),
            [
                ("href", UNKNOWN_UNEVALUATED),
                ("title", Fate::Final),
                ("href", UNKNOWN_EVALUATED)
            ],
            "{mode:?}"
        );
        assert!(effective.attributes[0].writes.is_empty());
        assert!(!effective.attributes[0].emitted);
        assert_eq!(effective.writers_of("href").count(), 0);
        assert_eq!(
            effective
                .writers_of("title")
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            [1]
        );
    }
    // A hydrating client adopts the server's markup: the template's and `setAttribute`'s
    // writes are not what an adopted element shows.
    let hydrating = fact(&planned, "a", Mode::DomHydratable);
    assert_eq!(hydrating.attributes[0].fate, UNKNOWN_UNEVALUATED);
    assert_eq!(hydrating.attributes[1].fate, UNKNOWN_EVALUATED);
    assert_eq!(hydrating.attributes[2].fate, UNKNOWN_EVALUATED);
    // The universal renderer receives every prop, and gives it its own meaning.
    let planned = planned_with(
        r#"const v = <a href="/one" title="t" href={url()} />;"#,
        true,
    );
    let effective = fact(&planned, "a", Mode::Universal);
    assert_eq!(effective.renderer, Renderer::Universal);
    assert!(
        effective
            .attributes
            .iter()
            .all(|attribute| attribute.fate == UNKNOWN_EVALUATED && !attribute.writes.is_empty())
    );
}

const UNKNOWN_EVALUATED: Fate = Fate::Unknown {
    evaluated: Some(true),
};
const UNKNOWN: Fate = Fate::Unknown { evaluated: None };
const UNKNOWN_UNEVALUATED: Fate = Fate::Unknown {
    evaluated: Some(false),
};

#[test]
fn spread_order_decides_what_a_later_source_may_override() {
    let planned = plan_of(r#"const v = <a href="/x" {...props} title="t" title={t()} />;"#);
    let effective = fact(&planned, "a", Mode::Dom);
    assert!(effective.spread);
    // A source may hold any key in any spelling, and the runtime reads or skips a getter by
    // its own policy: nothing of a spread element is known, not even what it evaluates.
    for mode in Mode::ALL {
        let effective = fact(&planned, "a", mode);
        assert!(
            effective
                .attributes
                .iter()
                .all(|attribute| attribute.fate == UNKNOWN),
            "{mode:?}"
        );
        assert_eq!(effective.content.writer, ContentWriter::Unknown);
    }
    // The planning is still the emitters': on the server a spread's events and `prop:` are
    // left out (no write).
    let planned = plan_of(r#"const v = <div {...p} onClick={go} prop:value={x} id="i" />;"#);
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert!(ssr.attributes[1].writes.is_empty());
    assert!(ssr.attributes[2].writes.is_empty());
    assert!(
        ssr.attributes
            .iter()
            .all(|attribute| attribute.fate == UNKNOWN)
    );
}

#[test]
fn prop_and_attribute_forms_are_distinct_targets_per_mode() {
    // The compiler-order case: the property write is not shadowed by the attribute, and which
    // one the element ends with is the runtime's order (the property reflects the attribute).
    let planned =
        plan_of(r#"const v = <a href={(() => "/safe")()} prop:href="javascript:void 0" />;"#);
    let dom = fact(&planned, "a", Mode::Dom);
    assert_eq!(
        fates(&dom),
        [
            ("href", UNKNOWN_EVALUATED),
            ("prop:href", UNKNOWN_EVALUATED)
        ]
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
    // The server leaves the property out; the attribute's value is not known at compile
    // time.
    let ssr = fact(&planned, "a", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("href", UNKNOWN_EVALUATED),
            ("prop:href", Fate::Omitted(Omission::ClientProperty))
        ]
    );
    let planned = plan_of(r#"const v = <a href="/safe" prop:href="javascript:void 0" />;"#);
    let ssr = fact(&planned, "a", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("href", Fate::Final),
            ("prop:href", Fate::Omitted(Omission::ClientProperty))
        ]
    );
    // `HREF` and `href` are two writes of one attribute: the parser keeps the first, a
    // runtime's `setAttribute` the last.
    let planned = plan_of(r#"const v = <a HREF="/a" href="/b" />;"#);
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        let effective = fact(&planned, "a", mode);
        assert!(
            effective
                .attributes
                .iter()
                .all(|attribute| attribute.fate == UNKNOWN_EVALUATED),
            "{mode:?}"
        );
    }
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
        [("class", UNKNOWN_UNEVALUATED), ("class", UNKNOWN_EVALUATED)]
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
    assert_eq!(dom.attributes[0].fate, UNKNOWN_UNEVALUATED);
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
    // Two `style` writers, and two style keys a shorthand may join: what the merged style
    // leaves is not claimed.
    assert!(dom.merged.is_empty());
    // A lone static style object is merged into the template's `style` text, which is the
    // attribute's value as written; with a repeated key the CSSOM keeps one declaration: not
    // claimed.
    let planned = plan_of(r#"const v = <div style={{ color: "red" }} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, Fate::MergedInto(None));
    assert_eq!(
        dom.merged[..],
        [solid_plan::effective::Write {
            target: "style".to_owned(),
            path: WritePath::Template,
            value: WriteValue::Text("color:red".to_owned())
        }]
    );
    let planned = plan_of(r#"const v = <div style={{ color: "red", color: "green" }} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert!(matches!(dom.attributes[0].fate, Fate::Unknown { .. }));
    assert!(dom.merged.is_empty());
    // Runtime style writes of one key twice, or of two keys a shorthand joins (`margin` sets
    // `margin-left`): unknown even with known values.
    for source in [
        r#"const v = <div style={{ color: get("red"), color: get("green") }} />;"#,
        r#"const v = <div style={{ "margin-left": get("7px"), margin: get("1px") }} />;"#,
    ] {
        let planned = plan_of(source);
        for mode in Mode::ALL {
            let effective = fact(&planned, "div", mode);
            assert!(!effective.attributes[0].is_final(), "{source} {mode:?}");
            assert_eq!(effective.writers_of("style:margin-left").count(), 0);
        }
    }
    // A class object whose every property folds to false writes nothing.
    let planned = plan_of(r#"const v = <div class={{ a: false, b: 0 }} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, Fate::Omitted(Omission::Empty));
}

#[test]
fn children_attribute_and_jsx_children() {
    // JSX children win over a `children` attribute (the emitters drop its value); with two
    // content sources, the writer is outside the confident core.
    let planned = plan_of(r#"const v = <div children="a">b</div>;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(
            effective.attributes[0].fate, UNKNOWN_UNEVALUATED,
            "{mode:?}"
        );
        assert!(!effective.attributes[0].emitted);
        assert_eq!(effective.content.writer, ContentWriter::Unknown);
        assert_eq!(effective.content.children, [0]);
    }
    // Plain JSX children alone are the content on a fresh client; the server's markup is
    // parsed where it is written (no tree is claimed there).
    let planned = plan_of(r#"const v = <div>a<b>b</b></div>;"#);
    for (mode, writer) in [
        (Mode::Dom, ContentWriter::Children),
        (Mode::Ssr, ContentWriter::Unknown),
    ] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(effective.content.writer, writer, "{mode:?}");
    }
    // An inserted expression among them: not claimed.
    let planned = plan_of(r#"const v = <div>a{b()}</div>;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(effective.content.writer, ContentWriter::Unknown, "{mode:?}");
    }
    // A `children` attribute: not claimed.
    let planned = plan_of(r#"const v = <div children="a" children={b()} />;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(
            fates(&effective),
            [
                ("children", UNKNOWN_UNEVALUATED),
                ("children", UNKNOWN_EVALUATED)
            ],
            "{mode:?}"
        );
        assert_eq!(effective.content.writer, ContentWriter::Unknown);
    }
}

#[test]
fn comment_only_children_render_nothing() {
    let planned = plan_of(r#"const v = <div>{/* nothing */}</div>;"#);
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        let effective = fact(&planned, "div", mode);
        assert!(effective.content.children.is_empty(), "{mode:?}");
        // No tree is claimed of the server's markup.
        let writer = if mode == Mode::Dom {
            ContentWriter::None
        } else {
            ContentWriter::Unknown
        };
        assert_eq!(effective.content.writer, writer, "{mode:?}");
    }
    // Plans built for the DOM and the server say nothing of the universal output.
    let universal = fact(&planned, "div", Mode::Universal);
    assert_eq!(universal.content.writer, ContentWriter::Unknown);
    // Nor of a universal renderer's: it gives props its own meaning.
    let planned = planned_with(r#"const v = <div>{/* nothing */}</div>;"#, true);
    let universal = fact(&planned, "div", Mode::Universal);
    assert_eq!(universal.content.writer, ContentWriter::Unknown);
}

#[test]
fn inner_html_and_children_per_mode() {
    let planned = plan_of(r#"const v = <div innerHTML={html()}><b /></div>;"#);
    // The fresh client clones the static children with the template, then writes the
    // property (a value not known: not final), which remains; a hydrating client adopts the
    // server's markup.
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, UNKNOWN_EVALUATED);
    assert_eq!(
        dom.content.writer,
        ContentWriter::Attribute {
            index: 0,
            key: ContentKey::InnerHtml
        }
    );
    assert_eq!(dom.content.children, [0]);
    let hydrating = fact(&planned, "div", Mode::DomHydratable);
    assert_eq!(hydrating.content.writer, ContentWriter::Unknown);
    // Beside an expression child, the runtime's order decides.
    let planned = plan_of(r#"const v = <div innerHTML={html()}>{kid()}</div>;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, UNKNOWN_EVALUATED);
    assert_eq!(dom.content.writer, ContentWriter::Unknown);
    // The server renders the children, unescaped, and drops the property.
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(ssr.attributes[0].fate, UNKNOWN_UNEVALUATED);
    assert_eq!(ssr.content.writer, ContentWriter::Unknown);
    assert_eq!(ssr.content.children, [0]);
    assert!(ssr.content.raw);
    // Two child properties: neither is claimed in any mode, but the server evaluates only the
    // last.
    let planned = plan_of(r#"const v = <div textContent="a" innerHTML={h()} />;"#);
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(
        fates(&ssr),
        [
            ("textContent", UNKNOWN_UNEVALUATED),
            ("innerHTML", UNKNOWN_EVALUATED)
        ]
    );
    let dom = fact(&planned, "div", Mode::Dom);
    assert!(dom.content.writers.is_empty());
    assert_eq!(dom.content.writer, ContentWriter::Unknown);
    // A single child property is the content.
    let planned = plan_of(r#"const v = <div innerHTML={h()} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(
        dom.content.writer,
        ContentWriter::Attribute {
            index: 0,
            key: ContentKey::InnerHtml
        }
    );
    // `textContent` beside JSX children is dropped on the DOM.
    let planned = plan_of(r#"const v = <p textContent={t()}>x</p>;"#);
    let dom = fact(&planned, "p", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, UNKNOWN_UNEVALUATED);
    // A prefixed child property, or one on a void element: not claimed (the DOM writes
    // `prop:textContent` to another node; the server skips a void element's content).
    for source in [
        r#"const v = <div prop:textContent={t()} />;"#,
        r#"const v = <input textContent={t()} />;"#,
    ] {
        let planned = plan_of(source);
        for mode in Mode::ALL {
            let tag = if source.contains("<input") {
                "input"
            } else {
                "div"
            };
            let effective = fact(&planned, tag, mode);
            assert_eq!(
                effective.content.writer,
                ContentWriter::Unknown,
                "{source} {mode:?}"
            );
            assert!(!effective.attributes[0].is_final());
        }
    }
    let planned = plan_of(r#"const v = <input textContent={t()} />;"#);
    for mode in Mode::ALL {
        assert_eq!(fact(&planned, "input", mode).attributes[0].fate, UNKNOWN);
    }
}

#[test]
fn a_textarea_value_replaces_its_children() {
    // The emitters drop the children; a textarea's content is outside the confident core.
    let planned = plan_of(r#"const v = <textarea value="a">b</textarea>;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let effective = fact(&planned, "textarea", mode);
        assert_eq!(effective.content.writer, ContentWriter::Unknown, "{mode:?}");
        assert!(effective.content.children.is_empty());
    }
}

#[test]
fn jsx_the_server_drops_does_not_render() {
    let planned = plan_of(
        r#"const v = <div onClick={() => show(<b />)} prop:x={<i />} title={<u />}>x</div>;"#,
    );
    let facts = RenderFacts::new(&planned.plans, ModeOptions::default());
    let [b] = nodes(&planned.plans, "b")[..] else {
        panic!()
    };
    let [i] = nodes(&planned.plans, "i")[..] else {
        panic!()
    };
    let [u] = nodes(&planned.plans, "u")[..] else {
        panic!()
    };
    // The client emits the handler's and the property's JSX: whether it renders is the code's
    // business.
    for mode in [Mode::Dom, Mode::DomHydratable] {
        for node in [b, i] {
            assert_eq!(facts.emitted(&planned.plans, node, mode), Some(true));
            assert_eq!(
                facts.in_root_tree(&planned.plans, node, mode),
                None,
                "{mode:?}"
            );
        }
    }
    for mode in [Mode::Ssr, Mode::SsrHydratable] {
        assert_eq!(
            facts.in_root_tree(&planned.plans, b, mode),
            Some(false),
            "{mode:?}"
        );
        assert_eq!(
            facts.in_root_tree(&planned.plans, i, mode),
            Some(false),
            "{mode:?}"
        );
        assert_eq!(
            facts.emitted(&planned.plans, u, mode),
            Some(true),
            "{mode:?}"
        );
        assert_eq!(
            facts.in_root_tree(&planned.plans, u, mode),
            None,
            "{mode:?}"
        );
    }
    // Plans built for the DOM and the server say nothing of the universal output.
    assert_eq!(facts.emitted(&planned.plans, b, Mode::Universal), None);
    // A shadowed attribute's JSX is never built either.
    let planned = plan_of(r#"const v = <div title={<b />} title="t" />;"#);
    let b = nodes(&planned.plans, "b")[0];
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        let rendered = facts_for(&planned).in_root_tree(&planned.plans, b, mode);
        assert_eq!(rendered, Some(false), "{mode:?}");
    }
}

fn facts_for(planned: &Planned) -> RenderFacts {
    RenderFacts::new(&planned.plans, ModeOptions::default())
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
    // No rule needs a listener's fate: unknown in every mode (the server drops the handler,
    // which is not evaluated).
    for mode in [Mode::Dom, Mode::DomHydratable] {
        assert!(
            fact(&planned, "button", mode)
                .attributes
                .iter()
                .all(|attribute| !attribute.is_final() && attribute.evaluated() == Some(true)),
            "{mode:?}"
        );
    }
    let ssr = fact(&planned, "button", Mode::Ssr);
    assert!(
        ssr.attributes
            .iter()
            .all(|attribute| attribute.fate == UNKNOWN_UNEVALUATED && attribute.writes.is_empty())
    );
}

#[test]
fn universal_elements_take_every_attribute_as_a_prop() {
    let planned = planned_with(
        r#"const v = <view title="a" title={t()} classList={x} />;"#,
        true,
    );
    let facts = RenderFacts::new(&planned.plans, ModeOptions::default());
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
    let facts = RenderFacts::new(&planned.plans, ModeOptions::default());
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
                Verdict::RemovedAttribute(attribute) => attribute.key.as_str(),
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
    // The marker writes nothing; its fate is not claimed.
    let hydrating = fact(&planned, "div", Mode::DomHydratable);
    assert_eq!(hydrating.attributes[0].fate, UNKNOWN_UNEVALUATED);
    let ssr = fact(&planned, "div", Mode::Ssr);
    assert_eq!(ssr.attributes[0].fate, UNKNOWN_UNEVALUATED);
    assert!(ssr.attributes[0].writes.is_empty());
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
        [("value", UNKNOWN_UNEVALUATED), ("value", UNKNOWN_EVALUATED)]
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
    assert_eq!(
        planned
            .facts
            .show()
            .lowered_without(*keyed_show, blockers[0], "keyed"),
        Some(true)
    );
    let (lowered_show, lowering) = planned.facts.show().lowered_elements().next().unwrap();
    assert!(lowering.fallback.is_some());
    let fallback_span = oxc_span::Span::new(fallback, fallback + "fallback={<i />}".len() as u32);
    assert_eq!(
        planned
            .facts
            .show()
            .lowered_without(lowered_show, fallback_span, "fallback"),
        Some(true)
    );
    assert_eq!(
        planned
            .facts
            .show()
            .lowered_without(lowered_show, fallback_span, "when"),
        Some(false)
    );
}

#[test]
fn a_promoted_children_attribute_renders_its_jsx_on_the_server() {
    let planned = plan_of(r#"const v = <div children={on() ? <b /> : text} />;"#);
    let facts = RenderFacts::new(&planned.plans, ModeOptions::default());
    let b = nodes(&planned.plans, "b")[0];
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        assert_eq!(
            facts.emitted(&planned.plans, b, mode),
            Some(true),
            "{mode:?}"
        );
    }
    // A textarea's literal value replaces a promoted `children` (and the JSX in it).
    let planned = plan_of(r#"const v = <textarea value="v" children={<s />} />;"#);
    let dom = fact(&planned, "textarea", Mode::Dom);
    assert_eq!(dom.attributes[1].fate, UNKNOWN_UNEVALUATED);
    assert!(!dom.attributes[1].emitted);
    let s = nodes(&planned.plans, "s")[0];
    assert_eq!(
        facts_for(&planned).in_root_tree(&planned.plans, s, Mode::Dom),
        Some(false)
    );
}

#[test]
fn spread_refs_and_keys_per_mode() {
    let planned = plan_of(r#"const v = <li $key={id} {...p} ref={el} ref={make()} />;"#);
    // Nothing of a spread element is claimed; the planning is the emitters' (the server never
    // runs a ref that calls nothing).
    for mode in Mode::ALL {
        let effective = fact(&planned, "li", mode);
        assert!(
            effective
                .attributes
                .iter()
                .all(|attribute| attribute.fate == UNKNOWN),
            "{mode:?}"
        );
    }
    let ssr = fact(&planned, "li", Mode::Ssr);
    assert!(ssr.attributes[2].writes.is_empty());
    assert_eq!(ssr.attributes[3].writes[0].path, WritePath::Ref);
}

#[test]
fn a_server_spread_writes_a_default_as_its_attribute() {
    // Upstream c70acfd (solidjs/solid#5347): the default writes the attribute's name in the
    // sources and the tail alike; the live property beside it is the client's (before or after
    // a source), never evaluated on the server. The client's spread keeps every name.
    let targets = |source: &str, tag: &str, mode: Mode| -> Vec<Vec<String>> {
        let planned = plan_of(source);
        fact(&planned, tag, mode)
            .attributes
            .iter()
            .map(|attribute| attribute.writes.iter().map(|w| w.target.clone()).collect())
            .collect()
    };
    let strings = |names: &[&[&str]]| -> Vec<Vec<String>> {
        names
            .iter()
            .map(|n| n.iter().map(|s| (*s).to_owned()).collect())
            .collect()
    };
    let live = r#"const v = <input checked={live()} {...p} defaultChecked={d()} />;"#;
    for mode in [Mode::Ssr, Mode::SsrHydratable] {
        assert_eq!(
            targets(live, "input", mode),
            strings(&[&[], &["..."], &["checked"]])
        );
    }
    assert_eq!(
        targets(live, "input", Mode::Dom),
        strings(&[&["checked"], &["..."], &["defaultChecked"]])
    );
    let before = r#"const v = <textarea defaultValue="a" {...p} value={live()} />;"#;
    assert_eq!(
        targets(before, "textarea", Mode::Ssr),
        strings(&[&["value"], &["..."], &[]])
    );
    // Where the default is no DOM property, both names stand.
    let select = r#"const v = <select {...p} value={v()} defaultValue="x" />;"#;
    assert_eq!(
        targets(select, "select", Mode::Ssr),
        strings(&[&["..."], &["value"], &["defaultValue"]])
    );
    // A live property alone stands.
    let alone = r#"const v = <video {...p} muted={m()} />;"#;
    assert_eq!(
        targets(alone, "video", Mode::Ssr),
        strings(&[&["..."], &["muted"]])
    );
}

#[test]
fn nullish_values_are_known() {
    let planned = plan_of(r#"const v = <button title={undefined} textContent={null} />;"#);
    let ssr = fact(&planned, "button", Mode::Ssr);
    assert_eq!(ssr.attributes[0].writes[0].value, WriteValue::Nullish);
}

// Review round 2: the inputs the review ran against the emitters and the runtime, with near
// variants. Each answer is the runtime's, or unknown.

const WEB: [Mode; 4] = [
    Mode::Dom,
    Mode::DomHydratable,
    Mode::Ssr,
    Mode::SsrHydratable,
];

#[test]
fn a_spread_element_claims_nothing() {
    // The review's spread inputs: eager values evaluated though shadowed, getters the runtime
    // skips, keys a source may hold. Every fact of a spread element is unknown, its evaluation
    // too, in every mode.
    for source in [
        r#"const v = <div {...{}} title={mark("first")} title={mark("last")} />;"#,
        r#"const v = <div {...{}} title={/* @static */ mark("old")} title={mark("new")} {...{}} />;"#,
        r#"const v = <div {...{}} children={/* @static */ mark("eager")}><b>kept</b></div>;"#,
        r#"const v = <div {...{}} children={mark("attr")}>{get("jsx")}</div>;"#,
        r#"const v = <div {...{innerHTML:"<i>spread</i>"}} textContent={mark("tail")}><b>JSX</b></div>;"#,
        r#"const v = <div {...{hidden:true}} hidden={false} />;"#,
        r#"const v = <div {...x} title={mark("first")} title={mark("last")} {...y} />;"#,
        r#"const v = <div title={a()} {...x} title={b()} />;"#,
        r#"const v = <a {...x} href={h()} href={i()} />;"#,
        r#"const v = <div {...{title:"first", TITLE:"second"}} />;"#,
        r#"const v = <div {...{children:"from spread"}}><b>explicit</b></div>;"#,
        r#"const v = <input {...{}} children={mark("void")} />;"#,
    ] {
        let planned = plan_of(source);
        let tag = &first_tag(source);
        for mode in Mode::ALL {
            let effective = fact(&planned, tag, mode);
            assert!(effective.spread);
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| attribute.fate == UNKNOWN),
                "{source} {mode:?}: {:?}",
                fates(&effective)
            );
            assert!(effective.merged.is_empty());
            assert_eq!(effective.content.writer, ContentWriter::Unknown);
        }
    }
    let planned = plan_of(
        r#"const v = <textarea {...get({value:"spread-v"})} children={mark("tail-child")} />;"#,
    );
    for mode in Mode::ALL {
        let effective = fact(&planned, "textarea", mode);
        assert!(effective.attributes.iter().all(|a| a.fate == UNKNOWN));
    }
    // The planning is still the emitters': the client's spread gets one object literal, with
    // the shadowed getter in it.
    let planned =
        plan_of(r#"const v = <div {...{}} title={mark("first")} title={mark("last")} />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert!(dom.attributes[1].emitted, "the getter is in the output");
}

/// The tag of the first element of `const v = <tag ...`.
fn first_tag(source: &str) -> String {
    let start = source.find('<').unwrap() + 1;
    source[start..]
        .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn spellings_of_one_attribute_and_reflected_properties_collide() {
    let unknown_but = |source: &str, tag: &str, modes: &[Mode], final_: &[&str]| {
        let planned = plan_of(source);
        for &mode in modes {
            let effective = fact(&planned, tag, mode);
            for attribute in &effective.attributes {
                if final_.contains(&attribute.name.as_str()) {
                    assert_eq!(
                        attribute.fate,
                        Fate::Final,
                        "{source} {mode:?} {}",
                        attribute.name
                    );
                } else if !matches!(attribute.fate, Fate::Omitted(_)) && attribute.name != "..." {
                    assert!(
                        matches!(attribute.fate, Fate::Unknown { .. }),
                        "{source} {mode:?} {} {:?}",
                        attribute.name,
                        attribute.fate
                    );
                }
            }
        }
    };
    unknown_but(
        r#"const v = <div title="first" TITLE="last" />;"#,
        "div",
        &WEB,
        &[],
    );
    unknown_but(
        r#"const v = <div title={get("effect")} TITLE="static" />;"#,
        "div",
        &WEB,
        &[],
    );
    unknown_but(
        r#"const v = <div {...{}} title="first" TITLE="last" />;"#,
        "div",
        &WEB,
        &[],
    );
    unknown_but(
        r#"const v = <svg viewBox="0 0 5 5" VIEWBOX="wrong"><use /></svg>;"#,
        "svg",
        &WEB,
        &[],
    );
    unknown_but(
        r#"const v = <x-widget fooBar="camel" FOOBAR="caps" prop:fooBar={get(3)} />;"#,
        "x-widget",
        &[Mode::Dom],
        &[],
    );
    // A property reflects its attribute: the runtime's order decides, both ways round.
    for source in [
        r#"const v = <a prop:href="/prop" href="/attr" />;"#,
        r#"const v = <a href="/attr" prop:href="/prop" />;"#,
    ] {
        unknown_but(source, "a", &[Mode::Dom, Mode::DomHydratable], &[]);
        // The server writes no property.
        unknown_but(source, "a", &[Mode::Ssr], &["href"]);
    }
    unknown_but(
        r#"const v = <div class="base" prop:className={get("prop")} />;"#,
        "div",
        &[Mode::Dom],
        &[],
    );
    unknown_but(
        r#"const v = <div style={{color:"red"}} prop:style={get("color:blue")} />;"#,
        "div",
        &[Mode::Dom],
        &[],
    );
    unknown_but(
        r#"const v = <div aria-label="a" prop:ariaLabel={l()} />;"#,
        "div",
        &[Mode::Dom],
        &[],
    );
    // Distinct names stay final.
    unknown_but(
        r#"const v = <div title="t" id="i" />;"#,
        "div",
        &[Mode::Dom, Mode::Ssr],
        &["title", "id"],
    );
}

#[test]
fn dom_content_from_more_than_one_source_is_unknown() {
    for source in [
        r#"const v = <div innerHTML={get("<i>raw</i>")} textContent="text" />;"#,
        r#"const v = <div textContent={get("text")} innerHTML="<i>raw</i>" />;"#,
        r#"const v = <div innerHTML="<i>raw</i>">{get("jsx")}</div>;"#,
        r#"const v = <div prop:textContent="prop"><b>jsx</b></div>;"#,
        r#"const v = <div innerText={get("text")}><b>jsx</b></div>;"#,
        r#"const v = <div textContent="text"><b>jsx</b></div>;"#,
        r#"const v = <div prop:innerHTML="<i>raw</i>"><b>jsx</b></div>;"#,
        r#"const v = <div innerHTML="<i>raw</i>"><b>jsx</b>{null}</div>;"#,
        r#"const v = <div innerHTML="<i>raw</i>"><a>jsx</a></div>;"#,
        r#"const v = <div innerHTML="<i>raw</i>"><b class="k">jsx</b></div>;"#,
        r#"const v = <div innerHTML="<i>raw</i>" children="c"><b>jsx</b></div>;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Dom, Mode::DomHydratable] {
            let dom = fact(&planned, "div", mode);
            assert_eq!(
                dom.content.writer,
                ContentWriter::Unknown,
                "{source} {mode:?}"
            );
            assert!(
                dom.attributes
                    .iter()
                    .all(|attribute| matches!(attribute.fate, Fate::Unknown { .. })),
                "{source} {mode:?}"
            );
            if let Some(b) = nodes(&planned.plans, "b").first() {
                assert_eq!(
                    facts_for(&planned).in_root_tree(&planned.plans, *b, mode),
                    None
                );
                assert_eq!(
                    facts_for(&planned).emitted(&planned.plans, *b, mode),
                    Some(true)
                );
            }
        }
    }
    // One source: the content is known on a fresh client (no tree is claimed of the
    // server's markup).
    let planned = plan_of(r#"const v = <div><b>jsx</b></div>;"#);
    let b = nodes(&planned.plans, "b")[0];
    for mode in WEB {
        assert_eq!(
            facts_for(&planned).in_root_tree(&planned.plans, b, mode),
            (mode == Mode::Dom).then_some(true)
        );
    }
}

#[test]
fn dom_inner_html_over_static_children_is_the_content() {
    // The fresh client's template holds static children, cloned before the element's code
    // writes `innerHTML`, which replaces them (`solid_compile/tests/inner_html_over_children.rs`
    // pins the output). A hydrating client adopts the server's markup: unknown there.
    for (source, tag, last) in [
        (
            r#"const v = <div innerHTML="<i>raw</i>"><b>jsx</b></div>;"#,
            "div",
            true,
        ),
        (
            r#"const v = <div innerHTML={live()}><b>jsx</b></div>;"#,
            "div",
            false,
        ),
        (
            r#"const v = <section innerHTML="<i>raw</i>">a <span>b<br /></span><p>c</p></section>;"#,
            "section",
            true,
        ),
        (
            r#"const v = <p innerHTML="<i>raw</i>"><em>jsx</em> text</p>;"#,
            "p",
            true,
        ),
    ] {
        let planned = plan_of(source);
        let dom = fact(&planned, tag, Mode::Dom);
        assert_eq!(
            dom.content.writer,
            ContentWriter::Attribute {
                index: 0,
                key: ContentKey::InnerHtml
            },
            "{source}"
        );
        assert_eq!(dom.attributes[0].fate == Fate::Final, last, "{source}");
        let hydrating = fact(&planned, tag, Mode::DomHydratable);
        assert_eq!(hydrating.content.writer, ContentWriter::Unknown, "{source}");
        // The children are replaced: never claimed in the root's tree.
        for child in ["b", "span", "em"] {
            for node in nodes(&planned.plans, child) {
                assert_eq!(
                    facts_for(&planned).in_root_tree(&planned.plans, node, Mode::Dom),
                    None,
                    "{source}"
                );
            }
        }
    }
    // A child the parser moves out of a `p`: unknown.
    let planned = plan_of(r#"const v = <p innerHTML="<i>raw</i>"><div>jsx</div></p>;"#);
    assert_eq!(
        fact(&planned, "p", Mode::Dom).content.writer,
        ContentWriter::Unknown
    );
}

#[test]
fn hydration_keeps_the_servers_markup_for_helper_writes() {
    // `setProperty`/`setAttribute` skip their first write on an adopted element.
    let planned = plan_of(
        r#"const v = <input type="checkbox" checked={get(false)} defaultChecked={true} />;"#,
    );
    let hydrating = fact(&planned, "input", Mode::DomHydratable);
    assert!(
        hydrating
            .attributes
            .iter()
            .all(|attribute| !attribute.is_final())
    );
    let planned =
        plan_of(r#"const v = <textarea defaultValue="initial" value={get("current")} />;"#);
    let hydrating = fact(&planned, "textarea", Mode::DomHydratable);
    assert!(
        hydrating
            .attributes
            .iter()
            .all(|attribute| !attribute.is_final())
    );
    // A plain property assignment runs on an adopted element too, but what a setter leaves is
    // not claimed on any client.
    let planned = plan_of(r#"const v = <div prop:foo="x" />;"#);
    for mode in [Mode::Dom, Mode::DomHydratable] {
        assert_eq!(
            fact(&planned, "div", mode).attributes[0].fate,
            UNKNOWN_EVALUATED
        );
    }
    // Listeners and refs are not claimed, and a client ref (user code on the element) leaves
    // nothing of it known.
    let planned = plan_of(r#"const v = <div onClick={go} ref={el} prop:foo="x" />;"#);
    for mode in [Mode::Dom, Mode::DomHydratable] {
        let effective = fact(&planned, "div", mode);
        assert!(
            effective
                .attributes
                .iter()
                .all(|attribute| attribute.fate == UNKNOWN_EVALUATED),
            "{mode:?}: {:?}",
            fates(&effective)
        );
    }
}

#[test]
fn the_template_root_decides_xmlns_and_adoption() {
    // Only a template's root leaves its `xmlns` to the wrapper.
    let planned =
        plan_of(r#"const v = <svg><g xmlns="http://www.w3.org/2000/svg"><path /></g></svg>;"#);
    let g = fact(&planned, "g", Mode::Dom);
    assert_eq!(g.attributes[0].fate, Fate::Final);
    assert_eq!(g.attributes[0].writes[0].path, WritePath::Template);
    let planned = plan_of(r#"const v = <circle xmlns="http://www.w3.org/2000/svg" cx="1" />;"#);
    let circle = fact(&planned, "circle", Mode::Dom);
    assert_eq!(circle.attributes[0].fate, Fate::Omitted(Omission::Xmlns));
    // A hydrating client adopts a server-only root and a document shell without a template.
    let planned = plan_of(
        r#"const v = <section $ServerOnly title="server"><b title="child">server</b></section>;"#,
    );
    for tag in ["section", "b"] {
        let hydrating = fact(&planned, tag, Mode::DomHydratable);
        assert!(hydrating.adopted, "{tag}");
        assert!(
            hydrating
                .attributes
                .iter()
                .all(|attribute| !attribute.is_final()),
            "{tag}"
        );
    }
    assert!(!fact(&planned, "section", Mode::Dom).adopted);
    // Nested in another template, a server-only element is that template's.
    let planned = plan_of(r#"const v = <div><section $ServerOnly><b>server</b></section></div>;"#);
    assert!(!fact(&planned, "section", Mode::DomHydratable).adopted);
    // The template parser drops a document shell's tags: nothing is known of them on the client.
    let planned = plan_of(
        r#"const v = <html lang="en"><head><title>T</title></head><body class="page"><b>body</b></body></html>;"#,
    );
    let b = nodes(&planned.plans, "b")[0];
    for mode in [Mode::Dom, Mode::DomHydratable] {
        for tag in ["html", "body"] {
            let shell = fact(&planned, tag, mode);
            assert!(
                shell
                    .attributes
                    .iter()
                    .all(|attribute| !attribute.is_final()),
                "{tag} {mode:?}"
            );
            assert_eq!(shell.content.writer, ContentWriter::Unknown);
        }
        assert_eq!(
            facts_for(&planned).in_root_tree(&planned.plans, b, mode),
            None
        );
    }
    // The server's shell merges into the page's own (the parser keeps the page's attributes).
    let ssr = fact(&planned, "html", Mode::Ssr);
    assert!(matches!(ssr.attributes[0].fate, Fate::Unknown { .. }));
}

#[test]
fn server_verdicts_are_the_ones_the_compile_gives() {
    let verdicts = |source: &str, tag: &str, mode: Mode| -> Vec<&'static str> {
        let planned = plan_of(source);
        let facts = facts_for(&planned);
        let node = nodes(&planned.plans, tag)[0];
        facts
            .verdicts(&planned.plans, node, mode)
            .iter()
            .map(Verdict::code)
            .collect()
    };
    const JSX: &str = "solid/option-value-jsx";
    for mode in [Mode::Ssr, Mode::SsrHydratable] {
        // In a select with no value the server marks no option: it compiles.
        let unbound = r#"const v = <select><option value={<b>v</b>}>label</option></select>;"#;
        assert!(verdicts(unbound, "option", mode).is_empty(), "{mode:?}");
        for refused in [
            r#"const v = <select value="v"><option value={<b>v</b>}>label</option></select>;"#,
            r#"const v = <option value={<b>v</b>}>label</option>;"#,
            r#"const v = <select {...{}}><option value={<b>v</b>}>label</option></select>;"#,
            r#"const v = <select {...{}} value="v"><option value={<b>v</b>}>label</option></select>;"#,
            r#"const v = <select {...get({value:"v"})}><option value={<b>v</b>}>label</option></select>;"#,
            r#"const v = <select><Pass><option value={<b>v</b>}>label</option></Pass></select>;"#,
        ] {
            assert_eq!(
                verdicts(refused, "option", mode),
                [JSX],
                "{refused} {mode:?}"
            );
        }
        // JSX the server drops is never lowered: no verdict on it.
        let dropped = r#"const v = <div onClick={() => <option value={<b>v</b>} />} />;"#;
        assert!(verdicts(dropped, "option", mode).is_empty());
        let dropped = r#"const v = <div prop:title={<span attr:id="old" />} />;"#;
        assert!(verdicts(dropped, "span", mode).is_empty());
    }
    let kept = r#"const v = <div prop:title={<span attr:id="old" />} />;"#;
    assert_eq!(
        verdicts(kept, "span", Mode::Dom),
        ["solid/removed-attribute"]
    );
}

#[test]
fn what_is_built_is_not_what_renders() {
    // A void element's spread `children`: the client inserts it, the server never reads it.
    let planned = plan_of(r#"const v = <input {...{}} children={<b>attr</b>} />;"#);
    let ssr = fact(&planned, "input", Mode::Ssr);
    assert_eq!(ssr.attributes[1].fate, UNKNOWN);
    assert!(ssr.attributes[1].emitted);
    let dom = fact(&planned, "input", Mode::Dom);
    assert_eq!(dom.attributes[1].fate, UNKNOWN);
    let b = nodes(&planned.plans, "b")[0];
    for mode in WEB {
        assert_eq!(
            facts_for(&planned).in_root_tree(&planned.plans, b, mode),
            None
        );
    }
    // A component decides what it does with its props and children.
    let planned = plan_of(
        r#"const Ignore = () => null; const v = <Ignore payload={<b>discarded</b>}><i>also discarded</i></Ignore>;"#,
    );
    for tag in ["b", "i"] {
        let node = nodes(&planned.plans, tag)[0];
        for mode in WEB {
            assert_eq!(
                facts_for(&planned).in_root_tree(&planned.plans, node, mode),
                None,
                "{tag} {mode:?}"
            );
            assert_eq!(
                facts_for(&planned).emitted(&planned.plans, node, mode),
                Some(true)
            );
        }
    }
    // A lowered `<Show>` emits both branches and mounts one.
    let planned = plan_of(
        r#"import { Show } from "solid-js"; const v = <Show when={get(false)} fallback={<i>fallback</i>}><b>then</b></Show>;"#,
    );
    for tag in ["b", "i"] {
        let node = nodes(&planned.plans, tag)[0];
        for mode in WEB {
            assert_eq!(
                facts_for(&planned).in_root_tree(&planned.plans, node, mode),
                None,
                "{tag} {mode:?}"
            );
        }
    }
    // A ref's JSX on the server: a closure never called, or a value built and never mounted.
    for source in [
        r#"const v = <div ref={() => <b>never</b>} />;"#,
        r#"const v = <div ref={mark(<b>setup</b>)} />;"#,
    ] {
        let planned = plan_of(source);
        let b = nodes(&planned.plans, "b")[0];
        for mode in WEB {
            assert_eq!(
                facts_for(&planned).in_root_tree(&planned.plans, b, mode),
                None,
                "{source} {mode:?}"
            );
        }
    }
    // The universal spread passes `$key` on; the DOM's drops it; the server writes `_key`.
    let planned = planned_with(r#"const v = <div {...{}} $key={get("k")} />;"#, true);
    let universal = fact(&planned, "div", Mode::Universal);
    assert_eq!(universal.attributes[1].fate, UNKNOWN);
    assert_eq!(universal.attributes[1].writes[0].target, "$key");
    let planned = plan_of(r#"const v = <div {...{}} $key={get("k")} />;"#);
    assert!(
        fact(&planned, "div", Mode::Dom).attributes[1]
            .writes
            .is_empty()
    );
    assert_eq!(
        fact(&planned, "div", Mode::Ssr).attributes[1].writes[0].target,
        "_key"
    );
    // The universal renderer gets both writes and decides the content.
    let planned = planned_with(
        r#"const v = <div innerHTML="a" innerHTML={get("b")}><b>children</b></div>;"#,
        true,
    );
    let universal = fact(&planned, "div", Mode::Universal);
    assert!(
        universal
            .attributes
            .iter()
            .all(|attribute| attribute.fate == UNKNOWN && attribute.writes.len() == 1)
    );
    assert_eq!(universal.content.writer, ContentWriter::Unknown);
}

#[test]
fn removing_an_attribute_from_a_show_kept_by_its_own_when_or_fallback_is_undecided() {
    let source = r#"import { Show } from "solid-js";
        const a = <Show when={get(false)} fallback="F"><b>then</b></Show>;
        const b = <Show when={get(false)} fallback={<i>first</i>} fallback={<i>second</i>}><b>then</b></Show>;
        const c = <Show when={get(false)} when={get(true)}><b>then</b></Show>;
        const d = <Show when={get(true)} keyed x="X"><b>then</b></Show>;"#;
    let planned = plan_of(source);
    let show = planned.facts.show();
    let element = |at: &str| -> NodeId {
        let start = source.find(at).unwrap() as u32;
        planned
            .elements
            .iter()
            .find(|(at, _)| *at == start)
            .map(|(_, node)| *node)
            .expect("the <Show>")
    };
    let span = |text: &str| {
        let start = source.find(text).unwrap() as u32;
        oxc_span::Span::new(start, start + text.len() as u32)
    };
    let a = element(r#"<Show when={get(false)} fallback="F">"#);
    assert_eq!(
        show.lowered_without(a, span(r#"fallback="F""#), "fallback"),
        None
    );
    let b = element(r#"<Show when={get(false)} fallback={<i>first"#);
    assert_eq!(
        show.lowered_without(b, span(r#"fallback={<i>first</i>}"#), "fallback"),
        None
    );
    let c = element(r#"<Show when={get(false)} when"#);
    assert_eq!(
        show.lowered_without(c, span("when={get(false)} when"), "when"),
        None
    );
    // Two blockers: removing one keeps it a component.
    let d = element(r#"<Show when={get(true)} keyed"#);
    assert_eq!(show.lowered_without(d, span("keyed"), "keyed"), Some(false));
}

#[test]
#[should_panic(expected = "render facts asked of plans they were not made for")]
fn render_facts_belong_to_one_build_of_plans() {
    let one = plan_of(r#"const x = <a href="/one" />;"#);
    let two = plan_of(r#"const x = <a href="/two" />;"#);
    let facts = RenderFacts::new(&one.plans, ModeOptions::default());
    let node = nodes(&one.plans, "a")[0];
    assert_eq!(
        facts
            .effective(&one.plans, node, Mode::Dom)
            .unwrap()
            .attributes[0]
            .writes[0]
            .value,
        WriteValue::Text("/one".to_owned())
    );
    // The same node id in another build: refused, not answered from the cache.
    let _ = facts.effective(&two.plans, nodes(&two.plans, "a")[0], Mode::Dom);
}

#[test]
fn without_the_output_options_what_depends_on_them_is_unknown() {
    let planned = plan_of(
        r#"const v = <div onClick={go} title={t()} style="color: red" style={{ width: w() }} />;"#,
    );
    let facts = RenderFacts::without_options(&planned.plans, None);
    let node = nodes(&planned.plans, "div")[0];
    let dom = facts.effective(&planned.plans, node, Mode::Dom).unwrap();
    assert_eq!(
        dom.attributes[0].writes[0].path,
        WritePath::Unknown { effect: None }
    );
    assert_eq!(
        dom.attributes[1].writes[0].path,
        WritePath::Unknown { effect: None }
    );
    // With the effect wrapper known alone, a runtime write still says whether it is bound in
    // an effect (sol-pr33 #4); a listener never does.
    for (wrapper, bound) in [(true, Some(true)), (false, Some(false))] {
        let facts = RenderFacts::without_options(&planned.plans, Some(wrapper));
        let dom = facts.effective(&planned.plans, node, Mode::Dom).unwrap();
        assert_eq!(
            dom.attributes[0].writes[0].path,
            WritePath::Unknown { effect: None }
        );
        assert_eq!(
            dom.attributes[1].writes[0].path,
            WritePath::Unknown { effect: bound }
        );
        // What the full options say of the same write.
        let full = RenderFacts::new(
            &planned.plans,
            ModeOptions {
                effect_wrapper: wrapper,
                ..ModeOptions::default()
            },
        );
        let dom = full.effective(&planned.plans, node, Mode::Dom).unwrap();
        assert!(matches!(
            dom.attributes[1].writes[0].path,
            WritePath::Dom { effect, .. } if Some(effect) == bound
        ));
    }
    assert_eq!(dom.attributes[1].fate, UNKNOWN_EVALUATED);
    assert!(dom.attributes[2..].iter().all(|a| a.fate == UNKNOWN));
    assert!(dom.merged.is_empty());
    // The server's facts depend on none of them.
    let ssr = facts.effective(&planned.plans, node, Mode::Ssr).unwrap();
    assert!(matches!(
        ssr.attributes[1].writes[0].path,
        WritePath::Server { .. }
    ));
}

/// Time of `f`, best of three.
// Round 3 of the review.

#[test]
fn a_document_shell_in_a_fresh_dom_template_is_never_built() {
    // The template parser drops `html`, `head` and `body`: the template's first child is what
    // they held.
    for (source, shells) in [
        (r#"const v = <head><title>T</title></head>;"#, &["head"][..]),
        (
            r#"const v = <body class="x"><b>y</b></body>;"#,
            &["body"][..],
        ),
        (
            r#"const v = <html lang="en"><head><title>T</title></head><body class="page"><b>body</b></body></html>;"#,
            &["html", "head", "body"][..],
        ),
        (
            r#"const v = <html lang={get("en")}><head><title>T</title></head><body>{get("x")}</body></html>;"#,
            &["html", "head", "body"][..],
        ),
        (
            r#"const v = <html {...p}><body /></html>;"#,
            &["html", "body"][..],
        ),
    ] {
        let planned = plan_of(source);
        let facts = facts_for(&planned);
        for tag in shells {
            let node = nodes(&planned.plans, tag)[0];
            assert_eq!(
                facts.in_root_tree(&planned.plans, node, Mode::Dom),
                None,
                "{source} {tag}"
            );
            assert_eq!(facts.emitted(&planned.plans, node, Mode::Dom), Some(true));
        }
        // The server writes the shell, a hydrating client adopts it: where it renders is
        // not claimed in any mode, nor what is inside it.
        for tag in ["html", "head", "body", "title", "b"] {
            let Some(&node) = nodes(&planned.plans, tag).first() else {
                continue;
            };
            for mode in Mode::ALL {
                assert_eq!(
                    facts.in_root_tree(&planned.plans, node, mode),
                    None,
                    "{source} {tag} {mode:?}"
                );
            }
        }
        // What a hydrating client adopts: its emission is not claimed either.
        let root = nodes(&planned.plans, shells[0])[0];
        assert_eq!(
            facts.emitted(&planned.plans, root, Mode::DomHydratable),
            None
        );
    }
    // Any other root renders.
    let planned = plan_of(r#"const v = <main><b>y</b></main>;"#);
    let main = nodes(&planned.plans, "main")[0];
    assert_eq!(
        facts_for(&planned).in_root_tree(&planned.plans, main, Mode::Dom),
        Some(true)
    );
}

#[test]
fn a_children_attribute_beside_a_child_property_is_unknown() {
    for source in [
        r#"const v = <div innerHTML={get("<i>h</i>")} children="c" />;"#,
        r#"const v = <div innerHTML={live()} children={<b>c</b>} />;"#,
        r#"const v = <div prop:innerHTML={get("<i>h</i>")} children="c" />;"#,
        r#"const v = <div innerText={get("t")} children="c" />;"#,
        r#"const v = <div innerHTML="<i>h</i>" children="c" />;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Dom, Mode::DomHydratable] {
            let dom = fact(&planned, "div", mode);
            assert_eq!(
                dom.content.writer,
                ContentWriter::Unknown,
                "{source} {mode:?}"
            );
            assert!(
                dom.attributes
                    .iter()
                    .all(|attribute| matches!(attribute.fate, Fate::Unknown { .. })),
                "{source} {mode:?}: {:?}",
                fates(&dom)
            );
        }
        // The universal renderer gives every prop its meaning: one may replace the content.
        let planned = planned_with(source, true);
        let universal = fact(&planned, "div", Mode::Universal);
        assert_eq!(universal.content.writer, ContentWriter::Unknown, "{source}");
        assert!(
            universal
                .attributes
                .iter()
                .all(|attribute| attribute.fate == UNKNOWN),
            "{source}: {:?}",
            fates(&universal)
        );
    }
    // Alone, a promoted `children` attribute is not claimed either (only an unprefixed child
    // property or plain JSX children are).
    let planned = plan_of(r#"const v = <div title="t" children="c" />;"#);
    let dom = fact(&planned, "div", Mode::Dom);
    assert_eq!(dom.attributes[0].fate, Fate::Final);
    assert!(!dom.attributes[1].is_final());
    assert_eq!(dom.content.writer, ContentWriter::Unknown);
    let planned = plan_of(r#"const v = <div title="t" innerHTML="<i>h</i>" />;"#);
    assert_eq!(
        fact(&planned, "div", Mode::Dom).content.writer,
        ContentWriter::Attribute {
            index: 1,
            key: ContentKey::InnerHtml
        },
    );
    // The server writes it raw: what its markup parses to is not known.
    for mode in [Mode::Ssr, Mode::SsrHydratable] {
        let effective = fact(&planned, "div", mode);
        assert_eq!(effective.content.writer, ContentWriter::Unknown, "{mode:?}");
    }
    let planned = planned_with(r#"const v = <view children="c" />;"#, true);
    let universal = fact(&planned, "view", Mode::Universal);
    assert_eq!(universal.attributes[0].fate, UNKNOWN);
}

#[test]
fn a_spread_source_claims_nothing() {
    // A sole literal source is not proof of its keys: the runtime may skip or fold them
    // (`{title, TITLE}`, `children` beside JSX children). Every source is unknown.
    for source in [
        r#"const v = <a {...{href: "javascript:void 0"}} href="/safe">x</a>;"#,
        r#"const v = <a {...{class: "a"}} class="b" />;"#,
        r#"const v = <a {...{title: "s"}} title={undefined} />;"#,
        r#"const v = <a {...p} {...q} />;"#,
        r#"const v = <a {...p} children={<b />} />;"#,
        r#"const v = <a href="/x" {...p} ref={el} />;"#,
        r#"const v = <a {...p} onClick={go} />;"#,
        r#"const v = <a {...p} children="c"><b /></a>;"#,
        r#"const v = <a {...{title:"first", TITLE:"second"}} />;"#,
    ] {
        let planned = plan_of(source);
        for mode in Mode::ALL {
            let effective = fact(&planned, "a", mode);
            for (index, attribute) in effective.attributes.iter().enumerate() {
                assert_eq!(attribute.fate, UNKNOWN, "{source} {mode:?}");
                assert!(!effective.maybe_overridden(index));
            }
        }
    }
}

#[test]
fn a_hydrating_client_adopts_what_the_server_writes() {
    // `<noscript>`: the server writes its children; the client's template drops them.
    for source in [
        r#"const v = <noscript><b>n</b></noscript>;"#,
        r#"const v = <div><noscript><b>n</b></noscript></div>;"#,
        r#"const v = <div><noscript title="t">text</noscript>{get("x")}</div>;"#,
    ] {
        let planned = plan_of(source);
        let hydrating = fact(&planned, "noscript", Mode::DomHydratable);
        assert_eq!(hydrating.content.writer, ContentWriter::Unknown, "{source}");
        let fresh = fact(&planned, "noscript", Mode::Dom);
        assert_eq!(fresh.content.writer, ContentWriter::None, "{source}");
    }
    // `xmlns` on a namespace root and `$key`: the server writes them; the adopted element
    // carries them.
    for (source, tag) in [
        (
            r#"const v = <math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</mi></math>;"#,
            "math",
        ),
        (
            r#"const v = <circle xmlns="http://www.w3.org/2000/svg" cx={get(1)} />;"#,
            "circle",
        ),
        (r#"const v = <div $key={get("k")} title="t" />;"#, "div"),
    ] {
        let planned = plan_of(source);
        let hydrating = fact(&planned, tag, Mode::DomHydratable);
        assert_eq!(
            hydrating.attributes[0].fate,
            Fate::Unknown {
                evaluated: Some(false)
            },
            "{source}"
        );
        assert!(!hydrating.attributes[0].emitted, "{source}");
        let fresh = fact(&planned, tag, Mode::Dom);
        assert!(
            matches!(
                fresh.attributes[0].fate,
                Fate::Omitted(Omission::Key | Omission::Xmlns)
            ),
            "{source}"
        );
    }
}

// Round 4: the third review's disagreements, under the reduced confident surface.

#[test]
fn listeners_sharing_a_delegated_event_are_not_claimed() {
    for source in [
        r#"const v = <button onClick={() => mark("first")} onCLick={() => mark("second")}>go</button>;"#,
        r#"const v = <button onDblClick={() => mark("first")} onDblclick={() => mark("second")}>go</button>;"#,
        r#"const v = <button onClick={go}>go</button>;"#,
    ] {
        let planned = plan_of(source);
        for mode in Mode::ALL {
            let effective = fact(&planned, "button", mode);
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| matches!(attribute.fate, Fate::Unknown { .. })),
                "{source} {mode:?}: {:?}",
                fates(&effective)
            );
            assert_eq!(effective.writers_of("click").count(), 0);
        }
    }
}

#[test]
fn a_statically_adopted_element_claims_no_client_emission() {
    let planned = plan_of(
        r#"const v = <section $ServerOnly data-exact="root"><b data-exact="inside">kept</b></section>;"#,
    );
    let facts = facts_for(&planned);
    for tag in ["section", "b"] {
        let node = nodes(&planned.plans, tag)[0];
        assert_eq!(
            facts.emitted(&planned.plans, node, Mode::DomHydratable),
            None,
            "{tag}"
        );
        assert_eq!(
            facts.in_root_tree(&planned.plans, node, Mode::DomHydratable),
            None,
            "{tag}"
        );
        let effective = facts
            .effective(&planned.plans, node, Mode::DomHydratable)
            .unwrap();
        assert!(effective.attributes.iter().all(|a| !a.is_final()), "{tag}");
    }
}

#[test]
fn a_templates_content_claims_neither_rendering_nor_evaluation() {
    let planned = plan_of(
        r#"const v = <template><b title={mark("inner-title")}>{mark("template-txt")}</b></template>;"#,
    );
    let facts = facts_for(&planned);
    let b = nodes(&planned.plans, "b")[0];
    for mode in Mode::ALL {
        assert_ne!(
            facts.in_root_tree(&planned.plans, b, mode),
            Some(true),
            "{mode:?}"
        );
        let effective = facts.effective(&planned.plans, b, mode).unwrap();
        assert_eq!(effective.attributes[0].fate, UNKNOWN, "{mode:?}");
    }
    // Nor does a `<noscript>`'s.
    let planned = plan_of(r#"const v = <div><noscript><b title="t">n</b></noscript></div>;"#);
    let b = nodes(&planned.plans, "b")[0];
    for mode in Mode::ALL {
        assert_ne!(
            facts_for(&planned).in_root_tree(&planned.plans, b, mode),
            Some(true),
            "{mode:?}"
        );
    }
    // Plain element children of a root render on a fresh client (no tree is claimed of the
    // server's markup).
    let planned = plan_of(r#"const v = <div><p>a<b title="t">b</b></p></div>;"#);
    let b = nodes(&planned.plans, "b")[0];
    for mode in WEB {
        assert_eq!(
            facts_for(&planned).in_root_tree(&planned.plans, b, mode),
            (mode == Mode::Dom).then_some(true),
            "{mode:?}"
        );
        // A hydrating client adopts the server's attributes.
        if mode != Mode::DomHydratable {
            assert_eq!(fact(&planned, "b", mode).attributes[0].fate, Fate::Final);
        }
    }
    // Beside an inserted expression: not claimed.
    let planned = plan_of(r#"const v = <div>{get("x")}<b title="t">b</b></div>;"#);
    let b = nodes(&planned.plans, "b")[0];
    for mode in WEB {
        assert_eq!(
            facts_for(&planned).in_root_tree(&planned.plans, b, mode),
            None
        );
    }
}

#[test]
fn a_selects_value_is_not_claimed() {
    // The option's `selected` effect changes the live value after the select's write.
    let planned = plan_of(
        r#"const v = <select value="y"><option value="x" selected={mark(true)}>x</option><option value="y">y</option></select>;"#,
    );
    for mode in Mode::ALL {
        let select = fact(&planned, "select", mode);
        assert!(!select.attributes[0].is_final(), "{mode:?}");
    }
}

#[test]
fn dynamic_values_and_refs_are_outside_the_confident_core() {
    // A value not known at compile time: evaluated, its fate unknown.
    let planned = plan_of(r#"const v = <a href={url()} title="t" />;"#);
    for mode in WEB {
        let effective = fact(&planned, "a", mode);
        assert_eq!(effective.attributes[0].fate, UNKNOWN_EVALUATED, "{mode:?}");
        if mode != Mode::DomHydratable {
            assert_eq!(effective.attributes[1].fate, Fate::Final, "{mode:?}");
        }
    }
    // A client ref runs user code on the element: nothing of it is claimed on the client.
    let planned =
        plan_of(r#"const v = <div title="initial" ref={el => { el.title = "changed"; }} />;"#);
    for mode in [Mode::Dom, Mode::DomHydratable] {
        assert!(!fact(&planned, "div", mode).attributes[0].is_final());
    }
    assert!(fact(&planned, "div", Mode::Ssr).attributes[0].is_final());
    let planned =
        plan_of(r#"const v = <div children="children" ref={el => el.textContent = "ref"} />;"#);
    assert_eq!(
        fact(&planned, "div", Mode::Dom).content.writer,
        ContentWriter::Unknown
    );
}

/// Large inputs stay linear: the facts' work (`solid_kernel::work`, counted, never timed) at n,
/// 2n and 4n.
#[test]
fn render_facts_stay_linear_on_large_inputs() {
    let pairs = |n: usize| {
        let mut source = String::from("const v = <div>");
        for _ in 0..n {
            source.push_str(r#"<p title={<i />} title="x" />"#);
        }
        source.push_str("</div>;");
        plan_of(&source)
    };
    let values = |n: usize| {
        let mut source = String::from("const v = <select");
        for index in 0..n {
            source.push_str(&format!(r#" value="{index}""#));
        }
        source.push_str(" />;");
        plan_of(&source)
    };
    let spellings = |n: usize| {
        let mut source = String::from("const v = <div");
        for index in 0..n {
            source.push_str(&format!(r#" title="{index}" TITLE="{index}""#));
        }
        source.push_str(" />;");
        plan_of(&source)
    };
    // Round 3: a class array's static tokens against its object's keys, and a class object's
    // static classes merged between its toggles (one compaction, not a removal each).
    let class_array = |n: usize| {
        let tokens: Vec<String> = (0..n).map(|index| format!("t{index}")).collect();
        let keys: Vec<String> = (0..n).map(|index| format!("k{index}: get()")).collect();
        plan_of(&format!(
            r#"const v = <div class={{["{}", {{ {} }}]}} />;"#,
            tokens.join(" "),
            keys.join(", ")
        ))
    };
    let class_object = |n: usize| {
        let pairs: Vec<String> = (0..n)
            .map(|index| format!("s{index}: true, d{index}: get()"))
            .collect();
        plan_of(&format!(
            r#"const v = <div class={{{{ {} }}}} />;"#,
            pairs.join(", ")
        ))
    };
    type Case = (&'static str, fn(usize) -> Planned, Mode);
    let cases: [Case; 5] = [
        ("dropped JSX roots", pairs, Mode::Dom),
        ("repeated select value", values, Mode::Ssr),
        ("spellings of one name", spellings, Mode::Dom),
        ("class array tokens and keys", class_array, Mode::Dom),
        ("class object static and toggles", class_object, Mode::Dom),
    ];
    for (name, build, mode) in cases {
        scaling::assert_linear(
            &format!("RenderFacts::new, {name}"),
            2_000,
            build,
            |planned| {
                let facts = RenderFacts::new(&planned.plans, ModeOptions::default());
                assert!(facts.all(&planned.plans, mode).count() > 0);
            },
        );
    }
}

/// Whether `mode` builds the first `tag` element in its root's tree.
fn in_tree(planned: &Planned, tag: &str, mode: Mode) -> Option<bool> {
    let node = nodes(&planned.plans, tag)[0];
    facts_for(planned).in_root_tree(&planned.plans, node, mode)
}

#[test]
fn a_bound_selects_state_decides_an_options_selected_attribute() {
    // The server marks the option from the select's value (`ssrOption`), whatever its own
    // `selected` says, and a hydrating client adopts that markup: only the fresh client omits.
    for source in [
        r#"const v = <select value="x"><option value="x" selected={false}>x</option><option value="y">y</option></select>;"#,
        r#"const v = <select value="y"><option value="x" selected={true}>x</option><option value="y">y</option></select>;"#,
        r#"const v = <select value="x"><option value="x" defaultSelected={false}>x</option></select>;"#,
        r#"const v = <select><option selected={false}>first</option><option>second</option></select>;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable] {
            let option = fact(&planned, "option", mode);
            let selected = option
                .attributes
                .iter()
                .find(|attribute| attribute.name.ends_with("elected"))
                .unwrap();
            assert!(
                matches!(selected.fate, Fate::Unknown { .. }),
                "{source} {mode:?}: {:?}",
                selected.fate
            );
        }
    }
    let planned = plan_of(
        r#"const v = <select value="x"><option value="x" selected={false}>x</option></select>;"#,
    );
    assert_eq!(
        fact(&planned, "option", Mode::Dom).attributes[1].fate,
        Fate::Omitted(Omission::False)
    );
}

#[test]
fn a_client_property_write_is_never_final() {
    // A property setter may sanitize, throw, depend on a sibling or replace the element.
    for (source, tag) in [
        (
            r#"const v = <input type="range" min="10" max="20" prop:value="99" />;"#,
            "input",
        ),
        (
            r#"const v = <input type="file" prop:value="foo.txt" />;"#,
            "input",
        ),
        (
            r#"const v = <input type="checkbox" prop:checked="false" />;"#,
            "input",
        ),
        (
            r#"const v = <select><option prop:selected={true}>a</option><option prop:selected={true}>b</option></select>;"#,
            "option",
        ),
        (
            r#"const v = <div><p prop:outerHTML="<b>new</b>"><i>old</i></p></div>;"#,
            "p",
        ),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Dom, Mode::DomHydratable] {
            let effective = fact(&planned, tag, mode);
            let property = effective
                .attributes
                .iter()
                .find(|attribute| attribute.name.starts_with("prop:"))
                .unwrap();
            assert!(!property.is_final(), "{source} {mode:?}");
        }
    }
    // What replaces the element (or its markup) leaves neither it nor its children built.
    for source in [
        r#"const v = <div><p prop:outerHTML="<b>new</b>"><i>old</i></p></div>;"#,
        r#"const v = <div><p outerHTML="<b>new</b>"><i>old</i></p></div>;"#,
        r#"const v = <div><p prop:outerText="new"><i>old</i></p></div>;"#,
    ] {
        let planned = plan_of(source);
        for mode in WEB {
            for tag in ["p", "i"] {
                assert_ne!(
                    in_tree(&planned, tag, mode),
                    Some(true),
                    "{source} {tag} {mode:?}"
                );
            }
        }
    }
}

#[test]
fn a_child_property_writes_content_only_through_a_content_operation() {
    // `textContent={true}` is a bare template attribute on the fresh client, nothing on the
    // server: no confident writer.
    for source in [
        r#"const v = <div textContent={true} />;"#,
        r#"const v = <div textContent={false} />;"#,
        r#"const v = <div innerHTML={false} />;"#,
        r#"const v = <section innerHTML={null} />;"#,
        r#"const v = <div textContent />;"#,
    ] {
        let planned = plan_of(source);
        let tag = first_tag(source);
        for mode in WEB {
            let effective = fact(&planned, &tag, mode);
            assert!(
                !matches!(effective.content.writer, ContentWriter::Attribute { .. }),
                "{source} {mode:?}: {:?}",
                effective.content.writer
            );
            assert!(!effective.attributes[0].is_final(), "{source} {mode:?}");
        }
    }
    // `innerText` is an HTML element's property only (an SVG element keeps no text).
    for (source, tag) in [
        (r#"const v = <svg><g innerText="tag" /></svg>;"#, "g"),
        (r#"const v = <div innerText="a&b" />;"#, "div"),
    ] {
        let planned = plan_of(source);
        for mode in WEB {
            let effective = fact(&planned, tag, mode);
            assert!(
                !matches!(effective.content.writer, ContentWriter::Attribute { .. }),
                "{source} {mode:?}"
            );
            assert!(!effective.attributes[0].is_final(), "{source} {mode:?}");
        }
    }
    // A string still is.
    let planned = plan_of(r#"const v = <div textContent="text" />;"#);
    for mode in [Mode::Dom, Mode::Ssr, Mode::SsrHydratable] {
        assert!(
            matches!(
                fact(&planned, "div", mode).content.writer,
                ContentWriter::Attribute {
                    key: ContentKey::TextContent,
                    ..
                }
            ),
            "{mode:?}"
        );
    }
}

#[test]
fn a_value_the_parser_changes_is_not_final() {
    for (source, tag) in [
        (r#"const v = <div title={"a\0b"} />;"#, "div"),
        (r#"const v = <div title={"a\rb"} />;"#, "div"),
        (r#"const v = <div title={"a\tb"} />;"#, "div"),
        (r#"const v = <div class={{"x\ty": true}} />;"#, "div"),
        (
            r#"const v = <div class={{"x\ny": true}} title="t" />;"#,
            "div",
        ),
    ] {
        let planned = plan_of(source);
        for mode in WEB {
            let effective = fact(&planned, tag, mode);
            assert!(
                !matches!(
                    effective.attributes[0].fate,
                    Fate::Final | Fate::MergedInto(_)
                ),
                "{source} {mode:?}: {:?}",
                effective.attributes[0].fate
            );
        }
    }
    // A repeated key in a merged static style: one declaration survives in the CSSOM.
    for source in [
        r#"const v = <div style={{"--t": "a", "--t": "b"}} />;"#,
        r#"const v = <div style={{color: "red", "color": "blue"}} />;"#,
        r#"const v = <div style="--t:a" style={{"--t": "b"}} />;"#,
    ] {
        let planned = plan_of(source);
        for mode in WEB {
            let effective = fact(&planned, "div", mode);
            assert!(effective.merged.is_empty(), "{source} {mode:?}");
            for attribute in &effective.attributes {
                assert!(
                    !matches!(attribute.fate, Fate::Final | Fate::MergedInto(_)),
                    "{source} {mode:?}: {:?}",
                    attribute.fate
                );
            }
        }
    }
}

#[test]
fn a_custom_element_on_a_client_claims_nothing_of_its_attributes_or_children() {
    for (source, tag) in [
        (
            r#"const v = <x-rev-changing title="first"><strong>gone</strong></x-rev-changing>;"#,
            "x-rev-changing",
        ),
        (
            r#"const v = <article><x-rev-changing title="first"><strong>gone</strong></x-rev-changing></article>;"#,
            "x-rev-changing",
        ),
        (
            r#"const v = <button is="x-button" title="first"><strong>gone</strong></button>;"#,
            "button",
        ),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Dom, Mode::DomHydratable] {
            let effective = fact(&planned, tag, mode);
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| matches!(attribute.fate, Fate::Unknown { .. })),
                "{source} {mode:?}"
            );
            assert_eq!(effective.content.writer, ContentWriter::Unknown);
            assert_ne!(
                in_tree(&planned, "strong", mode),
                Some(true),
                "{source} {mode:?}"
            );
        }
    }
}

#[test]
fn children_the_parser_does_not_keep_as_elements_are_not_claimed() {
    for (source, tag) in [
        (r#"const v = <style><b>text in CSS</b></style>;"#, "b"),
        (r#"const v = <div><title><b>t</b></title></div>;"#, "b"),
        (
            r#"const v = <div><textarea><b>t</b></textarea></div>;"#,
            "b",
        ),
        (
            r#"const v = <select><option>plain <b>repaired</b></option></select>;"#,
            "b",
        ),
        (
            r#"const v = <select><div><option>x</option></div></select>;"#,
            "div",
        ),
        (
            r#"const v = <select><div><option>x</option></div></select>;"#,
            "option",
        ),
    ] {
        let planned = plan_of(source);
        for mode in WEB {
            assert_ne!(
                in_tree(&planned, tag, mode),
                Some(true),
                "{source} {mode:?}"
            );
        }
    }
    // Options and groups of a select are kept.
    let planned =
        plan_of(r#"const v = <select><optgroup label="g"><option>a</option></optgroup></select>;"#);
    for mode in [Mode::Dom, Mode::Ssr] {
        let kept = (mode == Mode::Dom).then_some(true);
        assert_eq!(in_tree(&planned, "option", mode), kept, "{mode:?}");
        assert_eq!(in_tree(&planned, "optgroup", mode), kept, "{mode:?}");
    }
    let planned = plan_of(r#"const v = <style><b>text in CSS</b></style>;"#);
    for mode in WEB {
        assert_ne!(
            fact(&planned, "style", mode).content.writer,
            ContentWriter::Children,
            "{mode:?}"
        );
    }
}

#[test]
fn an_element_the_mode_does_not_emit_claims_nothing_evaluated() {
    for (source, modes) in [
        (
            r#"const v = <div onClick={() => <option value={<b>v</b>} />} />;"#,
            &[Mode::Ssr, Mode::SsrHydratable][..],
        ),
        (
            r#"const v = <noscript><option value={<b/>}>x</option></noscript>;"#,
            &[Mode::Dom, Mode::DomHydratable][..],
        ),
    ] {
        let planned = plan_of(source);
        let facts = facts_for(&planned);
        let option = nodes(&planned.plans, "option")[0];
        for &mode in modes {
            assert_eq!(
                facts.emitted(&planned.plans, option, mode),
                Some(false),
                "{source} {mode:?}"
            );
            let effective = facts.effective(&planned.plans, option, mode).unwrap();
            for attribute in &effective.attributes {
                assert_ne!(attribute.evaluated(), Some(true), "{source} {mode:?}");
                assert!(!attribute.emitted, "{source} {mode:?}");
            }
            assert_eq!(effective.content.writer, ContentWriter::Unknown);
        }
    }
    // Nor does a template's inert content, static or not.
    let planned =
        plan_of(r#"const v = <template><strong title="fixed">{mark("boom")}</strong></template>;"#);
    for mode in WEB {
        let strong = fact(&planned, "strong", mode);
        assert_eq!(strong.attributes[0].fate, UNKNOWN, "{mode:?}");
        assert_eq!(strong.content.writer, ContentWriter::Unknown, "{mode:?}");
    }
}

#[test]
fn user_code_at_mount_anywhere_in_a_root_unclaims_the_roots_facts() {
    // A ref or a custom element's callbacks reach any element of the tree (`parentNode`,
    // `previousSibling`) when the root mounts: the custom element is defined elsewhere.
    for source in [
        r#"const v = <article title="first"><x-rev5-clear /><b>kept</b></article>;"#,
        r#"const v = <article title="first"><i ref={el => el.parentNode.remove()} /><b>kept</b></article>;"#,
        r#"const v = <article title="first"><i><s ref={el => el.remove()} /></i><b>kept</b></article>;"#,
        r#"const v = <article title="first">{<i ref={el => el.parentNode.remove()} />}<b>kept</b></article>;"#,
        // In another root of the module: a same-module component or a top-level root may be
        // mounted into the tree (a hydrating client's ref sees the adopted ancestors).
        r#"const C = () => <i ref={el => el.parentNode.remove()} />; const v = <article title="first"><div><C /></div><b>kept</b></article>;"#,
        r#"const X = () => <i ref={el => el.parentNode.remove()} />; const v = <article title="first"><div>{X()}</div><b>kept</b></article>;"#,
        r#"const C = () => <x-rev6-rm />; const v = <article title="first"><div><C /></div><b>kept</b></article>;"#,
        r#"const v = <article title="first"><div /><b>kept</b></article>; const w = <i ref={el => el} />;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Dom, Mode::DomHydratable] {
            let article = fact(&planned, "article", mode);
            assert!(
                matches!(article.attributes[0].fate, Fate::Unknown { .. }),
                "{source} {mode:?}"
            );
            assert_eq!(article.content.writer, ContentWriter::Unknown, "{source}");
            assert_ne!(
                in_tree(&planned, "b", mode),
                Some(true),
                "{source} {mode:?}"
            );
        }
        // The server runs no ref; a custom element's callbacks run when the browser parses
        // the server's markup.
        let ssr = fact(&planned, "article", Mode::Ssr).attributes[0].fate;
        if source.contains("<x-") {
            assert!(matches!(ssr, Fate::Unknown { .. }), "{source}");
        } else {
            assert_eq!(ssr, Fate::Final, "{source}");
        }
        // (No tree is claimed of the server's markup.)
        assert_eq!(in_tree(&planned, "b", Mode::Ssr), None, "{source}");
    }
}

#[test]
fn tree_changes_unclaim_the_roots_tree() {
    // (source, the modes whose tree claims are unknown)
    for (source, modes) in [
        // A client property other than the content writer's.
        (
            r##"const v = <div><a href="#x" prop:text="new"><b>old</b></a></div>;"##,
            &[Mode::Dom, Mode::DomHydratable][..],
        ),
        (
            r#"const v = <div><select prop:length={0}><option>a</option></select><b>x</b></div>;"#,
            &[Mode::Dom, Mode::DomHydratable],
        ),
        // Raw server HTML.
        (
            r#"const v = <div><p innerHTML="<div>block</div>" /><b>x</b></div>;"#,
            &[Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable],
        ),
        (
            r#"const v = <div><style>{get("</style>")}</style><b>x</b></div>;"#,
            &[Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable],
        ),
        // Markup a server inserts into an HTML element, which the parser may rearrange (a block
        // closes the `p`).
        (
            r#"const v = <div><p><span>{<i>blk</i>}</span><b>x</b></p></div>;"#,
            &[Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable],
        ),
        (
            r#"const v = <div><p><span><Pass><i>blk</i></Pass></span><b>x</b></p></div>;"#,
            &[Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable],
        ),
        (
            r#"const v = <div><p><span children={<i>blk</i>} /><b>x</b></p></div>;"#,
            &[Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable],
        ),
        // A foreign-content breakout.
        (
            r#"const v = <div><svg><font color="red">x</font></svg><b>x</b></div>;"#,
            &[
                Mode::Dom,
                Mode::DomHydratable,
                Mode::Ssr,
                Mode::SsrHydratable,
            ],
        ),
    ] {
        let planned = plan_of(source);
        for mode in [
            Mode::Dom,
            Mode::DomHydratable,
            Mode::Ssr,
            Mode::SsrHydratable,
        ] {
            let claimed = in_tree(&planned, "b", mode);
            // No tree is claimed of the server's markup (where it is written decides it).
            if modes.contains(&mode) || mode != Mode::Dom {
                assert_eq!(claimed, None, "{source} {mode:?}");
                assert_eq!(
                    fact(&planned, "div", mode).content.writer,
                    ContentWriter::Unknown,
                    "{source} {mode:?}"
                );
            } else {
                assert_eq!(claimed, Some(true), "{source} {mode:?}");
            }
        }
    }
}

#[test]
fn normalized_and_escaped_values_are_not_final() {
    for (source, mode) in [
        ("const v = <div class=\"a\u{a0}b\" />;", Mode::Dom),
        (r#"const v = <div class="  a   b  " />;"#, Mode::Ssr),
        (r#"const v = <div style="--x:'a   b'" />;"#, Mode::Ssr),
    ] {
        let planned = plan_of(source);
        let effective = fact(&planned, "div", mode);
        assert!(
            matches!(effective.attributes[0].fate, Fate::Unknown { .. }),
            "{source} {mode:?}"
        );
    }
    let planned = plan_of(r#"const v = <div style={{ "--y": "'a   b'" }} />;"#);
    assert!(fact(&planned, "div", Mode::Dom).merged.is_empty());
    // The server escapes text in a raw-text element other than `script`/`style`.
    for tag in ["xmp", "iframe", "noembed", "noframes"] {
        let planned = plan_of(&format!(
            r#"const v = <div><{tag} textContent="a<b" /></div>;"#
        ));
        for mode in [Mode::Ssr, Mode::SsrHydratable] {
            assert_eq!(
                fact(&planned, tag, mode).content.writer,
                ContentWriter::Unknown,
                "{tag} {mode:?}"
            );
        }
    }
    // A hydratable server writes `value || " "`: a space for falsy content.
    for value in [r#""""#, "0", "-0", "0.0", "NaN"] {
        let planned = plan_of(&format!("const v = <div textContent={{{value}}} />;"));
        assert_eq!(
            fact(&planned, "div", Mode::SsrHydratable).content.writer,
            ContentWriter::Unknown,
            "{value}"
        );
    }
    for value in [r#""0""#, "1", "-1"] {
        let planned = plan_of(&format!("const v = <div textContent={{{value}}} />;"));
        assert!(
            matches!(
                fact(&planned, "div", Mode::SsrHydratable).content.writer,
                ContentWriter::Attribute { .. }
            ),
            "{value}"
        );
    }
}

#[test]
fn the_servers_markup_claims_no_tree() {
    const MARKUP: [Mode; 3] = [Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable];
    // An inserted root's markup is reparsed where it is written (a block closes a `p` around
    // it): neither its children nor its content writer are claimed, even with no caller in the
    // module.
    for source in [
        r#"const C = () => <span title="t"><div>x</div><b>y</b></span>; const v = <section><p><C /></p></section>;"#,
        r#"const el = <span title="t"><div>x</div><b>y</b></span>; const v = <section><p>{el}</p></section>;"#,
        r#"export const C = () => <span title="t"><div>x</div><b>y</b></span>;"#,
    ] {
        let planned = plan_of(source);
        for mode in MARKUP {
            let span = fact(&planned, "span", mode);
            assert_eq!(
                span.content.writer,
                ContentWriter::Unknown,
                "{source} {mode:?}"
            );
            assert_eq!(in_tree(&planned, "div", mode), None, "{source} {mode:?}");
            assert_eq!(in_tree(&planned, "b", mode), None, "{source} {mode:?}");
            // What its attributes leave holds.
            if mode != Mode::DomHydratable {
                assert_eq!(span.attributes[0].fate, Fate::Final, "{source} {mode:?}");
            }
        }
        assert_eq!(in_tree(&planned, "b", Mode::Dom), Some(true), "{source}");
        assert_eq!(
            fact(&planned, "span", Mode::Dom).content.writer,
            ContentWriter::Children
        );
    }
    // Raw server HTML or a `<script>` in another family of the module: nothing the module's
    // elements leave is claimed (a formatting element is reconstructed in a later family, a
    // script runs at parse).
    for source in [
        r#"const H = () => <div innerHTML="<a href='#'>" />; const A = () => <article title="t"><b>kept</b></article>;"#,
        r#"const H = () => <script>{"document.querySelectorAll('b').forEach(e => e.remove())"}</script>; const A = () => <article title="t"><b>kept</b></article>;"#,
        r#"const H = () => <span textContent={get(<i>x</i>)} />; const A = () => <article title="t"><b>kept</b></article>;"#,
        r#"const H = () => <span innerText={live()} />; const A = () => <article title="t"><b>kept</b></article>;"#,
        r#"const H = () => <plaintext />; const A = () => <article title="t"><b>kept</b></article>;"#,
    ] {
        let planned = plan_of(source);
        for mode in MARKUP {
            let article = fact(&planned, "article", mode);
            assert!(
                matches!(article.attributes[0].fate, Fate::Unknown { .. }),
                "{source} {mode:?}"
            );
            assert_eq!(in_tree(&planned, "b", mode), None, "{source} {mode:?}");
        }
        assert_eq!(
            fact(&planned, "article", Mode::Dom).attributes[0].fate,
            Fate::Final,
            "{source}"
        );
    }
    // Text the server escapes is not raw: a raw-text element's own text other than a
    // script's or style's, a `textContent` known at compile time.
    for source in [
        r#"const H = () => <title>T</title>; const A = () => <article title="t"><b>kept</b></article>;"#,
        r#"const H = () => <textarea>{get("</textarea><b>")}</textarea>; const A = () => <article title="t"><b>kept</b></article>;"#,
        r#"const H = () => <span textContent="<i>x</i>" />; const A = () => <article title="t"><b>kept</b></article>;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable] {
            assert_eq!(
                fact(&planned, "article", mode).attributes[0].fate,
                Fate::Final,
                "{source} {mode:?}"
            );
        }
    }
    // A server content operation is claimed only for a string or a number known at compile
    // time; of JSX or a runtime value it writes markup.
    for (source, known) in [
        (r#"const v = <div textContent="x" />;"#, true),
        (r#"const v = <div textContent={1} />;"#, true),
        (r#"const v = <div textContent={get(<b>x</b>)} />;"#, false),
        (r#"const v = <div textContent={<b>x</b>} />;"#, false),
        (r#"const v = <div textContent={live()} />;"#, false),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable] {
            let writer = fact(&planned, "div", mode).content.writer;
            assert_eq!(
                matches!(
                    writer,
                    ContentWriter::Attribute {
                        key: ContentKey::TextContent,
                        ..
                    }
                ),
                known,
                "{source} {mode:?}"
            );
        }
    }
    // JSX in an attribute value, which SSR writes raw inside the quotes: nothing the family's
    // elements leave is claimed; another family's is.
    for source in [
        r#"const v = <div title={<b class="c">x</b>} data-k="v"><i>y</i></div>; const w = <p data-k="w" />;"#,
        r#"const v = <div><input value={<b class="c">x</b>} data-k="v" /><i data-k="v">y</i></div>; const w = <p data-k="w" />;"#,
        r#"const v = <div data-k="v"><i title={get(<b class="c">x</b>)} /></div>; const w = <p data-k="w" />;"#,
    ] {
        let planned = plan_of(source);
        let family = |mode| {
            ["div", "input", "i"]
                .into_iter()
                .filter(|tag| !nodes(&planned.plans, tag).is_empty())
                .flat_map(|tag| fact(&planned, tag, mode).attributes.clone())
                .collect::<Vec<_>>()
        };
        for mode in [Mode::Ssr, Mode::SsrHydratable] {
            assert!(
                family(mode)
                    .iter()
                    .all(|attribute| matches!(attribute.fate, Fate::Unknown { .. })),
                "{source} {mode:?}"
            );
            assert_eq!(
                fact(&planned, "p", mode).attributes[0].fate,
                Fate::Final,
                "{source} {mode:?}"
            );
        }
        assert!(
            family(Mode::Dom)
                .iter()
                .any(|attribute| attribute.fate == Fate::Final),
            "{source}"
        );
    }
}

/// The fate of the attribute written as `name`.
fn fate_of(effective: &Effective, name: &str) -> Fate {
    effective
        .attributes
        .iter()
        .find(|attribute| attribute.name == name)
        .unwrap_or_else(|| panic!("no attribute {name}"))
        .fate
}

fn unknown_fate(fate: &Fate) -> bool {
    matches!(fate, Fate::Unknown { .. })
}

#[test]
fn a_server_script_of_any_kind_makes_the_module_raw() {
    // A parser-inserted `<script src>` runs at parse too, a module script before the
    // hydration entry when it comes first, whatever its spelling.
    for source in [
        r#"const v = <article title="t"><b>x</b><script src="data:text/javascript,0"></script></article>;"#,
        r#"const v = <main><script src="/app.js" /><article title="t">x</article></main>;"#,
        r#"const v = <main><article title="t">x</article><script type="module" src="/app.js" /></main>;"#,
        r#"const S = () => <script async src={get("/a.js")} />; const v = <article title="t">x</article>;"#,
        r#"const S = () => <svg><script href="/a.js" /></svg>; const v = <article title="t">x</article>;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable, Mode::DomHydratable] {
            assert!(
                unknown_fate(&fate_of(&fact(&planned, "article", mode), "title")),
                "{source} {mode:?}"
            );
        }
        // Scripts a fresh client builds never run.
        assert_eq!(
            fate_of(&fact(&planned, "article", Mode::Dom), "title"),
            Fate::Final,
            "{source}"
        );
    }
}

#[test]
fn a_custom_element_in_the_servers_markup_unclaims_the_module() {
    // Its definition's callbacks run when the browser parses the server's markup, and reach
    // any element.
    for (source, tag) in [
        (
            r#"const v = <x-rev8 title="t"><b>x</b></x-rev8>;"#,
            "x-rev8",
        ),
        (
            r#"const v = <div><button is="x-rev8-btn" title="t">b</button></div>;"#,
            "button",
        ),
        (
            r#"const v = <main><x-rev8 /><article title="t"><b>x</b></article></main>;"#,
            "article",
        ),
        (
            r#"const C = () => <x-rev8 />; const v = <article title="t"><b>x</b></article>;"#,
            "article",
        ),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable, Mode::DomHydratable] {
            assert!(
                unknown_fate(&fate_of(&fact(&planned, tag, mode), "title")),
                "{source} {mode:?}"
            );
        }
    }
    // The names the HTML standard reserves are SVG's and MathML's own elements.
    let planned = plan_of(
        r#"const v = <math><semantics><mi>x</mi><annotation-xml encoding="application/xhtml+xml"><b>y</b></annotation-xml></semantics></math>;"#,
    );
    for mode in [Mode::Ssr, Mode::SsrHydratable] {
        assert_eq!(
            fate_of(&fact(&planned, "annotation-xml", mode), "encoding"),
            Fate::Final,
            "{mode:?}"
        );
    }
}

#[test]
fn attributes_the_browser_rewrites_on_insertion_are_never_final() {
    const ALL: [Mode; 4] = [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ];
    // A named `details`' `open`: the exclusive accordion closes it when another open
    // `details` of the group is in the document.
    for source in [
        r#"const v = <div><details name="g" open><summary>a</summary></details><details name="g" open><summary>b</summary></details></div>;"#,
        r#"const v = <details name="g" open><summary>a</summary></details>;"#,
        r#"const v = <details open name={get("g")}><summary>a</summary></details>;"#,
        r#"const v = <details open={true} NAME="g"><summary>a</summary></details>;"#,
    ] {
        let planned = plan_of(source);
        for mode in ALL {
            let details = fact(&planned, "details", mode);
            let open = details
                .attributes
                .iter()
                .find(|attribute| attribute.name == "open")
                .expect("open");
            assert!(unknown_fate(&open.fate), "{source} {mode:?}");
        }
    }
    // With no name, or an empty one, there is no group.
    for source in [
        r#"const v = <details open><summary>a</summary></details>;"#,
        r#"const v = <details name="" open><summary>a</summary></details>;"#,
        r#"const v = <details name={false} open><summary>a</summary></details>;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Dom, Mode::Ssr] {
            assert_eq!(
                fate_of(&fact(&planned, "details", mode), "open"),
                Fate::Final,
                "{source} {mode:?}"
            );
        }
    }
    // `nonce` on any element: hidden (set to "") once connected under a header-delivered CSP.
    for (source, tag) in [
        (r#"const v = <div nonce="abc"><b>x</b></div>;"#, "div"),
        (r#"const v = <div><script nonce="abc" /></div>;"#, "script"),
        (r#"const v = <style nonce="abc" />;"#, "style"),
        (r#"const v = <svg nonce="abc"><g /></svg>;"#, "svg"),
        (
            r#"const v = <link rel="stylesheet" href="/a.css" nonce="abc" />;"#,
            "link",
        ),
        (r#"const v = <div nonce={"ab" + "c"} />;"#, "div"),
        (r#"const v = <div NONCE="abc" />;"#, "div"),
    ] {
        let planned = plan_of(source);
        for mode in ALL {
            let effective = fact(&planned, tag, mode);
            assert!(
                effective
                    .attributes
                    .iter()
                    .filter(|attribute| attribute.name.eq_ignore_ascii_case("nonce"))
                    .all(|attribute| unknown_fate(&attribute.fate)),
                "{source} {mode:?}"
            );
        }
    }
}

#[test]
fn the_servers_own_attributes_share_a_sink_in_every_spelling() {
    // The hydratable server writes `_hk` first; the parser keeps the first of two spellings.
    let planned = plan_of(r#"const v = <div _HK="mine" />;"#);
    for mode in [Mode::SsrHydratable, Mode::DomHydratable] {
        assert!(
            unknown_fate(&fate_of(&fact(&planned, "div", mode), "_HK")),
            "{mode:?}"
        );
    }
    // The server writes `$key` as `_key`: an omitted `_key` in any spelling beside it is not
    // absent, nor on the element a hydrating client adopts.
    for (source, name) in [
        (r#"const v = <div $key="k" _KEY={false} />;"#, "_KEY"),
        (r#"const v = <div _key={false} $key="k" />;"#, "_key"),
        (r#"const v = <div $key={get("k")} _Key={false} />;"#, "_Key"),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable, Mode::DomHydratable] {
            assert!(
                unknown_fate(&fate_of(&fact(&planned, "div", mode), name)),
                "{source} {mode:?}"
            );
        }
    }
}

#[test]
fn a_document_shells_attributes_are_unknown_in_the_servers_markup() {
    // The parser merges a `<body>`'s or `<html>`'s attributes into the page's own shell,
    // keeping those it already has.
    for (source, tag) in [
        (
            r#"const B = () => <body class="x" data-k="v"><main /></body>; const v = <div><B /></div>;"#,
            "body",
        ),
        (
            r#"const v = <html lang="en"><head /><body class="x"><main /></body></html>;"#,
            "html",
        ),
        (
            r#"const v = <html lang="en"><head /><body class="x"><main /></body></html>;"#,
            "body",
        ),
        (
            r#"const v = <html><head title="h" /><body /></html>;"#,
            "head",
        ),
        (r#"const v = <body class={false}><main /></body>;"#, "body"),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable, Mode::DomHydratable] {
            let effective = fact(&planned, tag, mode);
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| unknown_fate(&attribute.fate)),
                "{source} {tag} {mode:?}"
            );
        }
    }
}

#[test]
fn a_native_spread_or_a_dynamic_makes_the_servers_module_raw() {
    // A spread's keys are not known: it may hold an `innerHTML` (written raw), an `is` (a
    // customized built-in, upgraded at parse) or a `<style>`'s `children` (written raw), as may
    // `Dynamic`'s or a component's props of those names.
    for (source, tag) in [
        (
            r#"const v = <main><div {...{ innerHTML: "<section title='" }} /><section title="t" data-q="'">x</section></main>;"#,
            "section",
        ),
        (
            r#"const v = <main><button {...{ is: "x-rev8-btn" }}>b</button><article title="t"><b>x</b></article></main>;"#,
            "article",
        ),
        (
            r#"const Btn = (props) => <button {...props} />; const v = <main><Btn is="x-rev8-btn">b</Btn><article title="t"><b>x</b></article></main>;"#,
            "article",
        ),
        (
            r#"const Html = (props) => <div {...props} />; const v = <main><Html innerHTML={get("<section title='")} /><section title="t" data-q="'">x</section></main>;"#,
            "section",
        ),
        (
            r#"const Html = (props) => <div {...props} />; const v = <main><article title="t"><b>x</b></article><Html innerHTML={get("<script>x</script>")} /></main>;"#,
            "article",
        ),
        (
            r#"const v = <main><article title="t"><b>x</b></article><div {...get({ innerHTML: "<script>x</script>" })} /></main>;"#,
            "article",
        ),
        (
            r#"const v = <main><style {...{ children: "</style><section title='" }} /><section title="t">x</section></main>;"#,
            "section",
        ),
        (
            r#"import { Dynamic } from "@solidjs/web"; const v = <main><Dynamic component="div" innerHTML={"<section title='"} /><section title="t" data-q="'">x</section></main>;"#,
            "section",
        ),
        (
            r#"import { Dynamic } from "@solidjs/web"; const v = <main><Dynamic component="div" {...rest} /><section title="t">x</section></main>;"#,
            "section",
        ),
        (
            r#"import { Dynamic as D } from "@solidjs/web"; const v = <main><D component="div" INNERHTML={get("<b")} /><section title="t">x</section></main>;"#,
            "section",
        ),
        (
            r#"const v = <main><Ui.Dynamic component={tag} /><section title="t">x</section></main>;"#,
            "section",
        ),
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable, Mode::DomHydratable] {
            let effective = fact(&planned, tag, mode);
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| unknown_fate(&attribute.fate)),
                "{source} {mode:?}"
            );
            let without = RenderFacts::without_options(&planned.plans, None);
            let node = nodes(&planned.plans, tag)[0];
            let effective = without.effective(&planned.plans, node, mode).unwrap();
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| unknown_fate(&attribute.fate)),
                "without options: {source} {mode:?}"
            );
        }
    }
    // A component's other props, and a spread on one, are its own module's (or library's).
    for source in [
        r#"const v = <main><Card {...rest} title="c" /><section title="t">x</section></main>;"#,
        r#"const v = <main><Card component="div" /><section title="t">x</section></main>;"#,
    ] {
        let planned = plan_of(source);
        for mode in [Mode::Ssr, Mode::SsrHydratable] {
            assert_eq!(
                fate_of(&fact(&planned, "section", mode), "title"),
                Fate::Final,
                "{source} {mode:?}"
            );
        }
    }
}

#[test]
fn the_platform_fills_selectedcontent() {
    // A customizable select's `<selectedcontent>` takes a clone of the selected option's
    // content when inserted (Chrome since 135), whatever its own content was.
    const ALL: [Mode; 4] = [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ];
    for source in [
        r#"const v = <div><select><button><selectedcontent /></button><option>a</option></select></div>;"#,
        r#"const v = <div><select><button><selectedcontent><b>p</b></selectedcontent></button><option>a</option></select></div>;"#,
        r#"const v = <div><select><button><selectedcontent textContent="p" /></button><option>a</option></select></div>;"#,
        r#"const v = <div><select><button><selectedcontent /></button><option value="a"><span title="t">A</span></option></select></div>;"#,
        r#"const v = <div><select><button><selectedcontent innerHTML="<i>p</i>" /></button><option>a</option></select></div>;"#,
    ] {
        let planned = plan_of(source);
        for mode in ALL {
            let effective = fact(&planned, "selectedcontent", mode);
            assert_eq!(
                effective.content.writer,
                ContentWriter::Unknown,
                "{source} {mode:?}"
            );
            assert!(
                effective
                    .attributes
                    .iter()
                    .all(|attribute| unknown_fate(&attribute.fate)),
                "{source} {mode:?}"
            );
            if source.contains("<b>") {
                assert_eq!(in_tree(&planned, "b", mode), None, "{source} {mode:?}");
            }
        }
    }
}

/// `built_as_written` is `in_root_tree` without its premise on user code at mount (#85 item 4):
/// a `ref`, a spread or a custom element elsewhere in the module no longer unanswers the tree;
/// what the parser drops and what an ancestor's content writer may replace still does.
#[test]
fn built_as_written_lifts_only_code_at_mount() {
    let answers = |source: &str| {
        let planned = plan_of(source);
        let b = nodes(&planned.plans, "b")[0];
        let facts = facts_for(&planned);
        WEB.map(|mode| {
            (
                facts.in_root_tree(&planned.plans, b, mode),
                facts.built_as_written(&planned.plans, b, mode),
            )
        })
    };
    // `in_root_tree` unanswered in every mode; `built_as_written` `answer` on a fresh client.
    let fresh = |answer: Option<bool>| {
        WEB.map(|mode| (None, if mode == Mode::Dom { answer } else { None }))
    };
    // Code at mount elsewhere: only `built_as_written` answers, on a fresh client.
    for source in [
        r#"const v = <div><i ref={r} /><b /></div>;"#,
        r#"const v = <div><b /><i ref={r} /></div>;"#,
        r#"const v = <div><my-el /><b /></div>;"#,
        r#"const v = <div><i is="my-i" /><b /></div>;"#,
        r#"const v = <div><i {...p} /><b /></div>;"#,
        r#"const v = <><div><b /></div><Box ref={r} /><i ref={r} /></>;"#,
    ] {
        assert_eq!(answers(source), fresh(Some(true)), "{source}");
    }
    // Without such code the two agree.
    let plain = answers(r#"const v = <div><i /><b /></div>;"#);
    for (mode, (rendered, built)) in WEB.into_iter().zip(plain) {
        assert_eq!(rendered, built, "{mode:?}");
        assert_eq!(built, (mode == Mode::Dom).then_some(true), "{mode:?}");
    }
    // Still unanswered: an ancestor's `ref` or spread (a writer of its content), the
    // element's own spread, the parser's drops, an ancestor's `innerHTML`, a client property
    // that may replace children, HTML in foreign content.
    for source in [
        r#"const v = <div ref={r}><b /></div>;"#,
        r#"const v = <div {...p}><b /></div>;"#,
        r#"const v = <div><i ref={r} /><b {...p} /></div>;"#,
        r#"const v = <div><i ref={r} /><select><option><b /></option></select></div>;"#,
        r#"const v = <div><i ref={r} /><template><b /></template></div>;"#,
        r#"const v = <div><i ref={r} /><p innerHTML={h}><b /></p></div>;"#,
        r#"const v = <div><select prop:length={0} /><b /></div>;"#,
        r#"const v = <svg><div><i ref={r} /><b /></div></svg>;"#,
    ] {
        assert_eq!(answers(source), fresh(None), "{source}");
    }
    // What the mode never builds is never built (a `<noscript>`'s children on a client).
    let noscript = answers(r#"const v = <div><i ref={r} /><noscript><b /></noscript></div>;"#);
    for (mode, (rendered, built)) in WEB.into_iter().zip(noscript) {
        assert_eq!(rendered, built, "{mode:?}");
    }
}

/// Recall round: `built_where_placed` is `built_as_written` read from the element's own
/// template, wherever it is placed: a component's JSX child or prop (imported or not), a nested
/// root (a conditional's branch). What the template's own tree decides still decides it, and
/// the client alone answers.
#[test]
fn built_where_placed_reads_a_component_s_children_from_their_own_root() {
    let answers = |source: &str| {
        let planned = plan_of(source);
        let b = nodes(&planned.plans, "b")[0];
        let facts = facts_for(&planned);
        WEB.map(|mode| {
            (
                facts.built_as_written(&planned.plans, b, mode),
                facts.built_where_placed(&planned.plans, b, mode),
            )
        })
    };
    let fresh = |built: Option<bool>, placed: Option<bool>| {
        WEB.map(|mode| {
            if mode == Mode::Dom {
                (built, placed)
            } else {
                (None, None)
            }
        })
    };
    for source in [
        r#"const v = <Card><b /></Card>;"#,
        r#"const v = <Card header={<b />} />;"#,
        r#"const v = <Card><div><b /></div></Card>;"#,
        r#"const v = <div><Card><b /></Card></div>;"#,
        r#"const v = <div>{c() && <b />}</div>;"#,
    ] {
        assert_eq!(answers(source), fresh(None, Some(true)), "{source}");
    }
    // A top-level root: the two agree.
    assert_eq!(
        answers(r#"const v = <div><b /></div>;"#),
        fresh(Some(true), Some(true))
    );
    // Still unanswered within the template: the parser's drops, an ancestor's content writer,
    // a spread, HTML in foreign content.
    for source in [
        r#"const v = <Card><select><option><b /></option></select></Card>;"#,
        r#"const v = <Card><template><b /></template></Card>;"#,
        r#"const v = <Card><p innerHTML={h}><b /></p></Card>;"#,
        r#"const v = <Card><div {...p}><b /></div></Card>;"#,
        r#"const v = <Card><div ref={r}><b /></div></Card>;"#,
        r#"const v = <Card><svg><div><b /></div></svg></Card>;"#,
    ] {
        let placed = answers(source).map(|(_, placed)| placed);
        assert!(
            placed.iter().all(|placed| *placed != Some(true)),
            "{source}: {placed:?}"
        );
    }
}

/// Review 3 of lane B, B4: the content writer keeps its local order, but the mounted tree
/// takes it as harmless only where it creates no element. Markup may create a custom element
/// whose `connectedCallback` removes a sibling at mount (an SVG `textarea` has no RCDATA; an
/// HTML `div` parses the markup alike). Both builds print the sibling absent after mount.
#[test]
fn a_content_writer_with_markup_proves_no_sibling_mounted_review3_b4() {
    for (source, host, key) in [
        (
            r#"const root = <svg><textarea innerHTML="<foreignObject><prune-sibling></prune-sibling></foreignObject>">old</textarea><g id="keep" /></svg>;"#,
            "textarea",
            ContentKey::InnerHtml,
        ),
        (
            r#"const root = <section><div innerHTML="<prune-sibling></prune-sibling>"><b>old</b></div><g id="keep" /></section>;"#,
            "div",
            ContentKey::InnerHtml,
        ),
        (
            r#"const root = <section><div innerHTML="<b onclick=x>y</b><iframe onload=f()>"><b>old</b></div><g id="keep" /></section>;"#,
            "div",
            ContentKey::InnerHtml,
        ),
    ] {
        let planned = plan_of(source);
        // The writer still orders the element's own content.
        assert!(
            matches!(
                fact(&planned, host, Mode::Dom).content.writer,
                ContentWriter::Attribute { key: k, .. } if k == key
            ),
            "{source}"
        );
        let g = nodes(&planned.plans, "g")[0];
        assert_ne!(
            facts_for(&planned).in_root_tree(&planned.plans, g, Mode::Dom),
            Some(true),
            "{source}"
        );
    }
    // Text alone creates no element: the sibling stays proven.
    for source in [
        r#"const root = <section><div innerHTML="plain text"><b>old</b></div><i id="keep" /></section>;"#,
        r#"const root = <section><div textContent="<b>x</b>" /><i id="keep" /></section>;"#,
        r#"const root = <section><div innerHTML="<b>x</b><br/></P>"><b>old</b></div><i id="keep" /></section>;"#,
    ] {
        let planned = plan_of(source);
        let i = nodes(&planned.plans, "i")[0];
        assert_eq!(
            facts_for(&planned).in_root_tree(&planned.plans, i, Mode::Dom),
            Some(true),
            "{source}"
        );
    }
}

/// Review 4 of lane B: markup that may run user code at mount reaches every family of the
/// module, as a `ref` does (`built_as_written`: "anywhere in the module"); the custom element
/// it may create runs `connectedCallback`, which may remove an element of another root.
#[test]
fn markup_code_reaches_every_family_review4() {
    let source = r#"const a = <div innerHTML="<prune-other></prune-other>"><b>old</b></div>;
const b = <section><i id="keep" /></section>;"#;
    let planned = plan_of(source);
    let i = nodes(&planned.plans, "i")[0];
    assert_ne!(
        facts_for(&planned).in_root_tree(&planned.plans, i, Mode::Dom),
        Some(true)
    );
    let source = r#"const a = <div innerHTML="plain text"><b>old</b></div>;
const b = <section><i id="keep" /></section>;"#;
    let planned = plan_of(source);
    let i = nodes(&planned.plans, "i")[0];
    assert_eq!(
        facts_for(&planned).in_root_tree(&planned.plans, i, Mode::Dom),
        Some(true)
    );
}

/// Review 3 of lane B, B5: a `<div>` start tag inside a `span` inside a `p` closes the `p`,
/// and the `div` leaves the `span` (`validate: false`, both builds print
/// `<div><p><span>x</span></p><div>y</div></div>`): its children are not overwritten. A
/// button-scope boundary between hides the `p`.
#[test]
fn an_open_p_around_the_host_moves_its_block_children_out_review3_b5() {
    for source in [
        r#"const root = <div><p><span innerHTML="x"><div>y</div></span></p></div>;"#,
        r#"const root = <p><em><span innerHTML="x"><p>y</p></span></em></p>;"#,
    ] {
        let planned = plan_of(source);
        assert_eq!(
            fact(&planned, "span", Mode::Dom).content.writer,
            ContentWriter::Unknown,
            "{source}"
        );
    }
    for source in [
        r#"const root = <div><span innerHTML="x"><div>y</div></span></div>;"#,
        r#"const root = <p><button><span innerHTML="x"><div>y</div></span></button></p>;"#,
    ] {
        let planned = plan_of(source);
        assert!(
            matches!(
                fact(&planned, "span", Mode::Dom).content.writer,
                ContentWriter::Attribute {
                    key: ContentKey::InnerHtml,
                    ..
                }
            ),
            "{source}"
        );
    }
}
