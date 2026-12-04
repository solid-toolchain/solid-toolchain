mod support;
use support::*;

const RULE: &str = "solid/no-destructure";

#[test]
fn parameter() {
    let source = "function Greeting({ name }) { return <h1>Hello {name}</h1>; }";
    assert_eq!(spans(source, &check(RULE, source)), ["{ name }"]);
    assert_eq!(
        fixed(RULE, source),
        "function Greeting(props) { return <h1>Hello {props.name}</h1>; }"
    );
}

#[test]
fn arrow_with_types_renamed_and_quoted_keys() {
    let source = r#"const Card = ({ title: heading, "aria-label": label }: Props) => (
  <section aria-label={label}><h2>{heading}</h2></section>
);"#;
    assert_eq!(
        fixed(RULE, source),
        r#"const Card = (props: Props) => (
  <section aria-label={props["aria-label"]}><h2>{props.title}</h2></section>
);"#
    );
}

#[test]
fn shorthand_and_nested_functions() {
    let source = "function Item({ id, label }) {\n  const select = () => send({ id });\n  return <li onClick={select}>{label}</li>;\n}";
    assert_eq!(
        fixed(RULE, source),
        "function Item(props) {\n  const select = () => send({ id: props.id });\n  return <li onClick={select}>{props.label}</li>;\n}"
    );
}

