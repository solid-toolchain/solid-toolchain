//! The namespace fact (`RenderFacts::namespace`): per planned element and mode, the namespace
//! the HTML parser creates it in. Its runtime agreement is `solid_equiv/tests/jsx_no_script_url.rs`.

use oxc_allocator::Allocator;
use oxc_syntax::node::NodeId;
use solid_html::namespace::Namespace;
use solid_kernel::Document;
use solid_plan::effective::{Mode, RenderFacts};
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

/// Every planned element with tag `tag`, in source order.
fn elements(plans: &Plans, tag: &str) -> Vec<NodeId> {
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
    found.into_iter().map(|(_, node)| node).collect()
}

/// The namespace of each `tag` of `source` in the DOM and on the server.
fn namespaces(source: &str, tag: &str) -> Vec<(Option<Namespace>, Option<Namespace>)> {
    let plans = plans_of(source);
    let facts = RenderFacts::without_options(&plans, Some(true));
    elements(&plans, tag)
        .into_iter()
        .map(|node| {
            (
                facts.namespace(&plans, node, Mode::Dom),
                facts.namespace(&plans, node, Mode::Ssr),
            )
        })
        .collect()
}

const HTML: Option<Namespace> = Some(Namespace::Html);
const SVG: Option<Namespace> = Some(Namespace::Svg);
const MATH: Option<Namespace> = Some(Namespace::MathMl);

#[test]
fn templates_and_markup() {
    // A root's own namespace in the DOM; on the server only a breakout tag decides a root.
    assert_eq!(namespaces("const v = <a href='/' />;", "a"), [(HTML, None)]);
    assert_eq!(
        namespaces("const v = <div><a href='/' /></div>;", "a"),
        [(HTML, HTML)]
    );
    assert_eq!(
        namespaces("const v = <svg><a href='/' /></svg>;", "a"),
        [(SVG, None)]
    );
    assert_eq!(
        namespaces("const v = <div><svg><a href='/' /></svg></div>;", "a"),
        [(SVG, SVG)]
    );
    // A template rooted at an SVG element is parsed in its wrapper.
    assert_eq!(
        namespaces("const v = <use href='/' />;", "use"),
        [(SVG, None)]
    );
    // A nested root (an insert) is a template of its own in the DOM.
    assert_eq!(
        namespaces(
            "const v = <div><svg>{c() && <a href='/' />}</svg></div>;",
            "a"
        ),
        [(HTML, None)]
    );
    // Breakout tags and integration points.
    assert_eq!(
        namespaces(
            "const v = <div><svg><foreignObject><a href='/' /></foreignObject></svg></div>;",
            "a"
        ),
        [(HTML, HTML)]
    );
    assert_eq!(
        namespaces(
            "const v = <div><math><mrow><a href='/' /></mrow></math></div>;",
            "a"
        ),
        [(MATH, MATH)]
    );
    assert_eq!(
        namespaces(
            "const v = <div><math><mi><a href='/' /></mi></math></div>;",
            "a"
        ),
        [(HTML, HTML)]
    );
    // No element made: inside an HTML `textarea`'s or `select`'s content, a nested `form`.
    assert_eq!(
        namespaces(
            "const v = <div><form action='/'><div><form action='/' /></div></form></div>;",
            "form"
        ),
        [(HTML, HTML), (None, None)]
    );
}
