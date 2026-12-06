//! Dead code (research D0–D1, ruling M: `CheckCx::dead`): each shape the fact proves never runs,
//! beside a twin one token apart that runs, and the shapes it must not claim. Each `"@key"` string
//! literal is a marked node; the answer is asked in both builds (`D` dead, `-` not proven).
//! `solid_equiv`'s `dead` runs the runtime side of the same shapes in every build.

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::Build;
use solid_semantic::modes::Run;

const IMPORTS: &str = "import { createSignal, Show, For, Switch, Match } from 'solid-js';\nimport * as solid from 'solid-js';\nimport { isServer } from '@solidjs/web';\n";

/// Reports each marked node's answers, `key client server`, and `(reach …)` where
/// `CheckCx::reach` also answers `Never` (it must stay as it was).
struct Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "test/dead"
    }
    fn description(&self) -> &'static str {
        "the dead-code answer at each marked node"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("\"@") {
            let start = at + offset;
            let end = source[start + 1..].find('"').unwrap() + start + 2;
            let key = &source[start + 2..end - 1];
            let span = Span::new(start as u32, end as u32);
            let dead = |build| if cx.dead(span, build) { "D" } else { "-" };
            let reach = cx.reach(span);
            let never = |run: Run| if run == Run::Never { "D" } else { "-" };
            let mut line = format!("{key} {} {}", dead(Build::Client), dead(Build::Server));
            if reach.client == Run::Never || reach.server == Run::Never {
                line.push_str(&format!(
                    " (reach {} {})",
                    never(reach.client),
                    never(reach.server)
                ));
            }
            found.push(line);
            at = end;
        }
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

fn answers(body: &str) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&Probe, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

/// `<App>` returning `jsx` (with `before` in its body).
fn app(before: &str, jsx: &str) -> String {
    format!("export function App() {{ {before} return <div>{jsx}</div>; }}")
}

