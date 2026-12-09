//! The facts API (ARCHITECTURE.md D4) on known cases: what `analyze` reports for signal reads,
//! prop and store access, folded constants, the static marker, handlers, components, built-ins
//! and their shadowing, refresh signatures, and the queries by position.

use solidjs_compiler::facts::{
    Analysis, Binding, ElementKind, Evaluation, ExpressionFact, ExpressionRole, FACTS_API_VERSION,
    Layout, Range, ReadKind, RefreshSignature, Value,
};
use solidjs_compiler::{AnalyzeOptions, CompileOptions, Generate, analyze, compile};

fn options() -> AnalyzeOptions {
    AnalyzeOptions {
        compile: CompileOptions {
            filename: Some("view.tsx".into()),
            ..CompileOptions::default()
        },
        refresh: false,
        component_shapes: false,
    }
}

fn facts(source: &str) -> Analysis {
    analyze(source, &options()).expect("analyzes")
}

fn text(source: &str, range: Range) -> &str {
    &source[range.start as usize..range.end as usize]
}

/// The expression whose text is `needle` (its first occurrence as an expression).
fn expression<'f>(source: &str, facts: &'f Analysis, needle: &str) -> &'f ExpressionFact {
    facts
        .expressions
        .iter()
        .find(|fact| text(source, fact.range) == needle)
        .unwrap_or_else(|| panic!("no expression `{needle}` in {:#?}", facts.expressions))
}

const COUNTER: &str = r#"import { createSignal } from "solid-js";
import * as icons from "./icons";
const LABEL = "Count";
const STEP = 2;
export function Counter(props) {
  const [count, setCount] = createSignal(0);
  return (
    <section class={props.class} id={LABEL} title={icons.title} data-step={STEP * 2}>
      <button onClick={() => setCount(count() + STEP)}>{LABEL}: {count()}</button>
      <p>{props.user.name} {format(props.date)} {/*@static*/ count()}</p>
      <Item value={count()} label={LABEL} {...props} />
      <For each={props.items}>{(item) => <li>{item}</li>}</For>
    </section>
  );
}
"#;

#[test]
fn version_is_major_minor() {
    let (major, minor) = FACTS_API_VERSION.split_once('.').expect("major.minor");
    assert!(major.parse::<u32>().is_ok() && minor.parse::<u32>().is_ok());
}

#[test]
fn a_signal_read_in_jsx_is_tracked() {
    let facts = facts(COUNTER);
    let child = facts
        .expressions
        .iter()
        .find(|fact| text(COUNTER, fact.range) == "count()" && fact.role == ExpressionRole::Child)
        .expect("the child");
    assert!(child.reactive && !child.marked);
    assert_eq!(child.evaluation, Evaluation::Effect);
    assert!(child.is_tracked());
    assert_eq!(child.reads.len(), 1);
    assert_eq!(child.reads[0].kind, ReadKind::Call);
    assert_eq!(child.reads[0].root.as_deref(), Some("count"));
    assert_eq!(child.reads[0].range, child.range);
}

#[test]
fn prop_access_is_tracked_as_an_effect_or_a_getter() {
    let facts = facts(COUNTER);
    let class = expression(COUNTER, &facts, "props.class");
    assert_eq!(class.role, ExpressionRole::Attribute("class".into()));
    assert_eq!(class.evaluation, Evaluation::Effect);
    assert_eq!(class.reads[0].kind, ReadKind::Member);
    assert_eq!(class.reads[0].root.as_deref(), Some("props"));
    // A store-like path is one read.
    let name = expression(COUNTER, &facts, "props.user.name");
    assert_eq!(name.evaluation, Evaluation::Effect);
    assert_eq!(name.reads.len(), 1);
    // A call's arguments are reads of their own.
    let format = expression(COUNTER, &facts, "format(props.date)");
    let reads: Vec<_> = format
        .reads
        .iter()
        .map(|read| (text(COUNTER, read.range), read.kind))
        .collect();
    assert_eq!(
        reads,
        [
            ("format(props.date)", ReadKind::Call),
            ("props.date", ReadKind::Member)
        ]
    );
    // On a component, a reactive prop is a getter.
    let each = expression(COUNTER, &facts, "props.items");
    assert_eq!(each.evaluation, Evaluation::Getter);
    let value = expression(COUNTER, &facts, "count()");
    assert!(value.reactive);
}

