//! The writers fact (`solid_plan::effective::Writers`, `ComponentProps`): per element, mode and
//! sink, the planned writers, the winner and the reasons. Its runtime agreement is
//! `solid_equiv/tests/render_facts.rs` (`writers_agree_with_the_runtime`).

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use oxc_syntax::node::NodeId;
use solid_kernel::Document;
use solid_plan::effective::{Mode, ModeOptions, Reasons, RenderFacts, Sink, SinkWriters, Sole};
use solid_plan::{PlanNode, Plans, build};
use solid_semantic::{AnalysisOptions, Needs, analyze};

fn plans_of(source: &str) -> Plans {
    let allocator = Allocator::default();
    let mut module = solid_syntax::parse(&allocator, &Document::new(source, "t.tsx")).unwrap();
    solid_syntax::normalize_jsx_attribute_values(&allocator, &mut module.program);
    let built_ins: Vec<String> = ["For", "Show"].iter().map(|n| (*n).to_owned()).collect();
    let options = AnalysisOptions {
        wrap_conditionals: true,
        built_ins: &built_ins,
        lower_show: Some("solid-js"),
        memo_wrapper: true,
        ..AnalysisOptions::default()
    };
    let facts = analyze(
        &module,
        Needs::STATIC_VALUES | Needs::JSX | Needs::BUILTIN_SHADOWING | Needs::SHOW,
        &options,
    );
    build(&module, &facts, &options).unwrap()
}

/// The planned elements and components, in source order, by tag or component label.
fn nodes(plans: &Plans, tag: &str) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut stack: Vec<&PlanNode> = plans.roots.values().map(|root| &root.node).collect();
    while let Some(node) = stack.pop() {
        match node {
            PlanNode::Element(element) => {
                if element.tag == tag {
                    found.push((element.span.start, element.node));
                }
                stack.extend(element.children.iter());
            }
            PlanNode::Component(component) => {
                if component.label == tag {
                    found.push((component.span.start, component.node));
                }
                for child in &component.children {
                    if let solid_plan::ComponentChild::Node(node) = child {
                        stack.push(node);
                    }
                }
            }
            PlanNode::Fragment(fragment) => {
                for child in &fragment.children {
                    if let solid_plan::FragmentChild::Node(node) = child {
                        stack.push(node);
                    }
                }
            }
            _ => {}
        }
    }
    found.sort_unstable();
    found.dedup();
    found.into_iter().map(|(_, node)| node).collect()
}

/// The writers of `sink` on the first `<div>` (or `tag`) of `source` in `mode`, as
/// `(planned, whole, winner, children, reasons)`.
fn ask(
    source: &str,
    mode: Mode,
    sink: Sink,
) -> (Vec<usize>, Vec<usize>, Option<usize>, bool, Reasons) {
    ask_tag(source, "div", mode, sink)
}

fn ask_tag(
    source: &str,
    tag: &str,
    mode: Mode,
    sink: Sink,
) -> (Vec<usize>, Vec<usize>, Option<usize>, bool, Reasons) {
    let plans = plans_of(source);
    let facts = RenderFacts::new(&plans, ModeOptions::default());
    let node = nodes(&plans, tag)[0];
    let writers = facts.writers(&plans, node, mode).expect("an element");
    let SinkWriters {
        planned,
        whole,
        winner,
        children,
        reasons,
        ..
    } = writers.of(&sink);
    (planned.to_vec(), whole.to_vec(), winner, children, reasons)
}

fn title() -> Sink {
    Sink::attribute("title", "div")
}

const WEB: [Mode; 4] = [
    Mode::Dom,
    Mode::DomHydratable,
    Mode::Ssr,
    Mode::SsrHydratable,
];

