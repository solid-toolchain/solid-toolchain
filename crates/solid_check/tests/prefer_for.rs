mod support;
use solid_check::types::{Answer, Ask};
use solid_kernel::Diagnostic;
use support::*;

const RULE: &str = "solid/prefer-for";

/// [`support::check_spa`] for the rule.
fn check_spa(source: &str) -> Vec<Diagnostic> {
    support::check_spa(RULE, source)
}

/// [`support::fixed`] under [`spa_render`].
fn fixed_spa(source: &str) -> String {
    let diagnostics = check_spa(source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    let fixed = diagnostics[0]
        .suggestions
        .first()
        .unwrap_or_else(|| panic!("no fix: {diagnostics:#?}"))
        .apply(source);
    let after = check_spa(&fixed);
    assert!(
        after.is_empty(),
        "the fix left diagnostics:\n{fixed}\n{after:#?}"
    );
    fixed
}

/// The rule with a type layer that answers [`Ask::ArrayMap`] yes, every receiver typed an
/// array, and [`Ask::Checked`] and [`Ask::Declared`] (asked with it, #171) yes; under [`spa_render`]
/// (most receivers here are props, which #232 (c) leaves unproven under hydration).
fn arrays(source: &str) -> Vec<Diagnostic> {
    check_typed_under(
        RULE,
        source,
        solid_kernel::SourceType::tsx(),
        spa_render(),
        |ask, _| {
            assert!(
                matches!(ask, Ask::ArrayMap | Ask::Checked | Ask::Declared),
                "{ask:?}"
            );
            Answer::Yes
        },
    )
    .0
}

/// [`support::fixed`] under [`arrays`] (so under [`spa_render`]): the only diagnostic's first fix
/// applied, which leaves nothing to report.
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
    let source = "function List(props) { return <ul>{[...props.items].map((item) => <li>{item.name}</li>)}</ul>; }";
    assert_eq!(
        spans(source, &arrays(source)),
        ["[...props.items].map((item) => <li>{item.name}</li>)"]
    );
    // #232 (b): `item.name` is not proven a primitive (a function would be called, an object
    // with a getter read, on every run of `.map` and once under `<For>`): no fix.
    assert!(arrays(source)[0].suggestions.is_empty());
    // Nor a member read in a tracked slot: `item.name` may be a getter, which `.map` runs
    // again on every run (review opus-232).
    let source = "function List(props) { return <ul>{[...props.items].map((item) => <li>{typeof item.name === \"string\" ? \"named\" : \"\"}</li>)}</ul>; }";
    assert!(arrays(source)[0].suggestions.is_empty());
}

#[test]
fn optional_chain_and_function_callback() {
    let source = "export const a = (props) => <ul>{Array.from(props.items())?.map(function (item) { return <li>{typeof item === \"string\" && item}</li>; })}</ul>;";
    assert_eq!(
        fixed_array(source),
        "import { For } from \"solid-js\";\nexport const a = (props) => <ul><For each={Array.from(props.items())}>{function (item) { return <li>{typeof item === \"string\" && item}</li>; }}</For></ul>;"
    );
}

#[test]
fn with_an_index() {
    let source = "export const a = (props) => <ol>{[...props.rows].map((row, index) => <li data-i={{ index }.index === 0} onClick={() => go(index)}>{index + 1}: {typeof row === \"string\" && row}</li>)}</ol>;";
    let diagnostics = arrays(source);
    assert!(diagnostics[0].message.contains("`i` becomes `i()`"));
    assert_eq!(
        fixed_array(source),
        "import { For } from \"solid-js\";\nexport const a = (props) => <ol><For each={[...props.rows]}>{(row, index) => <li data-i={{ index: index() }.index === 0} onClick={() => go(index())}>{index() + 1}: {typeof row === \"string\" && row}</li>}</For></ol>;"
    );
}

#[test]
fn without_a_parameter() {
    assert_eq!(
        fixed_array("let C = (props) => <ol>{[...props.data].map(() => <li />)}</ol>;"),
        "import { For } from \"solid-js\";\nlet C = (props) => <ol><For each={[...props.data]}>{() => <li />}</For></ol>;"
    );
}

