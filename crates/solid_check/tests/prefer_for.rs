mod support;
use support::*;

const RULE: &str = "solid/prefer-for";

#[test]
fn map_child() {
    let source = "function List(props) { return <ul>{props.items.map((item) => <li>{item.name}</li>)}</ul>; }";
    assert_eq!(
        spans(source, &check(RULE, source)),
        ["props.items.map((item) => <li>{item.name}</li>)"]
    );
    assert_eq!(
        fixed(RULE, source),
        "function List(props) { return <ul><For each={props.items}>{(item) => <li>{item.name}</li>}</For></ul>; }"
    );
}

#[test]
fn optional_chain_and_function_callback() {
    let source = "const a = <ul>{items()?.map(function (item) { return <li>{item}</li>; })}</ul>;";
    assert_eq!(
        fixed(RULE, source),
        "const a = <ul><For each={items()}>{function (item) { return <li>{item}</li>; }}</For></ul>;"
    );
}

#[test]
fn with_an_index() {
    let source = "const a = <ol>{rows.map((row, index) => <li data-i={{ index }.index} onClick={() => go(index)}>{index + 1}: {row}</li>)}</ol>;";
    let diagnostics = check(RULE, source);
    assert!(diagnostics[0].message.contains("`i` becomes `i()`"));
    assert_eq!(
        fixed(RULE, source),
        "const a = <ol><For each={rows}>{(row, index) => <li data-i={{ index: index() }.index} onClick={() => go(index())}>{index() + 1}: {row}</li>}</For></ol>;"
    );
}

#[test]
fn without_a_parameter() {
    assert_eq!(
        fixed(
            RULE,
            "let C = (props) => <ol>{props.data.map(() => <li />)}</ol>;"
        ),
        "let C = (props) => <ol><For each={props.data}>{() => <li />}</For></ol>;"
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
        let diagnostics = check(RULE, source);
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
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // Solid's own `For`, or a type named `For`, is the built-in.
    for source in [
        "import { For } from 'solid-js';\nconst a = <ul>{rows.map((row) => <li>{row}</li>)}</ul>;",
        "import type { For } from './types';\nconst a = <ul>{rows.map((row) => <li>{row}</li>)}</ul>;",
    ] {
        assert_eq!(check(RULE, source)[0].suggestions.len(), 1, "{source}");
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
        .spawn(move || check(RULE, &source).len())
        .expect("a thread")
        .join()
        .expect("no overflow");
    assert_eq!(count, 1);
}
