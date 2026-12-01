//! The rules' type questions (ARCHITECTURE.md D12) with canned answers: no type layer runs here.
//! Each rule asks only where the facts cannot decide, asks at the identifier's token, and its
//! result with every answer unknown is its fast-facts result.

mod support;
use solid_check::types::{Answer, Ask};
use support::*;

const PREFER_FOR: &str = "solid/prefer-for";
const REACTIVITY: &str = "solid/reactivity";

#[test]
fn prefer_for_asks_at_the_map_token() {
    let source =
        "function List(props) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }";
    let (_, pending) = check_typed(PREFER_FOR, source, |_, _| Answer::Unknown);
    assert_eq!(pending.len(), 1);
    let question = pending[0].questions[0];
    assert_eq!(question.ask, Ask::ArrayMap);
    assert_eq!(
        &source[question.span.start as usize..question.span.end as usize],
        "map"
    );
}

#[test]
fn prefer_for_only_on_an_array() {
    let source =
        "function List(props) { return <ul>{props.items.map((item) => <li>{item}</li>)}</ul>; }";
    // Unknown: the fast-facts result, the same as without the type layer.
    let (unknown, _) = check_typed(PREFER_FOR, source, |_, _| Answer::Unknown);
    assert_eq!(unknown, check(PREFER_FOR, source));
    assert_eq!(unknown.len(), 1);
    // An array: reported with its fix.
    let (array, _) = check_typed(PREFER_FOR, source, |_, _| Answer::Yes);
    assert_eq!(array, unknown);
    // Not an array (a custom collection's `.map`): not reported.
    let (other, _) = check_typed(PREFER_FOR, source, |_, _| Answer::No);
    assert!(other.is_empty(), "{other:#?}");
}

#[test]
fn prefer_for_asks_nothing_where_the_facts_decide() {
    // Not re-evaluated, a constant literal, no JSX: nothing to ask.
    for source in [
        "const a = <ul>{[\"a\", \"b\"].map((x) => <li>{x}</li>)}</ul>;",
        "function L(props) { return <ul>{props.items.map((x) => x.name)}</ul>; }",
    ] {
        let (diagnostics, pending) = check_typed(PREFER_FOR, source, |_, _| Answer::Yes);
        assert!(diagnostics.is_empty() && pending.is_empty(), "{source}");
    }
}

const CUSTOM: &str = r#"import { useCounter } from "./counter";
function Counter() {
  const count = useCounter();
  const value = count();
  return <p>{value}</p>;
}"#;

#[test]
fn reactivity_a_custom_accessor_read_once() {
    // The fast facts cannot know `count` is an accessor: silent without the type layer.
    assert!(check(REACTIVITY, CUSTOM).is_empty());
    let (unknown, pending) = check_typed(REACTIVITY, CUSTOM, |_, _| Answer::Unknown);
    assert!(unknown.is_empty());
    assert_eq!(pending.len(), 1);
    let question = pending[0].questions[0];
    assert_eq!(question.ask, Ask::Accessor);
    assert_eq!(
        &CUSTOM[question.span.start as usize..question.span.end as usize],
        "count"
    );
    // Proven an accessor: reported, with the fix reading it in the JSX.
    let (found, _) = check_typed(REACTIVITY, CUSTOM, |_, token| {
        if token == "count" {
            Answer::Yes
        } else {
            Answer::No
        }
    });
    assert_eq!(spans(CUSTOM, &found), ["value"]);
    assert!(
        found[0].message.contains("the accessor's value"),
        "{}",
        found[0].message
    );
    let fixed = found[0].suggestions[0].apply(CUSTOM);
    assert!(fixed.contains("<p>{count()}</p>"), "{fixed}");
    // Not an accessor (`() => T` written out, a plain function): silent.
    let (none, _) = check_typed(REACTIVITY, CUSTOM, |_, _| Answer::No);
    assert!(none.is_empty());
}

#[test]
fn reactivity_a_member_accessor_and_a_derived_read() {
    let source = r#"function Badge(props: { count: () => number }) {
  const n = props.count();
  const label = `${n} items`;
  const twice = props.count() * 2;
  return <p title={label}>{n}{twice}</p>;
}"#;
    let (found, pending) = check_typed(REACTIVITY, source, |ask, token| {
        assert_eq!(ask, Ask::Accessor);
        assert_eq!(token, "count");
        Answer::Yes
    });
    // `label` is computed from `n` (a local, not a read): not a capture of its own.
    assert_eq!(spans(source, &found), ["n", "twice"]);
    assert_eq!(pending.len(), 2);
    let fixed = found[1].suggestions[0].apply(source);
    assert!(fixed.contains("{(props.count() * 2)}"), "{fixed}");
}

#[test]
fn reactivity_known_signals_ask_nothing() {
    let source = r#"import { createSignal } from "solid-js";
function C() {
  const [count] = createSignal(0);
  const value = count();
  return <p>{value}</p>;
}"#;
    let (found, pending) = check_typed(REACTIVITY, source, |_, _| Answer::No);
    assert!(pending.is_empty());
    assert_eq!(spans(source, &found), ["value"]);
}

#[test]
fn reactivity_never_asks_about_unstable_or_called_with_arguments() {
    for source in [
        // `let`: reassigned; a parameter other than the props; arguments; optional call.
        "function C() { let f = get(); const v = f(); return <p>{v}</p>; }",
        "function C(props, other) { const v = other(); return <p>{v}</p>; }",
        "function C() { const f = get(); const v = f(1); return <p>{v}</p>; }",
        "function C() { const f = get(); const v = f?.(); return <p>{v}</p>; }",
        // A snapshot name.
        "function C() { const f = get(); const initialValue = f(); return <p>{initialValue}</p>; }",
    ] {
        let (found, pending) = check_typed(REACTIVITY, source, |_, _| Answer::Yes);
        assert!(
            found.is_empty() && pending.is_empty(),
            "{source}\n{found:#?}"
        );
    }
}