#[test]
fn one_static_attribute_is_the_sole_writer_in_every_web_mode() {
    for mode in WEB {
        let plans = plans_of(r#"const v = <div title="a" id="x" />;"#);
        let facts = RenderFacts::new(&plans, ModeOptions::default());
        let node = nodes(&plans, "div")[0];
        let writers = facts.writers(&plans, node, mode).unwrap();
        assert_eq!(writers.of(&title()).sole(), Sole::Yes(0), "{mode:?}");
        assert_eq!(writers.of(&title()).decided(), Some(0));
        // A sink nothing writes: no writer, nothing else.
        assert_eq!(writers.of(&Sink::Class).sole(), Sole::No);
        assert_eq!(writers.of(&Sink::Class).winner, None);
    }
}

#[test]
fn a_repeated_spelling_is_decided_by_the_plan() {
    // The emitters drop the first `title` for the last: decided.
    for mode in WEB {
        let (planned, _, winner, _, reasons) =
            ask(r#"const v = <div title="a" title={b()} />;"#, mode, title());
        assert_eq!(
            (planned, winner, reasons),
            (vec![0, 1], Some(1), Reasons::NONE),
            "{mode:?}"
        );
    }
    // Two spellings: the parser keeps the first, a runtime write the last.
    for mode in WEB {
        let (planned, _, winner, _, reasons) =
            ask(r#"const v = <div title="a" TITLE="b" />;"#, mode, title());
        assert_eq!((planned, winner), (vec![0, 1], None), "{mode:?}");
        // `TITLE` may not land in `title` (an SVG element keeps the case).
        assert_eq!(reasons, Reasons::REPEATED | Reasons::ALIAS, "{mode:?}");
    }
    // A property beside its attribute (the server drops the property).
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div title="a" prop:title={b()} />;"#,
        Mode::Dom,
        title(),
    );
    assert_eq!(
        (winner, reasons),
        (None, Reasons::REPEATED | Reasons::ALIAS)
    );
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div title="a" prop:title={b()} />;"#,
        Mode::Ssr,
        title(),
    );
    assert_eq!((winner, reasons), (Some(0), Reasons::NONE));
    // `class` and `className`.
    let (planned, _, winner, _, reasons) = ask(
        r#"const v = <div class="a" className={b()} />;"#,
        Mode::Dom,
        Sink::Class,
    );
    assert_eq!(
        (planned, winner, reasons),
        (vec![0, 1], None, Reasons::REPEATED | Reasons::ALIAS)
    );
}

#[test]
fn spreads_before_and_after_the_winner() {
    let source = r#"const v = <div {...a} title="w" {...b} />;"#;
    for mode in WEB {
        let (planned, _, winner, _, reasons) = ask(source, mode, title());
        assert_eq!((planned, winner), (vec![1], Some(1)), "{mode:?}");
        // A spread may hold an `innerHTML` the server writes raw: its markup may break.
        let markup = if mode == Mode::Dom {
            Reasons::NONE
        } else {
            Reasons::MARKUP_RAW
        };
        assert_eq!(
            reasons,
            Reasons::SPREAD_BEFORE | Reasons::SPREAD_AFTER | markup,
            "{mode:?}"
        );
    }
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div {...a} style="width: 1px" />;"#,
        Mode::Dom,
        Sink::Style,
    );
    assert_eq!((winner, reasons), (Some(1), Reasons::SPREAD_BEFORE));
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div style="width: 1px" {...a} />;"#,
        Mode::Dom,
        Sink::Style,
    );
    assert_eq!((winner, reasons), (Some(0), Reasons::SPREAD_AFTER));
    // No planned writer: the source may write it.
    let (planned, _, winner, _, reasons) = ask(r#"const v = <div {...a} />;"#, Mode::Dom, title());
    assert_eq!(
        (planned, winner, reasons),
        (vec![], None, Reasons::SPREAD_AFTER)
    );
    // Two props of one key: the last wins, a source between them or not.
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div title="a" {...s} title="b" />;"#,
        Mode::Dom,
        title(),
    );
    assert_eq!((winner, reasons), (Some(2), Reasons::SPREAD_BEFORE));
    // Two spellings in a spread: the runtime applies them in an order of its own.
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div {...s} title="a" TITLE="b" />;"#,
        Mode::Dom,
        title(),
    );
    assert_eq!(
        (winner, reasons),
        (
            None,
            Reasons::REPEATED | Reasons::SPREAD_BEFORE | Reasons::ALIAS
        )
    );
}

