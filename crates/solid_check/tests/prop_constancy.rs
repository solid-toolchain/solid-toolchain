//! The props premise asks the per-prop constancy fact (`CheckCx::prop_constancy`,
//! facts-gaps F12, L7, #145): a prop passed plain or constant at every render site of a component
//! this module alone renders never changes, so `solid/reactivity`, `solid/no-destructure` and
//! `solid/components-return-once` are silent where they would report it.
//! (`solid/no-module-scope-reactive-primitive` does not ask it: a constant written into
//! module-scope state still leaks between requests.) One site not seen, one value not proven: the premise stays. The
//! runtime's agreement (a dropped case never changes; a kept one goes stale) is
//! `solid_equiv/tests/prop_constancy.rs`.

mod support;
use support::*;

const REACTIVITY: &str = "solid/reactivity";
const DESTRUCTURE: &str = "solid/no-destructure";
const RETURN_ONCE: &str = "solid/components-return-once";

/// The L7 reproducer's component, rendered by `tags`.
fn label(tags: &str) -> String {
    format!(
        "function Label(props) {{\n  const text = props.text;\n  return <b>{{text}}</b>;\n}}\nexport const App = (p: any) => <>{tags}</>;\n"
    )
}

#[track_caller]
fn reported(rule: &str, source: &str) -> usize {
    check(rule, source).len()
}

#[test]
fn reactivity_l7_is_silent() {
    // facts-gaps L7: every tag passes a string literal.
    assert_none(
        REACTIVITY,
        &label("<Label text=\"hello\" /><Label text=\"world\" />"),
    );
    // Constants the evaluation fact proves; a key absent at a tag is `undefined` there.
    let source = format!(
        "const T = \"t\";\n{}",
        label("<Label text={T} /><Label text={`x`} /><Label />")
    );
    assert_none(REACTIVITY, &source);
}

#[test]
fn reactivity_keeps_every_report_the_fact_does_not_prove() {
    for (why, tags) in [
        (
            "an expression at one tag",
            "<Label text=\"a\" /><Label text={p.text} />",
        ),
        ("a spread", "<Label text=\"a\" /><Label {...p} />"),
        (
            "a namespaced attribute",
            "<Label text=\"a\" prop:x=\"b\" />",
        ),
        (
            "a direct call",
            "<Label text=\"a\" />{Label({ text: p.x })}",
        ),
        ("a row callback", "<Label text=\"a\" />{p.items.map(Label)}"),
    ] {
        assert_eq!(reported(REACTIVITY, &label(tags)), 1, "{why}");
    }
    // A tag counts whether or not it runs (a dead branch is no proof).
    assert_eq!(
        reported(
            REACTIVITY,
            &label("{false && <Label text={p.x} />}<Label text=\"a\" />")
        ),
        1
    );
    // JSX that is not Solid's (a pragma): no render site is proven.
    let source = format!(
        "/** @jsxImportSource preact */\n{}",
        label("<Label text=\"a\" />")
    );
    assert_eq!(reported(REACTIVITY, &source), 1);
    // Exported: another module's tags are not seen.
    let source = "export function Label(props) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\nexport const App = () => <Label text=\"a\" />;\n";
    assert_eq!(reported(REACTIVITY, source), 1);
    // Another source read beside the prop (a signal written later).
    let source = "import { createSignal } from \"solid-js\";\nfunction Label(props) {\n  const [n, setN] = createSignal(0);\n  const t = props.text + n();\n  return <b onClick={() => setN(1)}>{t}</b>;\n}\nexport const App = () => <Label text=\"a\" />;\n";
    assert_eq!(reported(REACTIVITY, source), 1);
    // The constant prop decides a branch whose other side reads a signal.
    let source = "import { createSignal } from \"solid-js\";\nfunction Label(props) {\n  const [n, setN] = createSignal(0);\n  const t = props.on && n();\n  return <b onClick={() => setN(1)}>{t}</b>;\n}\nexport const App = () => <Label on />;\n";
    assert_eq!(reported(REACTIVITY, source), 1);
}

/// #145 (eslint audit 3, FP-1): values the compiler passes as plain data properties, never as
/// getters. The prop then holds, for that instance, the value the tag evaluated.
#[test]
fn reactivity_is_silent_on_values_passed_plain() {
    // A keyed `<For>`'s item (`{ text: item }`).
    let source = "import { For } from \"solid-js\";\nfunction Label(props) {\n  const text = props.text;\n  return <li>{text}</li>;\n}\nexport const App = (p: any) => <ul><For each={p.rows}>{(item) => <Label text={item} />}</For></ul>;\n";
    assert_none(REACTIVITY, source);
    // A `<Show keyed>` parameter, read in JSX and in a handler.
    let source = "import { Show } from \"solid-js\";\nfunction Editor(props) {\n  const id = props.id;\n  return <button onClick={() => console.log(\"saving\", id)}>{id}</button>;\n}\nexport const App = (p: any) => <Show when={p.cur} keyed>{(id) => <Editor id={id} />}</Show>;\n";
    assert_none(REACTIVITY, source);
    // solid-start's `SerovalViewer` reduced: a recursive component forwarding `ctx={ctx}`, its
    // root passing an object literal of functions. `node` is a getter at one site (a member
    // read): its read stays reported.
    let source = "import { For, Show } from \"solid-js\";\nfunction Tree(props) {\n  const ctx = props.ctx;\n  const node = props.node;\n  return <div>{ctx.label(node)}<For each={node.children}>{(child) => <Tree ctx={ctx} node={child} />}</For><Show when={node.next}>{(next) => <Tree ctx={ctx} node={node.next} />}</Show></div>;\n}\nexport const App = (p: any) => <Show when={p.root} keyed>{(root) => <Tree ctx={{ label: (n) => p.name(n) }} node={root} />}</Show>;\n";
    let found = check(REACTIVITY, source);
    assert!(!found.is_empty());
    assert!(
        found.iter().all(|d| d.message.contains("node")),
        "{found:#?}"
    );
    // A `let` that changes later: the tag passed its value then.
    let source = format!(
        "let n = 0;\nsetInterval(() => n++, 10);\n{}",
        label("<Label text={n} />")
    );
    assert_none(REACTIVITY, &source);
    // A site forwarding the props of an exported component (PR2 X1: its props object is one
    // `Resolve::forwards` follows), the key written after the spread: the attribute is the
    // last writer whatever the importers pass (`solid_equiv`'s forwarded `method="post"`).
    let source = format!("let v = \"a\";\n{}", label("<Label {...p} text={v} />"));
    assert_none(REACTIVITY, &source);
}