#[test]
fn a_module_constant_is_static_and_folded() {
    let facts = facts(COUNTER);
    let id = expression(COUNTER, &facts, "LABEL");
    assert_eq!(id.role, ExpressionRole::Attribute("id".into()));
    assert!(!id.reactive && id.reads.is_empty());
    assert_eq!(id.evaluation, Evaluation::Static);
    assert_eq!(id.value, Some(Value::String("Count".into())));
    let step = expression(COUNTER, &facts, "STEP * 2");
    assert_eq!(step.evaluation, Evaluation::Static);
    assert_eq!(step.value, Some(Value::Number(4.0)));
    let identifier = facts.identifier_at(id.range.start).expect("the identifier");
    assert_eq!(identifier.name, "LABEL");
    assert_eq!(
        identifier.binding,
        Binding::Declared {
            constant: true,
            function: false
        }
    );
    assert_eq!(identifier.value, Some(Value::String("Count".into())));
    // A namespace member is static too, but not known: read once.
    let title = expression(COUNTER, &facts, "icons.title");
    assert!(!title.reactive && title.reads.is_empty());
    assert_eq!(title.evaluation, Evaluation::Once);
}

#[test]
fn the_static_marker_reads_once() {
    let facts = facts(COUNTER);
    let marked = facts
        .expressions
        .iter()
        .find(|fact| fact.marked)
        .expect("the marked child");
    assert_eq!(text(COUNTER, marked.range), "count()");
    assert!(marked.reactive);
    assert_eq!(marked.evaluation, Evaluation::Once);
}

#[test]
fn handlers_are_never_tracked() {
    let facts = facts(COUNTER);
    let handler = expression(COUNTER, &facts, "() => setCount(count() + STEP)");
    assert_eq!(handler.role, ExpressionRole::Event("onClick".into()));
    assert_eq!(handler.evaluation, Evaluation::Handler);
    assert!(!handler.is_tracked());
    // The function runs later: nothing in it is a read of the expression.
    assert!(handler.reads.is_empty());
}

#[test]
fn elements_components_and_built_ins() {
    let source = r#"import { Show } from "./show";
const View = () => (
  <main>
    <my-element />
    <Counter />
    <Ui.Button />
    <For each={list()}>{(x) => x}</For>
    <Show when={ok()}>yes</Show>
    <>{a()}</>
  </main>
);
"#;
    let facts = facts(source);
    let kind = |tag: &str| {
        let element = facts
            .elements
            .iter()
            .find(|fact| fact.tag == tag)
            .unwrap_or_else(|| panic!("no <{tag}>"));
        (element.kind, element.shadows_built_in, element.plan.layout)
    };
    assert_eq!(
        kind("main"),
        (ElementKind::Native, false, Some(Layout::Template))
    );
    assert_eq!(
        kind("my-element"),
        (ElementKind::Native, false, Some(Layout::Template))
    );
    assert_eq!(
        kind("Counter"),
        (ElementKind::Component, false, Some(Layout::Component))
    );
    assert_eq!(
        kind("Ui.Button"),
        (ElementKind::Component, false, Some(Layout::Component))
    );
    assert_eq!(
        kind("For"),
        (ElementKind::BuiltIn, false, Some(Layout::Component))
    );
    // `Show` names the module's import: a component, not the built-in.
    assert_eq!(
        kind("Show"),
        (ElementKind::Component, true, Some(Layout::Component))
    );
    assert_eq!(
        kind(""),
        (ElementKind::Fragment, false, Some(Layout::Fragment))
    );
    let main = &facts.elements[0];
    assert!(main.root && main.parent.is_none());
    assert!(facts.elements[1..].iter().all(|fact| fact.parent.is_some()));
    let tag = main.tag_range.expect("a tag range");
    assert_eq!(text(source, tag), "main");
    // The fragment's child is behind a memo.
    let child = expression(source, &facts, "a()");
    assert_eq!(child.evaluation, Evaluation::Memo);
    // Queries by position: the innermost element and expression.
    let offset = source.find("list()").expect("list") as u32;
    assert_eq!(
        facts.element_at(offset).map(|e| e.tag.as_str()),
        Some("For")
    );
    assert_eq!(
        facts
            .expression_at(offset + 1)
            .map(|e| text(source, e.range)),
        Some("list()")
    );
}

#[test]
fn an_unshadowed_show_is_lowered() {
    let source = "const View = () => <div><Show when={ok()} fallback={no()}>yes</Show></div>;";
    let facts = facts(source);
    let show = facts
        .elements
        .iter()
        .find(|fact| fact.tag == "Show")
        .expect("the show");
    assert_eq!(show.kind, ElementKind::BuiltIn);
    assert_eq!(show.plan.layout, Some(Layout::Lowered));
    let when = expression(source, &facts, "ok()");
    assert!(when.is_tracked());
    // In dev, `<Show>` stays a component.
    let mut dev = options();
    dev.compile.dev = true;
    dev.compile.lower_show = false;
    let facts = analyze(source, &dev).expect("analyzes");
    let show = facts
        .elements
        .iter()
        .find(|f| f.tag == "Show")
        .expect("show");
    assert_eq!(show.plan.layout, Some(Layout::Component));
    assert_eq!(
        expression(source, &facts, "ok()").evaluation,
        Evaluation::Getter
    );
}

