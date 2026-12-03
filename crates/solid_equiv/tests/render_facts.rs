//! The render facts (`solid_plan::effective`) against the runtime, on the reviews'
//! inputs (`solid_diff/tests/review/mod.rs`): each case runs through the harness (jsdom, the
//! pinned Solid runtime) in every web scenario, and every affirmative answer of the facts is
//! held to what the runtime leaves:
//!
//! - a final attribute with a value known at compile time is on the element with that value
//!   (the fresh client's DOM for `Dom`, the adopted DOM for `DomHydratable`, the parsed server
//!   HTML for `Ssr`/`SsrHydratable`);
//! - a final spread source written as a literal of string properties leaves each of them;
//! - an attribute omitted for a value that writes nothing (`false`, a namespace root's `xmlns`,
//!   `$key` as the server's `_key`) is absent, the adopted element of a hydrating client too;
//! - a value the facts call evaluated (or not) is (or is not), as `mark()` logs it;
//! - a known content writer is what the element holds: no children for none, the text of a
//!   final `textContent` or promoted `children` attribute, its rendered children for the JSX
//!   children (a `<noscript>`'s server markup excepted: a browser with scripting parses it as
//!   text);
//! - a text content writer (`textContent`, `innerText`) leaves no element child;
//! - an element the facts say is in its root's tree is there, under the root element the
//!   runtime mounted (which root mounts is not a fact): the top-level root the runtime's tree
//!   holds alone, and every other top-level root whose tag that tree holds exactly once (a
//!   same-module component or top-level element mounted into another root's tree). Outside
//!   the fresh client, where no tree is claimed, such a root's own attributes are checked,
//!   and those of every other emitted element whose tag the module plans once and the
//!   runtime's tree holds once (wherever the parser put it).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

#[path = "../../solid_diff/tests/review/mod.rs"]
mod review;

use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::Document;
use solid_plan::effective::{
    ContentKey, ContentWriter, Effective, Fate, Mode, ModeOptions, Omission, RenderFacts,
    WritePath, WriteValue,
};
use solid_plan::{Confident, PlanNode, Plans};
use solid_semantic::{AnalysisOptions, Needs};

/// A node of the harness's serialized DOM or HTML.
#[derive(Debug)]
enum Node {
    Element {
        tag: String,
        attributes: Vec<(String, String)>,
        children: Vec<Node>,
    },
    Text(String),
}

/// Parses the harness's serialization: `<tag a="v" .prop=v>`, `</tag>`, `"text"`, `<!--c-->`.
fn parse(text: &str) -> Vec<Node> {
    fn json_string(text: &str, at: &mut usize) -> String {
        let bytes = text.as_bytes();
        let start = *at;
        *at += 1;
        while bytes[*at] != b'"' {
            if bytes[*at] == b'\\' {
                *at += 1;
            }
            *at += 1;
        }
        *at += 1;
        serde_json::from_str(&text[start..*at]).expect("a JSON string")
    }
    fn nodes(text: &str, at: &mut usize) -> Vec<Node> {
        let mut out = Vec::new();
        while *at < text.len() {
            let rest = &text[*at..];
            if rest.starts_with("</") {
                *at += rest.find('>').unwrap() + 1;
                return out;
            }
            if rest.starts_with("<!--") {
                *at += rest.find("-->").unwrap() + 3;
                continue;
            }
            if rest.starts_with('"') {
                out.push(Node::Text(json_string(text, at)));
                continue;
            }
            assert!(rest.starts_with('<'), "{text} @ {rest}");
            *at += 1;
            let end = text[*at..].find([' ', '>']).unwrap() + *at;
            let tag = text[*at..end].to_owned();
            *at = end;
            let mut attributes = Vec::new();
            while text.as_bytes()[*at] == b' ' {
                *at += 1;
                let eq = text[*at..].find('=').unwrap() + *at;
                let name = text[*at..eq].to_owned();
                *at = eq + 1;
                let value = if text.as_bytes()[*at] == b'"' {
                    json_string(text, at)
                } else {
                    // An unquoted property value may hold a described node (`<option>`).
                    let mut depth = 0usize;
                    let end = text[*at..]
                        .char_indices()
                        .find(|(_, c)| match c {
                            '<' => {
                                depth += 1;
                                false
                            }
                            '>' if depth > 0 => {
                                depth -= 1;
                                false
                            }
                            ' ' | '>' => true,
                            _ => false,
                        })
                        .unwrap()
                        .0
                        + *at;
                    let value = text[*at..end].to_owned();
                    *at = end;
                    value
                };
                if !name.starts_with('.') && !hydration_key(&name) {
                    attributes.push((name, value));
                }
            }
            *at += 1;
            let children = nodes(text, at);
            out.push(Node::Element {
                tag,
                attributes,
                children,
            });
        }
        out
    }
    nodes(text, &mut 0)
}

