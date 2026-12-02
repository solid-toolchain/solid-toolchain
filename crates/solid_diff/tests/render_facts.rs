//! The render facts (`solid_plan::effective`) against what the compiler emits, over every
//! in-repo JSX input, in the DOM and server modes, hydratable or not.
//!
//! The facts are read from the attribute planning the emitters lay elements out with, so the
//! two cannot disagree on what is planned; this checks what the facts compose from it. Each
//! attribute value written as an expression is located in the output through the source map:
//!
//! - an attribute the fact says is evaluated (written, or read by a spread) has a copy of its
//!   value in the output;
//! - an attribute the fact says is not emitted (shadowed by a later one, or omitted in the
//!   mode) has none;
//! - an element the fact says the mode does not emit (in a dropped value, or in children its
//!   parent's content replaces) has none;
//! - the verdicts are the compile's: none where it succeeds, the one it reports where it
//!   refuses for a verdict's code.
//!
//! Left out: the branches of a lowered `<Show>` (lowered again where the ternary is). The
//! second review's inputs are checked the same way, and against the runtime in `solid_equiv`.

use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_diff::{Input, InputKind};
use solid_kernel::Document;
use solid_plan::effective::{Mode, ModeOptions, RenderFacts, WriteValue};
use solid_plan::{AttrSlot, PlanExpr, PlanNode, Plans, SpreadEntry};
use solid_semantic::{AnalysisOptions, Needs};
use solidjs_compiler::{CompileOptions, Generate, compile};

mod review;

fn inputs() -> Vec<Input> {
    solid_diff::inputs::discover()
        .into_iter()
        .filter(|input| !input.in_corpus() && input.kind == InputKind::Jsx)
        // The server-function pass rewrites the tree before the plans are built.
        .filter(|input| !input.source.contains("use server"))
        .collect()
}

/// The plans of `source` under the compile's default analysis options, and every node's span.
fn plans(input: &Input) -> Option<(Plans, FxHashMap<NodeId, Span>)> {
    let defaults = CompileOptions::default();
    let allocator = Allocator::default();
    let mut module =
        solid_syntax::parse(&allocator, &Document::new(&input.source, &input.filename)).ok()?;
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
    let plans = solid_plan::build(&module, &facts, &options).ok()?;
    struct Spans(FxHashMap<NodeId, Span>);
    impl<'a> Visit<'a> for Spans {
        fn enter_node(&mut self, kind: AstKind<'a>) {
            self.0.insert(kind.node_id(), kind.span());
        }
    }
    let mut spans = Spans(FxHashMap::default());
    spans.visit_program(&module.program);
    Some((plans, spans.0))
}

/// The source byte offsets the output's map points at, sorted.
fn mapped(source: &str, map: &str) -> Vec<u32> {
    let mut offsets = FxHashMap::default();
    let (mut line, mut column) = (0u32, 0u32);
    for (offset, ch) in source.char_indices() {
        offsets.insert((line, column), offset as u32);
        if ch == '\n' {
            line += 1;
            column = 0;
        } else {
            column += ch.len_utf16() as u32;
        }
    }
    let map = oxc_sourcemap::SourceMap::from_json_string(map).expect("a source map");
    let mut mapped: Vec<u32> = map
        .get_tokens()
        .filter_map(|token| {
            offsets
                .get(&(token.get_src_line(), token.get_src_col()))
                .copied()
        })
        .collect();
    mapped.sort_unstable();
    mapped.dedup();
    mapped
}

/// Whether some mapped offset lies in `span`: a copy of (part of) it is in the output.
fn copied(mapped: &[u32], span: Span) -> bool {
    let at = mapped.partition_point(|offset| *offset < span.start);
    mapped.get(at).is_some_and(|offset| *offset < span.end)
}