/// #145: every hole that leaves a render site unseen, or a plain value open to change, keeps
/// the report.
#[test]
fn reactivity_keeps_reports_values_passed_plain_do_not_prove() {
    let plain = |tags: &str| format!("let v = \"a\";\n{}", label(tags));
    for (why, source) in [
        (
            "a getter at one tag",
            plain("<Label text={v} /><Label text={p.text} />"),
        ),
        (
            "a call at one tag",
            plain("<Label text={v} /><Label text={p.f()} />"),
        ),
        ("a spread", plain("<Label text={v} /><Label {...p} />")),
        (
            "a spread of an unknown object before",
            plain("<Label {...p.o} text={v} />"),
        ),
        (
            "a spread literal with a getter",
            plain("<Label {...{ text: v, u: p.u }} />"),
        ),
        (
            "a direct call",
            plain("<Label text={v} />{Label({ text: p.x })}"),
        ),
        (
            "a row callback",
            plain("<Label text={v} />{p.items.map(Label)}"),
        ),
        (
            "passed as a value",
            plain("<Label text={v} />{p.wrap(Label)}"),
        ),
        (
            "rendered through <Dynamic>",
            format!(
                "import {{ Dynamic }} from \"@solidjs/web\";\n{}",
                plain("<Label text={v} /><Dynamic component={Label} text={p.x} />")
            ),
        ),
        (
            "an alias",
            format!(
                "const L = Label;\n{}",
                plain("<Label text={v}>x</Label><L text={p.x} />")
            ),
        ),
        (
            "exported",
            format!("{}export {{ Label }};\n", plain("<Label text={v} />")),
        ),
        (
            "stored",
            format!(
                "{}export const forms = {{ Label }};\n",
                plain("<Label text={v} />")
            ),
        ),
    ] {
        assert_eq!(reported(REACTIVITY, &source), 1, "{why}");
    }
    // The static marker (C1 review): the compiler writes a marked value as a data property
    // (`text: p.text`, evaluated once when the tag runs), in every mode: silent, as for any
    // value passed plain.
    assert_eq!(
        reported(REACTIVITY, &plain("<Label text={/*@static*/ p.text} />")),
        0
    );
    // The component writes its props (a plain property takes the write), or hands the object
    // to code that may (opus-pr151 B1): the read once goes stale.
    for write in [
        "props.text = \"b\";",
        "props.other ??= 1;",
        "arguments[0].text = \"b\";",
        "Object.assign(props, { text: \"b\" });",
        "Object.defineProperty(props, \"text\", { value: \"b\" });",
        "Reflect.set(props, \"text\", \"b\");",
        "mut(props);",
        "let q; q = props; q.text = \"b\";",
        "[props][0].text = \"b\";",
        "const r = helper(props);",
        "const s = props; s.text = \"b\";",
        "props.__defineGetter__(\"text\", () => \"b\");",
        "(props.__defineGetter__)(\"text\", () => \"b\");",
        "props[\"__defineGetter__\"]?.(\"text\", () => \"b\");",
        "props[String(1)]();",
        "props.toString`x`;",
        "delete props.text;",
        "({ text: props.text } = { text: \"b\" });",
        "for (props.text of [\"b\"]);",
        "(props as any).text = \"b\";",
        "queueMicrotask(() => Object.assign(props, { text: \"b\" }));",
    ] {
        let source = format!(
            "let v = \"a\";\nfunction mut(o) {{ o.text = \"b\"; }}\nfunction helper(o) {{ return o; }}\nfunction Label(props) {{\n  const text = props.text;\n  {write}\n  return <b>{{text}}</b>;\n}}\nexport const App = () => <Label text={{v}} />;\n"
        );
        let found = check(REACTIVITY, &source);
        assert!(
            found
                .iter()
                .any(|d| d.message.starts_with("`text` holds `props.text`")),
            "{write}: {found:#?}"
        );
    }
}

/// opus-pr151 B1: the props object handed to JSX (`p={props}`, a child, a handler) may be
/// written by the receiver; read, spread or derived through Solid's `merge`/`omit`, it is not.
#[test]
fn props_handed_on_keep_the_report() {
    let component = |body: &str, jsx: &str| {
        format!(
            "import {{ merge, omit }} from \"solid-js\";\nlet v = \"a\";\nfunction Kid(k) {{ k.p.text = \"b\"; return <i />; }}\nfunction Label(props) {{\n  const text = props.text;\n  {body}\n  return <b>{{text}}{jsx}</b>;\n}}\nexport const App = () => <Label text={{v}} />;\n"
        )
    };
    for (why, body, jsx) in [
        ("a child given the object", "", "<Kid p={props} />"),
        (
            "a handler handing it on",
            "",
            "<button onClick={() => Object.assign(props, { text: \"b\" })} />",
        ),
        ("a child of the object", "", "{props}"),
        (
            "returned from a helper",
            "const get = () => props;",
            "{get().text}",
        ),
        // A spread at a component tag with no attribute nor kept child: the compiler passes the
        // object itself as `Kid2`'s props (`createComponent(Kid2, props)`), which `Kid2` writes.
        ("a child's lone spread", "", "<Kid2 {...props} />"),
        (
            "a child's lone spread, parenthesized",
            "",
            "<Kid2 {...(props)} />",
        ),
        // Children the transform drops (`createComponent(Kid2, props)` all the same), and a
        // second spread that may be `undefined`: Solid's `merge` returns its one truthy source
        // as it is (opus-pr159 B1). A `ref` alone, whose target the transform may drop.
        ("a newline child", "", "<Kid2 {...props}>\n</Kid2>"),
        ("a comment child", "", "<Kid2 {...props}>{/* c */}</Kid2>"),
        ("an empty container child", "", "<Kid2 {...props}>{}</Kid2>"),
        (
            "a second spread that may be empty",
            "const none = undefined;",
            "<Kid2 {...props} {...none} />",
        ),
        (
            "a second spread first",
            "const none = undefined;",
            "<Kid2 {...none} {...props} />",
        ),
        ("a ref alone", "let r;", "<Kid2 {...props} ref={r} />"),
    ] {
        let source = component(body, jsx).replace(
            "function Kid(k)",
            "function Kid2(k) { k.text = \"b\"; return <i />; }\nfunction Kid(k)",
        );
        assert_eq!(reported(REACTIVITY, &source), 1, "{why}");
    }
    // Read only: member reads, a spread onto an element, an object pattern, Solid's
    // `merge`/`omit` and an alias, each read only.
    for (why, body, jsx) in [
        ("member reads", "const n = props.n; props.a.b.c();", "{n}"),
        ("a spread", "", "<i {...props} />"),
        // A spread `mergeProps` reads: beside another attribute, children or another spread.
        (
            "a spread beside an attribute",
            "",
            "<Kid {...props} p={{}} />",
        ),
        ("a spread with children", "", "<Kid {...props}>x</Kid>"),
        ("a spread with a kept space", "", "<Kid {...props}> </Kid>"),
        (
            "a spread with a valueless attribute",
            "",
            "<Kid {...props} on />",
        ),
        ("an object pattern", "const { other } = props;", "{other}"),
        (
            "merge, omit, an alias",
            "const m = merge({ a: 1 }, props); const o = omit(props, \"x\"); const p = props; const z = m.a + o.y + p.y;",
            "{z}",
        ),
    ] {
        assert_eq!(reported(REACTIVITY, &component(body, jsx)), 0, "{why}");
    }
    // `no-destructure`: the destructured key written through `Object.assign`.
    let source = "let v = \"first\";\nfunction Card(props) {\n  const { title } = props;\n  Object.assign(props, { title: \"second\" });\n  return <h1>{title}</h1>;\n}\nexport const App = () => <Card title={v} />;\n";
    assert_eq!(reported(DESTRUCTURE, source), 1);
}

#[test]
fn merge_defaults() {
    let component = |defaults: &str, tags: &str| {
        format!(
            "import {{ merge }} from \"solid-js\";\nfunction Mod(props) {{\n  const m = merge({defaults}, props);\n  const size = m.size;\n  return <p>{{size}}</p>;\n}}\nexport const App = (p: any) => <><Mod />{tags}</>;\n"
        )
    };
    // Both the default and every site's value constant.
    assert_none(REACTIVITY, &component("{ size: 2 }", "<Mod size={3} />"));
    assert_none(REACTIVITY, &component("{ size: -1, other: p0 }", ""));
    // A site's value not constant.
    assert_eq!(
        reported(REACTIVITY, &component("{ size: 2 }", "<Mod size={p.s} />")),
        1
    );
    // Two literals at one key: both must be literals.
    assert_eq!(
        reported(
            REACTIVITY,
            &component("{ size: 2 }, { size: Math.random() }", "")
        ),
        1
    );
    // A default not a literal.
    assert_eq!(
        reported(REACTIVITY, &component("{ size: Math.random() }", "")),
        1
    );
    // `omit`: the props object's members but its hidden keys.
    let source = "import { merge, omit } from \"solid-js\";\nfunction Mod(props) {\n  const o = omit(props, \"size\");\n  const m = merge({ size: 2 }, o);\n  const size = m.size;\n  const label = o.label;\n  return <p>{size}{label}</p>;\n}\nexport const App = (p: any) => <Mod size={p.s} label=\"x\" />;\n";
    assert_none(REACTIVITY, source);
}

