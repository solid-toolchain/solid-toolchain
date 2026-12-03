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
                marked: false,
            }),
            _ => None,
        });
    }
    element.attrs.iter().find_map(|slot| match slot {
        solid_plan::AttrSlot::Write {
            span: at,
            value: solid_plan::PlanExpr::Source(value),
            dynamic,
            marked,
            ..
        } if *at == span => Some(WriteValue::Dynamic {
            source: Some(*value),
            reactive: *dynamic,
            marked: *marked,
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

// ---------------------------------------------------------------------------------------------
// The writers (`solid_plan::effective::Writers`, `ComponentProps`) against the runtime.
// ---------------------------------------------------------------------------------------------

/// The module every generated writers case declares: `v` is 0 when the element is built and
/// turns 1 at the first settle (a timer), so the DOM and hydration runs are read after an update
/// (every spread source below changes with it), and the server's markup before it.
const WRITERS_PRELUDE: &str = r#"import { createSignal } from "solid-js";
const [v, setV] = createSignal(0);
setTimeout(() => setV(1));
const dir = (name, value) => (el) => el.setAttribute(name, value);
const spt = () => (v() ? { TITLE: "x" } : { title: "y" });
const spc = () => (v() ? { CLASS: "x" } : { class: "y" });
const sps = () => (v() ? { style: "left: 3px" } : { STYLE: "bottom: 5px" });
const spk = () => (v() ? { k: "x" } : {});
const proto = { k: "p" };
const Echo = (props) => <i title={String(props.k)} />;
"#;

/// What a sink holds: an attribute's text, a class's tokens, a style's declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    Text(Option<String>),
    Tokens(Vec<String>),
    Declarations(Vec<(String, String)>),
}

/// One writer of the generated cases: its JSX, and what the sink holds when it alone writes it
/// (`server`: in the server's markup; `v`: the state).
struct Generated {
    jsx: &'static str,
    held: fn(server: bool, v: u8) -> Held,
}

fn text(text: &str) -> Held {
    Held::Text(Some(text.to_owned()))
}

fn tokens(tokens: &[&str]) -> Held {
    let mut tokens: Vec<String> = tokens.iter().map(|token| (*token).to_owned()).collect();
    tokens.sort();
    Held::Tokens(tokens)
}

fn declarations(pairs: &[(&str, &str)]) -> Held {
    let mut pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    pairs.sort();
    Held::Declarations(pairs)
}

/// The writers of `title`: static, dynamic, another spelling, the property, a value that turns
/// nullish, an earlier or later spread of either spelling, an inline ref and a directive.
const TITLE_WRITERS: &[Generated] = &[
    Generated {
        jsx: r#"title="s""#,
        held: |_, _| text("s"),
    },
    Generated {
        jsx: r#"title={"d" + v()}"#,
        held: |_, v| text(&format!("d{v}")),
    },
    Generated {
        jsx: r#"TITLE="c""#,
        held: |_, _| text("c"),
    },
    Generated {
        jsx: r#"prop:title={"p" + v()}"#,
        held: |_, v| text(&format!("p{v}")),
    },
    Generated {
        jsx: r#"title={v() ? undefined : "u"}"#,
        held: |_, v| Held::Text((v == 0).then(|| "u".to_owned())),
    },
    Generated {
        jsx: r#"{...spt()}"#,
        held: |_, v| text(if v == 0 { "y" } else { "x" }),
    },
    Generated {
        jsx: r#"ref={(el) => el.setAttribute("title", "r")}"#,
        held: |_, _| text("r"),
    },
    Generated {
        jsx: r#"ref={dir("title", "f")}"#,
        held: |_, _| text("f"),
    },
];

/// The writers of the class: static, dynamic, an object, an array with an object, `className`,
/// a spread of either spelling, and a ref adding a token.
const CLASS_WRITERS: &[Generated] = &[
    Generated {
        jsx: r#"class="a""#,
        held: |_, _| tokens(&["a"]),
    },
    Generated {
        jsx: r#"class={"b" + v()}"#,
        held: |_, v| tokens(&[if v == 0 { "b0" } else { "b1" }]),
    },
    Generated {
        jsx: r#"class={{ on: !!v(), off: !v() }}"#,
        held: |_, v| tokens(&[if v == 0 { "off" } else { "on" }]),
    },
    Generated {
        jsx: r#"class={["base", { k: !v() }]}"#,
        held: |_, v| {
            if v == 0 {
                tokens(&["base", "k"])
            } else {
                tokens(&["base"])
            }
        },
    },
    Generated {
        jsx: r#"className="cn""#,
        held: |_, _| tokens(&["cn"]),
    },
    Generated {
        jsx: r#"{...spc()}"#,
        held: |_, v| tokens(&[if v == 0 { "y" } else { "x" }]),
    },
    Generated {
        jsx: r#"ref={(el) => el.classList.add("ext")}"#,
        held: |_, _| tokens(&["ext"]),
    },
];

/// The writers of the style: a string, objects (dynamic and static), a dynamic string, a
/// spread of either spelling, and a ref setting a property.
const STYLE_WRITERS: &[Generated] = &[
    Generated {
        jsx: r#"style="width: 1px""#,
        held: |_, _| declarations(&[("width", "1px")]),
    },
    Generated {
        jsx: r#"style={{ color: v() ? "red" : "blue" }}"#,
        held: |_, v| declarations(&[("color", if v == 0 { "blue" } else { "red" })]),
    },
    Generated {
        jsx: r#"style={"top: " + v() + "px"}"#,
        held: |_, v| declarations(&[("top", if v == 0 { "0px" } else { "1px" })]),
    },
    Generated {
        jsx: r#"style={{ "margin-top": "2px" }}"#,
        held: |_, _| declarations(&[("margin-top", "2px")]),
    },
    // A static property beside a dynamic one (fable-pr50 D1): the DOM inlines the static ones
    // into the template's merged `style`, the rest is written at runtime.
    Generated {
        jsx: r#"style={{ color: "red", top: v() + "px" }}"#,
        held: |_, v| {
            declarations(&[
                ("color", "red"),
                ("top", if v == 0 { "0px" } else { "1px" }),
            ])
        },
    },
    Generated {
        jsx: r#"style={{ "--x": "1", width: "2px", height: v() + "px" }}"#,
        held: |_, v| {
            declarations(&[
                ("--x", "1"),
                ("width", "2px"),
                ("height", if v == 0 { "0px" } else { "1px" }),
            ])
        },
    },
    Generated {
        jsx: r#"{...sps()}"#,
        held: |_, v| {
            if v == 0 {
                declarations(&[("bottom", "5px")])
            } else {
                declarations(&[("left", "3px")])
            }
        },
    },
    Generated {
        jsx: r#"ref={(el) => { el.style.right = "4px"; }}"#,
        held: |_, _| declarations(&[("right", "4px")]),
    },
];

/// The writers of a component's `k` prop (`Echo` writes `String(props.k)` as its `<i>`'s
/// title): static, dynamic, a spread, a `__proto__`.
const PROP_WRITERS: &[Generated] = &[
    Generated {
        jsx: r#"k="a""#,
        held: |_, _| text("a"),
    },
    Generated {
        jsx: r#"k={"d" + v()}"#,
        held: |_, v| text(&format!("d{v}")),
    },
    Generated {
        jsx: r#"{...spk()}"#,
        held: |_, v| text(if v == 0 { "undefined" } else { "x" }),
    },
    Generated {
        jsx: r#"__proto__={proto}"#,
        held: |_, _| text("p"),
    },
];

/// Every sequence of one to three writers of `pool` (repeats included).
fn sequences(pool: &[Generated]) -> Vec<Vec<usize>> {
    let mut all: Vec<Vec<usize>> = Vec::new();
    let mut last: Vec<Vec<usize>> = vec![Vec::new()];
    for _ in 0..3 {
        let next: Vec<Vec<usize>> = last
            .iter()
            .flat_map(|prefix| {
                (0..pool.len()).map(move |index| {
                    let mut sequence = prefix.clone();
                    sequence.push(index);
                    sequence
                })
            })
            .collect();
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// Which sink a generated case writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Subject {
    Title,
    Class,
    Style,
    Prop,
}

impl Subject {
    fn pool(self) -> &'static [Generated] {
        match self {
            Subject::Title => TITLE_WRITERS,
            Subject::Class => CLASS_WRITERS,
            Subject::Style => STYLE_WRITERS,
            Subject::Prop => PROP_WRITERS,
        }
    }

    /// What the element shows of the sink.
    fn held(self, attributes: &[(String, String)]) -> Held {
        let named = |name: &str| {
            attributes
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        match self {
            Subject::Title | Subject::Prop => Held::Text(named("title")),
            Subject::Class => {
                let mut found: Vec<String> = named("class")
                    .unwrap_or_default()
                    .split_ascii_whitespace()
                    .map(str::to_owned)
                    .collect();
                found.sort();
                found.dedup();
                Held::Tokens(found)
            }
            Subject::Style => {
                let mut found: Vec<(String, String)> = named("style")
                    .unwrap_or_default()
                    .split(';')
                    .filter_map(|declaration| {
                        let (name, value) = declaration.split_once(':')?;
                        Some((name.trim().to_owned(), value.trim().to_owned()))
                    })
                    .collect();
                found.sort();
                Held::Declarations(found)
            }
        }
    }
}

/// A generated case's module.
fn writers_module(subject: Subject, sequence: &[usize]) -> String {
    let pool = subject.pool();
    let attributes: Vec<&str> = sequence.iter().map(|&index| pool[index].jsx).collect();
    let jsx = match subject {
        Subject::Prop => format!("<Echo {} />", attributes.join(" ")),
        _ => format!("<div {} />", attributes.join(" ")),
    };
    format!("{WRITERS_PRELUDE}export const App = () => ({jsx});\n")
}

/// What one scenario of a mode leaves, as trees: the fresh client's after its first settle and
/// after its last step, the server's markup, the hydrating client's after hydration and after
/// its last step; with the run's errors.
fn writers_observed(logs: &serde_json::Value, mode: Mode) -> Option<(Vec<Vec<Node>>, Vec<String>)> {
    let (run, entries): (&str, &[&str]) = match mode {
        Mode::Dom => ("client a:dom", &["dom settled: ", "dom tick 2: "]),
        Mode::DomHydratable => ("hydrate a:domH", &["dom hydrated: ", "dom tick 2: "]),
        Mode::Ssr => ("server a:ssr #", &["html "]),
        Mode::SsrHydratable => ("server a:ssrH", &["html "]),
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
    let trees = entries
        .iter()
        .filter_map(|entry| lines.iter().find_map(|line| line.strip_prefix(entry)))
        .map(parse)
        .collect();
    let errors = lines
        .iter()
        .filter(|line| line.starts_with("error "))
        .map(|line| (*line).to_owned())
        .collect();
    Some((trees, errors))
}

/// For each reason, a case where it is the only one (with `REF_MAY_WRITE` beside `DIRECTIVE`,
/// and the server's `MARKUP` for a spread aside) and the runtime leaves something other than
/// the plan's own guess (the winner, or the last kept writer when there is none): the reason
/// is real.
#[derive(Default)]
struct Witnesses(FxHashMap<&'static str, (bool, String)>);

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn writers_agree_with_the_runtime() {
    use solid_plan::effective::{Reasons, Sink};
    let ours = Backend::parse("ours").unwrap();
    let mut generated: Vec<(Subject, Vec<usize>)> = Vec::new();
    for subject in [
        Subject::Title,
        Subject::Class,
        Subject::Style,
        Subject::Prop,
    ] {
        for sequence in sequences(subject.pool()) {
            // Two `__proto__` props are two in one object literal: a syntax error.
            let proto = |index: &&usize| subject.pool()[**index].jsx.starts_with("__proto__");
            if sequence.iter().filter(proto).count() > 1 {
                continue;
            }
            generated.push((subject, sequence));
        }
    }
    let cases: Vec<CaseInput> = generated
        .iter()
        .enumerate()
        .map(|(index, (subject, sequence))| {
            CaseInput::single(Input {
                path: format!("writers/{index}.jsx").into(),
                filename: format!("writers-{index}.jsx"),
                source: writers_module(*subject, sequence),
                kind: InputKind::Jsx,
            })
        })
        .collect();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        dump: true,
        progress: false,
        fix_check: None,
    };
    let results = run(&cases, &config);
    let (mut decided, mut unknown, mut held_anyway) = (0usize, 0usize, 0usize);
    // Decided style properties held to the runtime.
    let mut properties = 0usize;
    let mut failures = Vec::new();
    let mut witnesses = Witnesses::default();
    // Each case's answer and what the last tree of each mode held, by its JSX.
    let mut seen: FxHashMap<(String, Mode), (Reasons, Option<usize>, Held)> = FxHashMap::default();
    for ((subject, sequence), result) in generated.iter().zip(&results) {
        let module = writers_module(*subject, sequence);
        assert!(!result.crashed(), "{module}: {:?}", result.crash);
        // Its JSX, to name it in a failure.
        let source = module.lines().last().unwrap_or_default().to_owned();
        let pool = subject.pool();
        let (plans, _) = plans(&module);
        let facts = RenderFacts::new(&plans, ModeOptions::default());
        let logs = result.logs.as_ref().expect("the logs");
        let root = plans
            .order
            .iter()
            .map(|key| plans.root(*key))
            .find(|root| {
                root.parent.is_none()
                    && match (&root.node, subject) {
                        (PlanNode::Component(_), Subject::Prop) => true,
                        (
                            PlanNode::Element(element),
                            Subject::Title | Subject::Class | Subject::Style,
                        ) => element.tag == "div",
                        _ => false,
                    }
            })
            .expect("the App's root");
        // The planned writers, in source order: the attributes of the element, or the props of
        // the component (its spreads and `__proto__` included: `Component::props`).
        for mode in [
            Mode::Dom,
            Mode::DomHydratable,
            Mode::Ssr,
            Mode::SsrHydratable,
        ] {
            let Some((trees, errors)) = writers_observed(logs, mode) else {
                failures.push(format!("{source} {mode:?}: no run"));
                continue;
            };
            if !errors.is_empty() {
                failures.push(format!("{source} {mode:?}: {errors:?}"));
                continue;
            }
            let v = u8::from(!mode.server());
            let (writers, index_of): (_, Vec<usize>) = match (&root.node, subject) {
                (PlanNode::Component(component), Subject::Prop) => {
                    let props = facts.component_props(&plans, component.node).unwrap();
                    (props.prop("k"), (0..sequence.len()).collect())
                }
                (PlanNode::Element(element), _) => {
                    let writers = facts.writers(&plans, element.node, mode).unwrap();
                    let sink = match subject {
                        Subject::Title => Sink::attribute("title", "div"),
                        Subject::Class => Sink::Class,
                        Subject::Style => Sink::Style,
                        Subject::Prop => unreachable!(),
                    };
                    // The fact's attribute indexes are the element's attributes in source
                    // order (a spread element's: its entries, then its refs).
                    let effective = facts.effective(&plans, element.node, mode).unwrap();
                    let mut order: Vec<(u32, usize)> = effective
                        .attributes
                        .iter()
                        .enumerate()
                        .map(|(index, attribute)| (attribute.span.start, index))
                        .collect();
                    order.sort_unstable();
                    let mut index_of = vec![0; effective.attributes.len()];
                    for (position, (_, index)) in order.into_iter().enumerate() {
                        index_of[index] = position;
                    }
                    (writers.of(&sink), index_of)
                }
                _ => panic!("{source}: an unexpected root"),
            };
            let element = match subject {
                Subject::Prop => "i",
                _ => "div",
            };
            for tree in &trees {
                let found = descendants(tree, element);
                let [Node::Element { attributes, .. }] = &found[..] else {
                    failures.push(format!("{source} {mode:?}: <{element}> not found once"));
                    continue;
                };
                let held = subject.held(attributes);
                let jsx = source
                    .trim_start_matches("export const App = () => (")
                    .trim_end_matches(");")
                    .to_owned();
                seen.insert(
                    (jsx, mode),
                    (writers.reasons, writers.decided(), held.clone()),
                );
                let expect =
                    |index: usize| (pool[sequence[index_of[index]]].held)(mode.server(), v);
                // Each style property: a decided writer's value is the one held, and a
                // property with no writer and no reason is not held (fable-pr50 D1).
                if let (Subject::Style, PlanNode::Element(element)) = (subject, &root.node) {
                    let all = facts.writers(&plans, element.node, mode).unwrap();
                    let value = |held: &Held, property: &str| match held {
                        Held::Declarations(found) => found
                            .iter()
                            .find(|(name, _)| name == property)
                            .map(|(_, value)| value.clone()),
                        _ => None,
                    };
                    for property in ["width", "color", "top", "margin-top", "--x", "height"] {
                        let of = all.of(&Sink::StyleProperty(property.to_owned()));
                        if let Some(winner) = of.decided() {
                            properties += 1;
                            if value(&held, property) != value(&expect(winner), property) {
                                failures.push(format!(
                                    "{source} {mode:?}: `{property}` decided {winner}, held {held:?}"
                                ));
                            }
                        } else if of.planned.is_empty()
                            && of.whole.is_empty()
                            && of.reasons.is_empty()
                            && value(&held, property).is_some()
                        {
                            failures.push(format!(
                                "{source} {mode:?}: `{property}` has no writer, held {held:?}"
                            ));
                        }
                    }
                }
                if let Some(winner) = writers.decided() {
                    decided += 1;
                    let expected = expect(winner);
                    if held != expected {
                        failures.push(format!(
                            "{source} {mode:?}: decided {winner} ({}), expected {expected:?}, held {held:?}",
                            pool[sequence[index_of[winner]]].jsx
                        ));
                    }
                    continue;
                }
                unknown += 1;
                // The plan's own guess: the winner, else the last kept writer; nothing written
                // when there is none (`undefined` for a prop).
                let guess = writers
                    .winner
                    .or(writers.planned.last().copied())
                    .map(expect)
                    .unwrap_or(match subject {
                        Subject::Title => Held::Text(None),
                        Subject::Prop => text("undefined"),
                        Subject::Class => Held::Tokens(Vec::new()),
                        Subject::Style => Held::Declarations(Vec::new()),
                    });
                if held == guess {
                    held_anyway += 1;
                    continue;
                }
                let reasons = writers.reasons.without(Reasons::MARKUP);
                let only = if reasons == Reasons::REF_MAY_WRITE | Reasons::DIRECTIVE {
                    Some("DIRECTIVE")
                } else if reasons == Reasons::REPEATED | Reasons::ALIAS {
                    // The order of two spellings decides (the parser keeps the first).
                    Some("REPEATED")
                } else if reasons.names().count() == 1 {
                    reasons.names().next()
                } else {
                    None
                };
                if let Some(name) = only {
                    let witness = (
                        writers.winner.is_some(),
                        format!("{source} {mode:?}: held {held:?}, guessed {guess:?}"),
                    );
                    // A witness with a winner the runtime overrides first.
                    let entry = witnesses.0.entry(name).or_insert_with(|| witness.clone());
                    if witness.0 && !entry.0 {
                        *entry = witness;
                    }
                }
            }
        }
    }
    eprintln!(
        "{} cases: {decided} decided answers held to the runtime, {unknown} unknown \
         ({held_anyway} where the plan's guess held anyway)",
        cases.len()
    );
    let mut shown: Vec<_> = witnesses.0.iter().collect();
    shown.sort();
    for (reason, (_, witness)) in shown {
        eprintln!("witness {reason}: {witness}");
    }
    assert!(decided >= 500, "too little decided");
    eprintln!("{properties} decided style properties held to the runtime");
    assert!(properties >= 100, "too few decided style properties");
    // The reviews' seeds: a ref adding a class token beside a static class (sol-facts-pr33
    // #2), an earlier spread re-applying a style string on update (rev-facts-pr25 B1), a
    // repeated class (sol-facts-pr33 #5).
    let at = |jsx: &str, mode: Mode| seen.get(&(jsx.to_owned(), mode)).expect(jsx).clone();
    let (reasons, decided, held) = at(
        r#"<div class="a" ref={(el) => el.classList.add("ext")} />"#,
        Mode::Dom,
    );
    assert_eq!((reasons, decided), (Reasons::REF_MAY_WRITE, None));
    assert_eq!(held, tokens(&["a", "ext"]));
    let (reasons, decided, _) = at(
        r#"<div class="a" ref={(el) => el.classList.add("ext")} />"#,
        Mode::Ssr,
    );
    assert_eq!((reasons, decided), (Reasons::NONE, Some(0)));
    let (reasons, _, held) = at(r#"<div {...sps()} style="width: 1px" />"#, Mode::Dom);
    assert!(reasons.contains(Reasons::SPREAD_BEFORE), "{reasons:?}");
    assert_eq!(held, declarations(&[("width", "1px")]));
    let (reasons, _, held) = at(
        r#"<div {...sps()} style="width: 1px" ref={(el) => { el.style.right = "4px"; }} />"#,
        Mode::Dom,
    );
    assert!(
        reasons.contains(Reasons::SPREAD_BEFORE | Reasons::REF_MAY_WRITE),
        "{reasons:?}"
    );
    // The spread's update wrote the style string again, over the ref's property.
    assert_eq!(held, declarations(&[("width", "1px")]));
    for mode in [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ] {
        let (reasons, decided, _) = at(r#"<div class="a" class={"b" + v()} />"#, mode);
        assert_eq!((reasons, decided), (Reasons::NONE, Some(1)), "{mode:?}");
    }
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures.join("\n")
    );
    for reason in [
        "SPREAD_BEFORE",
        "SPREAD_AFTER",
        "REF_MAY_WRITE",
        "DIRECTIVE",
        "REPEATED",
        "ALIAS",
        "PROTO",
    ] {
        assert!(witnesses.0.contains_key(reason), "no witness of {reason}");
    }
}
