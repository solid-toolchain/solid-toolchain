mod support;
use solid_check::types::{Answer, Ask};
use solid_kernel::Diagnostic;
use support::*;

const RULE: &str = "solid/prefer-for";

/// The rule with a type layer that answers [`Ask::ArrayMap`] yes: every receiver typed an
/// array.
fn arrays(source: &str) -> Vec<Diagnostic> {
    check_typed(RULE, source, |ask, _| {
        assert_eq!(ask, Ask::ArrayMap);
        Answer::Yes
    })
    .0
}

/// [`support::fixed`] under [`arrays`]: the only diagnostic's first fix applied, which leaves
/// nothing to report.
fn fixed_array(source: &str) -> String {
    let diagnostics = arrays(source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    let fixed = diagnostics[0]
        .suggestions
        .first()
        .unwrap_or_else(|| panic!("no fix: {diagnostics:#?}"))
        .apply(source);
    let after = arrays(&fixed);
    assert!(
        after.is_empty(),
        "the fix left diagnostics:\n{fixed}\n{after:#?}"
    );
    fixed
}

#[test]
fn map_child() {
    let source = "function List(props) { return <ul>{props.items.map((item) => <li>{item.name}</li>)}</ul>; }";
    assert_eq!(
        spans(source, &arrays(source)),
        ["props.items.map((item) => <li>{item.name}</li>)"]
    );
    assert_eq!(
        fixed_array(source),
        "import { For } from \"solid-js\";\nfunction List(props) { return <ul><For each={props.items}>{(item) => <li>{item.name}</li>}</For></ul>; }"
    );
}

#[test]
fn optional_chain_and_function_callback() {
    let source = "const a = <ul>{items()?.map(function (item) { return <li>{item}</li>; })}</ul>;";
    assert_eq!(
        fixed_array(source),
        "import { For } from \"solid-js\";\nconst a = <ul><For each={items()}>{function (item) { return <li>{item}</li>; }}</For></ul>;"
    );
}

#[test]
fn with_an_index() {
    let source = "const a = <ol>{rows.map((row, index) => <li data-i={{ index }.index} onClick={() => go(index)}>{index + 1}: {row}</li>)}</ol>;";
    let diagnostics = arrays(source);
    assert!(diagnostics[0].message.contains("`i` becomes `i()`"));
    assert_eq!(
        fixed_array(source),
        "import { For } from \"solid-js\";\nconst a = <ol><For each={rows}>{(row, index) => <li data-i={{ index: index() }.index} onClick={() => go(index())}>{index() + 1}: {row}</li>}</For></ol>;"
    );
}

#[test]
fn without_a_parameter() {
    assert_eq!(
        fixed_array("let C = (props) => <ol>{props.data.map(() => <li />)}</ol>;"),
        "import { For } from \"solid-js\";\nlet C = (props) => <ol><For each={props.data}>{() => <li />}</For></ol>;"
    );
}

#[test]
fn reported_without_a_fix() {
    for source in [
        // A rest, `.map`'s array, an index pattern, default or write, `arguments`.
        "let C = (props) => <ol>{props.data.map((...args) => <li>{args[0].text}</li>)}</ol>;",
        "const a = <ol>{rows.map((row, i, all) => <li>{all.length}</li>)}</ol>;",
        "const a = <ol>{rows.map((row, [i]) => <li>{i}</li>)}</ol>;",
        "const a = <ol>{rows.map((row, i = 0) => <li>{i}</li>)}</ol>;",
        "const a = <ol>{rows.map((row, i) => <li>{(i += 1)}</li>)}</ol>;",
        "const a = <ol>{rows.map(function (row) { return <li>{arguments[1]}</li>; })}</ol>;",
    ] {
        let diagnostics = arrays(source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        assert!(diagnostics[0].message.contains("keyed={false}"), "{source}");
    }
}

#[test]
fn for_not_the_built_in_no_fix() {
    for source in [
        "import { For } from './my-for';\nconst a = <ul>{rows.map((row) => <li>{row}</li>)}</ul>;",
        "function A(props) { const For = props.for; return <ul>{rows.map((row) => <li>{row}</li>)}</ul>; }",
    ] {
        let diagnostics = arrays(source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // A type named `For` at the top level: the import the fix would add redeclares it.
    let source = "import type { For } from './types';\nconst a = <ul>{rows.map((row) => <li>{row}</li>)}</ul>;";
    assert!(arrays(source)[0].suggestions.is_empty(), "{source}");
    // Solid's own `For` is the built-in.
    let source =
        "import { For } from 'solid-js';\nconst a = <ul>{rows.map((row) => <li>{row}</li>)}</ul>;";
    assert_eq!(arrays(source)[0].suggestions.len(), 1, "{source}");
}

/// F3 (crates/solid_fuzz README, #61): inside JSX a user component is handed (children or an
/// attribute's value, at any depth), the component may read the rows without inserting them;
/// during hydration `.map` creates them then, `<For>` when its accessor is read, so the
/// module's later elements claim other hydration keys. Reported, no fix. The runtime's
/// control flow built-ins render their children in place.
#[test]
fn inside_a_user_component_no_fix() {
    for source in [
        "function A(props) { return <Card>{rows.map((row) => <li>{row}</li>)}</Card>; }",
        "function A(props) { return <Card>x<ul>{rows.map((row) => <li>{row}</li>)}</ul></Card>; }",
        "function A(props) { return <Card footer={<ul>{rows.map((row) => <li>{row}</li>)}</ul>} />; }",
        "function A(props) { return <ui.Card>{rows.map((row) => <li>{row}</li>)}</ui.Card>; }",
        "import { Show } from 'solid-js';\nfunction A(props) { return <Show when={props.on}><Card>{rows.map((row) => <li>{row}</li>)}</Card></Show>; }",
    ] {
        let diagnostics = arrays(source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    for source in [
        "import { Show } from 'solid-js';\nfunction A(props) { return <Show when={props.on}><ul>{rows.map((row) => <li>{row}</li>)}</ul></Show>; }",
        "function A(props) { return <><Card /><ul>{rows.map((row) => <li>{row}</li>)}</ul></>; }",
    ] {
        assert_eq!(arrays(source)[0].suggestions.len(), 1, "{source}");
    }
}

#[test]
fn not_reported() {
    for source in [
        // Not a child: an attribute, a variable, a nested position.
        "const a = <Select options={rows.map((row) => row.id)} />;",
        "const items = rows.map((row) => <li>{row}</li>);",
        "const a = <ul>{show() && rows.map((row) => <li>{row}</li>)}</ul>;",
        // Not a callback, or a `thisArg`.
        "const a = <ul>{rows.map(render)}</ul>;",
        "const a = <ul>{rows.map((row) => <li>{row}</li>, self)}</ul>;",
        // Another method.
        "const a = <ul>{rows.filter(Boolean)}</ul>;",
        "const a = <ul>{rows.flatMap((row) => [<li>{row}</li>])}</ul>;",
    ] {
        assert_none(RULE, source);
        assert!(arrays(source).is_empty(), "{source}");
    }
}

#[test]
fn a_binding_that_may_change_stays_reported() {
    for source in [
        // Written later, `let`, or not a literal of constants.
        "let SIZES = ['sm', 'md'];\nconst a = <ul>{SIZES.map((size) => <li class={size()}>{size}</li>)}</ul>;",
        "const SIZES = ['sm', 'md'];\nconst a = <ul>{[...SIZES, x()].map((size) => <li>{size}</li>)}</ul>;",
        "const ROWS = [{ id: 1 }];\nconst a = <ul>{ROWS.map((row) => <li class={sel()}>{row.id}</li>)}</ul>;",
        "const ROWS = [count()];\nconst a = <ul>{ROWS.map((row) => <li class={sel()}>{row}</li>)}</ul>;",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

#[test]
fn only_where_the_compiler_re_creates_elements() {
    for source in [
        // A map to strings creates no elements.
        "const a = <p>{props.names.map((name) => name.toUpperCase())}</p>;",
        // A literal of constants maps the same items on every run.
        "const a = <ul>{['sm', 'md'].map((size) => <li class={size()}>{size}</li>)}</ul>;",
        "const a = <ul>{([1, 2] as const).map((n) => <li>{n}</li>)}</ul>;",
        // So does a `const` holding one (a runtime oracle saw no row created again).
        "const SIZES = ['sm', 'md'];\nconst a = <ul>{SIZES.map((size) => <li class={size()}>{size}</li>)}</ul>;",
        "const SIZES = ['sm', 'md'] as const;\nfunction A() { return <ul>{SIZES.map((size, i) => <li>{size}{i}</li>)}</ul>; }",
        "function A() { const ROWS = [1, 2]; return <ul>{ROWS.map((n) => <li class={sel()}>{n}</li>)}</ul>; }",
        // Marked static: the compiler inserts it once.
        "const a = <ul>{/*@static*/ props.rows.map((row) => <li>{row}</li>)}</ul>;",
    ] {
        assert_none(RULE, source);
    }
}

/// Crash parity (PR #33's CI, `nesting/mapped-member-chain@child`): the rule asks the
/// evaluation fact of a `.map` child, which builds the origins, whose constant check
/// (`solid_semantic::jsx::is_static_expression`) recursed on a `const`'s initializer however
/// deep. On a 2 MiB thread (a multi-file run's worker), at a depth the parser survives.
#[test]
fn a_deep_member_chain_does_not_overflow_a_worker() {
    let size = if cfg!(debug_assertions) {
        1_500
    } else {
        16_500
    };
    let source = format!(
        "export const e = <div>{{props{}.map((v) => <i>{{v}}</i>)}}</div>;",
        ".a".repeat(size)
    );
    let count = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || arrays(&source).len())
        .expect("a thread")
        .join()
        .expect("no overflow");
    assert_eq!(count, 1);
}

/// L2 (facts-gaps): a receiver not proven an array is not reported, so no `<For>` fix there:
/// `<For>` over a custom collection whose own `.map` renders the rows renders nothing.
#[test]
fn a_receiver_not_proven_an_array_is_not_reported() {
    let pager = "class Paginator { constructor(rows) { this.rows = rows; } map(fn) { return this.rows.map(fn); } }\n";
    for source in [
        "function List(props) { return <ul>{props.pager.map((r) => <li>{r}</li>)}</ul>; }",
        "function List(props) { return <ul>{props.items.map((item) => <li>{item.name}</li>)}</ul>; }",
        "const a = <ul>{items()?.map((item) => <li>{item}</li>)}</ul>;",
    ] {
        // No type layer: unknown, nothing.
        assert_none(RULE, source);
        let source = format!("{pager}{source}");
        assert_none(RULE, &source);
        // The type layer says the `.map` is not an array's: nothing.
        assert!(
            check_typed(RULE, &source, |_, _| Answer::No).0.is_empty(),
            "{source}"
        );
        // Typed an array: reported, with the fix.
        let typed = arrays(&source);
        assert_eq!(typed.len(), 1, "{source}");
        assert_eq!(typed[0].suggestions.len(), 1, "{source}");
    }
}

/// Controls for L2: receivers the facts prove arrays are reported with the fix, unasked.
#[test]
fn a_receiver_the_facts_prove_an_array_is_reported_unasked() {
    for (source, each) in [
        // An array literal whose items are not constants.
        (
            "const a = <ul>{[first(), second()].map((item) => <li>{item}</li>)}</ul>;",
            "[first(), second()]",
        ),
        // A `const` holding one, mapped to elements that read a signal.
        (
            "function A() { const ROWS = [{ id: 1 }]; return <ul>{ROWS.map((row) => <li class={sel()}>{row.id}</li>)}</ul>; }",
            "ROWS",
        ),
        // `Array.from` and an array method's result.
        (
            "const a = <ul>{Array.from(props.rows).map((row) => <li>{row}</li>)}</ul>;",
            "Array.from(props.rows)",
        ),
        (
            "const a = <ul>{Object.keys(props.rows).map((key) => <li>{key}</li>)}</ul>;",
            "Object.keys(props.rows)",
        ),
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |_, _| {
            panic!("asked about a proven array: {source}")
        });
        assert!(pending.is_empty(), "{source}");
        assert_eq!(diagnostics.len(), 1, "{source}");
        let fixed = fixed(RULE, source);
        assert!(fixed.contains(&format!("<For each={{{each}}}>")), "{fixed}");
    }
}

/// Control for L2: a `createSignal<T[]>` accessor's `.map` is reported with the fix where the
/// type layer proves the array (asked at the `map` token).
#[test]
fn a_typed_signal_array_is_reported_with_the_fix() {
    let source = "import { createSignal } from 'solid-js';\nfunction A() { const [rows] = createSignal<string[]>([]); return <ul>{rows().map((row) => <li>{row}</li>)}</ul>; }";
    assert_none(RULE, source);
    let (diagnostics, pending) = check_typed(RULE, source, |ask, token| {
        assert_eq!((ask, token), (Ask::ArrayMap, "map"));
        Answer::Yes
    });
    assert_eq!(pending.len(), 1);
    assert_eq!(
        spans(source, &diagnostics),
        ["rows().map((row) => <li>{row}</li>)"]
    );
    assert_eq!(
        diagnostics[0].suggestions[0].apply(source),
        "import { createSignal, For } from 'solid-js';\nfunction A() { const [rows] = createSignal<string[]>([]); return <ul><For each={rows()}>{(row) => <li>{row}</li>}</For></ul>; }"
    );
}