#[test]
fn a_ref_on_the_element_may_write_any_sink_on_a_client() {
    for (source, directive) in [
        (
            r#"const v = <div class="a" ref={el => el.classList.add("x")} />;"#,
            false,
        ),
        (r#"const v = <div class="a" ref={named} />;"#, false),
        (r#"const v = <div class="a" ref={[one, two]} />;"#, false),
        (
            r#"const v = <div class="a" ref={ok ? one : two} />;"#,
            false,
        ),
        (
            r#"const v = <div class="a" ref={tooltip({ x: 1 })} />;"#,
            true,
        ),
        (
            r#"const v = <div class="a" ref={[tooltip(), two]} />;"#,
            true,
        ),
    ] {
        for mode in [Mode::Dom, Mode::DomHydratable] {
            let (_, _, winner, _, reasons) = ask(source, mode, Sink::Class);
            let expected = if directive {
                Reasons::REF_MAY_WRITE | Reasons::DIRECTIVE
            } else {
                Reasons::REF_MAY_WRITE
            };
            assert_eq!((winner, reasons), (Some(0), expected), "{source} {mode:?}");
        }
        // The server's markup is a string: no ref writes it.
        for mode in [Mode::Ssr, Mode::SsrHydratable] {
            let (_, _, winner, _, reasons) = ask(source, mode, Sink::Class);
            assert_eq!(
                (winner, reasons),
                (Some(0), Reasons::NONE),
                "{source} {mode:?}"
            );
        }
    }
    // The ref sink itself lists the refs.
    let (planned, _, winner, _, reasons) = ask(
        r#"const v = <div ref={a} title="t" ref={b} />;"#,
        Mode::Dom,
        Sink::Ref,
    );
    assert_eq!(
        (planned, winner, reasons),
        (vec![0, 2], None, Reasons::REPEATED)
    );
    // A ref on another element is not this element's writer (`Fate::Final` covers it).
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <section ref={a}><div title="t" /></section>;"#,
        Mode::Dom,
        title(),
    );
    assert_eq!((winner, reasons), (Some(0), Reasons::NONE));
}

#[test]
fn class_tokens_and_style_properties() {
    // A class object toggles its tokens; a class string replaces them all.
    let source = r#"const v = <div class={{ on: a(), off: !a() }} />;"#;
    let (planned, whole, winner, _, reasons) =
        ask(source, Mode::Dom, Sink::ClassToken("on".to_owned()));
    assert_eq!(
        (planned, whole, winner, reasons),
        (vec![0], vec![], Some(0), Reasons::NONE)
    );
    // On the server the object is the class string: a whole writer.
    let (planned, whole, winner, _, _) = ask(source, Mode::Ssr, Sink::ClassToken("on".to_owned()));
    assert_eq!((planned, whole, winner), (vec![], vec![0], Some(0)));
    // An array's static tokens and its object.
    let source = r#"const v = <div class={["base", { on: a() }]} />;"#;
    let (planned, whole, winner, _, reasons) =
        ask(source, Mode::Dom, Sink::ClassToken("on".to_owned()));
    assert_eq!(
        (planned, whole, winner, reasons),
        (vec![0], vec![0], Some(0), Reasons::NONE)
    );
    // A token beside a whole writer of another spelling.
    let source = r#"const v = <div className="x" class={{ on: a() }} />;"#;
    let (_, _, winner, _, reasons) = ask(source, Mode::Dom, Sink::ClassToken("on".to_owned()));
    assert_eq!(
        (winner, reasons),
        (None, Reasons::REPEATED | Reasons::ALIAS)
    );
    // Style properties of an object.
    let source = r#"const v = <div style={{ color: c(), top: "1px" }} />;"#;
    let (planned, _, winner, _, reasons) =
        ask(source, Mode::Dom, Sink::StyleProperty("color".to_owned()));
    assert_eq!(
        (planned, winner, reasons),
        (vec![0], Some(0), Reasons::NONE)
    );
    let (_, _, winner, _, reasons) = ask(source, Mode::Dom, Sink::Style);
    assert_eq!((winner, reasons), (Some(0), Reasons::NONE));
}

#[test]
fn content_sources() {
    let (planned, _, winner, children, reasons) = ask(
        r#"const v = <div textContent={t()} />;"#,
        Mode::Dom,
        Sink::Content,
    );
    assert_eq!(
        (planned, winner, children, reasons),
        (vec![0], Some(0), false, Reasons::NONE)
    );
    let (_, _, winner, children, reasons) =
        ask(r#"const v = <div>text</div>;"#, Mode::Dom, Sink::Content);
    assert_eq!((winner, children, reasons), (None, true, Reasons::NONE));
    let (_, _, winner, children, reasons) = ask(
        r#"const v = <div innerHTML={h()}>text</div>;"#,
        Mode::Dom,
        Sink::Content,
    );
    assert_eq!((winner, children, reasons), (None, true, Reasons::REPEATED));
    let (_, _, winner, _, reasons) = ask(
        r#"const v = <div innerHTML={h()} textContent="t" />;"#,
        Mode::Dom,
        Sink::Content,
    );
    assert_eq!((winner, reasons), (None, Reasons::REPEATED));
}

#[test]
fn listeners() {
    let (planned, _, winner, _, reasons) = ask(
        r#"const v = <div onClick={a} onClick={b} />;"#,
        Mode::Dom,
        Sink::listener("onClick"),
    );
    assert_eq!(
        (planned, winner, reasons),
        (vec![0, 1], Some(1), Reasons::NONE)
    );
    // The server attaches nothing.
    let (planned, _, winner, _, _) = ask(
        r#"const v = <div onClick={a} />;"#,
        Mode::Ssr,
        Sink::listener("onClick"),
    );
    assert_eq!((planned, winner), (vec![0], None));
}

#[test]
fn the_elements_own_reasons() {
    let (_, _, winner, _, reasons) =
        ask_tag(r#"const v = <x-a title="t" />;"#, "x-a", Mode::Dom, title());
    assert_eq!((winner, reasons), (Some(0), Reasons::CUSTOM_ELEMENT));
    let (_, _, _, _, reasons) = ask(
        r#"const v = <div nonce="n" />;"#,
        Mode::Dom,
        Sink::attribute("nonce", "div"),
    );
    assert_eq!(reasons, Reasons::PLATFORM);
    let (_, _, _, _, reasons) = ask_tag(
        r#"const v = <select value="a"><option value="a">a</option></select>;"#,
        "select",
        Mode::Dom,
        Sink::attribute("value", "select"),
    );
    assert_eq!(reasons, Reasons::PLATFORM);
    // Raw server HTML elsewhere in the module: the server's markup may break.
    let source = r#"const v = <main><p innerHTML={h()} /><div title="t" /></main>;"#;
    let (_, _, winner, _, reasons) = ask(source, Mode::Ssr, title());
    assert_eq!((winner, reasons), (Some(0), Reasons::MARKUP_RAW));
    let (_, _, _, _, reasons) = ask(source, Mode::Dom, title());
    assert_eq!(reasons, Reasons::NONE);
    // A refused form.
    let (_, _, _, _, reasons) = ask(
        r#"const v = <div class="a" classList={{ b: c() }} />;"#,
        Mode::Dom,
        Sink::Class,
    );
    assert_eq!(reasons, Reasons::REFUSED);
    // A hydratable server's key, which the plan drops from the attributes.
    let (planned, _, _, _, reasons) = ask(
        r#"const v = <div _hk="x" />;"#,
        Mode::SsrHydratable,
        Sink::attribute("_hk", "div"),
    );
    assert_eq!((planned, reasons), (vec![], Reasons::SERVER_KEY));
    let (_, _, _, _, reasons) = ask(
        r#"const v = <div $key="k" data-key="x" />;"#,
        Mode::Ssr,
        Sink::attribute("_key", "div"),
    );
    // `$key` is not spelled `_key`.
    assert_eq!(reasons, Reasons::SERVER_KEY | Reasons::ALIAS);
}

#[test]
fn component_props() {
    let props = |source: &str, name: &str| {
        let plans = plans_of(source);
        let facts = RenderFacts::new(&plans, ModeOptions::default());
        let node = nodes(&plans, "C")[0];
        let props = facts.component_props(&plans, node).expect("a component");
        let writers = props.prop(name);
        (
            writers.planned.to_vec(),
            writers.winner,
            writers.reasons,
            props.sole(name),
        )
    };
    assert_eq!(
        props(r#"const v = <C keyed a={1} />;"#, "keyed"),
        (vec![0], Some(0), Reasons::NONE, Sole::Yes(0))
    );
    assert_eq!(
        props(r#"const v = <C keyed keyed={false} />;"#, "keyed"),
        (vec![0, 1], Some(1), Reasons::NONE, Sole::No)
    );
    assert_eq!(
        props(r#"const v = <C keyed {...rest} />;"#, "keyed").2,
        Reasons::SPREAD_AFTER
    );
    assert_eq!(
        props(r#"const v = <C {...rest} keyed />;"#, "keyed").2,
        Reasons::SPREAD_BEFORE
    );
    // A `__proto__` prop is an own prop (`["__proto__"]: base`), not the props' prototype (#55).
    assert_eq!(
        props(r#"const v = <C __proto__={base} a={1} />;"#, "keyed"),
        (vec![], None, Reasons::NONE, Sole::No)
    );
    assert_eq!(
        props(
            r#"const v = <C __proto__={a} __proto__={b} />;"#,
            "__proto__"
        )
        .1,
        Some(1)
    );
    let (_, winner, reasons, sole) = props(r#"const v = <C children="a">b</C>;"#, "children");
    assert_eq!((winner, reasons, sole), (None, Reasons::NONE, Sole::No));
}

/// The fact is linear: at n, 2n and 4n (many attributes on one element, many elements, many
/// spreads, many class tokens beside repeated classes), building it and asking every sink of
/// every element does linear work (`solid_kernel::work`, counted, never timed).
#[test]
fn writers_stay_linear() {
    let attributes = |n: usize| {
        let mut source = String::from("const v = <div");
        for index in 0..n {
            source.push_str(&format!(r#" title="{index}" a{index}={{x()}}"#));
        }
        source.push_str(" />;");
        source
    };
    let spellings = |n: usize| {
        let mut source = String::from("const v = <div");
        for index in 0..n {
            source.push_str(&format!(r#" title="{index}" TITLE="{index}" class="c""#));
        }
        source.push_str(" />;");
        source
    };
    let elements = |n: usize| {
        let mut source = String::from("const v = <div>");
        for index in 0..n {
            source.push_str(&format!(
                r#"<p title="{index}" class={{{{ on: x() }}}} ref={{r}} {{...s}} />"#
            ));
        }
        source.push_str("</div>;");
        source
    };
    let spreads = |n: usize| {
        let mut source = String::from("const v = <div");
        for index in 0..n {
            source.push_str(&format!(r#" {{...s{index}}} title="{index}""#));
        }
        source.push_str(" />;");
        source
    };
    let tokens = |n: usize| {
        let keys: Vec<String> = (0..n).map(|index| format!("k{index}: x()")).collect();
        let mut source = String::from("const v = <div");
        for _ in 0..n {
            source.push_str(r#" class="a" className="b""#);
        }
        source.push_str(&format!(" class={{{{ {} }}}} />;", keys.join(", ")));
        source
    };
    let components = |n: usize| {
        let mut source = String::from("const v = <C");
        for index in 0..n {
            source.push_str(&format!(
                r#" a{index}={{x()}} {{...s{index}}} a{index}="b""#
            ));
        }
        source.push_str(" />;");
        source
    };
    type Shape = (&'static str, fn(usize) -> String);
    let shapes: [Shape; 6] = [
        ("attributes on one element", attributes),
        ("spellings and repeated classes", spellings),
        ("elements with mixed writers", elements),
        ("spreads on one element", spreads),
        ("class tokens beside repeated classes", tokens),
        ("component props and spreads", components),
    ];
    for (name, shape) in shapes {
        scaling::assert_linear(
            &format!("RenderFacts writers, {name}"),
            1_000,
            |size| (plans_of(&shape(size)), size),
            |(plans, size)| {
                for mode in [Mode::Dom, Mode::Ssr] {
                    let facts = RenderFacts::new(plans, ModeOptions::default());
                    let mut asked = 0usize;
                    for (node, _) in facts.all(plans, mode) {
                        let writers = facts.writers(plans, node, mode).unwrap();
                        for sink in writers.sinks() {
                            asked += writers.of(&sink).planned.len();
                        }
                    }
                    for node in nodes(plans, "C") {
                        let props = facts.component_props(plans, node).unwrap();
                        for index in 0..*size {
                            asked += props.prop(&format!("a{index}")).planned.len();
                        }
                    }
                    assert!(asked > 0 || name.starts_with("component"));
                }
            },
        );
    }
}

/// fable-pr50 D1: the DOM inlines a style object's static properties into the template's
/// merged `style`, which no attribute's writes hold: the object writes the whole style.
#[test]
fn a_style_object_s_static_properties_have_a_writer() {
    for source in [
        r#"const v = <div style={{ color: "red", top: v() + "px" }} />;"#,
        r#"const v = <div style={{ "--x": "1", top: v() + "px" }} />;"#,
        r#"const v = <div style={{ "background-color": "red", background: v() }} />;"#,
    ] {
        for mode in WEB {
            let property = if source.contains("--x") {
                "--x"
            } else if source.contains("background") {
                "background-color"
            } else {
                "color"
            };
            let (_, whole, winner, _, reasons) =
                ask(source, mode, Sink::StyleProperty(property.to_owned()));
            assert_eq!(
                (whole, winner, reasons),
                (vec![0], Some(0), Reasons::NONE),
                "{source} {mode:?}"
            );
        }
    }
    // Beside an earlier static style, which the later one drops: the object's `red` is what
    // the runtime leaves.
    let source =
        r#"const v = <div style="color: blue" style={{ color: "red", top: v() + "px" }} />;"#;
    for mode in [Mode::Dom, Mode::DomHydratable] {
        let (_, whole, winner, _, reasons) =
            ask(source, mode, Sink::StyleProperty("color".to_owned()));
        assert_eq!(
            (whole, winner, reasons),
            (vec![0, 1], Some(1), Reasons::NONE),
            "{mode:?}"
        );
    }
}

/// A static marker before a value (`WriteValue::Dynamic { marked }`): the compiler writes it
/// once, whatever it reads; the fact carries it with the options known and without them, in
/// every web mode, on an attribute's value and on a class object's property.
#[test]
fn a_static_marker_is_carried_by_the_write() {
    use solid_plan::effective::{WritePath, WriteValue};
    let source = r#"const v = <div class={/*@static*/ "a " + (b() ? "c" : "")} title={"a " + b()} style={{ color: /*@static*/ c() }} />;"#;
    let plans = plans_of(source);
    let node = nodes(&plans, "div")[0];
    for facts in [
        RenderFacts::new(&plans, ModeOptions::default()),
        RenderFacts::without_options(&plans, None),
        RenderFacts::without_options(&plans, Some(true)),
        RenderFacts::without_options(&plans, Some(false)),
    ] {
        for mode in WEB {
            let effective = facts.effective(&plans, node, mode).expect("an element");
            let marked = |name: &str| -> Vec<bool> {
                effective
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name == name)
                    .expect("the attribute")
                    .writes
                    .iter()
                    .filter_map(|write| match write.value {
                        WriteValue::Dynamic {
                            marked, reactive, ..
                        } => {
                            assert!(reactive, "{name} reads b() or c()");
                            Some(marked)
                        }
                        _ => None,
                    })
                    .collect()
            };
            assert_eq!(marked("class"), [true], "{mode:?}");
            assert_eq!(marked("title"), [false], "{mode:?}");
            if mode == Mode::Dom {
                assert_eq!(marked("style"), [true], "{mode:?}");
            }
        }
    }
    // With the options known, the marked write is the one written once.
    let facts = RenderFacts::new(&plans, ModeOptions::default());
    let effective = facts.effective(&plans, node, Mode::Dom).unwrap();
    let path = |name: &str| {
        effective
            .attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .unwrap()
            .writes[0]
            .path
            .clone()
    };
    assert!(matches!(
        path("class"),
        WritePath::Dom { effect: false, .. }
    ));
    assert!(matches!(path("title"), WritePath::Dom { effect: true, .. }));
    // The same with the effect wrapper known alone: the marker and the wrapper each stop it.
    for (wrapper, title) in [(true, true), (false, false)] {
        let facts = RenderFacts::without_options(&plans, Some(wrapper));
        let effective = facts.effective(&plans, node, Mode::Dom).unwrap();
        let effect = |name: &str| {
            effective
                .attributes
                .iter()
                .find(|attribute| attribute.name == name)
                .unwrap()
                .writes[0]
                .path
                .clone()
        };
        assert_eq!(
            effect("class"),
            WritePath::Unknown {
                effect: Some(false)
            }
        );
        assert_eq!(
            effect("title"),
            WritePath::Unknown {
                effect: Some(title)
            }
        );
    }
}

/// What each mode keeps of the content sink's writers (`SinkWriters::kept`): the DOM writes every
/// child property and the JSX children; the server only the last child property, none beside
/// JSX children, and drops a client property.
#[test]
fn the_content_writers_each_mode_keeps() {
    let kept = |source: &str, mode: Mode| {
        let plans = plans_of(source);
        let facts = RenderFacts::new(&plans, ModeOptions::default());
        let node = nodes(&plans, "div")[0];
        let content = facts
            .writers(&plans, node, mode)
            .unwrap()
            .of(&Sink::Content);
        (
            content.planned.to_vec(),
            content.kept.to_vec(),
            content.children,
        )
    };
    let source = r#"const v = (h) => <div innerHTML={h}><b>kid</b></div>;"#;
    assert_eq!(kept(source, Mode::Dom), (vec![0], vec![0], true));
    assert_eq!(kept(source, Mode::Ssr), (vec![0], vec![], true));
    assert_eq!(kept(source, Mode::SsrHydratable), (vec![0], vec![], true));
    // A comment is no JSX child to either mode.
    let source = r#"const v = (h) => <div innerHTML={h}>{/* c */}</div>;"#;
    assert_eq!(kept(source, Mode::Ssr), (vec![0], vec![0], false));
    // The server keeps the last child property; the DOM writes both.
    let source = r#"const v = (h, k) => <div innerHTML={h} children={k} />;"#;
    assert_eq!(kept(source, Mode::Ssr).1, vec![1]);
    assert_eq!(kept(source, Mode::Dom).1, vec![0, 1]);
    let source = r#"const v = (h) => <div prop:innerHTML={h} />;"#;
    assert_eq!(kept(source, Mode::Dom), (vec![0], vec![0], false));
    assert_eq!(kept(source, Mode::Ssr), (vec![0], vec![], false));
    // A value that folds to `false` writes nothing, and leaves the children.
    let source = r#"const v = <div innerHTML={false}><b>kid</b></div>;"#;
    assert_eq!(kept(source, Mode::Ssr).0, vec![0]);
}

/// What the JSX children print (`Writers::children_markup`, `print::children_markup`): the
/// markup of text, expressions that render nothing or that the compiler folds into the markup,
/// and bare plain phrasing elements one level deep, asked only of an element with a content
/// property. Runtime agreement: `solid_equiv/tests/no_innerhtml.rs` (an
/// `innerHTML` holding exactly this text leaves what the children leave, in every mode).
#[test]
fn what_the_children_print() {
    use solid_plan::effective::print::{ChildrenMarkup, Unserialized, ordinary_content};
    let markup = |source: &str, mode: Mode| {
        let plans = plans_of(source);
        let facts = RenderFacts::new(&plans, ModeOptions::default());
        let node = nodes(&plans, "div")[0];
        facts.writers(&plans, node, mode).unwrap().children_markup()
    };
    let printed = |text: &str| ChildrenMarkup::Markup(text.into());
    for (children, expected) in [
        ("<b>x</b>", "<b>x</b>"),
        ("hello", "hello"),
        ("a <b>x</b> and <i>y</i> z", "a <b>x</b> and <i>y</i> z"),
        ("\n  <b>x</b>\n", "<b>x</b>"),
        ("<span />", "<span></span>"),
        ("<code>a</code><kbd>b</kbd>", "<code>a</code><kbd>b</kbd>"),
        // No child renders: a comment, white space across lines, a value that folds to `""`.
        ("{/* c */}", ""),
        ("\n", ""),
        ("{\"\"}", ""),
        // #73: expressions that render nothing (`insert` leaves the content alone, the server
        // prints no text), and those the compiler folds into the markup.
        ("{null}", ""),
        ("{false}", ""),
        ("{true}", ""),
        ("{(null as any)}", ""),
        ("<b>x</b>{null}", "<b>x</b>"),
        ("<b>{false}x</b>", "<b>x</b>"),
        ("{\"x\"}", "x"),
        ("a{\"b\"}c", "abc"),
    ] {
        let source = format!("const v = (h) => <div innerHTML={{h}}>{children}</div>;");
        for mode in [Mode::Dom, Mode::Ssr, Mode::SsrHydratable] {
            assert_eq!(
                markup(&source, mode),
                printed(expected),
                "{children} {mode:?}"
            );
        }
    }
    for (children, reason) in [
        // An expression, whatever it folds to; a component; a fragment.
        ("{h}", Unserialized::Dynamic),
        ("{undefined}", Unserialized::Dynamic),
        ("{[]}", Unserialized::Dynamic),
        ("{h && null}", Unserialized::Dynamic),
        ("{\"<b>x</b>\"}", Unserialized::Text),
        // A number the compiler folds: its text is JavaScript's `Number::toString`, which is
        // not computed here (`1000000000000000.25` prints `1000000000000000.2`).
        ("{0}", Unserialized::Dynamic),
        ("{1.5}", Unserialized::Dynamic),
        ("{1000000000000000.25}", Unserialized::Dynamic),
        ("<Box />", Unserialized::Dynamic),
        ("<><b>x</b></>", Unserialized::Dynamic),
        ("<b>{h}</b>", Unserialized::Dynamic),
        // An element with a parsing rule of its own, an attribute, a spread, or more than text.
        ("<a>x</a>", Unserialized::Element),
        ("<p>x</p>", Unserialized::Element),
        ("<div>x</div>", Unserialized::Element),
        ("<br />", Unserialized::Element),
        ("<svg />", Unserialized::Element),
        ("<my-el />", Unserialized::Element),
        ("<B>x</B>", Unserialized::Dynamic),
        ("<b class=\"c\">x</b>", Unserialized::Element),
        ("<b {...h}>x</b>", Unserialized::Element),
        ("<b><i>x</i></b>", Unserialized::Element),
        // Text the parser may not read as written.
        ("a &amp; b", Unserialized::Text),
        ("<b>a &lt; b</b>", Unserialized::Text),
    ] {
        let source = format!("const v = (h) => <div innerHTML={{h}}>{children}</div>;");
        assert_eq!(
            markup(&source, Mode::Ssr),
            ChildrenMarkup::Unknown(reason),
            "{children}"
        );
    }
    // More than the constants hold.
    let long = "x".repeat(solid_plan::effective::print::MAX_CHILDREN_MARKUP + 1);
    let source = format!("const v = (h) => <div innerHTML={{h}}>{long}</div>;");
    assert_eq!(
        markup(&source, Mode::Ssr),
        ChildrenMarkup::Unknown(Unserialized::Long)
    );
    // Asked only of an element with a content property. A `children` attribute is one: its
    // value is an expression among the children, known only where it renders nothing or is
    // folded.
    assert_eq!(
        markup("const v = <div><b>x</b></div>;", Mode::Ssr),
        ChildrenMarkup::Unknown(Unserialized::Unasked)
    );
    assert_eq!(
        markup(
            "const v = (h) => <div innerHTML={h} children={<b>x</b>} />;",
            Mode::Ssr
        ),
        ChildrenMarkup::Unknown(Unserialized::Dynamic)
    );
    for (children, expected) in [("{null}", ""), ("\"plain\"", "plain")] {
        let source = format!("const v = (h) => <div innerHTML={{h}} children={children} />;");
        assert_eq!(markup(&source, Mode::Ssr), printed(expected), "{children}");
    }
    // A folded number: its text is JavaScript's, not computed here.
    assert_eq!(
        markup(
            "const v = (h) => <div innerHTML={h} children={0} />;",
            Mode::Ssr
        ),
        ChildrenMarkup::Unknown(Unserialized::Dynamic)
    );
    // Where the parser builds a balanced phrasing subtree as written.
    for tag in ["div", "p", "span", "ul", "li", "h1", "td", "section", "svg"] {
        assert!(ordinary_content(tag), "{tag}");
    }
    for tag in [
        "table", "tbody", "tr", "colgroup", "select", "template", "html", "head", "frameset",
        "script", "style", "textarea", "title", "br", "img", "my-el",
    ] {
        assert!(!ordinary_content(tag), "{tag}");
    }
}

/// Whether a constant written as `innerHTML` leaves other content than the children's markup
/// (`print::content_differs`, #73, C8): the value as the content oracle parses it, whatever
/// markup it holds; the children in their grammar, in an element of ordinary content. Runtime
/// agreement: `solid_equiv/tests/no_innerhtml.rs`.
#[test]
fn whether_innerhtml_leaves_other_content() {
    use solid_plan::effective::print::content_differs;
    use solid_semantic::values::Const;
    let string = |text: &str| Const::String(text.into());
    for (value, markup, differs) in [
        (string(""), "", Some(false)),
        (Const::Null, "", Some(false)),
        (string("<b>x</b>"), "<b>x</b>", Some(false)),
        (string("a <b>x</b> z"), "a <b>x</b> z", Some(false)),
        (Const::Undefined, "undefined", Some(false)),
        (string(""), "<b>kid</b>", Some(true)),
        (Const::Null, "kid", Some(true)),
        (string("<b>x</b>"), "", Some(true)),
        (string("<i>x</i>"), "<b>x</b>", Some(true)),
        (string("x"), "y", Some(true)),
        (string("a > b"), "a", Some(true)),
        (Const::Undefined, "", Some(true)),
        // The value is the oracle's: another spelling of the children's tree is the same tree
        // (a tag's case or white space, an end tag the parser implies or ignores, a reference
        // it decodes, a newline it normalizes)...
        (string("<b >x</b>"), "<b>x</b>", Some(false)),
        (string("<B>x</B>"), "<b>x</b>", Some(false)),
        (string("<b>x"), "<b>x</b>", Some(false)),
        (string("</b>"), "", Some(false)),
        (string("&#98;"), "b", Some(false)),
        (string("a&gt;b"), "a>b", Some(false)),
        (string("x\r\ny"), "x\ny", Some(false)),
        // ...and any other markup another tree.
        (string("<b class=\"a\">x</b>"), "", Some(true)),
        (string("<b class=\"a\">x</b>"), "<b>x</b>", Some(true)),
        (string("<p>x</p>"), "", Some(true)),
        (string("<p>x</p>"), "x", Some(true)),
        (string("a &amp; b"), "a", Some(true)),
        (string("a < b"), "a", Some(true)),
        (string("x\r\n"), "x", Some(true)),
        (string("<b><i>x</i></b>"), "<b>x</b>", Some(true)),
        // A value that may hold a comment, which may be all that differs: no answer.
        (string("<span>a</span><!---->"), "<span>a</span>", None),
        (string("<!doctype html>x"), "x", None),
        (string("</ x>y"), "y", None),
        (string("</3>y"), "y", None),
        (string("</>y"), "y", Some(false)),
        (string("x</"), "x", Some(true)),
        // Where the oracle does not prove the parse: no answer (C8's `Unknown`).
        (string("\u{feff}x"), "x", None),
        (string("x\0"), "x", None),
        (string("<select><option>x</option></select>"), "x", None),
        (string("<noscript>x</noscript>"), "x", None),
        (string("<my-el>x</my-el>"), "x", None),
        (string("<b is=\"my-b\">x</b>"), "x", None),
        (string("<p>a<table></table>"), "a", None),
        (string("<table>x</table>"), "x", None),
        // A breakout tag leaves the `svg` (another tree, proven); HTML kept below it is not.
        (string("<svg><div>x</div></svg>"), "x", Some(true)),
        (
            string("<svg><foreignObject><div>x</div></foreignObject></svg>"),
            "x",
            None,
        ),
        (string("<?x?>"), "", None),
        (string(&"<span>".repeat(300)), "", None),
        // The children outside their grammar: no answer, whatever the value.
        (string("<b><i>x</i></b>"), "<b><i>x</i></b>", None),
        (string("a &amp; b"), "a &amp; b", None),
        (string("x"), "<p>x</p>", None),
        (string("x"), "<b class=\"a\">x</b>", None),
        (Const::Bool(true), "", None),
        (Const::Bool(false), "", None),
        // A number: its text is not computed here.
        (Const::Number(7.0), "7", None),
        (Const::Number(0.0), "", None),
        (Const::Number(1e15 + 0.25), "1000000000000000.2", None),
    ] {
        assert_eq!(
            content_differs("div", &value, markup),
            differs,
            "{value:?} {markup:?}"
        );
    }
    // Only a short list of ordinary elements: not one that drops a leading newline (`pre`,
    // `textarea`, `listing`), filters its content (`select`, `option`, `optgroup`, `datalist`,
    // a table part) or has any other parsing rule of its own.
    for tag in [
        "table", "select", "option", "optgroup", "datalist", "template", "textarea", "pre",
        "listing", "img", "my-el", "a", "button", "ul", "li", "td", "ruby", "svg",
    ] {
        assert_eq!(content_differs(tag, &string("x"), "y"), None, "{tag}");
    }
    for tag in ["div", "p", "section", "h1", "span", "b"] {
        assert_eq!(content_differs(tag, &string("x"), "y"), Some(true), "{tag}");
    }
}

/// `MARKUP` is three reasons (C8, #69 item 4): raw server HTML anywhere in the module
/// (`MARKUP_RAW`), JSX in an attribute value of the family (`MARKUP_ATTRIBUTE`), both in the
/// markup modes only, and an HTML element in foreign content (`MARKUP_FOREIGN`), on a client
/// only. Each is set alone for its cause, in the modes that keep it, and `MARKUP` is their
/// mask.
#[test]
fn markup_is_three_reasons_each_in_its_modes() {
    let markup_modes = &[Mode::DomHydratable, Mode::Ssr, Mode::SsrHydratable][..];
    for (source, sink, cause, modes) in [
        // `<Dynamic>` elsewhere in the module: raw server HTML.
        (
            r#"const v = <div style={{ color: "red" }} />; const w = <Dynamic component="b" />;"#,
            Sink::Style,
            Reasons::MARKUP_RAW,
            markup_modes,
        ),
        // JSX in an attribute value of the family.
        (
            r#"const v = <div title={<b />} />;"#,
            title(),
            Reasons::MARKUP_ATTRIBUTE,
            markup_modes,
        ),
        // An HTML element in SVG content: on a client.
        (
            r#"const v = <svg><div title="a" /></svg>;"#,
            title(),
            Reasons::MARKUP_FOREIGN,
            &[Mode::Dom, Mode::DomHydratable][..],
        ),
    ] {
        for mode in WEB {
            let (.., reasons) = ask(source, mode, sink.clone());
            let expected = if modes.contains(&mode) {
                cause
            } else {
                Reasons::NONE
            };
            assert_eq!(reasons, expected, "{source} {mode:?}");
            assert_eq!(
                reasons.intersects(Reasons::MARKUP),
                modes.contains(&mode),
                "{source} {mode:?}"
            );
        }
    }
    assert_eq!(
        Reasons::MARKUP,
        Reasons::MARKUP_RAW | Reasons::MARKUP_ATTRIBUTE | Reasons::MARKUP_FOREIGN
    );
    assert_eq!(
        format!("{:?}", Reasons::MARKUP),
        "Reasons(MARKUP_RAW | MARKUP_ATTRIBUTE | MARKUP_FOREIGN)"
    );
}

/// `content_differs` asks the content oracle (`solid_html::content::same_tree`): inside the
/// children's grammar, where a tree has one spelling, it answers as the texts' equality does
/// (its answer before the oracle), for every pair the grammar holds; a value outside the
/// grammar beside children in it gets the oracle's own answer.
#[test]
fn the_oracle_answers_as_equality_in_the_childrens_grammar() {
    use solid_html::content::{Context, Tree, same_tree};
    use solid_plan::effective::print::content_differs;
    use solid_semantic::values::Const;
    const TOKENS: [&str; 9] = [
        "x", "y", " ", "<b>", "</b>", "<i>", "</i>", "<span>", "</span>",
    ];
    let mut texts = vec![String::new()];
    let mut layer = vec![String::new()];
    for _ in 0..3 {
        layer = layer
            .iter()
            .flat_map(|text| TOKENS.iter().map(move |token| format!("{text}{token}")))
            .collect();
        texts.extend(layer.iter().cloned());
    }
    // In the children's grammar: answered beside any value.
    let grammar = |text: &str| content_differs("div", &Const::String("".into()), text).is_some();
    let (mut answered, mut outside) = (0, 0);
    for a in &texts {
        for b in &texts {
            let differs = content_differs("div", &Const::String(a.as_str().into()), b);
            if !grammar(b) {
                assert_eq!(differs, None, "{a:?} {b:?}");
            } else if grammar(a) {
                assert_eq!(differs, Some(a != b), "{a:?} {b:?}");
                answered += 1;
            } else {
                let oracle = match same_tree(Context::html("div"), a, b) {
                    Tree::Same => Some(false),
                    Tree::Differs => Some(true),
                    Tree::Unknown(_) => None,
                };
                assert_eq!(differs, oracle, "{a:?} {b:?}");
                outside += usize::from(differs.is_some());
            }
        }
    }
    // The balanced texts (one level deep) of up to three tokens, every pair of them; and the
    // unbalanced values beside them.
    assert!(answered > 1500, "{answered}");
    assert!(outside > 1500, "{outside}");
    // The longest the grammar holds (`MAX_CHILDREN_MARKUP`): within the oracle's bounds, answered.
    let long = "<b>x</b>".repeat(1023);
    let other = format!("{long}y");
    assert!(other.len() <= solid_plan::effective::print::MAX_CHILDREN_MARKUP);
    let value = |text: &str| Const::String(text.into());
    assert_eq!(content_differs("div", &value(&long), &long), Some(false));
    assert_eq!(content_differs("div", &value(&long), &other), Some(true));
    let words = "<span>a b</span> ".repeat(480);
    assert_eq!(
        content_differs("p", &value(&words), &format!("{words}z")),
        Some(true)
    );
}

/// The reasons are computed over the writers the mode keeps (C8, #59, #80 item 5): a writer one
/// mode leaves out (`prop:` on the server, an event handler there, `$key` on a fresh client) is
/// no other spelling in that mode, while the modes that keep it still answer `REPEATED` and
/// `ALIAS`.
#[test]
fn a_writer_one_mode_leaves_out_counts_only_where_it_writes() {
    let href = Sink::attribute("href", "a");
    let source = r#"const v = <a href="javascript:x" prop:href="/" />;"#;
    for mode in WEB {
        let (planned, _, winner, _, reasons) = ask_tag(source, "a", mode, href.clone());
        assert_eq!(planned, vec![0, 1], "{mode:?}");
        if mode.server() {
            assert_eq!((winner, reasons), (Some(0), Reasons::NONE), "{mode:?}");
        } else {
            assert_eq!(
                (winner, reasons),
                (None, Reasons::REPEATED | Reasons::ALIAS),
                "{mode:?}"
            );
        }
    }
    // Content a mode drops for the JSX children (`textContent` on the DOM, a child property on
    // the server) is no other spelling either.
    for mode in WEB {
        let (.., reasons) = ask(
            r#"const v = <div textContent="a">x</div>;"#,
            mode,
            Sink::Content,
        );
        assert_eq!(reasons, Reasons::NONE, "{mode:?}");
    }
}