/// Whether `children` are the text `text`: an empty text leaves no node.
/// Whether `name` is a hydration key (`_hk`, `data-hk`) in some spelling, which the
/// serialization drops: the element's own value of it is not seen.
fn hydration_key(name: &str) -> bool {
    name.eq_ignore_ascii_case("_hk") || name.eq_ignore_ascii_case("data-hk")
}

fn holds_text(children: &[Node], text: &str) -> bool {
    match children {
        [] => text.is_empty(),
        [Node::Text(found)] => found == text,
        _ => false,
    }
}

/// Every element of `nodes` and their descendants whose tag is `tag` (ASCII case folded).
fn descendants<'a>(nodes: &'a [Node], tag: &str) -> Vec<&'a Node> {
    let mut found = Vec::new();
    for node in nodes {
        if let Node::Element {
            tag: at, children, ..
        } = node
        {
            if at.eq_ignore_ascii_case(tag) {
                found.push(node);
            }
            found.extend(descendants(children, tag));
        }
    }
    found
}

/// The elements of `node` and its descendants, in source order.
fn planned_elements<'p>(node: &'p PlanNode, found: &mut Vec<&'p solid_plan::Element>) {
    match node {
        PlanNode::Element(element) => {
            found.push(element);
            for child in &element.children {
                planned_elements(child, found);
            }
        }
        PlanNode::Component(component) => {
            for child in &component.children {
                if let solid_plan::ComponentChild::Node(node) = child {
                    planned_elements(node, found);
                }
            }
        }
        PlanNode::Fragment(fragment) => {
            for child in &fragment.children {
                if let solid_plan::FragmentChild::Node(node) = child {
                    planned_elements(node, found);
                }
            }
        }
        PlanNode::Text { .. } | PlanNode::Insert(_) | PlanNode::Foreign(_) => {}
    }
}

fn elements(nodes: &[Node]) -> Vec<&Node> {
    nodes
        .iter()
        .filter(|node| matches!(node, Node::Element { .. }))
        .collect()
}