#[test]
fn component_tag() {
    // `<props.Icon>` would be called as a method of `props` by the server build (F1, #61): a
    // local used as a tag has no fix.
    let source =
        "function Frame({ Icon, label }) { return <div><Icon size={2}>{label}</Icon></div>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

/// A pattern whose locals are read only where Solid binds the value once by design, or never,
/// holds what `props.key` would have there: a runtime oracle rendered both forms, updated the
/// props and saw no difference.
#[test]
fn bound_once_not_reported() {
    for source in [
        // Unused, or nothing bound.
        "function A({ a }) { return <i />; }",
        "let A = ({}) => <div />;",
        // A native element's handler or `ref`, bound once.
        "function A({ onPick, ref }) { return <button onClick={onPick} ref={ref} />; }",
        // A component tag (created once either way), a value marked static.
        "function A({ Icon }) { return <div><Icon size={2} /></div>; }",
        "function A({ a }) { return <i>{/*@static*/ a}</i>; }",
        // The body form.
        "function A(props) { const { onPick } = props; return <button onClick={onPick} />; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn read_beyond_once_reported() {
    for source in [
        // Setup code: what it computes is shown, and never updates.
        "function A({ name }) { const message = name ? `Hi ${name}` : 'Hi'; return <p>{message}</p>; }",
        "function A({ initial }) { const [n] = createSignal(initial); return <i>{n()}</i>; }",
        // A handler that runs later reads the prop then.
        "function A({ onPick }) { return <button onClick={() => onPick()} />; }",
        // A component's attribute is a getter, whatever its name.
        "function A({ onPick }) { return <Button onClick={onPick} />; }",
        // An effect, a closure in setup code, a spread, a custom element's handler.
        "function A({ a }) { createEffect(() => a, (v) => log(v)); return <i />; }",
        "function A({ a }) { const read = () => a; return <i onClick={read} />; }",
        "function A({ a }) { return <i {...{ a }} />; }",
        "function A({ onPick }) { return <my-el onPick={onPick} />; }",
        "function A(props) { const { a } = props; return <i>{a}</i>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

#[test]
fn reported_without_a_fix() {
    for source in [
        // A default, a rest, a nested pattern.
        "function A({ a = 1 }) { return <i>{a}</i>; }",
        "function A({ a, ...rest }) { return <i {...rest}>{a}</i>; }",
        "function A({ user: { name } }) { return <i>{name}</i>; }",
        // A computed key.
        "function A({ [key]: value }) { return <i>{value}</i>; }",
        // `props` already means something there.
        "function A({ a }) { const props = 1; return <i>{a}{props}</i>; }",
        "const props = {}; function A({ a }) { return <i>{a}{props.b}</i>; }",
        // A write.
        "function A({ a }) { a = 2; return <i>{a}</i>; }",
        // A parameter default.
        "function A({ a } = {}) { return <i>{a}</i>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn body() {
    let source = "function Greeting(props) {\n  const { name, title } = props;\n  return <h1>{title} {name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["{ name, title }"]);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn not_components() {
    for source in [
        // A callback's data item.
        "function List(props) { return <ul>{props.items.map(({ id }) => <li>{id}</li>)}</ul>; }",
        "const rows = items.map(({ id }) => <li>{id}</li>);",
        // A lowercase helper, a render prop.
        "function renderRow({ id }) { return <li>{id}</li>; }",
        "const row = ({ id }) => <li>{id}</li>;",
        "<Show when={x}>{({ id }) => <i>{id}</i>}</Show>;",
        // No JSX of its own.
        "function Store({ a }) { return () => <i>{a}</i>; }",
        "function format({ a }) { return a; }",
        // Two parameters.
        "function Pair({ a }, ref) { return <i>{a}</i>; }",
        // A destructure of something else in the body.
        "function A(props) { const { a } = store; return <i>{a}</i>; }",
        "function A(props) { const [local, rest] = splitProps(props, ['a']); return <i {...rest}>{local.a}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn hoc_argument_is_a_component() {
    let source = "export default Wrap(({ a }) => <i>{a}</i>);";
    assert_eq!(
        fixed(RULE, source),
        "export default Wrap((props) => <i>{props.a}</i>);"
    );
}

#[test]
fn a_props_value_destructured_and_read_in_jsx() {
    // smail's `Mailbox`: an object of accessors passed as one prop, destructured once.
    let source = "import { Show } from 'solid-js';\nfunction Mailbox(props) {\n  const { inbox, address, pending } = props.inbox;\n  const busy = () => pending() !== null;\n  return <Show when={address()}>{inbox().status}{busy()}</Show>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["{ inbox, address, pending }"]);
    assert!(
        diagnostics[0]
            .message
            .contains("Destructuring `props.inbox` reads the prop"),
        "{}",
        diagnostics[0].message
    );
    assert!(diagnostics[0].message.contains("(`props.inbox.address`)"));
    // #104: `address` is an accessor still called in the JSX, which updates with its signal;
    // what goes stale is the member taken once: a new `props.inbox`, or a member replaced on it.
    assert_eq!(
        diagnostics[0].message,
        "Destructuring `props.inbox` reads the prop, and each member taken from it, once when the component runs: the JSX that uses `address` keeps the member read then, and never sees a new `props.inbox` from the parent nor a member replaced on it. Read the member where it is used (`props.inbox.address`)"
    );
    assert!(!diagnostics[0].message.contains("never sees a new value"));
    // `pending()` is called in a function of its own (`busy`): with the member absent, its
    // error would name `(0 , props.inbox.pending)` instead of `pending`. No fix (F1, #61).
    assert!(diagnostics[0].suggestions.is_empty());
    // Called in the JSX itself, each call stays unbound: `this` stays `undefined`.
    let source = "import { Show } from 'solid-js';\nfunction Mailbox(props) {\n  const { inbox, address } = props.inbox;\n  return <Show when={address()}>{inbox().status}</Show>;\n}";
    assert_eq!(
        fixed(RULE, source),
        "import { Show } from 'solid-js';\nfunction Mailbox(props) {\n  return <Show when={(0, props.inbox.address)()}>{(0, props.inbox.inbox)().status}</Show>;\n}"
    );
}

/// F1 (crates/solid_fuzz README, #61): a called local stays an unbound call, so the callee's
/// `this` stays `undefined`, and the compiler's plain zero-argument child (`{show()}`, which
/// inserts the callee itself) stays one. A call in a function of the component's own (a
/// handler) is not fixed: with the prop absent it throws a message naming the callee as written.
#[test]
fn a_called_local_stays_unbound() {
    for (source, after) in [
        (
            "export function Spinner({ show }) { return <i>{show()}</i>; }",
            "export function Spinner(props) { return <i>{(0, props.show)()}</i>; }",
        ),
        (
            "function A({ format, value }) { return <i title={(format)(value)}>{format?.(value)}</i>; }",
            "function A(props) { return <i title={((0, props.format))(props.value)}>{(0, props.format)?.(props.value)}</i>; }",
        ),
        (
            "function A({ tag }) { return <i>{tag`x`}</i>; }",
            "function A(props) { return <i>{(0, props.tag)`x`}</i>; }",
        ),
        (
            "function Mailbox(props) {\n  const { address } = props.inbox;\n  return <i>{address()}</i>;\n}",
            "function Mailbox(props) {\n  return <i>{(0, props.inbox.address)()}</i>;\n}",
        ),
    ] {
        assert_eq!(fixed(RULE, source), after, "{source}");
    }
    for source in [
        "function A({ onPick }) { return <button onClick={() => onPick()} />; }",
        "function A({ items, format }) { return <ul>{items.map((item) => <li>{format(item)}</li>)}</ul>; }",
        "function Auth(props) {\n  const { afterSubmit } = props.form;\n  return <form onSubmit={function () { afterSubmit(); }}>{afterSubmit}</form>;\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert!(!diagnostics.is_empty(), "{source}");
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.suggestions.is_empty()),
            "{source}"
        );
    }
}

#[test]
fn a_props_value_destructured_forms() {
    // An array pattern, a string key, a shorthand use, a merged props object.
    let source = "import { merge } from 'solid-js';\nfunction List(_props) {\n  const props = merge({ items: [] }, _props);\n  const [first, second] = props.items;\n  const { 'aria-label': label, tone } = props.style.text;\n  return <ul aria-label={label} style={{ tone }}>{first}{second.name}</ul>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["[first, second]", "{ 'aria-label': label, tone }"]
    );
    // The array pattern: reported, no fix, and no index read advised (#146: it iterates, and
    // nothing proves a prop's member an array; `props.items[0]` of a `Set` is `undefined`).
    assert!(diagnostics[0].suggestions.is_empty());
    assert!(
        diagnostics[0]
            .message
            .ends_with("Read the member where it is used"),
        "{}",
        diagnostics[0].message
    );
    let after = diagnostics[1].suggestions[0].apply(source);
    assert!(
        after.contains("<ul aria-label={props.style.text[\"aria-label\"]} style={{ tone: props.style.text.tone }}>"),
        "{after}"
    );
    assert_eq!(check(RULE, &after).len(), 1);
    for source in [
        "function Tags(props) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}",
        "function Tags(props: { tags: Set<string> }) {\n  const [first] = props.tags;\n  return <b>{first}</b>;\n}",
        "function Tags(props: { tags: string[] }) {\n  const [first, , third] = props.tags;\n  return <b>{first}{third}</b>;\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics).len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    let source = "function Row(props) {\n  const { 'aria-label': label, tone } = props.style;\n  return <i aria-label={label} style={{ tone }} />;\n}";
    assert_eq!(
        fixed(RULE, source),
        "function Row(props) {\n  return <i aria-label={props.style[\"aria-label\"]} style={{ tone: props.style.tone }} />;\n}"
    );
}

#[test]
fn a_props_value_destructured_without_a_fix() {
    for source in [
        // A rest, a default, a nested pattern, two declarators.
        "function A(props) { const { a, ...rest } = props.v; return <i>{a}{rest.b}</i>; }",
        "function A(props) { const { a = 1 } = props.v; return <i>{a}</i>; }",
        "function A(props) { const { a: { b } } = props.v; return <i>{b}</i>; }",
        "function A(props) { const { a } = props.v, c = 1; return <i>{a}{c}</i>; }",
        // A write, the root shadowed at a use.
        "function A(props) { let { a } = props.v; a = 2; return <i>{a}</i>; }",
        "function A(props) { const { a } = props.v; return <For each={props.rows}>{(props) => <i>{a}</i>}</For>; }",
        // `<local />` that `props.v["a-b"]` cannot spell.
        "function A(props) { const { a, 'a-b': Icon } = props.v; return <i>{a}<Icon /></i>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn a_props_value_destructured_not_reported() {
    for source in [
        // A component tag: the compiler creates it once either way.
        "function A(props) { const { Icon } = props.v; return <Icon />; }",
        // Its locals used only in handlers, effects, setup code or functions in the JSX.
        "function A(props) { const { save, close } = props.actions; return <button onClick={() => save()} on:keydown={close}>ok</button>; }",
        "import { createEffect } from 'solid-js';\nfunction A(props) { const { address } = props.inbox; createEffect(() => console.log(address())); return <div />; }",
        "function A(props) { const { label } = props.v; console.log(label); return <i>{() => label}</i>; }",
        "function A(props) { const { label } = props.v; return <i>{/*@static*/ label}</i>; }",
        // Snapshots on purpose, children.
        "function A(props) { const { a } = props.initialValues; return <i>{a}</i>; }",
        "function A(props) { const [first] = props.children; return <i>{first}</i>; }",
        // Not a prop's value: a call on props, an optional chain, another object, an inner block.
        "function A(props) { const { a } = props.get(); return <i>{a}</i>; }",
        "function A(props) { const { a } = props?.v; return <i>{a}</i>; }",
        "function A(props) { const { a } = other.v; return <i>{a}</i>; }",
        "function A(props) { if (x) { const { a } = props.v; return <i>{a}</i>; } return null; }",
        // Inside a memo or an effect, where destructuring re-runs.
        "import { createMemo } from 'solid-js';\nfunction A(props) { const v = createMemo(() => { const { item } = props.v; return item; }); return <i>{v()}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn the_props_object_derived_by_solid() {
    for (source, span) in [
        (
            "import { merge } from 'solid-js';\nfunction A(_props) { const props = merge({ a: 1 }, _props); const { a } = props; return <i>{a}</i>; }",
            "{ a }",
        ),
        (
            "import { splitProps } from 'solid-js';\nfunction A(props) { const [local, rest] = splitProps(props, ['a']); const { a } = local; return <i {...rest}>{a}</i>; }",
            "{ a }",
        ),
        (
            "import { omit } from 'solid-js';\nfunction A(props) { const rest = omit(props, 'a'); const { b } = rest; return <i>{b}</i>; }",
            "{ b }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), [span], "{source}");
    }
    // Not Solid's, or not of the props.
    assert_none(
        RULE,
        "import { merge } from 'lodash';\nfunction A(_props) { const props = merge({ a: 1 }, _props); const { a } = props; return <i>{a}</i>; }",
    );
    assert_none(
        RULE,
        "import { merge } from 'solid-js';\nfunction A(props) { const o = merge({ a: 1 }, other); const { a } = o; return <i>{a}</i>; }",
    );
}

#[test]
fn a_parameter_named_props_and_a_string_key() {
    assert_eq!(
        fixed(RULE, "export const P = ({ props }) => <div>{props}</div>;"),
        "export const P = (props) => <div>{props.props}</div>;"
    );
    assert_eq!(
        fixed(RULE, "let Component = ({ ['a']: a }) => <div a={a} />;"),
        "let Component = (props) => <div a={props.a} />;"
    );
}

/// A component-shaped function called directly can still receive a reactive props object (an
/// accessor-bearing literal, or a props object passed on): destructuring it reads once, so the
/// diagnostic stays (PR #36 review §6).
#[test]
fn called_directly_with_reactive_props_still_reports() {
    for source in [
        "import { createSignal } from 'solid-js';\nfunction Card({ value }) { return <p>{value}</p>; }\nfunction App() { const [n, setN] = createSignal(1); const node = Card({ get value() { return n(); } }); return node; }",
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport function Outer(props) { return Card(props); }",
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport function Outer(props) { return Card({ ...props }); }",
        // Called with a fresh literal, and also rendered or passed on.
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport const a = Card({ title: 'x' });\nexport const b = <Card title={t()} />;",
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport const a = Card({ title: 'x' });\nexport const b = wrap(Card);",
    ] {
        assert_eq!(spans(source, &check(RULE, source)).len(), 1, "{source}");
    }
}

/// A parameter whose every value is a primitive written at the call: every use of the function
/// is a direct call whose arguments are primitive literals or object literals of them, and the
/// pattern binds each key directly (`FunctionUse::primitive_calls_only`). Each local holds what
/// `props.key` would, a value nothing changes, so destructuring loses nothing (the call-site proof
/// PR #36 asked for). Only this rule's parameter report reads it: the function stays a component
/// for every other rule (opus-pr116 B2).
#[test]
fn parameters_called_with_primitives_only() {
    for source in [
        // A direct call, never a tag (reported with a fix before).
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport const node = Card({ title: 'static' });",
        "function Card({ title, n }) { return <h1>{title}{n}</h1>; }\nexport const a = Card({ title: 'a', n: 1 });\nexport const b = Card({ title: `b`, n: null });",
        "const rows = { item: ({ label }) => <li>{label}</li> };\nexport const first = rows.item({ label: 'a' });",
        // PR #36's handler call: a deliberate snapshot of a primitive.
        "function Toast({ msg }) { return <div>{msg}</div>; }\nexport function App() { return <button onClick={() => Toast({ msg: 'x' })}>x</button>; }",
    ] {
        assert_none(RULE, source);
    }
    for source in [
        // A value that is not a primitive literal (B2b, B2c), a nested pattern, a default.
        "function Card({ title }) { return <h1>{title}</h1>; }\nexport function App() { const c = Card({ title: t() }); return <div>{c}</div>; }",
        "import { createStore } from 'solid-js';\nconst [st] = createStore({ item: { label: 'a' } });\nfunction Card({ item: { label } }) { return <h1>{label}</h1>; }\nexport function App() { const c = Card({ item: st.item }); return <div>{c}</div>; }",
        "function B({ p: { label } }) { return <li>{label}</li>; }\nexport function Mid(props) { const b = B({ p: props }); return <ul>{b}</ul>; }",
        "function Card({ item: { label } }) { return <h1>{label}</h1>; }\nexport const c = Card({ item: 1 });",
        "function Card({ title = t() }) { return <h1>{title}</h1>; }\nexport const c = Card({});",
        // Rows (opus-pr116 B1): `.map` in JSX or in setup code, `<For>`, `mapArray`.
        "import { createSignal } from 'solid-js';\nfunction Row({ label }) { return <li>{label}</li>; }\nexport function List() { const [items] = createSignal([{ label: 'a' }]); return <ul>{items().map(Row)}</ul>; }",
        "function Row({ label }) { return <li>{label}</li>; }\nexport function App(props) { const rows = props.items.map(Row); return <ul>{rows}</ul>; }",
        "import { For } from 'solid-js';\nconst forms = { Compiled: ({ label }) => <li>{label}</li> };\nexport function List(props) { return <ul><For each={props.items}>{forms.Compiled}</For></ul>; }",
        "import { mapArray } from 'solid-js';\nconst Row = ({ label }) => <li>{label}</li>;\nexport function List(props) { const rows = mapArray(() => props.items, Row); return <ul>{rows()}</ul>; }",
        // Exported; called with a primitive and also passed on.
        "export function Row({ label }) { return <li>{label}</li>; }\nexport const r = Row({ label: 'a' });",
        "function Row({ label }) { return <li>{label}</li>; }\nexport const r = Row({ label: 'a' });\nexport const l = wrap(Row);",
        // The TanStack column's `cell`: the object goes to another module, which renders it.
        "const helper = createColumnHelper();\nexport const columns = [helper.accessor('name', { cell: ({ getValue }) => <b>{getValue()}</b> })];",
        // Unused.
        "function Card({ title }) { return <h1>{title}</h1>; }",
    ] {
        assert_eq!(spans(source, &check(RULE, source)).len(), 1, "{source}");
    }
}

/// #109: a function a proven Solid render site renders is a component whatever its name or
/// position: a lowercase key used as a member tag, or given to `<Dynamic component>`. Solid
/// 2.0.4 keeps the destructured value of `<rows.item />` stale
/// (`solid_equiv/tests/function_use.rs`).
#[test]
fn rendered_functions_are_components_whatever_their_name() {
    for source in [
        "const rows = { item: ({ label }) => <li>{label}</li> };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "import { Dynamic } from '@solidjs/web';\nconst icons = { close: ({ size }) => <svg width={size} /> };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        "import { Dynamic } from '@solidjs/web';\nconst close = ({ size }) => <svg width={size} />;\nexport function Button(props) { return <Dynamic component={close} size={props.size} />; }",
        "import { createComponent } from 'solid-js';\nconst renderRow = ({ label }) => <li>{label}</li>;\nexport function List(props) { return createComponent(renderRow, { get label() { return props.label; } }); }",
    ] {
        assert_eq!(spans(source, &check(RULE, source)).len(), 1, "{source}");
    }
    // Not proven: `Dynamic` from elsewhere, a key written twice, an object that escapes.
    for source in [
        "import { Dynamic } from './dynamic';\nconst icons = { close: ({ size }) => <svg width={size} /> };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        "const rows = { item: ({ label }) => <li>{label}</li>, item: ({ label }) => <p>{label}</p> };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "const rows = { item: ({ label }) => <li>{label}</li> };\nexport { rows };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "const rows = { item: ({ label }) => <li>{label}</li> };\nrows.item = other;\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
    ] {
        assert_none(RULE, source);
    }
}

/// The questions an array pattern's fix asks (#154), each `ask token`.
fn questions(pending: &[solid_check::types::Pending], source: &str) -> Vec<String> {
    pending
        .iter()
        .flat_map(|case| &case.questions)
        .map(|question| {
            format!(
                "{} {}",
                question.ask.as_str(),
                &source[question.span.start as usize..question.span.end as usize]
            )
        })
        .collect()
}

/// #154: an array pattern of a prop's value is fixed (each element read at its index, a hole
/// skipped) only where the type layer proves the value an array holding those indices, read
/// unnarrowed: `array-or-tuple:<elements>` at the member's name, `unnarrowed` at each link
/// before it. Reported the same, with the same message, whatever the answers.
#[test]
fn an_array_pattern_fixed_where_the_types_prove_an_array() {
    use solid_check::types::{Answer, Ask};
    let source = "function Tags(props: { tags: string[] }) {\n  const [first, , third] = props.tags;\n  return <b title={third}>{first}</b>;\n}";
    let yes = |_: Ask, _: &str| Answer::Yes;
    let (diagnostics, pending) = check_typed(RULE, source, yes);
    assert_eq!(
        questions(&pending, source),
        ["array-or-tuple:3 tags", "unnarrowed props"]
    );
    assert_eq!(spans(source, &diagnostics), ["[first, , third]"]);
    let after = diagnostics[0].suggestions[0].apply(source);
    assert_eq!(
        after,
        "function Tags(props: { tags: string[] }) {\n  return <b title={props.tags[2]}>{props.tags[0]}</b>;\n}"
    );
    assert!(check(RULE, &after).is_empty(), "{after}");
    let message = diagnostics[0].message.clone();
    // Any answer short of yes: the same report, no fix.
    for (ask, answer) in [
        (Ask::Unnarrowed, Answer::No),
        (Ask::Unnarrowed, Answer::Unknown),
        (
            Ask::ArrayOrTuple(solid_check::types::Elements::new(3).unwrap()),
            Answer::No,
        ),
        (
            Ask::ArrayOrTuple(solid_check::types::Elements::new(3).unwrap()),
            Answer::Unknown,
        ),
    ] {
        let (diagnostics, _) = check_typed(RULE, source, |asked, _| {
            if asked == ask { answer } else { Answer::Yes }
        });
        assert_eq!(spans(source, &diagnostics), ["[first, , third]"], "{ask:?}");
        assert!(diagnostics[0].suggestions.is_empty(), "{ask:?} {answer:?}");
        assert_eq!(diagnostics[0].message, message);
    }
    // No type layer (the fallback): reported, no fix.
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
    assert_eq!(diagnostics[0].message, message);
    // A deeper chain asks at every link; `merge`'s props object is the root.
    for (source, asked, fixed) in [
        (
            "function Tags(props: { inbox: { tags: string[] } }) {\n  const [first] = props.inbox.tags;\n  return <b>{first}</b>;\n}",
            vec![
                "array-or-tuple:1 tags",
                "unnarrowed inbox",
                "unnarrowed props",
            ],
            "{props.inbox.tags[0]}",
        ),
        (
            "import { merge } from 'solid-js';\nfunction Tags(_props: { tags?: string[] }) {\n  const props = merge({ tags: [] as string[] }, _props);\n  const [first, second] = props.tags;\n  return <b>{first}{second}</b>;\n}",
            vec!["array-or-tuple:2 tags", "unnarrowed props"],
            "{props.tags[0]}{props.tags[1]}",
        ),
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, yes);
        assert_eq!(questions(&pending, source), asked, "{source}");
        let after = diagnostics[0].suggestions[0].apply(source);
        assert!(after.contains(fixed), "{after}");
    }
}

/// #154: the forms the fix does not reach ask nothing, and get no fix even where every answer
/// would be yes: a rest (a new array at each read), a default, a nested pattern, nothing bound,
/// a type assertion or a non-null assertion on the value, a type annotation on the
/// declaration (the fix would drop what they say of the elements), two declarators.
#[test]
fn an_array_pattern_the_fix_does_not_reach() {
    use solid_check::types::Answer;
    for source in [
        "function A(props: { v: string[] }) { const [a, ...rest] = props.v; return <i>{a}{rest.length}</i>; }",
        "function A(props: { v: string[] }) { const [a = 'x'] = props.v; return <i>{a}</i>; }",
        "function A(props: { v: string[][] }) { const [[a]] = props.v; return <i>{a}</i>; }",
        "function A(props: { v: unknown[] }) { const [a] = props.v as string[]; return <i>{a}</i>; }",
        "function A(props: { v?: string[] }) { const [a] = props.v!; return <i>{a}</i>; }",
        "function A(props: { v: unknown[] }) { const [a]: string[] = props.v as string[]; return <i>{a}</i>; }",
        "function A(props: { v: string[] }) { const [a] = props.v, b = 1; return <i>{a}{b}</i>; }",
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |_, _| Answer::Yes);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
        assert!(questions(&pending, source).is_empty(), "{source}");
    }
}