/// Each attribute of each element, in the fact's order, with the expression its value is.
fn sources(plans: &Plans) -> FxHashMap<NodeId, Vec<Option<NodeId>>> {
    fn walk(node: &PlanNode, out: &mut FxHashMap<NodeId, Vec<Option<NodeId>>>) {
        match node {
            PlanNode::Element(element) => {
                let source = |value: &PlanExpr| match value {
                    PlanExpr::Source(value) => Some(value.0),
                    PlanExpr::Folded(_) | PlanExpr::Synth(_) | PlanExpr::Show(_) => None,
                };
                let slot = |slot: &AttrSlot| match slot {
                    AttrSlot::Inline { expression, .. } => {
                        expression.and_then(|(value, literal)| (!literal).then_some(value.0))
                    }
                    AttrSlot::Write { value, .. } => source(value),
                    AttrSlot::Event { handler, .. } => source(&handler.value),
                    AttrSlot::Ref(shape) => source(&shape.value),
                    AttrSlot::Children(children) => children
                        .child
                        .as_ref()
                        .and_then(|child| source(&child.value)),
                };
                let values =
                    match &element.spread {
                        Some(spread) => {
                            spread
                                .entries
                                .iter()
                                .map(|entry| match entry {
                                    SpreadEntry::Source { value, .. } => Some(value.0),
                                    SpreadEntry::Prop { value, .. }
                                    | SpreadEntry::Key { value, .. } => match value {
                                        solid_plan::SpreadValue::Expression { value, .. } => {
                                            Some(value.0)
                                        }
                                        solid_plan::SpreadValue::Bare
                                        | solid_plan::SpreadValue::Text(_) => None,
                                    },
                                })
                                .chain(element.attrs.iter().filter_map(
                                    |attribute| match attribute {
                                        AttrSlot::Ref(shape) => Some(source(&shape.value)),
                                        _ => None,
                                    },
                                ))
                                .collect()
                        }
                        None => element.attrs.iter().map(slot).collect(),
                    };
                out.insert(element.node, values);
                for child in &element.children {
                    walk(child, out);
                }
            }
            PlanNode::Component(component) => {
                for child in &component.children {
                    if let solid_plan::ComponentChild::Node(node) = child {
                        walk(node, out);
                    }
                }
            }
            PlanNode::Fragment(fragment) => {
                for child in &fragment.children {
                    if let solid_plan::FragmentChild::Node(node) = child {
                        walk(node, out);
                    }
                }
            }
            PlanNode::Text { .. } | PlanNode::Insert(_) | PlanNode::Foreign(_) => {}
        }
    }
    let mut out = FxHashMap::default();
    for root in plans.roots.values() {
        walk(&root.node, &mut out);
    }
    out
}

/// The elements of a lowered `<Show>`'s branch: lowered again where the ternary is, a
/// callback's parameter reads replaced by copies of `when`, so the map does not locate their
/// values where they are written.
fn lowered_show_elements(plans: &Plans) -> rustc_hash::FxHashSet<NodeId> {
    let mut lowered = rustc_hash::FxHashSet::default();
    for (key, root) in &plans.roots {
        let mut in_show = matches!(
            key,
            solid_plan::RootKey::ShowBody { .. } | solid_plan::RootKey::ShowCallbackBody { .. }
        );
        let mut parent = root.parent;
        while let Some(at) = parent {
            in_show |= matches!(
                at,
                solid_plan::RootKey::ShowBody { .. } | solid_plan::RootKey::ShowCallbackBody { .. }
            );
            parent = plans.root(at).parent;
        }
        if in_show {
            fn collect(node: &PlanNode, out: &mut rustc_hash::FxHashSet<NodeId>) {
                if let PlanNode::Element(element) = node {
                    out.insert(element.node);
                    for child in &element.children {
                        collect(child, out);
                    }
                }
            }
            collect(&root.node, &mut lowered);
        }
    }
    lowered
}

/// The object literal values every property of which is known at compile time.
fn confident_objects(plans: &Plans) -> rustc_hash::FxHashSet<NodeId> {
    fn walk(node: &PlanNode, out: &mut rustc_hash::FxHashSet<NodeId>) {
        let PlanNode::Element(element) = node else {
            match node {
                PlanNode::Component(component) => {
                    for child in &component.children {
                        if let solid_plan::ComponentChild::Node(node) = child {
                            walk(node, out);
                        }
                    }
                }
                PlanNode::Fragment(fragment) => {
                    for child in &fragment.children {
                        if let solid_plan::FragmentChild::Node(node) = child {
                            walk(node, out);
                        }
                    }
                }
                _ => {}
            }
            return;
        };
        for slot in &element.attrs {
            if let AttrSlot::Write {
                value: PlanExpr::Source(value),
                object,
                class_array,
                ..
            } = slot
            {
                let object = object
                    .as_deref()
                    .or(class_array.as_deref().map(|array| &array.object));
                if object.is_some_and(|object| {
                    object
                        .properties
                        .iter()
                        .all(|property| property.evaluated.is_some())
                }) {
                    out.insert(value.0);
                }
            }
        }
        for child in &element.children {
            walk(child, out);
        }
    }
    let mut out = rustc_hash::FxHashSet::default();
    for root in plans.roots.values() {
        walk(&root.node, &mut out);
    }
    out
}

/// What the agreement checks counted.
#[derive(Default)]
struct Agreement {
    files: usize,
    evaluated: usize,
    dropped: usize,
    unrendered: usize,
    verdicts: usize,
    failures: Vec<String>,
}

const MODES: [(Mode, Generate, bool); 4] = [
    (Mode::Dom, Generate::Dom, false),
    (Mode::DomHydratable, Generate::Dom, true),
    (Mode::Ssr, Generate::Ssr, false),
    (Mode::SsrHydratable, Generate::Ssr, true),
];