/// The plans of `source` as the compile builds them, and every node's span.
fn plans(source: &str) -> (Plans, FxHashMap<NodeId, Span>) {
    let defaults = solidjs_compiler::CompileOptions::default();
    let allocator = Allocator::default();
    let mut module = solid_syntax::parse(&allocator, &Document::new(source, "case.jsx")).unwrap();
    solid_syntax::normalize_jsx_attribute_values(&allocator, &mut module.program);
    let options = AnalysisOptions {
        static_marker: &defaults.static_marker,
        built_ins: &defaults.built_ins,
        lower_show: Some(&defaults.module_name),
        wrap_conditionals: true,
        memo_wrapper: true,
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(
        &module,
        Needs::STATIC_VALUES
            | Needs::JSX
            | Needs::BUILTIN_SHADOWING
            | Needs::SHOW
            | Needs::TAKEN_NAMES,
        &options,
    );
    let plans = solid_plan::build(&module, &facts, &options).unwrap();
    struct Spans(FxHashMap<NodeId, Span>);
    impl<'a> Visit<'a> for Spans {
        fn enter_node(&mut self, kind: AstKind<'a>) {
            self.0.insert(kind.node_id(), kind.span());
        }
    }
    let mut spans = Spans(FxHashMap::default());
    spans.visit_program(&module.program);
    (plans, spans.0)
}

/// What one scenario left: its tree, and the `mark()` arguments it logged.
struct Observed {
    tree: Vec<Node>,
    marks: Vec<String>,
}

/// The scenario of each mode in the harness's logs, and the entry its tree is read from.
fn observed(logs: &serde_json::Value, mode: Mode) -> Option<Observed> {
    let (run, entry) = match mode {
        Mode::Dom => ("client a:dom", "dom settled: "),
        Mode::DomHydratable => ("hydrate a:domH", "dom hydrated: "),
        Mode::Ssr => ("server a:ssr #", "html "),
        Mode::SsrHydratable => ("server a:ssrH", "html "),
        Mode::Universal => return None,
    };
    let (_, lines) = logs
        .as_object()?
        .iter()
        .find(|(name, _)| name.starts_with(run))?;
    let lines: Vec<&str> = lines
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .collect();
    let tree = lines.iter().find_map(|line| line.strip_prefix(entry))?;
    let marks = lines
        .iter()
        .filter_map(|line| line.strip_prefix("order log mark "))
        .map(str::to_owned)
        .collect();
    Some(Observed {
        tree: parse(tree),
        marks,
    })
}

/// The value an attribute shows for a write known at compile time; `None` for one that is not.
fn shown(value: &WriteValue) -> Option<Option<String>> {
    match value {
        WriteValue::Bare | WriteValue::Folded(Confident::Bool(true)) => Some(Some(String::new())),
        WriteValue::Folded(Confident::Bool(false)) | WriteValue::Nullish => Some(None),
        WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) => {
            Some(Some(text.clone()))
        }
        // As JavaScript formats it (`-0` is "0").
        WriteValue::Folded(Confident::Num(number)) => {
            Some(Some(solid_semantic::static_value::format_number(*number)))
        }
        WriteValue::Dynamic { .. } => None,
    }
}

struct Checker<'a> {
    case: &'a str,
    source: &'a str,
    mode: Mode,
    plans: &'a Plans,
    facts: &'a RenderFacts,
    spans: &'a FxHashMap<NodeId, Span>,
    observed: &'a Observed,
    checked: usize,
    failures: Vec<String>,
}