/// Each case: the body after [`IMPORTS`], and each marked key's `key client server`.
fn cases() -> Vec<(&'static str, String, Vec<&'static str>)> {
    let show = |when: &str| app("", &format!("<Show {when}><i>{{\"@a\"}}</i></Show>"));
    let show_child = |child: &str| app("", &format!("<Show when={{false}}>{child}</Show>"));
    vec![
        // D1: `<Show>` with a literal falsy `when` never renders its children.
        ("show false", show("when={false}"), vec!["a D D"]),
        ("show null", show("when={null}"), vec!["a D D"]),
        ("show 0", show("when={0}"), vec!["a D D"]),
        ("show empty string", show("when=\"\""), vec!["a D D"]),
        ("show empty template", show("when={``}"), vec!["a D D"]),
        ("show undefined", show("when={undefined}"), vec!["a D D"]),
        ("show void", show("when={void 0}"), vec!["a D D"]),
        ("show !1", show("when={!1}"), vec!["a D D"]),
        ("show (false)", show("when={(false)}"), vec!["a D D"]),
        // Twins: a truthy literal, data, a value the facts do not fold.
        ("twin show true", show("when={true}"), vec!["a - -"]),
        ("twin show bare when", show("when"), vec!["a - -"]),
        ("twin show 1", show("when={1}"), vec!["a - -"]),
        ("twin show string", show("when=\"0\""), vec!["a - -"]),
        ("twin show []", show("when={[]}"), vec!["a - -"]),
        ("twin show data", app("const [on] = createSignal(false);", "<Show when={on()}><i>{\"@a\"}</i></Show>"), vec!["a - -"]),
        ("twin show a constant (not a literal)", app("const off = false;", "<Show when={off}><i>{\"@a\"}</i></Show>"), vec!["a - -"]),
        ("twin show false as boolean", show("when={false as boolean}"), vec!["a - -"]),
        ("twin show undefined declared", app("const undefined = 1;", "<Show when={undefined}><i>{\"@a\"}</i></Show>"), vec!["a - -"]),
        ("twin show isServer (not a literal)", show("when={isServer}"), vec!["a - -"]),
        // A spread may override `when`; a second `when` is not read.
        ("twin show spread", show("when={false} {...{ when: true }}"), vec!["a - -"]),
        ("twin show spread first", show("{...{}} when={false}"), vec!["a - -"]),
        ("twin show two whens", show("when={false} when={true}"), vec!["a - -"]),
        // Function children, keyed or not.
        ("show false keyed callback", app("", "<Show when={false} keyed>{(v) => <i>{\"@a\"}</i>}</Show>"), vec!["a D D"]),
        ("show 0 keyed callback", app("", "<Show when={0} keyed>{(v) => <i>{\"@a\"}</i>}</Show>"), vec!["a D D"]),
        ("twin show 1 keyed callback", app("", "<Show when={1} keyed>{(v) => <i>{\"@a\"}</i>}</Show>"), vec!["a - -"]),
        // The fallback: rendered when `when` is falsy, never when it is truthy.
        (
            "show false fallback",
            app("", "<Show when={false} fallback={<b>{\"@f\"}</b>}><i>{\"@a\"}</i></Show>"),
            vec!["f - -", "a D D"],
        ),
        (
            "show true fallback",
            app("", "<Show when={true} fallback={<b>{\"@f\"}</b>}><i>{\"@a\"}</i></Show>"),
            vec!["f D D", "a - -"],
        ),
        (
            "show bare when fallback",
            app("", "<Show when fallback={<b>{\"@f\"}</b>}><i>{\"@a\"}</i></Show>"),
            vec!["f D D", "a - -"],
        ),
        ("twin show data fallback", app("const [on] = createSignal(true);", "<Show when={on()} fallback={<b>{\"@f\"}</b>} />"), vec!["f - -"]),
        // The `when` itself runs.
        ("show when runs", app("", "<Show when={\"@w\" && false}><i /></Show>"), vec!["w - -"]),
        // A `children` attribute.
        ("show false children attribute", app("", "<Show when={false} children={<i>{\"@a\"}</i>} />"), vec!["a D D"]),
        ("twin show true children attribute", app("", "<Show when={true} children={<i>{\"@a\"}</i>} />"), vec!["a - -"]),
        // Identity: a namespace member is Solid's; a local `Show` is not.
        ("show namespace", app("", "<solid.Show when={false}><i>{\"@a\"}</i></solid.Show>"), vec!["a D D"]),
        ("twin show local", app("const Show = (p) => p.children;", "<Show when={false}><i>{\"@a\"}</i></Show>"), vec!["a - -"]),
        ("twin show alias", app("const When = Show;", "<When when={false}><i>{\"@a\"}</i></When>"), vec!["a - -"]),
        // Nested: everything in the dead children, and what only it calls (`Called`).
        (
            "show false nested",
            format!("function helper() {{ void \"@h\"; return 1; }}\n{}", app("", "<Show when={false}><Show when={true}><i>{helper()}{\"@a\"}</i></Show></Show>")),
            vec!["h D D", "a D D"],
        ),
        (
            "twin show true nested",
            format!("function helper() {{ void \"@h\"; return 1; }}\n{}", app("", "<Show when={true}><Show when={true}><i>{helper()}{\"@a\"}</i></Show></Show>")),
            vec!["h - -", "a - -"],
        ),
        (
            "show false: a component only it renders",
            format!("const Row = () => {{ void \"@r\"; return <i />; }};\n{}", app("", "<Show when={false}><Row /></Show>")),
            vec!["r D D"],
        ),
        // A fragment's children inside a live attribute are not the element's.
        (
            "show false fallback fragment",
            app("", "<Show when={false} fallback={<>{\"@f\"}</>}><i>{\"@a\"}</i></Show>"),
            vec!["f - -", "a D D"],
        ),
        // Only what the transform puts behind a getter (review B1): a value it passes as it is
        // runs where the element is created; a function literal so passed is created, never
        // called.
        ("twin show false, a literal child", show_child("{\"@a\"}"), vec!["a - -"]),
        ("twin show false, an assignment child", format!("let x;\n{}", app("", "<Show when={false}>{x = \"@a\"}</Show>")), vec!["a - -"]),
        ("twin show false, new", format!("class F {{}}\n{}", app("", "<Show when={false}>{new F(\"@a\")}</Show>")), vec!["a - -"]),
        ("twin show false, a literal children attribute", app("", "<Show when={false} children={\"@a\"} />"), vec!["a - -"]),
        ("twin show true, a literal fallback", app("", "<Show when fallback={\"@f\"}><i /></Show>"), vec!["f - -"]),
        ("twin match false, a literal child", app("", "<Switch><Match when={false}>{\"@m\"}</Match></Switch>"), vec!["m - -"]),
        ("twin show 0 keyed, an assignment child", format!("let n;\n{}", app("", "<Show when={0} keyed>{(n = \"@k\")}</Show>")), vec!["k - -"]),
        ("twin show false, a sequence holding a callback", app("", "<Show when={false}>{(\"@h\", (v) => <i />)}</Show>"), vec!["h - -"]),
        ("show false, a call child (dynamic)", format!("const f = (v) => v;\n{}", app("", "<Show when={false}>{f(\"@a\")}</Show>")), vec!["a D D"]),
        ("show false, a literal beside an element (an array getter)", app("", "<Show when={false}>{\"@a\"}<i /></Show>"), vec!["a D D"]),
        ("show false, a callback's parameters and body", app("", "<Show when={false}>{(v = \"@p\") => <i>{\"@a\"}</i>}</Show>"), vec!["p D D", "a D D"]),
        ("show false, a callback children attribute", app("", "<Show when={false} children={(v = \"@p\") => <i />} />"), vec!["p D D"]),
        ("show true, a callback fallback", app("", "<Show when fallback={(v = \"@p\") => <i />}><i /></Show>"), vec!["p D D"]),
        ("show true, a dynamic fallback", format!("const f = (v) => v;\n{}", app("", "<Show when fallback={f(\"@f\")}><i /></Show>")), vec!["f D D"]),
        ("twin show false, a static-marked call", format!("const f = (v) => v;\n{}", app("", "<Show when={false}>{/*@static*/ f(\"@a\")}</Show>")), vec!["a - -"]),
        // `<Match>`: only written directly among a proven `<Switch>`'s children.
        (
            "match false",
            app("", "<Switch><Match when={false}><i>{\"@a\"}</i></Match><Match when={true}><b>{\"@b\"}</b></Match></Switch>"),
            vec!["a D D", "b - -"],
        ),
        (
            "match null keyed callback",
            app("", "<Switch fallback={<p>{\"@f\"}</p>}><Match when={null} keyed>{(v) => <i>{\"@a\"}</i>}</Match></Switch>"),
            vec!["f - -", "a D D"],
        ),
        ("twin match outside switch", format!("const m = <Match when={{false}}><i>{{\"@a\"}}</i></Match>;\n{}", app("", "{m.children}")), vec!["a - -"]),
        ("twin match in a container", app("", "<Switch>{<Match when={false}><i>{\"@a\"}</i></Match>}</Switch>"), vec!["a - -"]),
        ("twin match in a fragment", app("", "<Switch><><Match when={false}><i>{\"@a\"}</i></Match></></Switch>"), vec!["a - -"]),
        ("twin match switch children attribute", app("", "<Switch children={null}><Match when={false}><i>{\"@a\"}</i></Match></Switch>"), vec!["a - -"]),
        ("twin match switch spread", app("", "<Switch {...{}}><Match when={false}><i>{\"@a\"}</i></Match></Switch>"), vec!["a - -"]),
        ("twin match in a local switch", app("const Switch = (p) => p.children;", "<Switch><Match when={false}><i>{\"@a\"}</i></Match></Switch>"), vec!["a - -"]),
        // `<For each={[]}>`: a function literal child is never called; it is created.
        ("for empty", app("", "<For each={[]}>{(row) => <i>{\"@a\"}</i>}</For>"), vec!["a D D"]),
        ("for empty parameter default", app("", "<For each={[]}>{(row = \"@p\") => <i />}</For>"), vec!["p D D"]),
        ("for empty unkeyed", app("", "<For each={[]} keyed={false}>{(row, i) => <i>{\"@a\"}</i>}</For>"), vec!["a D D"]),
        ("for empty function expression", app("", "<For each={[]}>{function (row) { return <i>{\"@a\"}</i>; }}</For>"), vec!["a D D"]),
        ("for empty children attribute", app("", "<For each={[]} children={(row) => <i>{\"@a\"}</i>} />"), vec!["a D D"]),
        ("for empty whitespace around", app("", "<For each={[]}> {(row) => <i>{\"@a\"}</i>} </For>"), vec!["a D D"]),
        ("twin for one item", app("", "<For each={[1]}>{(row) => <i>{\"@a\"}</i>}</For>"), vec!["a - -"]),
        ("twin for a hole", app("", "<For each={[,]}>{(row) => <i>{\"@a\"}</i>}</For>"), vec!["a - -"]),
        ("twin for data", app("const [rows] = createSignal([]);", "<For each={rows()}>{(row) => <i>{\"@a\"}</i>}</For>"), vec!["a - -"]),
        ("twin for spread", app("", "<For each={[]} {...{ each: [1] }}>{(row) => <i>{\"@a\"}</i>}</For>"), vec!["a - -"]),
        ("twin for element child (created)", app("", "<For each={[]}><i>{\"@a\"}</i></For>"), vec!["a - -"]),
        ("twin for callback built by a call", app("const make = () => (row) => <i />;", "<For each={[]}>{(\"@a\", make())}</For>"), vec!["a - -"]),
        (
            "for empty fallback",
            app("", "<For each={[]} fallback={<b>{\"@f\"}</b>}>{(row) => <i>{\"@a\"}</i>}</For>"),
            vec!["f - -", "a D D"],
        ),
        (
            "for empty: a helper only its callback calls",
            format!("const helper = () => {{ void \"@h\"; return 1; }};\n{}", app("", "<For each={[]}>{(row) => <i>{helper()}</i>}</For>")),
            vec!["h D D"],
        ),
        (
            "twin for one item: the helper",
            format!("const helper = () => {{ void \"@h\"; return 1; }};\n{}", app("", "<For each={[1]}>{(row) => <i>{helper()}</i>}</For>")),
            vec!["h - -"],
        ),
        // D0: `Called` in every module (no `Never` elsewhere).
        ("uncalled arrow", "const never = () => { void \"@a\"; };\nexport function App() { return <p />; }".to_owned(), vec!["a D D"]),
        ("twin called arrow", "const never = () => { void \"@a\"; };\nexport function App() { never(); return <p />; }".to_owned(), vec!["a - -"]),
        ("never-rendered local component", "const Row = () => { void \"@a\"; return <i />; };\nexport function App() { return <p />; }".to_owned(), vec!["a D D"]),
        ("twin rendered local component", "const Row = () => { void \"@a\"; return <i />; };\nexport function App() { return <p><Row /></p>; }".to_owned(), vec!["a - -"]),
        ("twin exported arrow", "export const never = () => { void \"@a\"; };".to_owned(), vec!["a - -"]),
        // The mode facts' own answers stay (and `CheckCx::reach` answers them too).
        ("if (false)", "export function App() { if (false) { void \"@a\"; } return <p />; }".to_owned(), vec!["a D D (reach D D)"]),
        ("isServer", "export function App() { if (isServer) { void \"@a\"; } return <p />; }".to_owned(), vec!["a D - (reach D -)"]),
        // Not in a module Solid's transform does not compile.
        ("twin other jsx runtime", format!("/** @jsxImportSource react */\n{}", show("when={false}")), vec!["a - -"]),
    ]
}