#[test]
fn children() {
    // Text children are the string the compiler passes; any other child is not constant.
    // (`solid/reactivity` never reports `props.children` read once: a snapshot by name.)
    let component = |tags: &str| {
        format!(
            "function Box(props) {{\n  if (props.children === \"x\") return null;\n  return <div />;\n}}\nexport const App = (p: any) => <>{tags}</>;\n"
        )
    };
    assert_none(RETURN_ONCE, &component("<Box>x</Box><Box>y</Box><Box />"));
    assert_eq!(
        reported(RETURN_ONCE, &component("<Box>x</Box><Box>{p.x}</Box>")),
        1
    );
    assert_eq!(reported(RETURN_ONCE, &component("<Box><i /></Box>")), 1);
    assert_eq!(reported(RETURN_ONCE, &component("<Box> {p.x} </Box>")), 1);
    // One expression child the compiler passes plain (`children: "x"`).
    assert_none(RETURN_ONCE, &component("<Box>{\"x\"}</Box><Box>{p}</Box>"));
    // A closing tag does not hide another use (here an export).
    let source = format!("{}export {{ Box }};\n", component("<Box>x</Box>"));
    assert_eq!(reported(RETURN_ONCE, &source), 1);
}

#[test]
fn no_destructure() {
    let card = |pattern: &str, tags: &str| {
        format!(
            "function Card({pattern}) {{\n  return <h1>{{title}}</h1>;\n}}\nexport const App = (p: any) => <>{tags}</>;\n"
        )
    };
    assert_none(
        DESTRUCTURE,
        &card("{ title }", "<Card title=\"a\" /><Card title=\"b\" />"),
    );
    assert_none(
        DESTRUCTURE,
        &card("{ title = \"x\" }", "<Card /><Card title=\"b\" />"),
    );
    assert_none(
        DESTRUCTURE,
        &card("{ title, ...rest }", "<Card title=\"a\" id=\"x\" />"),
    );
    for (why, pattern, tags) in [
        ("an expression", "{ title }", "<Card title={p.t} />"),
        ("a spread", "{ title }", "<Card title=\"a\" {...p} />"),
        (
            "a rest over a changing prop",
            "{ title, ...rest }",
            "<Card title=\"a\" id={p.id} />",
        ),
        ("a default not constant", "{ title = p.t }", "<Card />"),
        (
            "a nested pattern",
            "{ title: { length: title } }",
            "<Card title=\"a\" />",
        ),
        (
            "a row callback",
            "{ title }",
            "<Card title=\"a\" />{p.items.map(Card)}",
        ),
    ] {
        assert_eq!(reported(DESTRUCTURE, &card(pattern, tags)), 1, "{why}");
    }
    let exported = "export function Card({ title }) {\n  return <h1>{title}</h1>;\n}\nexport const App = () => <Card title=\"a\" />;\n";
    assert_eq!(reported(DESTRUCTURE, exported), 1);
    // In the body.
    let body = |tags: &str| {
        format!(
            "function Card(props) {{\n  const {{ title }} = props;\n  return <h1>{{title}}</h1>;\n}}\nexport const App = (p: any) => <>{tags}</>;\n"
        )
    };
    assert_none(DESTRUCTURE, &body("<Card title=\"a\" />"));
    // #149: a getter over a `const` holding a choice (`Settled::Fixed`) and closed data.
    let chosen = |tags: &str| {
        format!(
            "const CFG = {{ suffix: \"!\" }};\nfunction Card({{ title }}) {{\n  return <h1>{{title}}</h1>;\n}}\nexport const App = (p: any) => {{\n  const t = p.wide ? \"wide\" : \"narrow\";\n  return <>{tags}</>;\n}};\n"
        )
    };
    assert_none(
        DESTRUCTURE,
        &chosen("<Card title={t === \"wide\" ? CFG.suffix : t} />"),
    );
    // #145: a value passed plain (a keyed `<For>`'s item).
    let rows = "import { For } from \"solid-js\";\nfunction Card({ title }) {\n  return <h1>{title}</h1>;\n}\nexport const App = (p: any) => <For each={p.rows}>{(row) => <Card title={row} />}</For>;\n";
    assert_none(DESTRUCTURE, rows);
    let read = "import { For } from \"solid-js\";\nfunction Card({ title }) {\n  return <h1>{title}</h1>;\n}\nexport const App = (p: any) => <For each={p.rows}>{(row) => <Card title={row.title} />}</For>;\n";
    assert_eq!(reported(DESTRUCTURE, read), 1);
    // A `function` reading `arguments`: `arguments[0]` is the props object.
    let arguments = "let v = 1;\nfunction Card({ title }) {\n  arguments[0].title = 2;\n  return <h1>{title}</h1>;\n}\nexport const App = () => <Card title={v} />;\n";
    let found = check(DESTRUCTURE, arguments);
    assert_eq!(found.len(), 1);
    // No fix: `props.title` would read the value written through `arguments`.
    assert!(found[0].suggestions.is_empty(), "{found:#?}");
    assert_eq!(reported(DESTRUCTURE, &body("<Card title={p.t} />")), 1);
}

#[test]
fn components_return_once() {
    let gate = |tags: &str| {
        format!(
            "function Gate(props) {{\n  if (props.hidden || props.mode === \"off\") return null;\n  return <i>{{props.label}}</i>;\n}}\nexport const App = (p: any) => <>{tags}</>;\n"
        )
    };
    assert_none(
        RETURN_ONCE,
        &gate("<Gate hidden={false} label={p.l} /><Gate mode=\"off\" />"),
    );
    assert_eq!(reported(RETURN_ONCE, &gate("<Gate hidden={p.h} />")), 1);
    assert_eq!(reported(RETURN_ONCE, &gate("<Gate {...p} />")), 1);
    // #149: a `const` holding one of two values its initializer chose from a prop never
    // changes (`Settled::Fixed`, `Reruns::never_changes`), so a getter over it and closed data
    // reads the same value at every read: the prop stays constant, as before the fix that
    // stopped calling such a `const` invariant. (Passed alone, it is plain anyway: #145.)
    let chosen = |tags: &str| {
        format!(
            "const CFG = {{ on: true }};\nfunction Gate(props) {{\n  if (props.hidden) return null;\n  return <i />;\n}}\nexport const App = (p: any) => {{\n  const ok = !p.user;\n  return <>{tags}</>;\n}};\n"
        )
    };
    assert_none(RETURN_ONCE, &chosen("<Gate hidden={ok && CFG.on} />"));
    assert_eq!(
        reported(RETURN_ONCE, &chosen("<Gate hidden={!p.user && CFG.on} />")),
        1
    );
    // #145: a keyed `<Show>`'s value, passed plain.
    assert_none(
        RETURN_ONCE,
        &format!(
            "import {{ Show }} from \"solid-js\";\n{}",
            gate("<Show when={p.mode} keyed>{(mode) => <Gate mode={mode} hidden={p.h === 1 ? true : false} />}</Show>")
        )
        .replace("p.h === 1 ? true : false", "false"),
    );
    let exported = "export function Gate(props) {\n  if (props.hidden) return null;\n  return <i />;\n}\nexport const App = () => <Gate hidden={false} />;\n";
    assert_eq!(reported(RETURN_ONCE, exported), 1);
}