impl Checker<'_> {
    fn fail(&mut self, what: String) {
        self.failures
            .push(format!("{} {:?}: {what}", self.case, self.mode));
    }

    /// The argument of `mark("x")` when the value is that call.
    fn mark(&self, value: &WriteValue) -> Option<String> {
        let WriteValue::Dynamic {
            source: Some(source),
            ..
        } = value
        else {
            return None;
        };
        let span = self.spans.get(&source.0)?;
        let text = &self.source[span.start as usize..span.end as usize];
        let inner = text.strip_prefix("mark(\"")?.strip_suffix("\")")?;
        Some(inner.to_owned())
    }

    fn element(&mut self, element: &solid_plan::Element, node: &Node) {
        let Node::Element {
            tag,
            attributes,
            children,
        } = node
        else {
            return self.fail(format!("<{}> rendered, a text found", element.tag));
        };
        if !tag.eq_ignore_ascii_case(&element.tag) {
            return self.fail(format!("<{}> rendered, <{tag}> found", element.tag));
        }
        let effective: &Effective = self
            .facts
            .effective(self.plans, element.node, self.mode)
            .expect("a fact");
        let attribute = |name: &str| {
            attributes
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        for (index, fact) in effective.attributes.iter().enumerate() {
            // Evaluation, as `mark()` logs it (in the attribute's value or its shadowed one).
            if let Some(evaluated) = fact.evaluated()
                && let Some(value) = element_value(element, index, effective)
                && let Some(mark) = self.mark(&value)
            {
                self.checked += 1;
                if self.observed.marks.contains(&mark) != evaluated {
                    self.fail(format!(
                        "`{}` evaluated: {evaluated}, logged: {}",
                        fact.name, !evaluated
                    ));
                }
            }
            match fact.fate {
                Fate::Final => {
                    // A spread source of known keys: each of them is on the element.
                    if fact.name == "..." {
                        for (key, value) in self.source_literal(fact) {
                            self.checked += 1;
                            let found = attribute(&key);
                            if found.as_deref() != Some(value.as_str()) {
                                self.fail(format!(
                                    "final source writes {key}={value:?}, the element has {found:?}"
                                ));
                            }
                        }
                    }
                    for write in &fact.writes {
                        // A final promoted `children` attribute of known text is the content.
                        if write.path == WritePath::Content(ContentKey::Children)
                            && let Some(Some(text)) = shown(&write.value)
                        {
                            self.checked += 1;
                            let holds = holds_text(children, &text);
                            if !holds {
                                self.fail(format!(
                                    "final `children` {text:?}, <{}> holds {children:?}",
                                    element.tag
                                ));
                            }
                        }
                        let attribute_write = match &write.path {
                            WritePath::Template | WritePath::Server { .. } => true,
                            WritePath::Dom { shape, .. } => matches!(
                                shape,
                                solid_plan::effective::dom::WriteShape::SetAttribute(_)
                            ),
                            _ => false,
                        };
                        let target = write.target.as_str();
                        if !attribute_write
                            || target.contains(':')
                            || matches!(target, "class" | "style" | "...")
                        {
                            continue;
                        }
                        let Some(expected) = shown(&write.value) else {
                            continue;
                        };
                        // The serialization drops the hydration keys in any spelling.
                        if hydration_key(target) {
                            continue;
                        }
                        self.checked += 1;
                        let found = attribute(target);
                        if found != expected {
                            self.fail(format!(
                                "`{}` final {expected:?}, the element has {found:?}",
                                fact.name
                            ));
                        }
                    }
                }
                // Omitted: absent, on a fresh client, in the server's markup and on what a
                // hydrating client adopts (`$key` is the server's `_key`).
                Fate::Omitted(omission @ (Omission::False | Omission::Xmlns | Omission::Key)) => {
                    if hydration_key(&fact.name) {
                        continue;
                    }
                    self.checked += 1;
                    let name = if omission == Omission::Key {
                        "_key"
                    } else {
                        &fact.name
                    };
                    if let Some(found) = attribute(name) {
                        self.fail(format!(
                            "`{}` omitted, the element has {found:?}",
                            fact.name
                        ));
                    }
                }
                _ => {}
            }
        }
        // The content.
        let rendered = self.facts.in_root_tree(self.plans, element.node, self.mode);
        // A text writer leaves no element child, whatever its value.
        if let ContentWriter::Attribute {
            key: ContentKey::TextContent | ContentKey::InnerText,
            ..
        } = effective.content.writer
        {
            self.checked += 1;
            if !elements(children).is_empty() {
                self.fail(format!(
                    "<{}> content is text, it holds {children:?}",
                    element.tag
                ));
            }
        }
        match effective.content.writer {
            ContentWriter::None if rendered == Some(true) => {
                self.checked += 1;
                if !children.is_empty() {
                    self.fail(format!(
                        "<{}> has no content, it holds {children:?}",
                        element.tag
                    ));
                }
            }
            ContentWriter::Attribute {
                index,
                key: ContentKey::TextContent,
            } if effective.attributes[index].is_final() => {
                if let Some(Some(text)) = effective.attributes[index]
                    .writes
                    .first()
                    .and_then(|write| shown(&write.value))
                {
                    self.checked += 1;
                    let holds = holds_text(children, &text);
                    if !holds {
                        self.fail(format!(
                            "<{}> holds {children:?}, not {text:?}",
                            element.tag
                        ));
                    }
                }
            }
            _ => {}
        }
        // The children the facts say render, among the element's: matched in order when the
        // element's children are all elements and text (each element child is then one of
        // the elements it holds).
        let planned: Vec<(&solid_plan::Element, bool)> = element
            .children
            .iter()
            .filter_map(|child| match child {
                PlanNode::Element(child) => Some((
                    child,
                    self.facts.in_root_tree(self.plans, child.node, self.mode) == Some(true),
                )),
                _ => None,
            })
            .collect();
        // A browser with scripting parses a `<noscript>`'s markup as text (the facts' server
        // answers are about the markup; see the module documentation).
        if !planned.iter().any(|(_, rendered)| *rendered)
            || (self.mode.server() && element.tag == "noscript")
        {
            return;
        }
        let only_elements_and_text = element
            .children
            .iter()
            .all(|child| matches!(child, PlanNode::Element(_) | PlanNode::Text { .. }));
        let found = elements(children);
        if !only_elements_and_text {
            return;
        }
        if found.len() != planned.len() {
            self.fail(format!(
                "<{}> renders {} elements, holds {}",
                element.tag,
                planned.len(),
                found.len()
            ));
            return;
        }
        for ((child, rendered), node) in planned.into_iter().zip(found) {
            if rendered {
                self.element(child, node);
            }
        }
    }
}

