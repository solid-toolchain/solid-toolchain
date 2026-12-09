//! PR2 X1: an exported component whose every in-module site keeps a prop constant
//! ([`PropConstancy::foreign`], [`CheckCx::assuming_foreign`]) is reported on a pending case
//! that asks the project host whether every importer renders it the same way
//! ([`Ask::PropsConstant`], and [`Ask::PropsThisFree`] for a method of the props called on
//! them): yes drops the report, unknown keeps it. Nothing is asked where the module's own
//! sites already decide. The host's answer is `solid_project/tests/foreign_props.rs`; the
//! runtime's agreement `solid_equiv/tests/prop_constancy.rs`.

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, RenderConfig};

const REACTIVITY: &str = "solid/reactivity";
const RETURN_ONCE: &str = "solid/components-return-once";

/// The rule's direct reports, and for each pending case its questions and whether it reports
/// on yes and on unknown.
fn asked(rule: &str, source: &str) -> (usize, Vec<(Vec<Ask>, bool, bool)>) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig::UNKNOWN;
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            answers_loaded: true,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(rule).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    let cases = checked
        .pending
        .iter()
        .map(|case| {
            (
                case.questions.iter().map(|question| question.ask).collect(),
                !case.resolve(|_| Answer::Yes).is_empty(),
                !case.resolve(|_| Answer::Unknown).is_empty(),
            )
        })
        .collect();
    (checked.diagnostics.len(), cases)
}

fn key(name: &str) -> Ask {
    Ask::PropsConstant(Ask::props_key(name))
}

fn this_free(name: &str) -> Ask {
    Ask::PropsThisFree(Ask::props_key(name))
}

#[test]
fn reactivity_asks_for_an_exported_component() {
    // Exported, rendered here with a literal: the snapshot is asked about, not reported.
    let source = "export function Label(props: any) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\nexport const App = () => <Label text=\"a\" />;\n";
    assert_eq!(
        asked(REACTIVITY, source),
        (0, vec![(vec![key("text")], false, true)])
    );
    // Exported and never rendered here: the same question.
    let source = "export function Label(props: any) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\n";
    assert_eq!(
        asked(REACTIVITY, source),
        (0, vec![(vec![key("text")], false, true)])
    );
    // A method called on the props hands them on as `this`: its this-freedom is asked too.
    let source = "export function Label(props: any) {\n  const text = props.text;\n  return <b onClick={() => props.log()}>{text}</b>;\n}\nexport const App = () => <Label text=\"a\" log={() => 1} />;\n";
    let (direct, cases) = asked(REACTIVITY, source);
    assert_eq!(direct, 0);
    assert_eq!(cases.len(), 1, "{cases:?}");
    assert!(cases[0].0.contains(&key("text")), "{cases:?}");
    assert!(cases[0].0.contains(&this_free("log")), "{cases:?}");
    assert!(!cases[0].1 && cases[0].2, "{cases:?}");
}

#[test]
fn reactivity_asks_nothing_where_the_module_decides() {
    // Not exported, rendered with a literal: proven here, silent, nothing asked.
    let source = "function Label(props: any) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\nexport const App = () => <Label text=\"a\" />;\n";
    assert_eq!(asked(REACTIVITY, source), (0, vec![]));
    // Exported, and a site here passes a signal read: reported at once, nothing asked.
    let source = "import { createSignal } from \"solid-js\";\nexport function Label(props: any) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\nexport const App = () => {\n  const [t] = createSignal(\"a\");\n  return <Label text={t()} />;\n};\n";
    assert_eq!(asked(REACTIVITY, source), (1, vec![]));
    // Exported and escaping another way (handed to a call): reported, nothing asked.
    let source = "export function Label(props: any) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\nexport const all = [Label];\n";
    assert_eq!(asked(REACTIVITY, source), (1, vec![]));
    // The props written in the component: reported, nothing asked.
    let source = "export function Label(props: any) {\n  props.text = \"b\";\n  const text = props.text;\n  return <b>{text}</b>;\n}\n";
    let (direct, cases) = asked(REACTIVITY, source);
    assert!(cases.is_empty(), "{cases:?}");
    assert!(direct >= 1);
}

#[test]
fn components_return_once_asks_for_an_exported_component() {
    let source = "export function Label(props: any) {\n  if (props.on) return <b />;\n  return <i />;\n}\nexport const App = () => <Label on />;\n";
    let (direct, cases) = asked(RETURN_ONCE, source);
    assert_eq!(direct, 0, "{cases:?}");
    assert_eq!(cases, vec![(vec![key("on")], false, true)]);
    // Not exported: proven here, nothing asked.
    let source = "function Label(props: any) {\n  if (props.on) return <b />;\n  return <i />;\n}\nexport const App = () => <Label on />;\n";
    assert_eq!(asked(RETURN_ONCE, source), (0, vec![]));
}

#[test]
fn every_snapshot_of_one_prop_is_asked_about() {
    // Two snapshots of the same prop: each its own case, each asking (the walk's memo answers
    // once, the questions are each snapshot's).
    let source = "export function W(props: { text?: string }) { const a = props.text!; const b = props.text as string; return <b><i title={a} /><i title={b} /></b>; }";
    assert_eq!(
        asked(REACTIVITY, source),
        (
            0,
            vec![
                (vec![key("text")], false, true),
                (vec![key("text")], false, true)
            ]
        )
    );
}