/// The three rules over n local components × n tags × n props, each grown alone (the others
/// fixed at 4): the fact is built once per module and every answer is a lookup, so the work is
/// linear in each.
#[test]
fn rules_over_components_tags_and_props_cost_linear_work() {
    let module = |components: usize, tags: usize, props: usize| {
        let mut source = String::new();
        for c in 0..components {
            let reads: String = (0..props)
                .map(|p| format!("const v{p} = props.p{p}; "))
                .collect();
            let shown: String = (0..props).map(|p| format!("{{v{p}}}")).collect();
            source.push_str(&format!(
                "function C{c}(props) {{ {reads}if (props.p0 === \"x\") return null; return <b>{shown}</b>; }}\nfunction D{c}({{ p0 }}) {{ return <i>{{p0}}</i>; }}\n"
            ));
        }
        source.push_str("export const App = () => <>");
        for c in 0..components {
            for _ in 0..tags {
                let attributes: String = (0..props).map(|p| format!(" p{p}=\"v\"")).collect();
                source.push_str(&format!("<C{c}{attributes} /><D{c} p0=\"v\" />"));
            }
        }
        source.push_str("</>;\n");
        source
    };
    let measure = |source: &String| {
        for rule in [REACTIVITY, DESTRUCTURE, RETURN_ONCE] {
            assert_eq!(check(rule, source).len(), 0, "{rule}");
        }
    };
    support::scaling::assert_linear(
        "prop constancy rules: n components",
        32,
        |n| module(n, 4, 4),
        measure,
    );
    support::scaling::assert_linear(
        "prop constancy rules: n tags",
        32,
        |n| module(4, n, 4),
        measure,
    );
    support::scaling::assert_linear(
        "prop constancy rules: n props",
        32,
        |n| module(4, 4, n),
        measure,
    );
}

/// One wide `merge` read key by key (opus-pr121 B2): n keys in the defaults literal and n
/// reads, or n props arguments and n reads. Each read's answer is constant time (the literal's
/// keys indexed once per `merge`, the props arguments deduplicated, each answer kept by object
/// and key); a scan of the literal or of the arguments per read is n × n.
#[test]
fn wide_merge_costs_linear_work() {
    let defaults = |n: usize| {
        let keys: Vec<String> = (0..n).map(|i| format!("k{i}: {i}")).collect();
        let reads: String = (0..n).map(|i| format!("const x{i} = m.k{i}; ")).collect();
        let shown: String = (0..n).map(|i| format!("{{x{i}}}")).collect();
        format!(
            "import {{ merge }} from \"solid-js\";\nfunction C(props) {{ const m = merge({{ {} }}, props); {reads}return <b>{shown}</b>; }}\nexport const App = () => <C k0=\"a\" />;\n",
            keys.join(", ")
        )
    };
    let arguments = |n: usize| {
        let reads: String = (0..n).map(|i| format!("const x{i} = m.k{i}; ")).collect();
        let shown: String = (0..n).map(|i| format!("{{x{i}}}")).collect();
        format!(
            "import {{ merge }} from \"solid-js\";\nfunction C(props) {{ const m = merge({}); {reads}return <b>{shown}</b>; }}\nexport const App = () => <C k0=\"a\" />;\n",
            vec!["props"; n].join(", ")
        )
    };
    let measure = |source: &String| assert_eq!(check(REACTIVITY, source).len(), 0);
    support::scaling::assert_linear(
        "wide merge: n-key defaults, n reads",
        256,
        defaults,
        measure,
    );
    support::scaling::assert_linear(
        "wide merge: n props arguments, n reads",
        256,
        arguments,
        measure,
    );
}

/// #145's paths at scale: n components each rendered in a keyed `<For>` with its item passed
/// plain (every answer a JSX-facts lookup), and a `function` component holding n arrows nested
/// in each other, each reading `arguments` (the props-written guard's climb keeps each scope's
/// owner: a climb per reference is n × n).
#[test]
fn plain_values_and_the_write_guard_cost_linear_work() {
    let rows = |n: usize| {
        let mut source = String::from("import { For } from \"solid-js\";\n");
        for c in 0..n {
            source.push_str(&format!(
                "function C{c}(props) {{ const v = props.item; const w = props.w; return <b>{{v}}{{w}}</b>; }}\n"
            ));
        }
        source.push_str("export const App = (p: any) => <>");
        for c in 0..n {
            source.push_str(&format!(
                "<For each={{p.rows}}>{{(item) => <C{c} item={{item}} w={{[item]}} />}}</For>"
            ));
        }
        source.push_str("</>;\n");
        source
    };
    support::scaling::assert_linear(
        "plain values: n components in keyed rows",
        32,
        rows,
        |source: &String| assert_eq!(check(REACTIVITY, source).len(), 0),
    );
    let nested = |n: usize| {
        let open: String = (0..n).map(|_| "const f = () => { arguments; ").collect();
        let close: String = (0..n).map(|_| "}; ").collect();
        format!(
            "let v = 1;\nfunction C(props) {{ const t = props.t; {open}{close}return <b>{{t}}</b>; }}\nexport const App = () => <C t={{v}} />;\n"
        )
    };
    support::scaling::assert_linear(
        "the write guard: a function reading `arguments` n arrows deep",
        8,
        nested,
        |source: &String| assert_eq!(check(REACTIVITY, source).len(), 1),
    );
}

/// opus-pr151 S1: `no-destructure` asks whether each reported pattern's `function` reads
/// `arguments` from the module's set (`CheckCx::reads_arguments`, one pass), not by scanning
/// every `arguments` reference of the module per pattern (n patterns × n references).
#[test]
fn destructured_functions_reading_arguments_cost_linear_work() {
    let module = |n: usize| {
        let mut source = String::new();
        for c in 0..n {
            source.push_str(&format!(
                "function C{c}({{ a }}) {{ return <b>{{a}}{{arguments.length}}</b>; }}\n"
            ));
        }
        source.push_str("export const App = (p: any) => <>");
        for c in 0..n {
            source.push_str(&format!("<C{c} a={{p.a}} />"));
        }
        source.push_str("</>;\n");
        source
    };
    support::scaling::assert_linear(
        "no-destructure: n functions reading `arguments`",
        64,
        module,
        |source: &String| {
            let found = check(DESTRUCTURE, source);
            assert!(!found.is_empty() && found.iter().all(|d| d.suggestions.is_empty()));
        },
    );
}