/// The facts of one input against its output in every web mode.
fn agree(input: &Input, out: &mut Agreement) {
    let Some((plans, spans)) = plans(input) else {
        return;
    };
    if plans.is_empty() {
        return;
    }
    out.files += 1;
    let values = sources(&plans);
    let confident_objects = confident_objects(&plans);
    let lowered = lowered_show_elements(&plans);
    let facts = RenderFacts::new(&plans, ModeOptions::default());
    for (mode, generate, hydratable) in MODES {
        let options = CompileOptions {
            filename: Some(input.filename.clone()),
            generate,
            hydratable,
            source_map: true,
            ..CompileOptions::default()
        };
        let line = |span: Span| input.source[..span.start as usize].matches('\n').count() + 1;
        // The verdicts are the compile's: a compile that succeeds has none on an element it
        // emits; one refused for a verdict's code has that verdict where it reports.
        let verdicts: Vec<(&'static str, u32)> = facts
            .all(&plans, mode)
            .flat_map(|(node, _)| facts.verdicts(&plans, node, mode))
            .map(|verdict| (verdict.code(), verdict.span().start))
            .collect();
        let compiled = compile(&input.source, &options);
        match &compiled {
            Ok(_) => {
                if let Some((code, start)) = verdicts.first() {
                    out.failures.push(format!(
                        "{}:{} {mode:?} verdict {code} but the compile succeeds",
                        input.key(),
                        line(Span::new(*start, *start))
                    ));
                }
            }
            Err(error) => {
                if let Some(diagnostic) = error.diagnostic()
                    && matches!(
                        diagnostic.code.as_str(),
                        "solid/removed-attribute" | solid_plan::OPTION_VALUE_JSX
                    )
                {
                    out.verdicts += 1;
                    if !verdicts.contains(&(diagnostic.code.as_str(), diagnostic.start)) {
                        out.failures.push(format!(
                            "{}:{} {mode:?} the compile refuses ({}) without that verdict",
                            input.key(),
                            line(Span::new(diagnostic.start, diagnostic.end)),
                            diagnostic.code
                        ));
                    }
                }
            }
        }
        let Ok(output) = compiled else {
            continue;
        };
        let Some(map) = output.source_map.as_deref() else {
            continue;
        };
        let mapped = mapped(&input.source, map);
        for (node, effective) in facts.all(&plans, mode) {
            if lowered.contains(&node) {
                continue;
            }
            if facts.emitted(&plans, node, mode) == Some(false) {
                out.unrendered += 1;
                if let Some(span) = spans.get(&node)
                    && copied(&mapped, *span)
                {
                    out.failures.push(format!(
                        "{}:{} {mode:?} element not emitted but in the output",
                        input.key(),
                        line(*span)
                    ));
                }
                // None of its code is output: nothing of it is evaluated or emitted.
                for attribute in &effective.attributes {
                    if attribute.evaluated() == Some(true) || attribute.emitted {
                        out.failures.push(format!(
                            "{}:{} {mode:?} `{}` of an element not emitted: {:?}, emitted {}",
                            input.key(),
                            line(attribute.span),
                            attribute.name,
                            attribute.fate,
                            attribute.emitted
                        ));
                    }
                }
                continue;
            }
            let values = &values[&node];
            for (index, attribute) in effective.attributes.iter().enumerate() {
                let Some(value) = values.get(index).copied().flatten() else {
                    continue;
                };
                let Some(span) = spans.get(&value) else {
                    continue;
                };
                let present = copied(&mapped, *span);
                // A value known at compile time leaves no copy: folded, a string, an object
                // literal of known values (the server writes its classes or styles as text).
                let folded = attribute
                    .writes
                    .iter()
                    .all(|write| !matches!(write.value, WriteValue::Dynamic { .. }))
                    || confident_objects.contains(&value);
                if attribute.evaluated() == Some(true) && !folded {
                    out.evaluated += 1;
                    if !present {
                        out.failures.push(format!(
                            "{}:{} {mode:?} `{}` evaluated ({:?}) but not in the output",
                            input.key(),
                            line(*span),
                            attribute.name,
                            attribute.fate
                        ));
                    }
                } else if !attribute.emitted {
                    out.dropped += 1;
                    if present {
                        out.failures.push(format!(
                            "{}:{} {mode:?} `{}` not emitted ({:?}) but in the output",
                            input.key(),
                            line(*span),
                            attribute.name,
                            attribute.fate
                        ));
                    }
                }
            }
        }
    }
}

fn report(out: &Agreement) {
    if let Ok(path) = std::env::var("SOLID_DIFF_RENDER_REPORT") {
        std::fs::write(path, out.failures.join("\n")).unwrap();
    }
    eprintln!(
        "{} files: {} evaluated and {} dropped values, {} unemitted elements located, {} \
         refusals matched to a verdict",
        out.files, out.evaluated, out.dropped, out.unrendered, out.verdicts
    );
    assert!(
        out.failures.is_empty(),
        "{} disagreements:\n{}",
        out.failures.len(),
        out.failures[..out.failures.len().min(60)].join("\n")
    );
}

#[test]
fn render_facts_agree_with_the_output() {
    let mut out = Agreement::default();
    for input in inputs() {
        agree(&input, &mut out);
    }
    assert!(
        out.evaluated > 1000 && out.dropped > 50 && out.unrendered > 5,
        "too few values checked"
    );
    report(&out);
}

/// The second review's inputs (`review/mod.rs`) against the output, as above; their runtime
/// agreement is `solid_equiv`'s `render_facts_agree_with_the_runtime`.
#[test]
fn render_facts_agree_with_the_output_on_the_review_cases() {
    let mut out = Agreement::default();
    for (name, jsx) in review::CASES {
        let filename = format!("{name}.jsx");
        let input = Input {
            path: std::path::PathBuf::from(&filename),
            source: review::module(jsx),
            kind: InputKind::Jsx,
            filename,
        };
        agree(&input, &mut out);
    }
    assert_eq!(out.files, review::CASES.len());
    assert!(out.verdicts >= 8, "the refused cases are matched");
    report(&out);
}

/// `invalid_templates` (every template the mode's `validate` refuses) against the compile, which
/// reports the first: over every JSX input (the fetched corpus too), in the DOM and server
/// modes, the compile's `invalid-markup` error is the first verdict, its other errors are the
/// verdicts' error, and a compile that succeeds has none.
#[test]
fn invalid_templates_agree_with_the_compile() {
    let inputs: Vec<Input> = solid_diff::inputs::discover()
        .into_iter()
        .filter(|input| input.kind == InputKind::Jsx)
        .collect();
    let (mut found, mut several, mut failures) = (0usize, 0usize, Vec::new());
    for input in &inputs {
        for (generate, hydratable) in [
            (Generate::Dom, false),
            (Generate::Dom, true),
            (Generate::Ssr, false),
            (Generate::Ssr, true),
        ] {
            let options = CompileOptions {
                filename: Some(input.filename.clone()),
                generate,
                hydratable,
                ..CompileOptions::default()
            };
            let compiled = compile(&input.source, &options);
            let verdicts = solidjs_compiler::invalid_templates(&input.source, &options);
            let agrees = match (&compiled, &verdicts) {
                (Ok(_), Ok(verdicts)) => verdicts.is_empty(),
                (Err(error), Ok(verdicts)) => verdicts.first().is_some_and(|first| {
                    found += 1;
                    several += usize::from(verdicts.len() > 1);
                    first.code == "solid/invalid-markup" && first.message == error.message()
                }),
                (Err(error), Err(verdict)) => error.message() == verdict.message(),
                (Ok(_), Err(_)) => false,
            };
            if !agrees {
                failures.push(format!(
                    "{} {generate:?} hydratable={hydratable}",
                    input.key()
                ));
            }
        }
    }
    eprintln!("{found} refused templates found, {several} compiles with more than one");
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures[..failures.len().min(40)].join("\n")
    );
}