#[test]
fn dead_answers() {
    let mut failures = Vec::new();
    for (name, body, expected) in cases() {
        let found = answers(&body);
        if found != expected {
            failures.push(format!("{name}: found {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The fact is apart: `CheckCx::reach` keeps its answers where only literal control flow or a
/// function with no site rules a node out.
#[test]
fn reach_keeps_its_answers() {
    for body in [
        app("", "<Show when={false}><i>{\"@a\"}</i></Show>"),
        app("", "<For each={[]}>{(row) => <i>{\"@a\"}</i>}</For>"),
        "const never = () => { void \"@a\"; };\nexport function App() { return <p />; }".to_owned(),
    ] {
        assert_eq!(answers(&body), ["a D D"], "{body}");
    }
}

mod support;

/// The cost (checklist F): the walk with literal control flow and the call graph on it are linear
/// in the module, whatever its nesting or chains, with one answer asked per marker.
#[test]
fn dead_is_linear() {
    use support::scaling::assert_linear;
    let siblings = |n: usize| {
        let elements: String = (0..n)
            .map(|k| format!("<Show when={{false}}><i>{{\"@s{k}\"}}</i></Show><For each={{[]}}>{{(row) => <b>{{help{k}()}}</b>}}</For><Switch><Match when={{0}}><u>{{\"@m{k}\"}}</u></Match></Switch>"))
            .collect();
        let helpers: String = (0..n)
            .map(|k| format!("const help{k} = () => {{ void \"@h{k}\"; return {k}; }};\n"))
            .collect();
        format!("{helpers}{}", app("", &elements))
    };
    let nested = |n: usize| {
        let open = "<Show when={false}><Show when={true} fallback={<b />}>".repeat(n);
        let close = "</Show></Show>".repeat(n);
        app("", &format!("{open}{{\"@a\"}}{close}"))
    };
    // A chain of helpers, each called only by the one before, the first only by a dead callback.
    let chain = |n: usize| {
        let helpers: String = (0..n)
            .map(|k| {
                format!(
                    "const help{k} = () => {{ void \"@h{k}\"; return help{}(); }};\n",
                    k + 1
                )
            })
            .collect();
        format!(
            "const help{n} = () => 0;\n{helpers}{}",
            app("", "<For each={[]}>{(row) => <b>{help0()}</b>}</For>")
        )
    };
    for (name, n, prepare) in [
        (
            "dead: n siblings",
            32,
            &siblings as &dyn Fn(usize) -> String,
        ),
        // Under the depth gate (`MAX_PLANNED_DEPTH`) at 4n; past it, nothing is proven.
        ("dead: n nested", 16, &nested),
        ("dead: a chain of n helpers", 32, &chain),
    ] {
        assert_linear(name, n, prepare, |source| {
            let found = answers(source);
            assert!(found.iter().all(|line| line.ends_with(" D D")), "{found:?}");
        });
    }
    assert_eq!(answers(&nested(256)), ["a - -"], "past the depth gate");
}