/// #207: a method of the props called in a component this module renders alone
/// (`props.f()`: the props object is the callee's `this`) hands the object on only when some
/// site passes there a value that may use its `this` (`PropConstancy::this_free`); a member
/// of a frozen `const` literal (`f={o.m}`) is constant. Silent where every site passes an
/// arrow (any: PR2 P1), a function literal naming no `this`, a plain binding holding one, a
/// `const` a plain function makes whose every own return is an arrow, a primitive or nothing
/// (AboutPage's `const press = waterFollows(figure)`), a frozen literal's method naming none,
/// or a computed `<Show keyed>` value; reported for everything else.
#[test]
fn methods_of_props_rendered_alone() {
    let module = |declarations: &str, local: &str, sites: &str, export: &str| {
        format!(
            "import {{ createSignal, Show }} from \"solid-js\";\n{declarations}\n{export}function Child(props) {{\n  {local}\n  if (props.n) return <i>yes</i>;\n  return <b>no</b>;\n}}\nexport function App() {{\n  return <>{sites}</>;\n}}\n"
        )
    };
    for (why, declarations, local, sites) in [
        (
            "a literal arrow",
            "",
            "props.f();",
            "<Child f={() => 0} n={0} />",
        ),
        (
            "a static computed key",
            "",
            "props[\"f\"]();",
            "<Child f={() => 0} n={0} />",
        ),
        (
            "a tagged template",
            "",
            "props.f`x`;",
            "<Child f={() => 0} n={0} />",
        ),
        (
            "a function literal naming no `this` (a nested function's own `this`)",
            "",
            "props.f();",
            "<Child f={function () { return function () { this.x = 1; }; }} n={0} />",
        ),
        (
            "a frozen literal's method",
            "const o = Object.freeze({ m() { return 0; } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
        ),
        (
            "a frozen literal's arrow",
            "const o = Object.freeze({ m: () => 0 });",
            "props.f();",
            "<Child f={o.m} n={0} />",
        ),
        (
            "a frozen literal's member read",
            "const o = Object.freeze({ m() { return 0; } });",
            "",
            "<Child n={o.m} />",
        ),
        (
            "an arrow child",
            "",
            "props.children();",
            "<Child n={0}>{() => 0}</Child>",
        ),
        (
            "a computed `<Show keyed>` value",
            "",
            "",
            "<Show when={1} keyed>{(v) => <Child n={v - 1} />}</Show>",
        ),
        // PR2 P1: an arrow's `this` is where it was written, so the props object reaches
        // none of its code; what it returns is no question for `props.n`.
        (
            "an arrow taking a parameter",
            "",
            "props.f(1);",
            "<Child f={(x: any) => x} n={0} />",
        ),
        (
            "an `async` arrow",
            "",
            "props.f();",
            "<Child f={async () => 0} n={0} />",
        ),
        (
            "a `const` arrow",
            "const f = (e: any) => { e.x = 1; };",
            "props.f(1);",
            "<Child f={f} n={0} />",
        ),
        (
            "a function declaration naming no `this`",
            "function f(e: any) { return e; }",
            "props.f(1);",
            "<Child f={f} n={0} />",
        ),
        (
            "a `const` a function makes, its every return an arrow (AboutPage's `waterFollows`)",
            "function make(n: number) { if (n) return (e: any) => e; return () => 0; }\nconst press = make(1);",
            "props.f(1);",
            "<Child f={press} n={0} />",
        ),
        (
            "a `const` an arrow makes, its expression body an arrow",
            "const make = () => (e: any) => e;\nconst press = make();",
            "props.f(1);",
            "<Child f={press} n={0} />",
        ),
        (
            "a maker whose nested function returns `this` (not its own return)",
            "function make() { function inner(this: any) { return this; } inner; return () => 0; }\nconst press = make();",
            "props.f();",
            "<Child f={press} n={0} />",
        ),
    ] {
        let source = module(declarations, local, sites, "");
        assert_eq!(reported(RETURN_ONCE, &source), 0, "{why}:\n{source}");
    }
    for (why, declarations, local, sites, export) in [
        (
            "exported",
            "",
            "props.f();",
            "<Child f={() => 0} n={0} />",
            "export ",
        ),
        (
            "`arguments`",
            "",
            "props.f();",
            "<Child f={function () { return arguments[0]; }} n={0} />",
            "",
        ),
        (
            "a function literal naming `this`",
            "",
            "props.f();",
            "<Child f={function () { this.n = 1; }} n={0} />",
            "",
        ),
        (
            "`this` in an arrow inside the function",
            "",
            "props.f();",
            "<Child f={function () { [1].forEach(() => { this.n = 1; }); }} n={0} />",
            "",
        ),
        (
            "a function declaration naming `this`",
            "function f(this: any) { this.n = 1; }",
            "props.f();",
            "<Child f={f} n={0} />",
            "",
        ),
        (
            "a `const` a function makes, one return a function naming `this`",
            "function make(n: number) { if (n) return function (this: any) { this.n = 1; }; return () => 0; }\nconst press = make(1);",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a `const` a function makes, one return a binding",
            "const g = function (this: any) { this.n = 1; };\nfunction make() { return g; }\nconst press = make();",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a `const` an `async` function makes (its value a promise: no proof kept)",
            "async function make() { return () => 0; }\nconst press = make();",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a `const` an optional call makes",
            "function make() { return () => 0; }\nconst press = make?.();",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a `let` an arrow-maker initializes, then written",
            "function make() { return () => 0; }\nlet press: any = make();\npress = function (this: any) { this.n = 1; };",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a maker reassigned",
            "let make: any = () => () => 0;\nmake = () => function (this: any) { this.n = 1; };\nconst press = make();",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a maker imported",
            "import { make } from \"./make\";\nconst press = make();",
            "props.f();",
            "<Child f={press} n={0} />",
            "",
        ),
        (
            "a `.bind`ed arrow (not a literal)",
            "const g = (() => 0).bind(null);",
            "props.f();",
            "<Child f={g} n={0} />",
            "",
        ),
        (
            "one site of two",
            "",
            "props.f();",
            "<Child f={() => 0} n={0} /><Child f={function () { this.n = 1; }} n={0} />",
            "",
        ),
        (
            "a dynamic key",
            "const k = \"f\";",
            "props[k]();",
            "<Child f={() => 0} n={0} />",
            "",
        ),
        (
            "an alias of the props",
            "",
            "const p = props; p.f();",
            "<Child f={() => 0} n={0} />",
            "",
        ),
        (
            "the key given twice",
            "",
            "props.f();",
            "<Child f={() => 0} f={function () { this.n = 1; }} n={0} />",
            "",
        ),
        (
            "a spread not followed",
            "let rest: any = {};",
            "props.f();",
            "<Child f={() => 0} n={0} {...rest} />",
            "",
        ),
        (
            "a literal spread naming `this`",
            "",
            "props.f();",
            "<Child {...{ f: function () { this.n = 1; } }} n={0} />",
            "",
        ),
        (
            "an optional call naming `this`",
            "",
            "props.f?.();",
            "<Child f={function () { this.n = 1; }} n={0} />",
            "",
        ),
        (
            "a function child naming `this`",
            "",
            "props.children();",
            "<Child n={0}>{function () { this.n = 1; }}</Child>",
            "",
        ),
        (
            "`Object.prototype`'s method",
            "",
            "props.__defineGetter__(\"n\", () => 1);",
            "<Child n={0} />",
            "",
        ),
        (
            "a frozen method naming `this`",
            "const o = Object.freeze({ m() { this.n = 1; } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "a frozen method naming `super`",
            "const o = Object.freeze({ m() { return super.toString(); } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "`this` in a class field inside a frozen method",
            "const o = Object.freeze({ m() { class K { x = this; } return new K(); } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "an object not frozen",
            "const o = { m() { return 0; } };",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "a `let` frozen",
            "let o = Object.freeze({ m() { return 0; } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "`Object` the module's own",
            "const Object = { freeze: (x: any) => x };\nconst o = Object.freeze({ m() { return 0; } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "a frozen getter",
            "const o = Object.freeze({ get m() { return () => 0; } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "a frozen spread",
            "const base = { m() { return 0; } };\nconst o = Object.freeze({ ...base });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "a frozen key written twice",
            "const o = Object.freeze({ m() { return 0; }, m: function () { this.n = 1; } });",
            "props.f();",
            "<Child f={o.m} n={0} />",
            "",
        ),
        (
            "a frozen `__proto__`",
            "const o = Object.freeze({ __proto__: { m: 1 } });",
            "",
            "<Child n={o.m} />",
            "",
        ),
    ] {
        let source = module(declarations, local, sites, export);
        // The early return on `props.n` (and on `props.f()`, where the module has one).
        let expected = if local.starts_with("if") { 2 } else { 1 };
        assert_eq!(reported(RETURN_ONCE, &source), expected, "{why}:\n{source}");
    }
    // PR2 P1: a this-free method whose calls return a changing value. The props object reaches
    // no code (`props.n`, absent at the one site, is `undefined` for good: silent), but the
    // call's value is no constant ([`PropConstancy::inert_method`] does not hold): the early
    // return on it stays reported, written in place or through a `?.()` (main reported these
    // through the hand-off). Through a `const` alias (`g()`, no `this`) a failed proof proves
    // nothing changes: silent, as on main (review 4, blocker 7).
    for (local, expected) in [
        ("if (props.f()) return null;", 1),
        ("const g = props.f; if (g()) return null;", 0),
        ("if (props.f?.()) return null;", 1),
    ] {
        let source = module(
            "const [count, setCount] = createSignal(0);\nsetTimeout(() => setCount(1));",
            local,
            "<Child f={() => count()} />",
            "",
        );
        assert_eq!(
            reported(RETURN_ONCE, &source),
            expected,
            "{local}:\n{source}"
        );
    }
}