#[test]
fn refresh_signatures_match_the_refresh_pass() {
    let mut options = options();
    options.refresh = true;
    let facts = analyze(COUNTER, &options).expect("analyzes");
    assert_eq!(facts.components.len(), 1);
    let counter = facts.component("Counter").expect("Counter");
    assert!(counter.dependencies.contains(&"LABEL".to_owned()));
    let Some(RefreshSignature::Hash(hash)) = counter.signature else {
        panic!("a signature: {counter:?}");
    };
    assert_eq!(
        facts
            .component_at(counter.range.start + 10)
            .map(|c| c.name.as_str()),
        Some("Counter")
    );
    // The refresh pass writes the same hash.
    let refreshed = solidjs_compiler_refresh(COUNTER);
    assert!(
        refreshed.contains(&format!("\"{hash:x}\"")),
        "{hash:x} not in {refreshed}"
    );
    // Without `refresh`, nothing is computed.
    assert!(self::facts(COUNTER).components.is_empty());
}

/// The component-shaped functions (facts 1.1, `component_shapes`): the lint rules' set,
/// not the refresh pass's registered components (neither holds the other).
#[test]
fn component_shapes_are_the_rules_components() {
    let source = r#"export default (props, ref) => <div ref={ref}>{props.a}</div>;
export function List(props) {
  const renderRow = (row) => <li>{row}</li>;
  return <ul>{props.rows.map((row) => <li>{row}</li>)}{(() => <b />)()}</ul>;
}
const Wrapped = HOC(() => <span />);
const object = { render() { return <i />; } };
function Plain() { return 1; }
"#;
    assert!(
        facts(source).component_shapes.is_empty(),
        "computed on request only"
    );
    let mut options = options();
    options.component_shapes = true;
    let facts = analyze(source, &options).expect("analyzes");
    let shapes: Vec<&str> = facts
        .component_shapes
        .iter()
        .map(|shape| text(source, shape.range))
        .collect();
    assert_eq!(
        shapes,
        [
            "(props, ref) => <div ref={ref}>{props.a}</div>",
            &source[source.find("function List").unwrap()..source.find("\nconst Wrapped").unwrap()],
            "() => <span />",
        ]
    );
    let list = source.find("const renderRow").unwrap() as u32;
    assert_eq!(
        facts.component_shape_at(list).map(|shape| shape.range),
        Some(facts.component_shapes[1].range)
    );
    assert!(
        facts
            .component_shape_at(source.find("render()").unwrap() as u32)
            .is_none()
    );
    // The refresh pass registers another set: not the two-parameter default export nor the
    // HOC's argument, but `Plain`, which renders no JSX.
    options.refresh = true;
    let refreshed = analyze(source, &options).expect("analyzes");
    assert_eq!(refreshed.component_shapes, facts.component_shapes);
    let registered: Vec<&str> = refreshed
        .components
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(registered, ["List", "Plain"]);
}

/// The module after the refresh pass, through `compile`'s passes (the napi `transformRefresh`
/// is not part of the Rust API).
fn solidjs_compiler_refresh(source: &str) -> String {
    let options = solid_compile::RefreshOptions {
        filename: Some("view.tsx"),
        root: None,
        bundler: solid_compile::Bundler::Vite,
        fix_render: true,
        granular: true,
        import_source: None,
        source_map: false,
    };
    solid_compile::transform_refresh(source, &options)
        .expect("refreshes")
        .code
}

#[test]
fn ranges_are_bytes_of_the_source() {
    let source = "const é = \"ü\"; const V = () => <p title=\"ö\">{é} {count()}</p>;";
    let facts = facts(source);
    let read = expression(source, &facts, "count()");
    assert_eq!(text(source, read.range), "count()");
    assert_eq!(read.range.start as usize, source.find("count()").unwrap());
    let constant = expression(source, &facts, "é");
    assert_eq!(constant.value, Some(Value::String("ü".into())));
}

#[test]
fn analysis_ignores_printing_options() {
    let mut ssr = options();
    ssr.compile.generate = Generate::Ssr;
    ssr.compile.hydratable = true;
    ssr.compile.source_map = true;
    assert_eq!(facts(COUNTER), analyze(COUNTER, &ssr).expect("analyzes"));
}

#[test]
fn skipped_and_failing_modules() {
    let mut options = options();
    options.compile.require_import_source = Some("solid-js".into());
    let skipped = analyze(COUNTER, &options).expect("analyzes");
    assert!(skipped.skipped && skipped.expressions.is_empty());
    let error = analyze("const x = <div>;", &self::options()).expect_err("does not parse");
    assert_eq!(error.code(), Some("solid/parse"));
    // The same error `compile` reports.
    let compiled = compile("const x = <div>;", &self::options().compile).expect_err("fails");
    assert_eq!(compiled.message(), error.message());
}