impl Checker<'_> {
    /// The keys and string values of a spread source written as a literal of string
    /// properties (`{...{href: "x"}}`); empty for any other source.
    fn source_literal(&self, fact: &solid_plan::effective::EffectiveAttr) -> Vec<(String, String)> {
        let text = &self.source[fact.span.start as usize..fact.span.end as usize];
        let Some(body) = text
            .strip_prefix("{...{")
            .and_then(|text| text.strip_suffix("}}"))
        else {
            return Vec::new();
        };
        let mut pairs = Vec::new();
        for property in body.split(',') {
            let Some((key, value)) = property.split_once(':') else {
                return Vec::new();
            };
            let (key, value) = (key.trim(), value.trim());
            let Some(value) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
                return Vec::new();
            };
            if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || key.starts_with("on")
                || matches!(key, "children" | "innerHTML" | "textContent" | "innerText")
                || value.contains('"')
            {
                return Vec::new();
            }
            pairs.push((key.to_owned(), value.to_owned()));
        }
        pairs
    }
}

/// The value of attribute `index` of the fact as written (a shadowed one's too).
fn element_value(
    element: &solid_plan::Element,
    index: usize,
    effective: &Effective,
) -> Option<WriteValue> {
    if let Some(write) = effective.attributes[index].writes.first() {
        return Some(write.value.clone());
    }
    // A dropped attribute has no write: its value as written.
    let span = effective.attributes[index].span;
    if let Some(spread) = &element.spread {
        return spread.entries.iter().find_map(|entry| match entry {
            solid_plan::SpreadEntry::Prop {
                span: at,
                value: solid_plan::SpreadValue::Expression { value, dynamic, .. },
                ..
            } if *at == span => Some(WriteValue::Dynamic {
                source: Some(*value),
                reactive: *dynamic,
            }),
            _ => None,
        });
    }
    element.attrs.iter().find_map(|slot| match slot {
        solid_plan::AttrSlot::Write {
            span: at,
            value: solid_plan::PlanExpr::Source(value),
            dynamic,
            ..
        } if *at == span => Some(WriteValue::Dynamic {
            source: Some(*value),
            reactive: *dynamic,
        }),
        _ => None,
    })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn render_facts_agree_with_the_runtime() {
    let ours = Backend::parse("ours").unwrap();
    let cases: Vec<CaseInput> = review::CASES
        .iter()
        .map(|(name, jsx)| {
            CaseInput::single(Input {
                path: format!("review/{name}.jsx").into(),
                filename: format!("{name}.jsx"),
                source: review::module(jsx),
                kind: InputKind::Jsx,
            })
        })
        .collect();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let results = run(&cases, &config);
    let (mut checked, mut ran, mut failures) = (0usize, 0usize, Vec::new());
    for ((name, jsx), result) in review::CASES.iter().zip(&results) {
        assert!(!result.crashed(), "{name}: {:?}", result.crash);
        let source = review::module(jsx);
        let (plans, spans) = plans(&source);
        let facts = RenderFacts::new(&plans, ModeOptions::default());
        let logs = result.logs.as_ref().expect("the logs");
        // The top-level roots: which one the App returns is not a fact (a conditional, a
        // discarded value); the one whose element the runtime mounted is checked, when only one
        // has that tag.
        let roots: Vec<&solid_plan::Element> = plans
            .order
            .iter()
            .map(|key| plans.root(*key))
            .filter(|root| root.parent.is_none())
            .filter_map(|root| match &root.node {
                PlanNode::Element(element) => Some(element),
                _ => None,
            })
            .collect();
        // Every element the module plans, in any root.
        let mut planned = Vec::new();
        for key in &plans.order {
            planned_elements(&plans.root(*key).node, &mut planned);
        }
        let mut seen = rustc_hash::FxHashSet::default();
        planned.retain(|element| seen.insert(element.node));
        for mode in [
            Mode::Dom,
            Mode::DomHydratable,
            Mode::Ssr,
            Mode::SsrHydratable,
        ] {
            let Some(observed) = observed(logs, mode) else {
                continue;
            };
            ran += 1;
            let mut checker = Checker {
                case: name,
                source: &source,
                mode,
                plans: &plans,
                facts: &facts,
                spans: &spans,
                observed: &observed,
                checked: 0,
                failures: Vec::new(),
            };
            // The harness parses the server's markup (and hydrates it) inside a container
            // element, where the HTML parser drops a document shell's tags: what it shows of a
            // shell root is not the document's.
            // A root is checked when the facts place its outermost element in its tree: on a
            // fresh client `Some(true)`; elsewhere (no tree is claimed there) when it is
            // emitted at all.
            let placed = |element: &solid_plan::Element| match mode {
                Mode::Dom => facts.in_root_tree(&plans, element.node, mode) == Some(true),
                _ => facts.in_root_tree(&plans, element.node, mode) != Some(false),
            };
            let shell = |element: &solid_plan::Element| {
                mode != Mode::Dom && matches!(element.tag.as_str(), "html" | "head" | "body")
            };
            let mut mounted = None;
            if let [node @ Node::Element { tag, .. }] = &elements(&observed.tree)[..]
                && let [element] = &roots
                    .iter()
                    .filter(|element| element.tag.eq_ignore_ascii_case(tag))
                    .collect::<Vec<_>>()[..]
                && placed(element)
                && !shell(element)
            {
                mounted = Some(element.node);
                checker.element(element, node);
            }
            // Every other top-level root (a same-module component, a top-level element) whose
            // tag the runtime's tree holds exactly once: that element is the root's own, as
            // the runtime mounted it into another root's tree.
            for element in &roots {
                if Some(element.node) == mounted || !placed(element) || shell(element) {
                    continue;
                }
                if let [node] = &descendants(&observed.tree, &element.tag)[..] {
                    checker.element(element, node);
                }
            }
            // Outside the fresh client, where no tree is claimed, every other emitted element
            // whose tag the module plans once and the runtime's tree holds once: that element
            // is the planned one, wherever the parser put it (raw server HTML may move it into
            // another element's attribute or text).
            if mode != Mode::Dom {
                for element in &planned {
                    if roots.iter().any(|root| root.node == element.node)
                        || facts.in_root_tree(&plans, element.node, mode) == Some(false)
                        || shell(element)
                        || planned
                            .iter()
                            .filter(|other| other.tag.eq_ignore_ascii_case(&element.tag))
                            .count()
                            != 1
                    {
                        continue;
                    }
                    if let [node] = &descendants(&observed.tree, &element.tag)[..] {
                        checker.element(element, node);
                    }
                }
            }
            checked += checker.checked;
            failures.extend(checker.failures);
        }
    }
    eprintln!(
        "{} cases, {ran} runs, {checked} answers held to the runtime",
        cases.len()
    );
    assert!(ran >= 100 && checked >= 100, "too little checked");
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