/// Review 4, blocker 7: a callback called through a `const` holding the prop (`const choose =
/// props.choose; choose(true)`) whose only site returns its argument, or `true` however
/// written, never changes the branch. The `inert_method` proof failing (a parameter, a block
/// body, a binding) is no proof that it changes: silent, as on main. The in-place method call
/// (`props.choose(true)`) keeps main's report (main's hand-off).
#[test]
fn a_constant_callback_through_a_const_is_no_evidence() {
    let module = |declarations: &str, local: &str, site: &str| {
        format!(
            "{declarations}\nfunction Child(props) {{\n  {local}\n  return <div>no</div>;\n}}\nexport function App() {{ return <Child choose={{{site}}} />; }}\n"
        )
    };
    let alias = "const choose = props.choose;\n  if (choose(true)) return <div>yes</div>;";
    let in_place = "if (props.choose(true)) return <div>yes</div>;";
    let mut wrong = Vec::new();
    for (why, declarations, local, site, expected) in [
        ("argument", "", alias, "(flag) => flag", 0),
        (
            "block",
            "",
            alias,
            "() => { const flag = true; return flag; }",
            0,
        ),
        (
            "same-module const",
            "const constantYes = () => true;",
            alias,
            "constantYes",
            0,
        ),
        ("literal control", "", alias, "() => true", 0),
        ("in place", "", in_place, "(flag) => flag", 1),
    ] {
        let source = module(declarations, local, site);
        let found = reported(RETURN_ONCE, &source);
        if found != expected {
            wrong.push(format!("{why}: {found}, not {expected}\n{source}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// #385 (audit R1, devtools icons.tsx): the icons live in a module-private object, rendered
/// only by tags of a `const` looked up in it (`const C = icons[name]; <C id={name} />`), the
/// tag passing a `.map` callback's parameter (plain): every render site seen, each value
/// fixed for the instance. The runtime's agreement is `solid_equiv/tests/prop_constancy.rs`
/// (`lookup-tag-plain`, `lookup-tag-expression`).
#[test]
fn lookup_tags_of_a_private_object() {
    let module = |object: &str, extra: &str, tag: &str| {
        format!(
            "const Close = ({{ id }}) => <svg id={{`c_${{id}}`}} />;\nfunction Open(props) {{ const id = props.id; return <i id={{id}} />; }}\n{object}\nfor (const k in icons) {{}}\n{extra}\nexport const App = (p: any) => <div>{{Object.keys(icons).map((name) => {{ const C = icons[name] as any; return {tag}; }})}}</div>;\n"
        )
    };
    let object = "const icons = { Close, Open, Dot: ({ id }) => <i id={id} /> } as const;";
    let tag = "<C id={name} />";
    let source = module(object, "", tag);
    assert_none(DESTRUCTURE, &source);
    assert_none(REACTIVITY, &source);
    // Each case: the reports of `Close`'s destructured parameter and of `Open`'s snapshot.
    for (why, object, extra, tag, reports) in [
        (
            "a value that changes",
            object,
            "",
            "<C id={p.id} />",
            (1, 1),
        ),
        ("a spread", object, "", "<C id={name} {...p} />", (1, 1)),
        (
            "the object exported",
            "export const icons = { Close, Open, Dot: ({ id }) => <i id={id} /> };",
            "",
            tag,
            (1, 1),
        ),
        (
            "the object written",
            object,
            "(icons as any).Close = Open;",
            tag,
            (1, 1),
        ),
        (
            "its values read",
            object,
            "Object.values(icons);",
            tag,
            (1, 1),
        ),
        (
            "its entries read",
            object,
            "Object.entries(icons);",
            tag,
            (1, 1),
        ),
        (
            "a lookup passed on",
            object,
            "export const leak = icons.Open;",
            tag,
            (1, 1),
        ),
        // `Open` has a tag of its own, so the object holds no lookup of it: `Close` keeps its
        // lookup tags, `Open` its snapshot (the property is a use its own tags don't account).
        (
            "a function rendered elsewhere",
            object,
            "export const D = () => <Open id=\"x\" />;",
            tag,
            (0, 1),
        ),
        (
            "a function passed on",
            object,
            "export const leak = Open;",
            tag,
            (1, 1),
        ),
        (
            "a function held twice",
            object,
            "const more = { Open };\nfor (const k in more) {}",
            tag,
            (1, 1),
        ),
        (
            "a `let` object",
            &object.replace("const icons", "let icons"),
            "",
            tag,
            (1, 1),
        ),
    ] {
        let source = module(object, extra, tag);
        assert_eq!(
            (
                reported(DESTRUCTURE, &source),
                reported(REACTIVITY, &source)
            ),
            reports,
            "{why}:\n{source}"
        );
    }
    // A lookup used other than as a tag, or a `let` lookup.
    for source in [
        module(object, "", "(console.log(C), <C id={name} />)"),
        module(object, "", tag).replace("const C =", "let C ="),
    ] {
        assert_eq!(reported(DESTRUCTURE, &source), 1, "{source}");
        assert_eq!(reported(REACTIVITY, &source), 1, "{source}");
    }
}

/// #385 R3 (tanstack-solid primitives/index.tsx): a component rendered only by another that
/// forwards its props object (`<Test {...props} method="post" />`, the attribute after the
/// spread), that one rendered only by a `<For>` item spread (`{(t) => <Prim {...t} />}`) over
/// a `const` list of data literals (written in place or given to an identity helper, through
/// `as`). Each forwarded key is the forwarding component's prop; `props.data.type` reads a
/// row's nested literal no code writes or hands on. The runtime's agreement is
/// `solid_equiv/tests/prop_constancy.rs` (`forwarded-for-item*`).
#[test]
fn forwarded_props_and_for_items() {
    let module = |list: &str, test: &str, prim: &str, route: &str, extra: &str| {
        format!(
            "import {{ For, createSignal }} from \"solid-js\";\nconst [s, setS] = createSignal(\"a\");\nfunction make(p) {{ return p; }}\n{list}\nfunction Test(props) {{\n  {test}\n  return <div data-testid={{testId}} />;\n}}\nfunction Prim(props) {{\n  {prim}\n}}\nexport function Route() {{\n  return {route};\n}}\n{extra}\n"
        )
    };
    let list = "const cases = [make({ data: { type: \"null\", value: null } }), { data: { type: \"string\", value: \"x\" } }] as any[];";
    let test = "const testId = `${props.method}-${props.data.type}`;";
    let prim = "return <><h2>{props.data.type}</h2><Test {...props} method=\"post\" /><Test {...props} method=\"get\" /></>;";
    let route = "<For each={cases}>{(t) => <Prim {...t} />}</For>";
    assert_none(REACTIVITY, &module(list, test, prim, route, ""));
    // A forwarded key read whole, and a forward chain two deep.
    for (why, test, prim, extra) in [
        (
            "the prop read whole",
            "const testId = props.data;",
            prim,
            "",
        ),
        (
            "two forwards",
            test,
            "return <Mid {...props} k=\"1\" />;",
            "function Mid(props) { return <Test {...props} method=\"m\" />; }",
        ),
    ] {
        let source = module(list, test, prim, route, extra);
        assert_eq!(reported(REACTIVITY, &source), 0, "{why}:\n{source}");
    }
    for (why, list, test, prim, route, extra) in [
        (
            "a signal in a row",
            &list.replace("type: \"string\"", "type: s()") as &str,
            test,
            prim,
            route,
            "",
        ),
        (
            "a row holding a shared object",
            "const SHARED = { type: \"x\" };\nconst cases = [{ data: SHARED }];",
            test,
            prim,
            route,
            "export const edit = () => { SHARED.type = s(); };",
        ),
        (
            "a getter in a row",
            "const cases = [{ get data() { return { type: s() }; } }];",
            test,
            prim,
            route,
            "",
        ),
        (
            "a getter in a row's literal",
            "const cases = [{ data: { get type() { return s(); } } }];",
            test,
            prim,
            route,
            "",
        ),
        (
            "an override after the spread changes",
            list,
            test,
            &prim.replace("method=\"post\"", "method={s()}"),
            route,
            "",
        ),
        (
            "an attribute before the spread changes",
            list,
            test,
            &prim.replace("{...props} method=\"post\"", "method={s()} {...props}"),
            route,
            "",
        ),
        (
            "the list written later",
            list,
            test,
            prim,
            route,
            "export const add = () => cases.push({ data: { type: s() } });",
        ),
        (
            "a row written later",
            list,
            test,
            prim,
            route,
            "export const edit = () => { cases[0].data.type = s(); };",
        ),
        (
            "the list exported",
            &format!("export {list}"),
            test,
            prim,
            route,
            "",
        ),
        (
            "`keyed={false}` (an accessor)",
            list,
            test,
            prim,
            "<For each={cases} keyed={false}>{(t) => <Prim {...t} />}</For>",
            "",
        ),
        (
            "the list given to a second `<For>`",
            list,
            test,
            prim,
            route,
            "function Other(props) { props.data.type = s(); return null; }\nexport const O = () => <For each={cases}>{(u) => <Other {...u} />}</For>;",
        ),
        (
            "the item used elsewhere",
            list,
            test,
            prim,
            "<For each={cases}>{(t) => <Prim {...t} row={t} />}</For>",
            "",
        ),
        (
            "the item spread at two components",
            list,
            test,
            prim,
            "<For each={cases}>{(t) => <><Prim {...t} /><Test {...t} /></>}</For>",
            "",
        ),
        ("a copying helper", list, test, prim, route, ""),
        (
            "the helper replaced",
            list,
            test,
            prim,
            route,
            "export const swap = () => { make = (p) => ({ ...p }); };",
        ),
        (
            "the forwarder writes the value",
            list,
            test,
            &format!("props.data.type = s();\n  {prim}"),
            route,
            "",
        ),
        (
            "the forwarder hands the value on",
            list,
            test,
            &format!("console.log(props.data);\n  {prim}"),
            route,
            "",
        ),
        (
            "the forwarder calls a method of the value",
            list,
            test,
            &format!("props.data.toString();\n  {prim}"),
            route,
            "",
        ),
        (
            "the forwarder hands its props on",
            list,
            test,
            &format!("console.log(props);\n  {prim}"),
            route,
            "",
        ),
        (
            "the component hands the value on",
            list,
            &format!("console.log(props.data);\n  {test}"),
            prim,
            route,
            "",
        ),
        (
            "a sibling forward writes the value",
            list,
            test,
            &prim.replace("<h2>", "<Other {...props} x=\"1\" /><h2>"),
            route,
            "function Other(props) { props.data.type = s(); return null; }",
        ),
        (
            "a lone forward",
            list,
            test,
            &prim.replace("{...props} method=\"get\"", "{...props}"),
            route,
            "",
        ),
        (
            "the forwarder rendered with a value",
            list,
            test,
            prim,
            route,
            "export const X = () => <Prim data={{ type: s() }} />;",
        ),
        (
            "the forwarder exported",
            list,
            test,
            prim,
            route,
            "export { Prim };",
        ),
    ] {
        let mut source = module(list, test, prim, route, extra);
        if why == "a copying helper" {
            source = source.replace("{ return p; }", "{ return { ...p }; }");
        }
        assert_eq!(reported(REACTIVITY, &source), 1, "{why}:\n{source}");
    }
    // An index parameter is kept out too (the second argument would be an index accessor).
    let source = module(
        list,
        test,
        prim,
        "<For each={cases}>{(t, i) => <Prim {...t} />}</For>",
        "",
    );
    assert_eq!(reported(REACTIVITY, &source), 1, "{source}");
}

/// Forwarded props objects (#385 R3): a chain of n components each forwarding the previous
/// one's props (`<C{i+1} {...props} k{i}="v" />`), each snapshotting a plain prop and a
/// nested one (`` `${props.k}-${props.data.type}` ``), at the end of a `<For>` over n rows;
/// or one forwarder rendering n forwarding children (each nested answer walks down to the
/// siblings). Each answer reaches at most `FORWARDED` components, and each `<For>` row's
/// literals are read once: a walk of the whole chain per answer is n × n.
#[test]
fn forwarded_props_cost_linear_work() {
    let chain = |n: usize| {
        let rows: String = (0..n)
            .map(|r| format!("{{ data: {{ type: \"t{r}\" }}, k: {r} }}, "))
            .collect();
        let mut source = format!(
            "import {{ For }} from \"solid-js\";\nconst rows = [{rows}];\nexport const App = () => <For each={{rows}}>{{(t) => <C0 {{...t}} />}}</For>;\n"
        );
        for i in 0..n {
            let next = if i + 1 < n {
                format!("<C{} {{...props}} k{i}=\"v\" />", i + 1)
            } else {
                "null".to_owned()
            };
            source.push_str(&format!(
                "function C{i}(props) {{ const a = `${{props.k}}-${{props.data.type}}`; return <p>{{a}}{next}</p>; }}\n"
            ));
        }
        source
    };
    let fan = |n: usize| {
        let mut source = String::from(
            "import { For } from \"solid-js\";\nconst rows = [{ data: { type: \"a\" } }];\nexport const App = () => <For each={rows}>{(t) => <P {...t} />}</For>;\nfunction P(props) { return <>",
        );
        for i in 0..n {
            source.push_str(&format!("<C{i} {{...props}} k=\"{i}\" />"));
        }
        source.push_str("</>; }\n");
        for i in 0..n {
            source.push_str(&format!(
                "function C{i}(props) {{ const a = `${{props.k}}-${{props.data.type}}`; return <p>{{a}}</p>; }}\n"
            ));
        }
        source
    };
    let measure = |source: &String| {
        check(REACTIVITY, source);
    };
    support::scaling::assert_linear("forwarded props: a chain of n", 128, chain, measure);
    support::scaling::assert_linear("forwarded props: n children", 128, fan, measure);
}

/// #385 R3 (tanstack-solid function-method/index.tsx): a component rendered only by a `<For>`
/// over `Object.entries` (or `Object.values`) of a `const` object literal nothing else uses,
/// spreading each row (`{([, row]) => <Test {...row} />}`): each key a row's data property,
/// evaluated once when the module ran (an imported function included), fixed for the row's
/// life. The runtime's agreement is `solid_equiv/tests/prop_constancy.rs` (`entries-item*`).
#[test]
fn rows_of_an_object_literal() {
    let module = |object: &str, each: &str, extra: &str| {
        format!(
            "import {{ For, createSignal }} from \"solid-js\";\nimport {{ remote }} from \"./remote\";\nconst [s, setS] = createSignal(\"a\");\n{object}\nfunction Test({{ fn, expected }}) {{\n  return <button onClick={{() => fn()}}>{{expected.name}}</button>;\n}}\nexport function App() {{\n  return <For each={{{each}}}>{{([, row]) => <Test {{...row}} />}}</For>;\n}}\n{extra}\n"
        )
    };
    let object = "const functions = {\n  first: { fn: remote, expected: { name: \"first\" } },\n  second: { fn: () => \"two\", expected: { name: \"second\" } },\n} satisfies Record<string, unknown>;";
    let entries = "Object.entries(functions)";
    assert_none(DESTRUCTURE, &module(object, entries, ""));
    let values = module(object, "Object.values(functions)", "").replace("([, row]) =>", "(row) =>");
    assert_none(DESTRUCTURE, &values);
    for (why, source) in [
        (
            "the object written later",
            module(
                object,
                entries,
                "export const edit = () => { functions.first.fn = s; };",
            ),
        ),
        (
            "the object exported",
            module(&format!("export {object}"), entries, ""),
        ),
        (
            "a getter in a row",
            module(
                &object.replace("fn: remote,", "get fn() { return s(); },"),
                entries,
                "",
            ),
        ),
        (
            "a row spread into the object",
            module(
                &object.replace("first:", "...{ x: 1 }, first:"),
                entries,
                "",
            ),
        ),
        (
            "a computed key",
            module(&object.replace("first:", "[`first`]:"), entries, ""),
        ),
        (
            "`Object` bound in the module",
            module(
                object,
                entries,
                "const Object = { entries: (o: any) => [[0, { fn: s }]] };",
            ),
        ),
        (
            "`Object.keys` (the keys, no row)",
            module(object, "Object.keys(functions)", "").replace("([, row]) =>", "(row) =>"),
        ),
        (
            "the entry read whole",
            module(object, entries, "").replace(
                "([, row]) => <Test {...row} />",
                "(row) => <Test {...row} />",
            ),
        ),
        (
            "`Object.values` with an entry pattern",
            module(object, "Object.values(functions)", ""),
        ),
        (
            "a default in the entry pattern",
            module(object, entries, "").replace("([, row])", "([, row = { fn: s }])"),
        ),
        (
            "`keyed={false}`",
            module(object, entries, "").replace("<For each", "<For keyed={false} each"),
        ),
    ] {
        assert_eq!(reported(DESTRUCTURE, &source), 1, "{why}:\n{source}");
    }
}

/// #385 R3 review (opus-385-r3.md): each attack on the forward and `<For>` item shapes beside
/// its silent twin. The value that changes is a `const` object whose getter reads a signal
/// (`SH`: the same object at every read, so the prop `data` is constant, while
/// `props.data.type` tracks); every other source is a row's literal.
#[test]
fn forwarded_props_and_for_items_review_attacks() {
    const HEAD: &str = "import { For, createSignal } from \"solid-js\";\nconst [s, setS] = createSignal(\"a\");\nconst SH = { get type() { return s(); } };\nconst X = { data: SH, k: 1 };\nconst rows = [{ k: 1, data: { type: \"x\" } }];\nfunction C(props) { const v = `${props.k}-${props.data.type}`; return <b data-x={v} />; }\n";
    const ROUTE: &str = "export const App = () => <For each={rows}>{(t) => <F {...t} />}</For>;";
    let forwarder = |body: &str| {
        format!(
            "{HEAD}function F(props) {{ {body} return <C {{...props}} z=\"1\" />; }}\n{ROUTE}\n"
        )
    };
    for source in [
        forwarder(""),
        format!(
            "{HEAD}export const App = () => <For each={{rows}}>{{(t) => <C {{...t}} />}}</For>;\n"
        ),
        format!(
            "{HEAD}function F(props) {{ return <C {{...props}} z=\"1\" />; }}\nexport const App = () => <For each={{rows}}>{{(t) => <F {{...t}} {{...t}} />}}</For>;\n"
        ),
        format!(
            "{HEAD}function G(props) {{ return <i>{{props.data.type}}</i>; }}\nfunction F(props) {{ return <><C {{...props}} z=\"1\" /><G {{...props}} y=\"1\" /></>; }}\n{ROUTE}\n"
        ),
    ] {
        assert_eq!(reported(REACTIVITY, &source), 0, "{source}");
    }
    let mut kept: Vec<(&str, String)> = [
        (
            "a destructuring assignment",
            "({ a: props.data.type } = { a: s() });",
        ),
        ("a `for…of` target", "for (props.data.type of [s()]) {}"),
        ("an update", "props.data.type++;"),
        ("a delete", "delete props.data.type;"),
        ("`arguments`", "arguments[0].data.type = s();"),
        (
            "`Object.defineProperty`",
            "Object.defineProperty(props.data, \"type\", { get: s });",
        ),
    ]
    .into_iter()
    .map(|(why, body)| (why, forwarder(body)))
    .collect();
    kept.extend([
        (
            "the same item twice, and a site spreading `X`",
            format!("{HEAD}export const App = () => <><For each={{rows}}>{{(t) => <C {{...t}} {{...t}} />}}</For><C {{...X}} /></>;\n"),
        ),
        (
            "an item, then `X` over it",
            format!("{HEAD}export const App = () => <For each={{rows}}>{{(t) => <C {{...t}} {{...X}} />}}</For>;\n"),
        ),
        (
            "the forwarder also given `X`",
            format!("{HEAD}function F(props) {{ return <C {{...props}} z=\"1\" />; }}\nexport const App = () => <><For each={{rows}}>{{(t) => <F {{...t}} />}}</For><F {{...X}} /></>;\n"),
        ),
        (
            "`X` after the forwarded spread",
            format!("{HEAD}function F(props) {{ return <C {{...props}} {{...X}} />; }}\n{ROUTE}\n"),
        ),
        (
            "an attribute before the forwarded spread",
            format!("{HEAD}function F(props) {{ return <C data={{SH}} {{...props}} k=\"1\" />; }}\n{ROUTE}\n"),
        ),
        (
            "an alias written by a sibling forward",
            format!("{HEAD}function D(props) {{ const d = props.data; d.type = s(); return null; }}\nfunction F(props) {{ return <><C {{...props}} z=\"1\" /><D {{...props}} z=\"2\" /></>; }}\n{ROUTE}\n"),
        ),
        (
            "a write two forwards down a sibling",
            format!("{HEAD}function E(props) {{ props.data.type = s(); return null; }}\nfunction D(props) {{ return <E {{...props}} y=\"1\" />; }}\nfunction F(props) {{ return <><C {{...props}} z=\"1\" /><D {{...props}} z=\"2\" /></>; }}\n{ROUTE}\n"),
        ),
        (
            "a write below the asked component's own forward",
            format!("{HEAD}function G(props) {{ props.data.type = s(); return null; }}\nfunction F(props) {{ return <C2 {{...props}} z=\"1\" />; }}\nfunction C2(props) {{ const v = `${{props.k}}-${{props.data.type}}`; return <><b data-x={{v}} /><G {{...props}} y=\"1\" /></>; }}\n{ROUTE}\n"),
        ),
        (
            "a write in the asked component's handler",
            format!("{HEAD}function F(props) {{ return <C2 {{...props}} z=\"1\" />; }}\nfunction C2(props) {{ const v = `${{props.k}}-${{props.data.type}}`; return <b data-x={{v}} onClick={{() => {{ props.data.type = s(); }}}} />; }}\n{ROUTE}\n"),
        ),
        (
            "the row written in the `<For>` callback",
            format!("{HEAD}function F(props) {{ return <C {{...props}} z=\"1\" />; }}\nexport const App = () => <For each={{rows}}>{{(t) => {{ t.data.type = s(); return <F {{...t}} />; }}}}</For>;\n"),
        ),
    ]);
    // A forward chain past `FORWARDED` components, and a cycle, a signal passed at its top.
    let mut chain = format!("{HEAD}export const App = () => <C0 k={{s()}} />;\n");
    for i in 0..20 {
        let body = if i == 19 {
            "const v = props.k; return <p>{v}</p>;".to_owned()
        } else {
            format!("return <C{} {{...props}} z=\"1\" />;", i + 1)
        };
        chain.push_str(&format!("function C{i}(props) {{ {body} }}\n"));
    }
    kept.push(("a chain of 20 forwards", chain));
    kept.push((
        "a cycle of forwards",
        format!("{HEAD}function A(props) {{ const v = props.k; return <>{{v}}<B {{...props}} z=\"1\" /></>; }}\nfunction B(props) {{ return <A {{...props}} z=\"2\" />; }}\nexport const App = () => <><A k=\"1\" /><B k={{s()}} /></>;\n"),
    ));
    for (why, source) in &kept {
        assert_eq!(reported(REACTIVITY, source), 1, "{why}:\n{source}");
    }
}