#[test]
fn every_invalid_template_is_a_verdict_with_its_position() {
    let source =
        "const a = <p><div /></p>;\nconst b = <ul><li /></ul>;\nconst c = <table><td /></table>;\n";
    for (generate, hydratable) in [
        (Generate::Dom, false),
        (Generate::Dom, true),
        (Generate::Ssr, false),
        (Generate::Ssr, true),
    ] {
        let options = CompileOptions {
            filename: Some("t.jsx".to_owned()),
            generate,
            hydratable,
            ..CompileOptions::default()
        };
        let verdicts = solidjs_compiler::invalid_templates(source, &options).unwrap();
        let starts: Vec<u32> = verdicts.iter().map(|verdict| verdict.start).collect();
        assert_eq!(
            starts,
            [
                source.find("<p>").unwrap() as u32,
                source.find("<table>").unwrap() as u32
            ],
            "{generate:?} hydratable={hydratable}"
        );
        assert!(
            verdicts
                .iter()
                .all(|verdict| verdict.code == "solid/invalid-markup")
        );
        // The compile reports the first.
        let error = compile(source, &options).unwrap_err();
        assert_eq!(error.message(), verdicts[0].message);
    }
    let options = CompileOptions {
        generate: Generate::Universal,
        ..CompileOptions::default()
    };
    assert!(
        solidjs_compiler::invalid_templates(source, &options)
            .unwrap()
            .is_empty()
    );
}