#[test]
fn reported_without_a_fix() {
    for source in [
        // A rest, `.map`'s array, an index pattern, default or write, `arguments`.
        "let C = (props) => <ol>{props.data.map((...args) => <li>{args[0].text}</li>)}</ol>;",
        "const a = (props) => <ol>{props.rows.map((row, i, all) => <li>{all.length}</li>)}</ol>;",
        "const a = (props) => <ol>{props.rows.map((row, [i]) => <li>{i}</li>)}</ol>;",
        "const a = (props) => <ol>{props.rows.map((row, i = 0) => <li>{i}</li>)}</ol>;",
        "const a = (props) => <ol>{props.rows.map((row, i) => <li>{(i += 1)}</li>)}</ol>;",
        "const a = (props) => <ol>{props.rows.map(function (row) { return <li>{arguments[1]}</li>; })}</ol>;",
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
        "import { For } from './my-for';\nconst a = (props) => <ul>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;",
        "function A(props) { const For = props.for; return <ul>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>; }",
    ] {
        let diagnostics = arrays(source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // A type named `For` at the top level: the import the fix would add redeclares it.
    let source = "import type { For } from './types';\nconst a = (props) => <ul>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;";
    assert!(arrays(source)[0].suggestions.is_empty(), "{source}");
    // Solid's own `For` is the built-in.
    let source = "import { For } from 'solid-js';\nconst a = (props) => <ul>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;";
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
        "function A(props) { return <Card>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Card>; }",
        "function A(props) { return <Card>x<ul>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul></Card>; }",
        "function A(props) { return <Card footer={<ul>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>} />; }",
        "function A(props) { return <ui.Card>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ui.Card>; }",
        "import { Show } from 'solid-js';\nfunction A(props) { return <Show when={props.on}><Card>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Card></Show>; }",
    ] {
        let diagnostics = arrays(source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    for source in [
        "import { Show } from 'solid-js';\nfunction A(props) { return <Show when={props.on}><ul>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul></Show>; }",
        "export function A(props) { return <><Card /><ul>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul></>; }",
    ] {
        assert_eq!(arrays(source)[0].suggestions.len(), 1, "{source}");
    }
}

#[test]
fn not_reported() {
    for source in [
        // Not a child: an attribute, a variable, a nested position.
        "const a = <Select options={rows.map((row) => row.id)} />;",
        "const items = rows.map((row) => <li>{typeof row === \"string\" && row}</li>);",
        "const a = <ul>{show() && rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;",
        // Not a callback, or a `thisArg`.
        "const a = <ul>{rows.map(render)}</ul>;",
        "const a = <ul>{rows.map((row) => <li>{typeof row === \"string\" && row}</li>, self)}</ul>;",
        // Another method.
        "const a = <ul>{rows.filter(Boolean)}</ul>;",
        "const a = <ul>{rows.flatMap((row) => [<li>{typeof row === \"string\" && row}</li>])}</ul>;",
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
        "const ROWS = [{ id: first() }];\nconst a = <ul>{ROWS.map((row) => <li class={sel()}>{row.id}</li>)}</ul>;",
        "const ROWS = [count()];\nconst a = <ul>{ROWS.map((row) => <li class={sel()}>{typeof row === \"string\" && row}</li>)}</ul>;",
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
        "const a = <ul>{/*@static*/ props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;",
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
        "export const e = (props) => <div>{{props{}.map((v) => <i>{{v}}</i>)}}</div>;",
        ".a".repeat(size)
    );
    let count = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || arrays(&source).len())
        .expect("a thread")
        .join()
        .expect("no overflow");
    // Read through more names than the rule asks about (`MAX_DECLARED`): not reported.
    assert_eq!(count, 0);
}

/// L2 (facts-gaps): a receiver not proven an array is not reported, so no `<For>` fix there:
/// `<For>` over a custom collection whose own `.map` renders the rows renders nothing.
#[test]
fn a_receiver_not_proven_an_array_is_not_reported() {
    let pager = "class Paginator { constructor(rows) { this.rows = rows; } map(fn) { return this.rows.map(fn); } }\n";
    for source in [
        "export function List(props) { return <ul>{props.pager.map((r) => <li>{r}</li>)}</ul>; }",
        "export function List(props) { return <ul>{props.items.map((item) => <li>{item.name}</li>)}</ul>; }",
        "export function List(props) { return <ul>{props.items()?.map((item) => <li>{typeof item === \"string\" && item}</li>)}</ul>; }",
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
        // Typed an array: reported, without a fix (#171: a declared type is no proof of
        // what runs, nor of a dense array).
        let typed = arrays(&source);
        assert_eq!(typed.len(), 1, "{source}");
        assert!(typed[0].suggestions.is_empty(), "{source}");
    }
}

/// Controls for L2: receivers the facts prove dense arrays are reported with the fix, unasked;
/// arrays the facts prove but not dense ones (a binding, which code may make sparse:
/// `rows.length = 1`), without it (#171).
#[test]
fn a_receiver_the_facts_prove_an_array_is_reported_unasked() {
    for source in [
        "function A() { const ROWS = [{ id: first() }]; return <ul>{ROWS.map((row) => <li class={sel()}>{row.id}</li>)}</ul>; }",
        "export const a = <ul>{(rows() as string[]).map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;",
        "export const a = <ul>{Array(count()).map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;",
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |_, _| {
            panic!("asked about a proven array: {source}")
        });
        assert!(pending.is_empty(), "{source}");
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    for (source, each) in [
        // An array literal whose items are not constants.
        (
            "export const a = <ul>{[first(), second()].map((item) => <li>{typeof item === \"string\" && item}</li>)}</ul>;",
            "[first(), second()]",
        ),
        // A spread leaves no hole, whatever it iterates.
        (
            "export const a = <ul>{[...rows()].map((item) => <li>{typeof item === \"string\" && item}</li>)}</ul>;",
            "[...rows()]",
        ),
        (
            "export const a = <ul>{[...rows()].filter(Boolean).map((item) => <li>{typeof item === \"string\" && item}</li>)}</ul>;",
            "[...rows()].filter(Boolean)",
        ),
        // `Array.from` and an array method's result.
        (
            "export const a = <ul>{Array.from(props.rows).map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>;",
            "Array.from(props.rows)",
        ),
        (
            "export const a = <ul>{Object.keys(props.rows).map((key) => <li>{typeof key === \"string\" && key}</li>)}</ul>;",
            "Object.keys(props.rows)",
        ),
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |_, _| {
            panic!("asked about a proven array: {source}")
        });
        assert!(pending.is_empty(), "{source}");
        assert_eq!(diagnostics.len(), 1, "{source}");
        // #232 (c): items no fact proves the same in both builds (a global's call, a prop):
        // no fix where the output may hydrate.
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        let fixed = fixed_spa(source);
        assert!(fixed.contains(&format!("<For each={{{each}}}>")), "{fixed}");
    }
}

/// Control for L2: a `createSignal<T[]>` accessor's `.map` is reported where the type layer
/// proves the array (asked at the `map` token), without a fix: a declared type proves no dense
/// array (#171).
#[test]
fn a_typed_signal_array_is_reported_without_the_fix() {
    let source = "import { createSignal } from 'solid-js';\nfunction A() { const [rows] = createSignal<string[]>([]); return <ul>{rows().map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>; }";
    assert_none(RULE, source);
    let (diagnostics, pending) = check_typed(RULE, source, |ask, token| {
        match ask {
            Ask::Checked => {}
            Ask::Declared => assert_eq!(token, "rows"),
            _ => assert_eq!((ask, token), (Ask::ArrayMap, "map")),
        }
        Answer::Yes
    });
    assert_eq!(pending.len(), 1);
    assert_eq!(
        spans(source, &diagnostics),
        ["rows().map((row) => <li>{typeof row === \"string\" && row}</li>)"]
    );
    assert!(diagnostics[0].suggestions.is_empty());
}

/// #118: inside a component of this module that inserts the prop in place (read once, as a
/// native element's JSX child, in the JSX it returns, nowhere else), `.map`'s rows and
/// `<For>`'s are created in that insertion alike: the fix comes back.
#[test]
fn inside_a_component_that_inserts_in_place_fix() {
    let fixed = |source: &str| arrays(source)[0].suggestions.len();
    for source in [
        "function Box(props) { return <div class={props.class}>{props.children}</div>; }\nexport function A(props) { return <Box>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "const Box = (props) => <section><h1>{props.title}</h1>{props.children}</section>;\nexport function A(props) { return <Box title=\"t\">x<ul>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul></Box>; }",
        // An attribute's prop, inserted in place.
        "function Card(props) { return <div><header>{props.header}</header>{props.children}</div>; }\nexport function A(props) { return <Card header={<ul>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>} />; }",
        // Never read: nothing is created either way.
        "function Empty(props) { return <hr />; }\nexport function A(props) { return <Empty>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</Empty>; }",
        // Through another component proven in place, declared later.
        "function Outer(props) { return <Inner>{props.children}</Inner>; }\nexport function A(props) { return <Outer>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</Outer>; }\nfunction Inner(props) { return <main>{props.children}</main>; }",
        // A fragment or a built-in's children on the way to the native parent.
        "import { Show } from 'solid-js';\nfunction Box(props) { return <><Show when={props.on}><div>{props.children}</div></Show></>; }\nexport function A(props) { return <Box on>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // A nested `function` has `arguments` of its own; a local named `arguments` is no alias.
        "function Box(props) { function log() { return arguments.length; } return <div onClick={log}>{props.children}</div>; }\nexport function A(props) { return <Box>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props: { children: any }) { return <div>{props.children as any}</div>; }\nexport function A(props) { return <Box>{[...props.rows].map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
    ] {
        assert_eq!(fixed(source), 1, "{source}");
    }
    for source in [
        // Read without inserting, or read elsewhere too.
        "function Peek(props) { const c = props.children; return <div />; }\nexport function A(props) { return <Peek>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Peek>; }",
        "function Box(props) { return <div>{props.children}{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { createEffect(() => props.children); return <div>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { const c = children(() => props.children); return <div>{c()}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { return <div>{props.on ? props.children : null}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { return <div title={props.children} />; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { return <div onClick={() => props.children}>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // The component returns its children (read when it runs), or a fragment holds them.
        "function Box(props) { return props.children; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { return <>{props.children}</>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // JSX not returned.
        "function Box(props) { const el = <div>{props.children}</div>; return <span />; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // The props object escapes, is destructured, spread or written.
        "function Box(props) { log(props); return <div>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box({ children }) { return <div>{children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { return <div {...props}>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { props.x = 1; return <div>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // Through a component not proven, or imported.
        "function Outer(props) { return <Card>{props.children}</Card>; }\nexport function A(props) { return <Outer>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Outer>; }",
        "import { Box } from './box';\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // The tag spreads, or the binding may hold another function.
        "function Box(props) { return <div>{props.children}</div>; }\nexport function A(p) { return <Box {...p}>{p.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "let Box = (props) => <div>{props.children}</div>;\nBox = other;\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // Proven for `children`, but the list is in another prop it reads elsewhere.
        "function Card(props) { return <div title={props.header}>{props.children}</div>; }\nexport function A(props) { return <Card header={<ul>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</ul>} />; }",
        // Inside a proven component, but also inside one that is not.
        "function Box(props) { return <div>{props.children}</div>; }\nexport function A(props) { return <Card><Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box></Card>; }",
        // #135 B1: `arguments[0]` is the props object, read another way (also through an
        // arrow inside, an alias, a destructuring, a `function` expression bound to a `const`).
        "function Box(props) { return <div title={String(arguments[0].children)} />; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { return <div><u>{String(arguments[0].children)}</u>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { const p = arguments[0]; return <div title={String(p.children)}>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { const [p] = arguments; return <div title={String(p.children)} />; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "const Box = function (props) { return <div title={String(arguments[0].children)} />; };\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        "function Box(props) { const f = () => arguments[0].children; return <div title={String(f())}>{props.children}</div>; }\nexport function A(props) { return <Box>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</Box>; }",
        // A cycle.
        "function P(props) { return <Q>{props.children}</Q>; }\nfunction Q(props) { return <P>{props.children}</P>; }\nexport function A(props) { return <P>{props.rows.map((row) => <li>{typeof row === \"string\" && row}</li>)}</P>; }",
    ] {
        let diagnostics = arrays(source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

/// #118's cost: n components each proven and each rendered with a `.map` child, a chain of n
/// components inserting their children as the next one's, one component reading n props, and
/// one read under n nested proven components: one walk of the module, one memoized proof per
/// prop (at most `MAX_HOPS` deep), a lookup per key read, a counted (not scanned) path per
/// read, and a binary search per candidate. Linear work.
#[test]
fn proofs_cost_linear_work() {
    let map = "{Array.from(xs).map((v) => <i>{typeof v === \"string\" && v}</i>)}";
    let components = |n: usize| {
        let declared: String = (0..n)
            .map(|i| format!("function B{i}(props) {{ return <div><b>{{props.t}}</b>{{props.children}}</div>; }}\n"))
            .collect();
        let used: String = (0..n)
            .map(|i| format!("<B{i} t=\"{i}\">{map}</B{i}>"))
            .collect();
        format!("{declared}export const App = () => <div>{used}</div>;\n")
    };
    let chain = |n: usize| {
        let declared: String = (0..n)
            .map(|i| {
                format!(
                    "function C{}(props) {{ return <C{i}>{{props.children}}</C{i}>; }}\n",
                    i + 1
                )
            })
            .collect();
        let used: String = (0..n).map(|i| format!("<C{i}>{map}</C{i}>")).collect();
        format!(
            "function C0(props) {{ return <div>{{props.children}}</div>; }}\n{declared}export const App = () => <div>{used}</div>;\n"
        )
    };
    let props = |n: usize| {
        let reads: String = (0..n).map(|i| format!("<b>{{props.p{i}}}</b>")).collect();
        format!(
            "function B(props) {{ return <div>{reads}{{props.children}}</div>; }}\nexport const App = () => <B>{map}</B>;\n"
        )
    };
    let nested = |n: usize| {
        format!(
            "function C(props) {{ return <div>{{props.children}}</div>; }}\nfunction B(props) {{ return <div>{}{{props.children}}{}</div>; }}\nexport const App = () => <B>{map}</B>;\n",
            "<C>".repeat(n),
            "</C>".repeat(n)
        )
    };
    let measure = |source: &String| check_spa(source).len();
    support::scaling::assert_linear("children in place: n components", 64, components, measure);
    support::scaling::assert_linear("children in place: a chain of n", 64, chain, measure);
    support::scaling::assert_linear("children in place: n props read", 64, props, measure);
    support::scaling::assert_linear("children in place: n nested", 32, nested, measure);
    // Each `.map` is reported, and fixed inside a proven component.
    let source = components(3);
    let diagnostics = check_spa(&source);
    assert_eq!(diagnostics.len(), 3);
    assert!(
        diagnostics.iter().all(|d| d.suggestions.len() == 1),
        "{diagnostics:#?}"
    );
}

/// Third audit FP-PF1–PF4 (#146): `.map` runs the callback again on every run, inside the
/// child's effect, so whatever the callback's own code reads is tracked and the index is
/// always the current one; `<For>` runs it once per item, untracked. The fix is offered only
/// when the rows show the same after an update: nothing that can change read outside what the
/// row's JSX tracks, and every index read where the compiler tracks `i()` (or in a native
/// element's event handler's own code). Reported all the same.
#[test]
fn a_fix_only_where_the_rows_show_the_same_after_an_update() {
    let header = "import { createSignal } from 'solid-js';\nconst [rows] = createSignal(['a', 'b']);\nconst [sel] = createSignal('a');\n";
    for body in [
        // The index read where the callback runs: read once by `<For>`.
        "export const a = <ul>{Array.from(rows()).map((x, i) => { const n = i + 1; return <li>{n}:{x}</li>; })}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => (i === 0 ? <b>{typeof x === \"string\" && x}</b> : <i>{typeof x === \"string\" && x}</i>))}</ul>;",
        // A signal read where the callback runs (shared with the plugin's autofix).
        "export const a = <ul>{Array.from(rows()).map((x) => (sel() === x ? <b>{typeof x === \"string\" && x}</b> : <i>{typeof x === \"string\" && x}</i>))}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => { const on = sel() === x; return <li class={on ? 'on' : ''}>{typeof x === \"string\" && x}</li>; })}</ul>;",
        // A member of the item (a store item's member is tracked by `.map`'s run only).
        "export const a = <ul>{Array.from(rows()).map((x) => (x.done ? <b>{x.name}</b> : <i>{x.name}</i>))}</ul>;",
        "export const a = <ul>{Array.from(rows()).map(({ name }) => <li>{name}</li>)}</ul>;",
        // The index handed to a component, which may read the getter once.
        "function Row(props) { return <li>{props.index}</li>; }\nexport const a = <ul>{Array.from(rows()).map((x, i) => <Row index={i} />)}</ul>;",
        "import { Show } from 'solid-js';\nexport const a = <ul>{Array.from(rows()).map((x, i) => <Show when={x}><li>{i}</li></Show>)}</ul>;",
        // The index in a function a handler makes, a `ref`, or marked static.
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li onClick={() => setTimeout(() => go(i))}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li ref={(el) => keep(el, i)}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li>{/*@static*/ i}</li>)}</ul>;",
        // A type written on the index: `<For>` passes an accessor (TS2769, FP-PF3).
        "export const a = <ul>{Array.from(rows()).map((x: string, i: number) => <li>{x}{i}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, _i: number) => <li>{typeof x === \"string\" && x}</li>)}</ul>;",
        // `this` in a `function`, a hole (FP-PF4).
        "export const a = <ul>{Array.from(rows()).map(function (x) { return <li>{String(this)}{x}</li>; })}</ul>;",
        "export const a = <ul>{[sel(), , sel()].map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>;",
        // Own code that runs user code (the effects oracle): a call, a write, a conversion.
        // `untrack` reads the count anew on `.map`'s every run, once per row under `<For>`.
        "import { untrack } from 'solid-js';\nexport const a = <ul>{Array.from(rows()).map((x) => { const v = untrack(sel); return <li>{v}{x}</li>; })}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => { console.log(x); return <li>{typeof x === \"string\" && x}</li>; })}</ul>;",
        "const seen = [];\nexport const a = <ul>{Array.from(rows()).map((x) => { seen.push(x); return <li>{typeof x === \"string\" && x}</li>; })}</ul>;",
        "let count = 0;\nexport const a = <ul>{Array.from(rows()).map((x) => { count++; return <li>{typeof x === \"string\" && x}</li>; })}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li title={'#' + x}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => { const t = `#${x}`; return <li title={t}>{typeof x === \"string\" && x}</li>; })}</ul>;",
        // A binding read there that may hold another value on the next run: a `let` a handler
        // writes, a binding a `ref` assigns, an import (its module may write it).
        "let label = 'x';\nexport const set = () => { label = 'y'; };\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={label}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "let last;\nexport const a = <ul>{Array.from(rows()).map((x) => <li ref={last}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "import { LABEL } from './labels';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={LABEL}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export function A(props) { const set = () => { props = {}; }; return <ul onClick={set}>{Array.from(rows()).map((x) => <li title={props}>{typeof x === \"string\" && x}</li>)}</ul>; }",
        // A `var` (or a parameter) declared outside the callback: it reads `undefined` until its
        // initializer runs, with no write reference; a row made before keeps it under `<For>`.
        "const view = <ul>{Array.from(rows()).map((x) => <li title={tag}>{typeof x === \"string\" && x}</li>)}</ul>;\nvar tag = 'set';\nexport const a = view;",
        "var tag = 'set';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={tag}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "var tag;\nfunction tag() {}\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={tag}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export const a = (props) => <ul>{Array.from(rows()).map((x) => <li title={props}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export function A() { try { return null; } catch (e) { const view = <ul>{Array.from(rows()).map((x) => <li title={e}>{typeof x === \"string\" && x}</li>)}</ul>; var e = 'set'; return view; } }",
        "export function A(list) { const out = []; for (var k in list) out.push(<ul>{Array.from(rows()).map((x) => <li title={k}>{typeof x === \"string\" && x}</li>)}</ul>); return out; }",
        // A function made there (called later with what it captured), a branch it returns from.
        "export const a = <ul>{Array.from(rows()).map((x) => { const f = () => x; return <li title={f}>{typeof x === \"string\" && x}</li>; })}</ul>;",
        "const on = true;\nexport const a = <ul>{Array.from(rows()).map((x) => { if (on) return <b>{typeof x === \"string\" && x}</b>; return <i>{typeof x === \"string\" && x}</i>; })}</ul>;",
        // The fix-offer gate (#232 part A): `Object.entries` of a value not written in place
        // may read `location` off the global object (F4 opaque), and a patch there would see
        // `<For>` stop calling `Array.prototype.map`.
        "export const a = <ul>{Object.entries(rows()).map(([key, value]) => <li title={key}>{value}</li>)}</ul>;",
    ] {
        let source = format!("{header}{body}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // A classic script: a `with` may rebind any name, so nothing is proven constant.
    let script = "const a = <ul>{Array.from(rows()).map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>;";
    assert!(check(RULE, script)[0].suggestions.is_empty());
    // The same patterns over data that may hold getters, or with a default: no fix.
    for body in [
        "export const a = <ul>{[{ get label() { return sel(); } }].map(({ label }) => <li>{label}</li>)}</ul>;",
        "export const a = <ul>{[{ __proto__: rows(), n: 1 }].map(({ label }) => <li>{label}</li>)}</ul>;",
        "export const a = <ul>{[['a', sel()]].map(([label = sel()]) => <li>{label}</li>)}</ul>;",
        // Not the global `Object` (reported only where the type layer proves the array).
        "const Object = { entries: (x) => x };\nexport const a = <ul>{Object.entries(rows()).map(([key]) => <li>{typeof key === \"string\" && key}</li>)}</ul>;",
    ] {
        let source = format!("{header}{body}");
        for diagnostics in [check(RULE, &source), arrays(&source)] {
            assert!(
                diagnostics
                    .iter()
                    .all(|diagnostic| diagnostic.suggestions.is_empty()),
                "{source}"
            );
        }
    }
    // #232 (b): a value not proven a primitive, converted where the row sets the attribute:
    // `.map` converts it again on every run (an object's `toString`, a function's own), `<For>`
    // once per row. A pattern of names, a `let`, a function, a class, a catch parameter, a
    // `var`: reported, no fix (a type grant may prove some, a follow-up).
    for body in [
        "export const a = <ul>{[['a', sel()], ['b', 2]].map(([label, n]) => <li title={label}>{n}</li>)}</ul>;",
        "export const a = <ul>{([{ label: 'a', n: sel() }] as const).map(({ label, n }) => <li title={label}>{n}</li>)}</ul>;",
        "let label = 'x';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={label}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "import { Show } from 'solid-js';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={Show}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "function tag() {}\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={tag}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "class Tag {}\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={Tag}>{typeof x === \"string\" && x}</li>)}</ul>;",
        "export function A() { try { return null; } catch (e) { return <ul>{Array.from(rows()).map((x) => <li title={e}>{typeof x === \"string\" && x}</li>)}</ul>; } }",
        "export const a = <ul>{Array.from(rows()).map((x) => { var y = x; return <li title={y}>{typeof x === \"string\" && x}</li>; })}</ul>;",
    ] {
        let source = format!("{header}{body}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    for (body, each) in [
        // The index where the compiler tracks `i()`: a native element's child or attribute.
        (
            "export const a = <ul>{Array.from(rows()).map((x, i) => <li title={`#${i}`}>{i + 1}: {typeof x === \"string\" && x}</li>)}</ul>;",
            "<li title={`#${i()}`}>{i() + 1}: {typeof x === \"string\" && x}</li>",
        ),
        // In a native element's event handler's own code: run on the current row.
        (
            "export const a = <ul>{Array.from(rows()).map((x, i) => <li onClick={() => pick(i)}>{typeof x === \"string\" && x}</li>)}</ul>;",
            "<li onClick={() => pick(i())}>{typeof x === \"string\" && x}</li>",
        ),
        // Bindings read whole, and a signal read where the row's JSX tracks it.
        (
            "export const a = <ul>{Array.from(rows()).map((x) => { const label = x; return <li class={sel() === x ? 'on' : ''}>{typeof label === \"string\" && label}</li>; })}</ul>;",
            "const label = x;",
        ),
        // A pattern of names over plain data the list makes: values, which a new list remakes.
        // Bindings that hold one value: a `const`, a `let` nothing writes, a Solid import, a
        // parameter around the child, a `var` of the callback's own (the oracle's statements).
        (
            "const LABEL = 'x';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={LABEL}>{typeof x === \"string\" && x}</li>)}</ul>;",
            "<li title={LABEL}>{typeof x === \"string\" && x}</li>",
        ),
        // A function, a class and a catch parameter nothing writes: initialized before any
        // row runs (a class's uninitialized span throws alike under both forms).
        (
            "const on = true;\nexport const a = <ul>{Array.from(rows()).map((x) => (on ? <b>{typeof x === \"string\" && x}</b> : <i>{typeof x === \"string\" && x}</i>))}</ul>;",
            "(on ? <b>{typeof x === \"string\" && x}</b> : <i>{typeof x === \"string\" && x}</i>)",
        ),
        // The same bindings as values a `typeof` test proves primitive (#232 (b)).
        (
            "import { Show } from 'solid-js';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={typeof Show === \"string\" ? Show : \"\"}>{typeof x === \"string\" && x}</li>)}</ul>;",
            "title={typeof Show === \"string\" ? Show : \"\"}",
        ),
        (
            "function tag() {}\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={typeof tag === \"string\" ? tag : \"\"}>{typeof x === \"string\" && x}</li>)}</ul>;",
            "title={typeof tag === \"string\" ? tag : \"\"}",
        ),
        (
            "class Tag {}\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={typeof Tag === \"string\" ? Tag : \"\"}>{typeof x === \"string\" && x}</li>)}</ul>;",
            "title={typeof Tag === \"string\" ? Tag : \"\"}",
        ),
        (
            "export const a = <ul>{Array.from(rows()).map((x) => { var y = x; return <li title={typeof y === \"string\" ? y : \"\"}>{typeof x === \"string\" && x}</li>; })}</ul>;",
            "var y = x;",
        ),
    ] {
        let source = format!("{header}{body}");
        assert!(
            !check(RULE, &source)[0].suggestions.is_empty(),
            "no fix: {source}"
        );
        let fixed = fixed(RULE, &source);
        assert!(fixed.contains("<For each={"), "{fixed}");
        assert!(fixed.contains(each), "{fixed}");
    }
}

/// #146: the proof walks the callback once: a row of `n` index reads (children, attributes,
/// handlers) costs `n`.
#[test]
fn the_proof_is_linear_in_the_row() {
    use solid_kernel::SourceType;
    use support::scaling::assert_linear;
    assert_linear(
        "prefer-for proof, index reads in one row",
        256,
        |n| {
            let reads: String = (0..n)
                .map(|k| format!("<i title={{i}} onClick={{() => pick(i, {k})}}>{{i + {k}}}</i>"))
                .collect();
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\nconst [rows] = createSignal(['a']);\nexport const a = <ul>{{Array.from(rows()).map((x, i) => <li>{reads}</li>)}}</ul>;"
            );
            Analyzed::new(source, SourceType::tsx(), dom_options())
        },
        |analyzed| {
            let found = analyzed.run(RULE);
            assert_eq!(found[0].suggestions.len(), 1);
        },
    );
}

/// Audit 3, item 9: a list proven never to change. `.map` over it runs each row once and never
/// again (Solid 2.0.4: the same first `<li>` after unrelated updates, as under `<For>`), so
/// there is nothing `<For>` keeps: not reported, typed or not.
#[test]
fn lists_that_never_change_not_reported() {
    let prelude = "import { createSignal, createStore } from 'solid-js';\nconst [n, setN] = createSignal(3);\nexport const bump = () => setN(4);\nconst CONFIG = { a: 1, b: 2 };\nconst GET = { get a() { return n(); } };\nconst ROWS = [{ id: 1 }];\n";
    for body in [
        "export const a = <ul>{Array.from({ length: 5 }).map((_, i) => <li class={n()}>{i}</li>)}</ul>;",
        "export const a = <ul>{[...Array(3)].map(() => <li class={n()} />)}</ul>;",
        "export const a = <ul>{Object.keys(CONFIG).map((k) => <li class={n()}>{k}</li>)}</ul>;",
        // Own keys only: a getter of the literal's never runs.
        "export const a = <ul>{Object.keys(GET).map((k) => <li class={n()}>{k}</li>)}</ul>;",
        "export const a = <ul>{Object.entries({ a: 1, b: 2 }).map(([k]) => <li class={n()}>{k}</li>)}</ul>;",
        "export const a = <ul>{Array.of(1, 2).map((v) => <li class={n()}>{typeof v === \"string\" && v}</li>)}</ul>;",
        "export const a = <ul>{new Array(2).map((v) => <li class={n()}>{typeof v === \"string\" && v}</li>)}</ul>;",
        "export const a = <ul>{(Array.from({ length: 2 }) as number[]).map((v) => <li class={n()}>{typeof v === \"string\" && v}</li>)}</ul>;",
        // A `const` holding an array literal (of objects too), iterated or spread.
        "export const a = <ul>{ROWS.map((row) => <li class={n()}>{row.id}</li>)}</ul>;",
        "export const a = <ul>{Array.from(ROWS).map((row) => <li class={n()}>{row.id}</li>)}</ul>;",
        "export const a = <ul>{[...ROWS, { id: 2 }].map((row) => <li class={n()}>{row.id}</li>)}</ul>;",
        // #386: the values of a data literal of primitives no code writes (`module_data`).
        "export const a = <ul>{Object.values(CONFIG).map((v) => <li class={n()}>{typeof v === \"string\" && v}</li>)}</ul>;",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
        assert!(arrays(&source).is_empty(), "{source}");
    }
}

/// Controls for item 9: a list whose making reads a source, runs a getter or a callback, or
/// whose own keys a store's proxy enumerates (tracked) stays reported; so do the values of a
/// literal given a getter (#386: `Object.defineProperty` declines `module_data`).
#[test]
fn lists_that_may_change_stay_reported() {
    let prelude = "import { createSignal, createStore } from 'solid-js';\nconst [n, setN] = createSignal(3);\nexport const bump = () => setN(4);\nconst [state, setState] = createStore({ a: 1 });\nexport const write = () => setState('b', 2);\nconst CONFIG = { a: 1, b: 2 };\nObject.defineProperty(CONFIG, 'c', { get: () => n(), enumerable: true });\nconst GET = { get a() { return n(); } };\n";
    for body in [
        "export const a = <ul>{Array.from({ length: n() }).map((_, i) => <li>{i}</li>)}</ul>;",
        "export const a = <ul>{Array.from({ get length() { return n(); } }).map((_, i) => <li>{i}</li>)}</ul>;",
        "export const a = <ul>{Array.from({ length: 5 }, () => n()).map((v) => <li>{typeof v === \"string\" && v}</li>)}</ul>;",
        "export const a = <ul>{Array(n()).map((_, i) => <li>{i}</li>)}</ul>;",
        "export const a = <ul>{[...Array(n())].map((_, i) => <li>{i}</li>)}</ul>;",
        "export const a = <ul>{Object.keys(state).map((k) => <li>{k}</li>)}</ul>;",
        // Values run a getter: a binding's literal may hold one.
        "export const a = <ul>{Object.values(GET).map((v) => <li>{typeof v === \"string\" && v}</li>)}</ul>;",
        "export const a = <ul>{Object.values(CONFIG).map((v) => <li>{typeof v === \"string\" && v}</li>)}</ul>;",
        "export const a = <ul>{Object.values({ get a() { return n(); } }).map((v) => <li>{typeof v === \"string\" && v}</li>)}</ul>;",
    ] {
        let source = format!("{prelude}{body}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// Review of #73/#65, blocker 1 (`Calls::data` per key, through `Evaluation::link`): a signal
/// getter installed on the literal's object through an alias, read through the other spelling
/// of a numeric key (JavaScript names `1000000000000000.25` `"1000000000000000.2"`). The read
/// may re-run, so the rows may not show the same after an update: no `<For>` fix (7b34d563
/// offered one; with it applied, Solid 2.0.4 keeps `stable: before` where the original shows
/// `stable: after`).
#[test]
fn a_getter_behind_a_numeric_key_keeps_the_fix_off() {
    for key in ["1000000000000000.25", "\"1000000000000000.2\""] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';
const [label, setLabel] = createSignal('before');
export const update = () => setLabel('after');
const data = {{ {key}: {{ label: 'initial' }} }};
const member = data[\"1000000000000000.2\"];
Object.defineProperty(member, 'label', {{ get: label }});
export function App(props) {{
  return <ul>{{['stable', ...props.rows].map((row) => {{ const label = data[\"1000000000000000.2\"].label; return <li>{{row}}: {{label}}</li>; }})}}</ul>;
}}
"
        );
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}: {diagnostics:#?}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

/// #188, opus-23 B3: `Ask::Checked` is asked whatever the file's pragma: a `// @ts-check`
/// makes TypeScript check the file only in a program that holds it, without `noCheck` (the
/// type layer reads the pragma as an effective `checkJs`).
#[test]
fn checked_is_asked_under_a_ts_check_pragma_too() {
    let body = "/** @type {string[]} */\nconst rows = globalThis.rows;\nexport const Rows = () => <ul>{rows.map((r) => <li>{r}</li>)}</ul>;\n";
    let asked = |source: &str, dialect| {
        let (diagnostics, pending) = check_typed_as(RULE, source, dialect, |_, _| Answer::Yes);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let mut asks: Vec<Ask> = pending
            .iter()
            .flat_map(|case| case.questions.iter().map(|question| question.ask))
            .collect();
        asks.sort();
        asks
    };
    let jsx = solid_kernel::SourceType::jsx();
    assert_eq!(
        asked(&format!("// @ts-check\n{body}"), jsx),
        [Ask::ArrayMap, Ask::Checked, Ask::Declared]
    );
    assert_eq!(
        asked(body, jsx),
        [Ask::ArrayMap, Ask::Checked, Ask::Declared]
    );
    assert_eq!(
        asked(body, solid_kernel::SourceType::tsx()),
        [Ask::ArrayMap, Ask::Checked, Ask::Declared]
    );
}

/// Research T3's declaration form (#171): a report on the type layer's answer asks
/// `Ask::Declared` at every name the receiver is read through, and reports only where each
/// answers yes; a receiver whose type no name declares (a cast, a computed member, `await`)
/// is not reported.
#[test]
fn declared_is_asked_at_every_name_the_receiver_is_read_through() {
    let declared = |receiver: &str| {
        let source = format!(
            "class Box {{ #rows: string[] = []; rows: string[] = []; view(props: any, getRows: any, a: any, b: any) {{ return <ul>{{{receiver}.map((r: string) => <li>{{r}}</li>)}}</ul>; }} }}\n"
        );
        let (diagnostics, pending) = check_typed(RULE, &source, |_, _| Answer::Yes);
        let mut tokens: Vec<String> = pending
            .iter()
            .flat_map(|case| case.questions.iter())
            .filter(|question| question.ask == Ask::Declared)
            .map(|question| {
                source[question.span.start as usize..question.span.end as usize].to_owned()
            })
            .collect();
        tokens.sort();
        (diagnostics.len(), tokens)
    };
    let names = |names: &[&str]| -> (usize, Vec<String>) {
        (1, names.iter().map(|name| (*name).to_owned()).collect())
    };
    assert_eq!(declared("props.items"), names(&["items", "props"]));
    assert_eq!(declared("props?.items"), names(&["items", "props"]));
    assert_eq!(declared("props.items!"), names(&["items", "props"]));
    assert_eq!(declared("(props.items)"), names(&["items", "props"]));
    assert_eq!(
        declared("getRows().filter(Boolean)"),
        names(&["filter", "getRows"])
    );
    assert_eq!(declared("getRows?.()"), names(&["getRows"]));
    assert_eq!(declared("(a ?? b)"), names(&["a", "b"]));
    assert_eq!(declared("(props.ok ? a : [])"), names(&["a"]));
    assert_eq!(declared("this.rows"), names(&["rows"]));
    assert_eq!(declared("this.#rows"), names(&["#rows"]));
    // A cast: no name declares the type (an array-typed assertion is the facts' own proof,
    // `Origins::is_array`, which asks nothing).
    for receiver in ["(a as string[])", "(a satisfies string[])"] {
        assert_eq!(declared(receiver).1, Vec::<String>::new(), "{receiver}");
    }
    for receiver in [
        "a[0]",
        "props[\"items\"]",
        "new Array<string>()",
        "(a = b)",
        "(a, b)",
    ] {
        assert_eq!(declared(receiver), (0, Vec::new()), "{receiver}");
    }
    // Every answer must be yes.
    let source = "export const List = (props: { items: string[] }) => <ul>{props.items.map((r) => <li>{r}</li>)}</ul>;\n";
    for no in [Answer::No, Answer::Unknown] {
        let (diagnostics, _) = check_typed(RULE, source, |ask, token| {
            if ask == Ask::Declared && token == "props" {
                no
            } else {
                Answer::Yes
            }
        });
        assert!(diagnostics.is_empty(), "{no:?}");
    }
}

/// The fix stays off for receivers and callbacks whose rows `<For>` would not keep alike: a
/// getter, a collection with its own `map`, an `Array` subclass, a callback by name, the third
/// argument, the index read beside a call where the callback runs, a write the callback makes.
#[test]
fn receivers_and_callbacks_the_rows_differ_for_keep_the_fix_off() {
    let header = "import { createSignal } from 'solid-js';\nconst [rows] = createSignal(['a', 'b']);\nconst log = (v) => v;\n";
    for body in [
        "const o = { get list() { return [...rows()]; } };\nexport const a = <ul>{o.list.map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>;",
        "const list = { map: (f) => [f(rows()[0])] };\nexport const a = <ul>{list.map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>;",
        "class Rows extends Array {}\nexport const a = <ul>{Rows.from(rows()).map((x) => <li>{typeof x === \"string\" && x}</li>)}</ul>;",
        "const row = (x) => <li>{typeof x === \"string\" && x}</li>;\nexport const a = <ul>{Array.from(rows()).map(row)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i, all) => <li>{all.length}{x}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => { log(i); return <li>{i}</li>; })}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => { const n = i; return <li>{n}{x}</li>; })}</ul>;",
        "let picked = '';\nexport const a = <ul>{Array.from(rows()).map((x) => { picked = x; return <li>{typeof x === \"string\" && x}</li>; })}</ul>;",
    ] {
        let source = format!("{header}{body}");
        assert!(
            check(RULE, &source)
                .iter()
                .all(|diagnostic| diagnostic.suggestions.is_empty()),
            "{source}"
        );
    }
}

/// recall-map §3 (ark toc examples): a list made from a member of a literal list's row
/// (`Array.from({ length: item.lines })` inside `ITEMS.map((item) => …)`) reads a primitive the
/// literal wrote, the same at every run; a `const` snapshot of a plain signal (`const inv =
/// list()`) never changes, and the child re-runs only if the value held then is reactive, which
/// no fact proves (silence): neither child re-runs here, so `.map` keeps its rows as `<For>` would (recall-map/fp1.jsx:
/// the same nodes after unrelated updates). Not reported, typed or not; nor the literal list
/// itself under `as const`, which `Origins` does not see through.
#[test]
fn rows_of_literal_lists_and_array_snapshots_not_reported() {
    let prelude = "import { createSignal } from 'solid-js';\nconst [t, setT] = createSignal(0);\nexport const bump = () => setT(1);\n";
    for body in [
        "const items = [{ lines: 2 }, { lines: 3 }];\nexport function App() { return <div><b>{t()}</b>{items.map((item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)}</div>; }",
        // `as const`, a string key, a template, the index, a `function`, `Array(n)` and `Array.of`.
        "const items = [{ \"lines\": 2, label: `a` }] as const;\nexport function App() { return <div>{items.map(function (item, i) { return <ul data-i={i}>{Array.from({ length: item.lines }).map(() => <li>{item.label}</li>)}</ul>; })}{items.map((row) => <ol>{Array(row.lines).map(() => <li />)}{Array.of(row.label, row.lines).map((v) => <li>{typeof v === \"string\" && v}</li>)}</ol>)}</div>; }",
        // A literal list of anything, only mapped: iterating it reads what the literal made.
        "const [st] = createStore({ row: { lines: 2 } });\nconst items = [st.row, { lines: 1 }, , ...[3]];\nexport function App() { return <div><b>{t()}</b>{items.map(({ lines }) => <i>{lines}</i>)}</div>; }",
        // A row read again elsewhere, as a plain member read.
        "const items = [{ lines: 2 }];\nexport function App() { return <div>{items.map((item) => <ul title={String(item.lines)}>{[item.lines, 1].map(() => <li />)}</ul>)}</div>; }",
        "const [l, setL] = createSignal([1, 2]);\nexport const grow = () => setL((p) => [...p, 3]);\nexport function App() { const inv = l(); return <p><b>{t()}</b>{inv.map((x) => <i>{typeof x === \"string\" && x}</i>)}{inv?.map((x) => <i>{typeof x === \"string\" && x}</i>)}</p>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
        assert!(arrays(&source).is_empty(), "{source}");
    }
}

/// Controls for [`rows_of_literal_lists_and_array_snapshots_not_reported`]: a list or a record
/// the module itself changes or exports (exported in any form, mutated, a member written with a
/// value not proven primitive, given a getter through a member `Object.prototype` gives, the
/// list handed to the callback as `.map`'s third argument), a record value not a primitive
/// literal, a getter, a namespace member, or a snapshot of anything but a plain signal's
/// accessor (a store's member, a memo, a `let`), stays reported. A list or a row only handed on
/// is no control since #386 ([`module_data_handed_on_not_reported`]).
#[test]
fn rows_and_snapshots_reachable_elsewhere_stay_reported() {
    let prelude = "import { createSignal, createStore, createMemo } from 'solid-js';\nconst [t, setT] = createSignal(0);\nexport const bump = () => setT(1);\nconst [st, setSt] = createStore({ list: [1, 2] });\nexport const write = () => setSt((s) => { s.list.push(3); });\n";
    let inner = "(item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>";
    let rows = |declaration: &str, map: &str| {
        format!(
            "{prelude}{declaration}\nexport function App() {{ return <div><b>{{t()}}</b>{{{map}}}</div>; }}"
        )
    };
    let mut sources = vec![
        rows(
            "export const items = [{ lines: 2 }];",
            &format!("items.map({inner})"),
        ),
        rows(
            "const items = [{ lines: 2 }];\nexport const add = () => items.push({ lines: 3 });",
            &format!("items.map({inner})"),
        ),
        rows(
            "const items = [{ lines: t() }];",
            &format!("items.map({inner})"),
        ),
        rows(
            "const items = [{ get lines() { return t(); } }];",
            &format!("items.map({inner})"),
        ),
        rows(
            "const items = [{ lines: 2 }];",
            "items.map((item, i, all) => <ul>{Array.from({ length: item.lines }).map(() => <li>{all.length}</li>)}</ul>)",
        ),
        rows(
            "const items = [{ lines: 2 }];",
            "items.map((item) => { item.lines = t(); return <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>; })",
        ),
        rows(
            "namespace N { export const items = [{ lines: 2 }]; }\nconst items = N.items;",
            &format!("items.map({inner})"),
        ),
        // `import x = items` is `var x = items`, a reference oxc leaves unresolved.
        rows(
            "const items = [{ lines: 2 }];\nimport alias = items;\nexport const add = () => alias.push({ lines: 3 });",
            &format!("items.map({inner})"),
        ),
        // A row handed on through a member `Object.prototype` gives (review of the branch).
        rows(
            "const items = [{ lines: 2 }];",
            "items.map((item) => { Object.defineProperty((item.valueOf as () => { lines: number })(), 'lines', { get: () => t() }); return <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>; })",
        ),
        rows(
            "const items = [{ lines: 2 }];",
            "items.map((item) => { Object.defineProperty(item.valueOf(), 'lines', { get: () => t() }); return <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>; })",
        ),
        rows(
            "const items = [{ lines: 2 }];",
            "items.map((item) => { Object.defineProperty(item.__proto__, 'more', { get: () => t(), configurable: true }); return <ul>{Array.from({ length: item.more }).map(() => <li />)}</ul>; })",
        ),
        rows(
            "const items = [{ lines: 2 }];\nexport default items;",
            &format!("items.map({inner})"),
        ),
        rows(
            "const items = [{ lines: 2 }];\nexport { items as list };",
            &format!("items.map({inner})"),
        ),
    ];
    for (declaration, snapshot) in [
        ("", "const inv = st.list;"),
        ("const l = createMemo(() => st.list);", "const inv = l();"),
        (
            "const [l, setL] = createSignal([1, 2]);\nexport const swap = () => setL(st.list);",
            "let inv = l();",
        ),
        (
            "const [l, setL] = createSignal(() => st.list);",
            "const inv = l();",
        ),
        ("const l = () => st.list;", "const inv = l();"),
    ] {
        sources.push(format!("{prelude}{declaration}\nexport function App() {{ {snapshot} return <p>{{inv.map((x) => <i>{{x}}</i>)}}</p>; }}"));
    }
    // The inner list's report (the outer list, now reachable, may be reported besides).
    for source in &sources {
        let reported = spans(source, &arrays(source));
        assert!(
            reported
                .iter()
                .any(|span| span.starts_with("Array.from") || span.starts_with("inv.")),
            "{source}\n{reported:?}"
        );
    }
}

/// #386 (corpus audit P1, `reviews/opus-corpus-fp-audit.md`): fourteen of the fifteen corpus
/// lists that read nothing reactive, each as the corpus writes it, and the audit's twin
/// (`audit/corpus-fps/twins/p1-nothing-reactive.tsx`). The list's expression never re-runs, so
/// `.map` makes each row once, as `<For>` would (runtime pair `prefer-for-nothing-reactive`:
/// only `<For>`'s own body and hydration keys differ). Not reported, typed or not:
///
/// - ark's toc examples (×10): `Array.from({ length: item.lines })`, `[...Array(item.lines)]`,
///   `section.lines ?? 5` over a row of a `const` literal of primitive records, handed to
///   components (`items={items}`, `item={item}`) and to a call (`createTreeCollection`), nested
///   rows (`section.children?.map((child) => …)`) included (`CheckCx::module_data`);
/// - kobalte's stories (×2): a `const` made by `[…literals].map((label) => ({ label, state }))`,
///   only mapped (a fresh array no other code holds: `CheckCx::literal_list`);
/// - solid-primitives' platform demo: `Object.entries` of a relative namespace import;
/// - TanStack's kitchen-sink: a spread chosen by `auth.status === "loggedOut"`, a member of a
///   plain object of the module (`CheckCx::plain_object`) that its own methods write and a
///   component is handed.
///
/// The fifteenth, solid-router's `claims.spec.tsx:1071` (`uniqueLinks.filter((link) =>
/// !link.end)` over records reached through a local function, `flatMap`, a `Map` and a spread
/// of its iterator), is left reported: proving those records plain needs dataflow through
/// local functions and collections (a follow-up).
#[test]
fn corpus_lists_reading_nothing_reactive_not_reported() {
    for source in [
        // ark toc/examples/basic.tsx (and single-active, with-collapsible, with-hover,
        // with-indicator, tests/basic).
        r#"import { Toc } from '@ark-ui/solid/toc'
import styles from 'styles/toc.module.css'

const items = [
  { value: '01-introduction', depth: 2, label: 'Introduction', lines: 12 },
  { value: '01-usage', depth: 2, label: 'Usage', lines: 14 },
]

export const Basic = () => {
  let contentRef: HTMLElement | null = null
  return (
    <Toc.Root class={styles.Root} items={items} scrollEl={() => contentRef}>
      <Toc.Content class={styles.Content} ref={(el) => (contentRef = el)}>
        {items.map((item) => (
          <section>
            <h2 id={item.value}>{item.label}</h2>
            <div class={styles.DummyText}>
              {Array.from({ length: item.lines }).map(() => (
                <div class={styles.DummyLine} />
              ))}
            </div>
          </section>
        ))}
      </Toc.Content>
      <Toc.Nav class={styles.Nav}>
        <Toc.List class={styles.List}>
          {items.map((item) => (
            <Toc.Item class={styles.Item} item={item}>
              <Toc.Link class={styles.Link} href={`#${item.value}`}>
                {item.label}
              </Toc.Link>
            </Toc.Item>
          ))}
        </Toc.List>
      </Toc.Nav>
    </Toc.Root>
  )
}
"#,
        // ark toc/examples/nested.tsx (and with-rail).
        r#"import { Toc } from '@ark-ui/solid/toc'
import { Dynamic } from 'solid-js/web'
import styles from 'styles/toc.module.css'

const items = [
  { value: '02-introduction', depth: 2, label: 'Introduction', lines: 10 },
  { value: '02-installation', depth: 3, label: 'Installation', lines: 8 },
]

export const Nested = () => {
  let contentRef: HTMLElement | null = null
  return (
    <Toc.Root class={styles.Root} items={items} scrollEl={() => contentRef}>
      <Toc.Content class={styles.Content} ref={(el) => (contentRef = el)}>
        {items.map((item) => (
          <section>
            <Dynamic component={item.depth === 2 ? 'h2' : 'h3'} id={item.value}>
              {item.label}
            </Dynamic>
            <div class={styles.DummyText}>
              {[...Array(item.lines)].map(() => (
                <div class={styles.DummyLine} />
              ))}
            </div>
          </section>
        ))}
      </Toc.Content>
    </Toc.Root>
  )
}
"#,
        // ark toc/examples/with-tree-view.tsx (two reports).
        r#"import { Toc } from '@ark-ui/solid/toc'
import { createTreeCollection } from '@ark-ui/solid/tree-view'
import { createSignal } from 'solid-js'

type TocNode = { id: string; name: string; depth: number; lines?: number; children?: TocNode[] }

const sections: TocNode[] = [
  {
    id: '09-guides',
    name: 'Guides',
    depth: 2,
    lines: 10,
    children: [
      { id: '09-quick-start', name: 'Quick Start', depth: 3, lines: 6 },
      { id: '09-manual-setup', name: 'Manual Setup', depth: 3, lines: 5 },
    ],
  },
  { id: '09-advanced', name: 'Advanced', depth: 2 },
]

const collection = createTreeCollection<TocNode>({
  nodeToValue: (node) => node.id,
  rootNode: { id: 'ROOT', name: '', depth: 0, children: sections },
})

const allItems = sections.flatMap((section) => [
  { value: section.id, depth: section.depth },
  ...(section.children ?? []).map((child) => ({ value: child.id, depth: child.depth })),
])

export const WithTreeView = () => {
  const [expandedValue, setExpandedValue] = createSignal<string[]>([])
  return (
    <Toc.Root
      items={allItems}
      collection={collection}
      expanded={expandedValue()}
      onActiveChange={({ activeItems }) => {
        const activeIds = new Set(activeItems.map((i) => i.value))
        const next = sections
          .filter(
            (section) => activeIds.has(section.id) || (section.children ?? []).some((child) => activeIds.has(child.id)),
          )
          .map((s) => s.id)
        setExpandedValue(next)
      }}
    >
      <Toc.Content>
        {sections.map((section) => (
          <section>
            <h2 id={section.id}>{section.name}</h2>
            <div>
              {Array.from({ length: section.lines ?? 5 }).map(() => (
                <div />
              ))}
            </div>
            {section.children?.map((child) => (
              <div>
                <h3 id={child.id}>{child.name}</h3>
                <div>
                  {Array.from({ length: child.lines ?? 3 }).map(() => (
                    <div />
                  ))}
                </div>
              </div>
            ))}
          </section>
        ))}
      </Toc.Content>
    </Toc.Root>
  )
}
"#,
        // kobalte create-disclosure-state.stories.tsx (and create-toggle-state's).
        r#"import { createDisclosureState } from "../create-disclosure-state";

export const Multiple = {
	name: "Multiple",
	render: () => {
		const sections = ["Introduction", "Details", "Summary"].map((label) => ({
			label,
			state: createDisclosureState(),
		}));
		return (
			<div class="flex flex-col gap-2 font-sans w-72">
				{sections.map(({ label, state }) => (
					<div class="rounded-md border">
						<button type="button" class="w-full" onClick={state.toggle}>
							{label}
							<span class="text-slate-400 text-xs">{state.isOpen() ? "▲" : "▼"}</span>
						</button>
					</div>
				))}
			</div>
		);
	},
};
"#,
        // solid-primitives platform/dev/index.tsx.
        r#"import { type Component } from "solid-js";

import * as platform from "../src/index.js";

const App: Component = () => {
  return (
    <div class="box-border flex">
      <ul>
        {Object.entries(platform).map(([name, value]) => (
          <li>
            <h5 class={value ? "text-green-500" : "text-red-500"} textContent={name.substring(2)} />
          </li>
        ))}
      </ul>
    </div>
  );
};

export default App;
"#,
        // TanStack examples/solid/kitchen-sink/src/main.tsx.
        r#"import { render } from 'solid-js/web'
import { Link, Outlet, RouterProvider } from '@tanstack/solid-router'

function RootComponent() {
  return (
    <div class={`divide-y w-56`}>
      {(
        [
          ['/', 'Home'],
          ['/dashboard', 'Dashboard'],
          ...(auth.status === 'loggedOut' ? [['/login', 'Login']] : []),
        ] as const
      ).map(([to, label]) => {
        return (
          <div>
            <Link to={to} preload="intent" class={`block py-2 px-3 text-blue-700`} activeProps={{ class: `font-bold` }}>
              {label}
            </Link>
          </div>
        )
      })}
      <Outlet />
    </div>
  )
}

const auth: Auth = {
  status: 'loggedOut',
  username: undefined,
  login: (username: string) => {
    auth.username = username
    auth.status = 'loggedIn'
  },
  logout: () => {
    auth.status = 'loggedOut'
    auth.username = undefined
  },
}

function App() {
  return <RouterProvider router={router} context={{ auth }} />
}

render(() => <App />, document.getElementById('app')!)

type Auth = {
  login: (username: string) => void
  logout: () => void
  status: 'loggedOut' | 'loggedIn'
  username?: string
}
"#,
        // The audit's twin (`audit/corpus-fps/twins/p1-nothing-reactive.tsx`).
        r#"import * as platform from "./platform-ns";
const items = [{ v: "a", lines: 2 }, { v: "b", lines: 3 }];
const sections = ["Intro", "Details"].map((label) => ({ label }));
export function Toc() {
  return (
    <div>
      {items.map((item) => (
        <section>{Array.from({ length: item.lines }).map(() => <div class="line" />)}</section>
      ))}
      <ul>{Object.entries(platform).map(([name, value]) => <li class={value ? "y" : "n"}>{name}</li>)}</ul>
      {sections.map(({ label }) => <p>{label}</p>)}
      {([["/", "Home"], ...(auth.status === "loggedOut" ? [["/login", "Login"]] : [])] as const).map(([to, label]) => {
        return <a href={to}>{label}</a>;
      })}
      <button onClick={() => auth.login()}>login</button>
    </div>
  );
}

interface Auth { status: "loggedOut" | "loggedIn"; login: () => void }
const auth: Auth = { status: "loggedOut", login: () => { auth.status = "loggedIn"; } };
"#,
    ] {
        assert_none(RULE, source);
        assert!(arrays(source).is_empty(), "{source}");
        assert!(check_spa(source).is_empty(), "{source}");
    }
}

/// #386: the module's own data handed on, or written with primitives, still reads nothing
/// reactive (`CheckCx::module_data`'s premise: no code makes the module's own literals
/// reactive, so what a component, a hook, an importer or a local alias given the data does is
/// the premise's; a violation written through the binding or its rows is seen, the controls in
/// [`module_data_changed_by_the_module_stays_reported`]). Formerly controls of
/// [`rows_and_snapshots_reachable_elsewhere_stay_reported`] (the list returned, a member written
/// with a primitive, a row kept by a `ref`), the literal's fact then requiring that nothing else
/// hold it. Also: `?? []` and `&&` choosing a list, a plain object's member compared, a member of
/// a namespace import's entries.
#[test]
fn module_data_handed_on_not_reported() {
    let prelude = "import { createSignal } from 'solid-js';\nimport { useThing, Box } from 'lib';\nimport * as ns from './ns';\nconst [t, setT] = createSignal(0);\nexport const bump = () => setT(1);\n";
    let inner = "(item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>";
    for (declaration, child) in [
        ("const items = [{ lines: 2 }];\nexport const peek = () => items;", format!("items.map({inner})")),
        ("const items = [{ lines: 2 }];\nexport const set = () => { items[0].lines = 4; items[0].lines += 1; items[0].lines++; delete items[0].lines; };", format!("items.map({inner})")),
        ("const items = [{ lines: 2 }];\nlet kept;", "items.map((item) => <ul ref={() => (kept = item)}>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)".to_owned()),
        ("const items = [{ lines: 2, more: { n: -1, s: `x` } }];\nuseThing(items, { all: items });", "items.map((item) => <Box row={item}>{[...Array(item.more.n)].map(() => <li />)}</Box>)".to_owned()),
        ("const items = [{ lines: 2, list: [1, 2] }];", "items.map((item) => <ul>{[...(item.list ?? []), ...(item.lines === 2 && [3])].map(() => <li />)}</ul>)".to_owned()),
        ("const conf = { on: true, f: () => conf.on = false };\nuseThing(conf);", "[1, ...(!conf.on ? [2] : [])].map(() => <li />)".to_owned()),
        ("", "Object.keys(ns).map((key) => <li>{key}</li>)".to_owned()),
        ("type Row = { lines: number };\nconst items = [{ lines: 2 }] satisfies Row[];", format!("items.map({inner})")),
        // Nested rows; a row of a chain with a computed key (no data itself) only read.
        ("const groups = [[{ lines: 2 }]];\nconst k = 0;\ngroups[k].forEach((item) => { void item.lines; });", "groups.map((g) => <ol>{g.map((item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)}</ol>)".to_owned()),
    ] {
        let source = format!("{prelude}{declaration}\nexport function App() {{ return <div><b>{{t()}}</b>{{{child}}}</div>; }}");
        let reported = spans(&source, &check(RULE, &source));
        assert!(
            !reported.iter().any(|span| span.contains("=> <li")),
            "{source}\n{reported:?}"
        );
    }
}

/// Controls for #386: the module's data changed by the module itself, a list or a value it
/// cannot prove plain, stays reported: a `let`; a getter given to a record
/// (`Object.defineProperty`), a record swapped or given a store's member, the list sorted, a
/// row written with a value not proven primitive (through `forEach` too, or a row of a chain with
/// a computed key, itself no data), a `function` callback
/// reading `arguments` (the array itself); a record holding a function (no data literal); a
/// plain object's member converted (`length`, `>`) or read deeper, or the object given a getter,
/// another prototype, or a member at a computed key; a namespace of a package, of a CommonJS
/// module, or read by `Array.from` (which reads a `length` export); a test reading a signal.
#[test]
fn module_data_changed_by_the_module_stays_reported() {
    let prelude = "import { createSignal, createStore } from 'solid-js';\nimport { useThing } from 'lib';\nimport * as pkg from 'pkg';\nimport * as cjs from './legacy.cjs';\nimport * as ns from './ns';\nconst [t, setT] = createSignal(0);\nexport const bump = () => setT(1);\nconst [st] = createStore({ row: { lines: 2 } });\n";
    let inner = "(item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>";
    let sources = [
        ("let items = [{ lines: 2 }];", format!("items.map({inner})")),
        (
            "const items = [{ lines: 2 }];\nObject.defineProperty(items[0], 'lines', { get: () => t() });",
            format!("items.map({inner})"),
        ),
        (
            "const items = [{ lines: 2 }];\nexport const swap = () => { items[0] = st.row; };",
            format!("items.map({inner})"),
        ),
        (
            "const items = [{ lines: 2 }];\nexport const order = () => items.sort();",
            format!("items.map({inner})"),
        ),
        (
            "const items = [{ lines: 2 }];\nitems.forEach((item) => { item.lines = st.row.lines; });",
            format!("items.map({inner})"),
        ),
        (
            "const items = [{ lines: 2 }];\nitems.forEach(function () { arguments[2].push(st.row); });",
            format!("items.map({inner})"),
        ),
        (
            "const items = [{ lines: 2, f() {} }];",
            format!("items.map({inner})"),
        ),
        (
            "const items = [{ lines: 2, f: () => 1 }];",
            format!("items.map({inner})"),
        ),
        // Handed on (`useThing(conf)`): the evaluation fact's closed data declines it.
        (
            "const conf = { n: 2, f: () => 1 };\nuseThing(conf);",
            "Array.from({ length: conf.n }).map(() => <li />)".to_owned(),
        ),
        (
            "const conf = { n: 2, f: () => 1 };\nuseThing(conf);",
            "[1, ...(conf.n > 1 ? [2] : [])].map(() => <li />)".to_owned(),
        ),
        (
            "const conf = { box: { n: 2 }, f: () => 1 };\nuseThing(conf);",
            "[1, ...(conf.box.n === 2 ? [2] : [])].map(() => <li />)".to_owned(),
        ),
        (
            "const conf = { n: 2, f: () => 1 };\nObject.defineProperty(conf, 'n', { get: () => t() });",
            "[1, ...(conf.n === 2 ? [2] : [])].map(() => <li />)".to_owned(),
        ),
        (
            "const conf = { n: 2, f: () => 1 };\nconf.__proto__ = st.row;",
            "[1, ...(conf.lines === 2 ? [2] : [])].map(() => <li />)".to_owned(),
        ),
        (
            "const conf = { n: 2, f: () => 1 };\nconst key = 'n';\nconf[key] = 3;",
            "[1, ...(conf.n === 2 ? [2] : [])].map(() => <li />)".to_owned(),
        ),
        (
            "",
            "Object.keys(pkg).map((key) => <li>{key}</li>)".to_owned(),
        ),
        (
            "",
            "Object.keys(cjs).map((key) => <li>{key}</li>)".to_owned(),
        ),
        ("", "Array.from(ns).map(() => <li />)".to_owned()),
        (
            "const items = [{ lines: 2 }];",
            "[1, ...(t() > 0 ? [2] : [])].map(() => <li />)".to_owned(),
        ),
        // Exported in TypeScript's form too (as `export default`, `export { items as list }`).
        (
            "const items = [{ lines: 2 }];\nexport = items;",
            format!("items.map({inner})"),
        ),
        // A row of a chain with a computed key is no data (not followed).
        (
            "const groups = [[{ lines: 2 }]];\nconst k = 0;",
            "groups[k].map((item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)".to_owned(),
        ),
        // A row of a chain with a computed key, written: the records are shared.
        (
            "const groups = [[{ lines: 2 }]];\nconst k = 0;\ngroups[k].forEach((item) => { item.lines = st.row.lines; });",
            "groups.map((g) => <ol>{g.map((item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>)}</ol>)".to_owned(),
        ),
    ];
    for (declaration, child) in sources {
        let source = format!(
            "{prelude}{declaration}\nexport function App() {{ return <div><b>{{t()}}</b>{{{child}}}</div>; }}"
        );
        let reported = spans(&source, &check(RULE, &source));
        assert!(
            reported.iter().any(|span| span.contains("=> <li")),
            "{source}\n{reported:?}"
        );
    }
}

/// #232: the fix is withheld where the row's code can tell `.map` from `<For>` after an update
/// (`.map` runs the row's slots again for every row it makes again, `<For>` once per row).
/// The report stays. Runtime twins: `solid_equiv/tests/prefer_for.rs`
/// (`rows_that_tell_the_forms_apart`).
#[test]
fn rows_that_tell_the_forms_apart_keep_the_report_without_a_fix() {
    let header = "import { createSignal } from 'solid-js';\nconst [rows] = createSignal(['a', 'b']);\nconst [sel] = createSignal('a');\n";
    let withheld = [
        // (a) A call in a tracked slot that is no Solid accessor nor a pure built-in.
        "export const a = <ul>{Array.from(rows()).map((x) => <li title={(console.log(x), 'row')}>-</li>)}</ul>;",
        "const format = (v) => `#${v}`;\nexport const a = <ul>{Array.from(rows()).map((x) => <li>{format(x)}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li>{Math.random() + i}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li>{new Date(i).getTime()}</li>)}</ul>;",
        "let n = 0;\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li>{(n++, i)}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li>{String(x)}</li>)}</ul>;",
        // (b) A value not proven a primitive, converted where the row sets or inserts it.
        "export const a = <ul>{Array.from(rows()).map((x) => <li title={x}>-</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li>{x}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li>{`#${x}`}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li>{x + 1}</li>)}</ul>;",
        "const tag = { toString() { return sel(); } };\nexport const a = <ul>{Array.from(rows()).map((x) => <li data-tag={tag}>-</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li style={{ color: x }}>-</li>)}</ul>;",
        // (c) Under hydration: the module reads its environment, or the row reads an import or
        // a global that may differ between the server's build and the client's.
        "import { isServer } from '@solidjs/web';\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li title={isServer ? 's' : 'c'}>{i}</li>)}</ul>;",
        "import { LABEL } from './labels';\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li>{LABEL === 'a' ? i : 0}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li>{navigator.onLine ? i : 0}</li>)}</ul>;",
        "import { Row } from './row';\nexport const a = <ul>{Array.from(rows()).map((x) => <Row />)}</ul>;",
        // Review (opus-232): a member read may run a getter, per remake under `.map`, once
        // per row under `<For>`: tracked or not, the module's own object or an item.
        "const o = { get v() { console.log('get'); return 'a'; } };\nexport const a = <ul>{Array.from(rows()).map((x) => <li class={sel() === o.v ? 'on' : ''}>-</li>)}</ul>;",
        "const o = { get v() { console.log('get'); return 'a'; } };\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={o.v === 'a' ? 'y' : 'n'}>-</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x) => <li class={sel() === x.id ? 'on' : ''}>-</li>)}</ul>;",
        // Review (opus-232), (c): a binding of this module that holds an import's value.
        "import { LABEL } from './labels';\nconst L = LABEL;\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li>{L === 'a' ? i : 0}</li>)}</ul>;",
        "import { LABEL } from './labels';\nconst [m] = createSignal(LABEL);\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li>{m() === 'a' ? i : 0}</li>)}</ul>;",
        // Review (opus-232): a user component's body runs per remake under `.map`.
        "function Row() { console.log('row'); return <span>r</span>; }\nexport const a = <ul>{Array.from(rows()).map((x) => <li><Row /></li>)}</ul>;",
        "import { LABEL } from './labels';\nfunction Row() { return <span>{LABEL}</span>; }\nexport const a = <ul>{Array.from(rows()).map((x) => <li><Row /></li>)}</ul>;",
        // (c) under hydration: a `let` declared outside the callback the constants do not know
        // (its initializer may hold an import's value; review opus-232).
        "let label = 'x';\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={typeof label === \"string\" ? label : \"\"}>{typeof x === \"string\" && x}</li>)}</ul>;",
        // Nor a catch parameter (a value one build may throw and the other not).
        "export function A() { try { return null; } catch (e) { return <ul>{Array.from(rows()).map((x) => <li title={typeof e === \"string\" ? e : \"\"}>{typeof x === \"string\" && x}</li>)}</ul>; } }",
        // Even one that runs nothing of its own: no fact proves a component's body pure yet
        // (a follow-up).
        "function Row(props) { return <li>{props.x}</li>; }\nexport const a = <ul>{Array.from(rows()).map((x) => <Row x={x} on={sel() === x} />)}</ul>;",
        // A patched built-in (the fix-offer gate, #232 part A).
        "Array.prototype.push = function (...v) { console.log('push'); return v.length; };\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li>{i}</li>)}</ul>;",
    ];
    let mut offered = Vec::new();
    for body in withheld {
        let source = format!("{header}{body}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        if !diagnostics[0].suggestions.is_empty() {
            offered.push(source);
        }
    }
    assert!(offered.is_empty(), "offered:\n{}", offered.join("\n---\n"));
    // Kept: Solid accessors and pure built-ins given primitives; the index, a literal, a
    // `typeof` test's binding, a list of primitives' item; a handler reads what it likes.
    let kept = [
        "export const a = <ul>{Array.from(rows()).map((x) => <li class={sel() === x ? 'on' : ''}>-</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li>{Math.max(i, 1)}: {String(i)}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li title={`#${i}`}>{typeof x === 'number' ? x : ''}</li>)}</ul>;",
        "export const a = <ul>{['a', sel() === 'a' ? 'b' : 'c'].map((x) => <li title={x}>{x}</li>)}</ul>;",
        "export const a = <ul>{Object.keys(rows()).map((k) => <li title={k}>{k}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li onClick={() => track(Date.now(), i)}>{i}</li>)}</ul>;",
        "export const a = <ul>{Array.from(rows()).map((x, i) => <li style={{ width: `${i}px` }}>-</li>)}</ul>;",
    ];
    for body in kept {
        let source = format!("{header}{body}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
    }
    // (c) applies only where the output may hydrate: a host attesting `hydratable: false`
    // keeps the fix beside an `isServer` read.
    let source = format!(
        "{header}import {{ isServer }} from '@solidjs/web';\nexport const a = <ul>{{Array.from(rows()).map((x, i) => <li title={{isServer ? 's' : 'c'}}>{{i}}</li>)}}</ul>;"
    );
    let render = solid_semantic::host::RenderConfig {
        hydratable: solid_semantic::host::Known::Known(false),
        ..dom_render()
    };
    let diagnostics = check_under(
        RULE,
        &source,
        false,
        solid_kernel::SourceType::tsx(),
        &render,
    );
    assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
}

/// #232 (c), the list: under hydration the client's item at an index adopts the row the server
/// rendered for its own item there; `<For>` keeps that row after an update, `.map` makes it
/// again with the client's value. So the list itself must be the same in both builds: made of
/// literals, the constants, Solid's imports, the globals' dense-array makers, and plain
/// signals seeded with such a value and written only by native elements' event handlers
/// written in place (run on an event, in the client, once the rows are hydrated). A prop, an
/// import, a signal seeded with one or written elsewhere (a timer, an effect, an export) is
/// not. Runtime twins: `solid_equiv/tests/prefer_for_fix.rs` (`list-import`, `list-props`,
/// `list-timer`, and `fix-kept`'s handler write).
#[test]
fn under_hydration_the_list_must_be_the_same_in_both_builds() {
    let row = "(x) => <li>{typeof x === \"string\" && x}</li>";
    let header = "import { createSignal } from 'solid-js';\n";
    let withheld = [
        // The issue's review (R1): a signal seeded with an import, a prop.
        "import { LIST } from './l';\nconst [rows] = createSignal(LIST);\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "export const A = (props) => <ul>{Array.from(props.rows()).map(ROW)}</ul>;",
        "export const A = (props) => <ul>{[...props.rows].map(ROW)}</ul>;",
        // Seeded with a binding the constants do not know, or an import inside a literal.
        "import { LABEL } from './l';\nconst [rows] = createSignal([LABEL]);\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "let seed = ['a'];\nconst [rows] = createSignal(seed);\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        // Written where the write may commit before the hydration in one build only.
        "const [rows, setRows] = createSignal(['a']);\nsetTimeout(() => setRows(['b']));\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "const [rows, setRows] = createSignal(['a']);\nexport { setRows };\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "import { load } from './l';\nconst [rows, setRows] = createSignal(['a']);\nload().then(setRows);\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        // A handler not written in place, or a component's (it may call it while rendering).
        "const [rows, setRows] = createSignal(['a']);\nconst add = () => setRows(['b']);\nexport const a = <><button onClick={add} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "import { Button } from './b';\nconst [rows, setRows] = createSignal(['a']);\nexport const a = <><Button onClick={() => setRows(['b'])} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "const [rows, setRows] = createSignal(['a']);\nexport const a = <><button onClick={(setRows(['b']), () => {})} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        // A receiver's own callback that reads what the builds may hold apart: an import, a
        // function of the module (its code runs once per `.map` run).
        "import { keep } from './k';\nconst [rows] = createSignal(['a']);\nexport const a = <ul>{Array.from(rows()).filter(keep).map(ROW)}</ul>;",
        "import { LABEL } from './l';\nconst [rows] = createSignal(['a']);\nfunction keep(x) { return x !== LABEL; }\nexport const a = <ul>{Array.from(rows()).filter((x) => keep(x)).map(ROW)}</ul>;",
        "const [rows] = createSignal(['a']);\nexport const a = <ul>{Array.from(rows(), (x) => x + navigator.language).map(ROW)}</ul>;",
        // The module reads its environment outside a handler (narrowed to handlers only, #232
        // item 2): a host global anywhere else, `import.meta`, `isServer`, a handler that is not
        // written in place or is a component's.
        "const [rows] = createSignal(['a']);\nconst key = Symbol('k');\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "const [rows] = createSignal(['a']);\nconst dev = import.meta.env.DEV;\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "import { isServer } from 'solid-js/web';\nconst [rows] = createSignal(['a']);\nconst on = isServer;\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "const [rows] = createSignal(['a']);\nconst go = () => fetch('/x');\nexport const a = <><button onClick={go} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "import { Button } from './b';\nconst [rows] = createSignal(['a']);\nexport const a = <><Button onClick={() => fetch('/x')} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "import * as S from 'solid-js';\nconst [rows] = createSignal(['a']);\nexport const a = <ul>{Array.from(rows()).map((x) => <li title={S.isServer ? 's' : 'c'}>-</li>)}</ul>;",
    ];
    let mut offered = Vec::new();
    for body in withheld {
        let source = format!("{header}{}", body.replace("ROW", row));
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        if !diagnostics[0].suggestions.is_empty() {
            offered.push(source.clone());
        }
        // Not vacuous: a host attesting no hydration offers the fix there, but where the
        // row or the gate refuses it for another reason.
        if !body.contains("isServer") && !body.contains("keep(x)") {
            assert_eq!(check_spa(&source)[0].suggestions.len(), 1, "{source}");
        }
    }
    assert!(offered.is_empty(), "offered:\n{}", offered.join("\n---\n"));
    let kept = [
        // A literal seed, written by native elements' handlers written in place only (an
        // updater, a nested function, `on:`).
        "const [rows, setRows] = createSignal(['a', 'b']);\nexport const a = <><button onClick={() => setRows([...rows(), 'c'])} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "const [rows, setRows] = createSignal([]);\nexport const a = <><button on:click={() => setTimeout(() => setRows((r) => [...r, 'c']))} /><ul>{[...rows()].filter((x) => x !== 'b').map(ROW)}</ul></>;",
        "const [rows, setRows] = createSignal([{ id: 1 }]);\nexport const a = <><button onClick={function () { setRows([]); }} /><ul>{Object.keys(rows()).map(ROW)}</ul></>;",
        // A seed of the constants; no setter.
        "const SEED = 'a';\nconst [rows] = createSignal([SEED, 'b']);\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        // The environment read in a native element's handler written in place only (#232
        // item 2): it runs on an event, in the client.
        "const [rows, setRows] = createSignal(['a']);\nexport const a = <><button onClick={async () => setRows(await (await fetch('/x')).json())} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "const [rows] = createSignal(['a']);\nexport const a = <ul>{Array.from(rows()).map((x, i) => <li onClick={() => console.log(window.location.href, i)}>{typeof x === \"string\" && x}</li>)}</ul>;",
    ];
    for body in kept {
        let source = format!("{header}{}", body.replace("ROW", row));
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
    }
    // One walk of the module: n lists over n signals, each written by its own handler.
    let lists = |n: usize| {
        let mut source = String::from(header);
        let mut jsx = String::new();
        for i in 0..n {
            source.push_str(&format!("const [r{i}, s{i}] = createSignal(['a']);\n"));
            jsx.push_str(&format!(
                "<button onClick={{() => s{i}(['b'])}} /><ul>{{Array.from(r{i}()).map({row})}}</ul>"
            ));
        }
        source.push_str(&format!("export const a = <>{jsx}</>;\n"));
        source
    };
    let source = lists(3);
    assert!(
        check(RULE, &source)
            .iter()
            .all(|d| d.suggestions.len() == 1),
        "{source}"
    );
    support::scaling::assert_linear("hydration: n lists", 64, lists, |source: &String| {
        check(RULE, source).len()
    });
}

/// Review (opus-232-2), #232 (c): the list's proof under hydration against a maker given a
/// value the builds compute apart, a store, a setter that escapes (a context, an object, the
/// tuple), and handlers written in place on a spread element or an `<img>` (run once the
/// element is claimed; a write before the hydration: `review-ref-click` and
/// `review-module-click` in `solid_equiv/tests/prefer_for_fix.rs`).
#[test]
fn under_hydration_the_list_proof_holds_against_review_probes() {
    let row = "(x) => <li>{typeof x === \"string\" && x}</li>";
    let header = "import { createSignal, createStore, createContext } from 'solid-js';\n";
    let withheld = [
        "const [rows] = createSignal(Array.from({ length: Math.random() * 3 | 0 }, () => 'a'));\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "const [rows] = createSignal([String(Math.random())]);\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "export const a = <ul>{Array.from(String(Date.now())).map(ROW)}</ul>;",
        "export const a = <ul>{Object.keys({ [String(Math.random())]: 1 }).map(ROW)}</ul>;",
        "export const a = <ul>{Array.of(new Date().toISOString()).map(ROW)}</ul>;",
        "export const a = <ul>{Array.from(String(performance.now())).map(ROW)}</ul>;",
        "export const a = <ul>{Array.from(crypto.randomUUID()).map(ROW)}</ul>;",
        "export const a = <ul>{Object.keys(globalThis).map(ROW)}</ul>;",
        "const [rows, setRows] = createStore(['a']);\nexport const a = <><button onClick={() => setRows(0, 'b')} /><ul>{Array.from(rows).map(ROW)}</ul></>;",
        "const [rows, setRows] = createSignal(['a']);\nconst Ctx = createContext();\nexport const a = <Ctx value={setRows}><ul>{Array.from(rows()).map(ROW)}</ul></Ctx>;",
        "const [rows, setRows] = createSignal(['a']);\nconst box = { setRows };\nsetTimeout(() => box.setRows(['b']));\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "const s = createSignal(['a']);\nconst [rows, setRows] = s;\nsetTimeout(() => s[1](['b']));\nexport const a = <ul>{Array.from(rows()).map(ROW)}</ul>;",
        "const [rows, setRows] = createSignal(['a']);\nexport const a = <><my-el onPing={() => setRows(['b'])} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
    ];
    let kept = [
        "const [rows, setRows] = createSignal(['a']);\nexport const a = (p) => <><button {...p} onClick={() => setRows(['b'])} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "const [rows, setRows] = createSignal(['a']);\nexport const a = <><img src='x' onLoad={() => setRows(['b'])} /><ul>{Array.from(rows()).map(ROW)}</ul></>;",
        "const [n] = createSignal(2);\nexport const a = <ul>{Array.from({ length: n() }, () => 'a').map(ROW)}</ul>;",
    ];
    let mut wrong = Vec::new();
    for (bodies, fixes) in [(&withheld[..], 0), (&kept[..], 1)] {
        for body in bodies {
            let source = format!("{header}{}", body.replace("ROW", row));
            let diagnostics = check(RULE, &source);
            if diagnostics.len() != 1 || diagnostics[0].suggestions.len() != fixes {
                wrong.push(format!("expected {fixes} fix: {source}\n{diagnostics:#?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

/// #232 (b) granted by the type layer (`CheckCx::primitive_items_grant`): over
/// `Array.from(props.items)` or `[...props.items]`, a row that converts its item (`{item}`,
/// `title={item}`) gets the `<For>` fix where TypeScript proves the props member declared an
/// array of primitives (`Ask::PrimitiveItemsMember`) and every T-gate holds; withheld when any
/// question answers anything but yes, and with no type layer (the report stands, no fix).
/// The questions as `kind@token`; `None`: the facts refuse the grant (no fix, whatever the
/// answers).
fn item_grant(source: &str) -> Option<Vec<String>> {
    let typed = |answer: &dyn Fn(Ask, &str) -> Answer| {
        check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            answer,
        )
    };
    // Without a type layer: the report, no fix.
    let fast = check_spa(source);
    assert_eq!(fast.len(), 1, "{source}: {fast:#?}");
    assert!(fast[0].suggestions.is_empty(), "{source}: {fast:#?}");
    let (unknown, _) = typed(&|_, _| Answer::Unknown);
    assert_eq!(unknown, fast, "{source}");
    let (found, pending) = typed(&|_, _| Answer::Yes);
    assert_eq!(found.len(), 1, "{source}: {found:#?}");
    let Some(case) = pending.iter().find(|case| !case.fixes.is_empty()) else {
        assert!(found[0].suggestions.is_empty(), "{source}: {found:#?}");
        return None;
    };
    assert_eq!(found[0].suggestions.len(), 1, "{source}");
    assert!(
        found[0].suggestions[0]
            .message
            .starts_with("Render the list with <For>")
    );
    let questions = &case.fixes[0].questions;
    assert!(
        questions
            .iter()
            .any(|question| matches!(question.ask, Ask::Verify(_))),
        "{source}: the fix gate (T7)"
    );
    // Any one answer but yes withholds it.
    for (index, question) in questions.iter().enumerate() {
        let token = &source[question.span.start as usize..question.span.end as usize];
        for refused in [Answer::No, Answer::Unknown] {
            let (found, _) = typed(&|ask, at| {
                if ask == question.ask && at == token {
                    refused
                } else {
                    Answer::Yes
                }
            });
            assert_eq!(found.len(), 1, "{source}: {index} {refused:?}");
            assert!(
                found[0].suggestions.is_empty(),
                "{source}: {index} {refused:?}"
            );
        }
    }
    Some(
        questions
            .iter()
            .filter(|question| !matches!(question.ask, Ask::Verify(_)))
            .map(|question| {
                format!(
                    "{}@{}",
                    question.ask.as_str(),
                    &source[question.span.start as usize..question.span.end as usize]
                )
            })
            .collect(),
    )
}

#[test]
fn a_type_grant_proves_a_props_list_of_primitives() {
    let source = "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n";
    assert_eq!(
        item_grant(source).unwrap(),
        [
            "checked@",
            "declared@items",
            // The property as the props' type declares it: from the props' binding to its name.
            "primitive-items-member@props: { items: string[] }) {\n  return <ul>{Array.from(props.items",
            // No error over the exporting statement, nor over the receiver.
            &format!("unreported@{}", source.trim_end()),
            "unreported@Array.from(props.items)",
        ]
    );
    let (found, _) = check_typed_under(
        RULE,
        source,
        solid_kernel::SourceType::tsx(),
        spa_render(),
        |_, _| Answer::Yes,
    );
    assert_eq!(
        found[0].suggestions[0].apply(source),
        "import { For } from \"solid-js\";\nexport function List(props: { items: string[] }) {\n  return <ul><For each={Array.from(props.items)}>{(item) => <li title={item}>{item}</li>}</For></ul>;\n}\n"
    );
    // A spread copy, an index, every exported form, a canonical `// @ts-check` (T1 unasked).
    for source in [
        "export function List(props: { items: number[] }) {\n  return <ul>{[...props.items].map((n) => <li>{n}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item, i) => <li title={`${i}`}>{item}</li>)}</ul>;\n}\n",
        "export default function (props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        "export const List = (props: { items: string[] }) => <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n",
        "export default (props: { items: string[] }) => <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n",
        "export const List = function (props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n};\n",
        "// @ts-check\nexport function List(props) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
    ] {
        let questions = item_grant(source).unwrap_or_else(|| panic!("no grant: {source}"));
        assert!(
            questions
                .iter()
                .any(|question| question.starts_with("primitive-items-member@props")),
            "{source}: {questions:?}"
        );
        assert_eq!(
            questions.iter().any(|question| question == "checked@"),
            !source.starts_with("// @ts-check"),
            "{source}: {questions:?}"
        );
    }
}

#[test]
fn a_type_grant_the_facts_refuse_keeps_the_fix_off() {
    for source in [
        // Not exported as itself: an unseen caller is no premise (T6), nor a caller the module
        // shows.
        "function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\nexport { List };\n",
        "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\nexport const App = () => <List items={[\"a\"]} />;\n",
        // A receiver whose items are not the member's own: a cast, a map function, a call,
        // another element, a shadowed `Array`, an optional chain.
        "export function List(props: { items: unknown }) {\n  return <ul>{Array.from(props.items as string[]).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items, (x) => x as any).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: () => string[] }) {\n  return <ul>{Array.from(props.items()).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul>{[...props.items, {}].map((item) => <li>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items.filter((x) => x)).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        // A props object not read by static members alone (a write, a hand-off), a default.
        "export function List(props: { items: string[] }) {\n  keep(props);\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] } = { items: [] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        // A call that may narrow the member where it is read (T4).
        "function only(v: unknown): asserts v is string[] {}\nexport function List(props: { items: unknown }) {\n  only(props.items);\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        // A suppressed error over the receiver (T2).
        "export function List(props: { items: number }) {\n  // @ts-ignore\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        // `// @ts-nocheck` (T1).
        "// @ts-nocheck\nexport function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
        // A pattern for the item reads its members once (unchanged: not the item itself).
        "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map(({ length }) => <li>{length}</li>)}</ul>;\n}\n",
    ] {
        assert_eq!(item_grant(source), None, "{source}");
    }
    // (a) and (c) stand: a call in a tracked slot, and under hydration a prop's list. Nor a
    // shadowed `Array` (no dense array: reported only on the type layer's answers).
    for (source, render) in [
        (
            "const Array = { from: (x: unknown) => [{}] };\nexport function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
            spa_render(),
        ),
        (
            "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li title={(console.log(item), item)}>-</li>)}</ul>;\n}\n",
            spa_render(),
        ),
        (
            "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;\n}\n",
            dom_render(),
        ),
    ] {
        let (found, _) = check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            render,
            |_, _| Answer::Yes,
        );
        assert_eq!(found.len(), 1, "{source}");
        assert!(found[0].suggestions.is_empty(), "{source}: {found:#?}");
    }
}

/// The type grant's gates cost linear work in the number of lists one component's props give
/// (each `Array.from(props.pN)` is a call handed the props: T4's narrowing calls of one root).
#[test]
fn item_grants_cost_linear_work() {
    let lists = |n: usize| {
        let maps: String = (0..n)
            .map(|i| format!("{{Array.from(props.p{i}).map((item) => <li>{{item}}</li>)}}"))
            .collect();
        format!(
            "export function List(props: {{ [k: string]: string[] }}) {{\n  return <ul>{maps}</ul>;\n}}\n"
        )
    };
    let measure = |source: &String| {
        check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            |_, _| Answer::Yes,
        )
        .0
        .iter()
        .filter(|found| !found.suggestions.is_empty())
        .count()
    };
    // Calls handed the props in handlers (functions that do not enclose the lists): each
    // grant's T4 asks of its own functions only. Another member than the lists' (a call
    // handed a list's own member withholds its grant).
    let handlers = |n: usize| {
        let maps: String = (0..n)
            .map(|i| format!("<button onClick={{() => use(props.q{i})}} />{{Array.from(props.p{i}).map((item) => <li>{{item}}</li>)}}"))
            .collect();
        format!(
            "export function List(props: {{ [k: string]: string[] }}) {{\n  return <ul>{maps}</ul>;\n}}\n"
        )
    };
    assert_eq!(measure(&lists(3)), 3);
    assert_eq!(measure(&handlers(3)), 3);
    support::scaling::assert_linear("item grants: n lists of one props", 64, lists, measure);
    support::scaling::assert_linear("item grants: n lists, n handlers", 64, handlers, measure);
}

/// `<For>` keeps a row whose new item is `===` its old one: `-0` for `0`. Only `/` and `**`
/// tell the zeros apart (`1 / -0` is `-Infinity`; every conversion to a string gives `"0"`),
/// so a row dividing by a binding its callback declares (the item, an alias of it) is not
/// fixed, whether the type layer grants the item (`number[]`) or the facts prove it (an
/// operator's result in a literal list). Runtime twin: `typed-negative-zero`.
#[test]
fn no_fix_where_a_row_tells_negative_zero_apart() {
    for source in [
        "export function List(props) {\n  return <ul>{[props.a * 1, 1].map((n, i) => <li>{i + 1 / n}</li>)}</ul>;\n}\n",
        "export function List(props) {\n  return <ul>{[props.a * 1, 1].map((n, i) => <li>{i + n ** -1}</li>)}</ul>;\n}\n",
        "export function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((n, i) => <li>{i + 1 / n}</li>)}</ul>;\n}\n",
        "export function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((n, i) => <li title={`${i}${1 / n}`}>x</li>)}</ul>;\n}\n",
        "export function List(props: { items: number[] }) {\n  return <ul>{[...props.items].map((n, i) => <li>{i + n ** -1}</li>)}</ul>;\n}\n",
        "export function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((n, i) => <li>{i + 1 / Math.sign(n)}</li>)}</ul>;\n}\n",
    ] {
        let (typed, _) = check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            |_, _| Answer::Yes,
        );
        for found in [check_spa(source), typed] {
            assert_eq!(found.len(), 1, "{source}: {found:#?}");
            assert!(found[0].suggestions.is_empty(), "{source}: {found:#?}");
        }
    }
    // Dividing by the index, or by nothing the callback declares, still is.
    for source in [
        "export function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((n, i) => <li title={n}>{i / 2}</li>)}</ul>;\n}\n",
        "export function List(props: { items: number[] }) {\n  return <ul>{Array.from(props.items).map((n, i) => <li>{i + n * -1}</li>)}</ul>;\n}\n",
    ] {
        let (typed, _) = check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            |_, _| Answer::Yes,
        );
        assert_eq!(typed.len(), 1, "{source}: {typed:#?}");
        assert_eq!(typed[0].suggestions.len(), 1, "{source}: {typed:#?}");
    }
    // Nested divisions by the index: each identifier is checked once, as the walk reaches it.
    let chain = |n: usize| {
        let divisions = (0..n).fold("i".to_owned(), |inner, _| format!("(i + 1) / ({inner})"));
        format!(
            "export function List(props: {{ items: number[] }}) {{\n  return <ul>{{Array.from(props.items).map((n, i) => <li title={{n}}>{{{divisions}}}</li>)}}</ul>;\n}}\n"
        )
    };
    let measure = |source: &String| {
        check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            |_, _| Answer::Yes,
        )
        .0[0]
            .suggestions
            .len()
    };
    assert_eq!(measure(&chain(3)), 1);
    support::scaling::assert_linear("nested divisions by the index", 64, chain, measure);
}

/// The grant reads the array the props member holds as its type declares it; the module may
/// not put anything else in it (review opus-type-grant): no use of the member but a copy
/// (`Array.from(props.items)`, a spread). A write in a handler, which no narrowing check sees
/// (it runs in a nested function), an `any` pushed, a cast, a call handed the array, a member
/// read of it: no fix. Two copies of one member: both fixed.
#[test]
fn no_type_grant_where_the_module_touches_the_props_list() {
    let fixes = |source: &str| -> Vec<usize> {
        let (typed, _) = check_typed_under(
            RULE,
            source,
            solid_kernel::SourceType::tsx(),
            spa_render(),
            |_, _| Answer::Yes,
        );
        typed.iter().map(|found| found.suggestions.len()).collect()
    };
    for source in [
        "export function List(props: { items: string[] }) {\n  return <ul onClick={() => props.items.push(JSON.parse(\"{}\"))}>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul onClick={() => { props.items[0] = JSON.parse(\"{}\"); }}>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  const go = () => (props.items as any[]).push({});\n  return <ul onClick={go}>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul onClick={() => Object.assign(props.items, [{}])}>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  queueMicrotask(() => props.items.splice(0, 0, JSON.parse(\"{}\")));\n  return <ul>{[...props.items].map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
        "export function List(props: { items: string[] }) {\n  return <ul data-n={props.items.length}>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}</ul>;\n}\n",
    ] {
        assert_eq!(fixes(source), [0], "{source}");
    }
    assert_eq!(
        fixes(
            "export function List(props: { items: string[] }) {\n  return <ul>{Array.from(props.items).map((item) => <li title={item}>{item}</li>)}{[...(props.items)].map((item) => <i>{item}</i>)}</ul>;\n}\n"
        ),
        [1, 1]
    );
}

/// Review of #386: what the module itself writes through its data stays seen when the walk
/// reaches a record past a method's or a built-in's result (`items.at(0)`, `items.find(f)`,
/// `items.filter(f).forEach(…)`, `items.slice()[0]`, `items.entries()`), through a `for … of`
/// variable, a local alias (`const first = items[0]`, `const [first] = items`, `const c =
/// conf`), any name a callback given the list binds (`reduce`'s item, `toSorted`'s, a default),
/// or exported as a record (`export const first = items[0]`, `export default items[0]`): a
/// getter given to a record, a store's member stored in one, still reported. Left to the
/// premise (code the data is handed to): a call's argument, a returned value, `new Proxy`,
/// `Array.prototype.forEach.call`, an array literal holding it.
#[test]
fn module_data_written_through_aliases_stays_reported() {
    let prelude = "import { createSignal, createStore } from 'solid-js';\nconst [t, setT] = createSignal(0);\nexport const bump = () => setT(1);\nconst [st] = createStore({ row: { lines: 2 } });\n";
    let inner = "(item) => <ul>{Array.from({ length: item.lines }).map(() => <li />)}</ul>";
    let conf = "[1, ...(conf.s === 'a' ? [2] : [])].map(() => <li />)";
    let sources = [
        (
            "const items = [{ lines: 2 }];\nfor (const x of items) Object.defineProperty(x, 'lines', { get: () => t() });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nfor (const x of items) x.lines = st.row;",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nlet x;\nfor (x of items);",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nObject.defineProperty(items.find(() => true), 'lines', { get: () => t() });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.at(0).lines = st.row;",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\n(items?.at(0)).lines = st.row;",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.filter(() => true).forEach((x) => { x.lines = st.row; });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nObject.values(items).forEach((x) => { x.lines = st.row; });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nconst first = items[0];\nfirst.lines = st.row;",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nconst [first] = items;\nObject.defineProperty(first, 'lines', { get: () => t() });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nexport const first = items[0];",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nexport const all = items;",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nexport default items[0];",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.slice()[0].lines = st.row;",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.reduce((acc, x) => { x.lines = st.row; return acc; }, 0);",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.toSorted((a) => { a.lines = st.row; return 0; });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.forEach((a = 1) => { a.lines = st.row; });",
            inner,
        ),
        (
            "const items = [{ box: { lines: 2 } }];\nitems.forEach(({ box }) => { box.lines = st.row; });",
            inner,
        ),
        (
            "const items = [{ lines: 2 }];\nitems.entries().next().value[1].lines = st.row;",
            inner,
        ),
        (
            "const conf = { s: 'a', f: () => 1 };\nconst c = conf;\nconst d = c;\nObject.defineProperty(d, 's', { get: () => t() });",
            conf,
        ),
        (
            "const conf = { s: 'a', f: () => 1 };\nexport const c = conf;",
            conf,
        ),
    ];
    for (declaration, child) in sources {
        let child = if child == inner {
            format!("items.map({inner})")
        } else {
            child.to_owned()
        };
        let source = format!(
            "{prelude}{declaration}\nexport function App() {{ return <div><b>{{t()}}</b>{{{child}}}</div>; }}"
        );
        let reported = spans(&source, &check(RULE, &source));
        assert!(
            reported.iter().any(|span| span.contains("=> <li")),
            "{source}\n{reported:?}"
        );
    }
}
