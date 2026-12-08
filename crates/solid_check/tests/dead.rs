//! Dead code (research D0–D4, ruling M: `CheckCx::dead`): each shape the fact proves never runs,
//! beside a twin one token apart that runs, and the shapes it must not claim. Each `"@key"` string
//! literal is a marked node; the answer is asked in both builds (`D` dead, `-` not proven).
//! `solid_equiv`'s `dead` runs the runtime side of the same shapes in every build.

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Alias, Build, Host, Known, OutputMode, RenderConfig};
use solid_semantic::modes::Run;

const IMPORTS: &str = "import { createSignal, Show, For, Switch, Match } from 'solid-js';\nimport * as solid from 'solid-js';\nimport { isServer } from '@solidjs/web';\n";

/// Reports each marked node's answers, `key client server`, and `(reach …)` where
/// `CheckCx::reach` answers `Never` in some build.
struct Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "test/dead"
    }
    fn description(&self) -> &'static str {
        "the dead-code answer at each marked node"
    }
    // Runs where the marker is unattested too (`attested`'s gate), so the fact's own reading
    // there is seen.
    fn marker_blind(&self) -> bool {
        true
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
            // The reading proving consumers take (`CheckCx::dead_in_every_build`), where it
            // differs: only the steps every build keeps.
            let every = |build| {
                if cx.dead_in_every_build(span, build) {
                    "D"
                } else {
                    "-"
                }
            };
            if (every(Build::Client), every(Build::Server))
                != (dead(Build::Client), dead(Build::Server))
            {
                line.push_str(&format!(
                    " (every build {} {})",
                    every(Build::Client),
                    every(Build::Server)
                ));
            }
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
    answers_under(body, &RenderConfig::UNKNOWN)
}

/// [`answers`] under a host that attests the server-function pass's `"use server"`.
fn answers_with_pass(body: &str) -> Vec<String> {
    answers_under(
        body,
        &RenderConfig {
            server_directive: Known::Known(Some("use server".to_owned())),
            ..RenderConfig::UNKNOWN
        },
    )
}

fn answers_under(body: &str, render: &RenderConfig) -> Vec<String> {
    answers_hosted(body, render, false)
}

/// [`answers_under`], `test_module` saying whether the host marks the module a test runner's.
fn answers_hosted(body: &str, render: &RenderConfig, test_module: bool) -> Vec<String> {
    answers_attested(body, render, test_module, true)
}

/// [`answers_hosted`], the host attesting the static marker the analysis reads only where
/// `marker` (the built-ins always).
fn answers_attested(
    body: &str,
    render: &RenderConfig,
    test_module: bool,
    marker: bool,
) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let mut render = support::attesting(render.clone(), &AnalysisOptions::default());
    if !marker {
        render.static_marker = Known::Unknown;
    }
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            test_module,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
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

/// Whether a probe line answers dead in both builds (whatever the proving reading adds).
fn both_dead(line: &str) -> bool {
    line.split(' ').skip(1).take(2).eq(["D", "D"])
}

/// A helper `f` with `body`, called by `<App>`.
fn helper(body: &str) -> String {
    format!("function f() {{ {body} }}\nexport function App() {{ f(); return <p />; }}")
}

/// `<App>` returning `jsx` (with `before` in its body).
fn app(before: &str, jsx: &str) -> String {
    format!("export function App() {{ {before} return <div>{jsx}</div>; }}")
}

/// A local component `component` and an `<App>` returning `site` in a `<div>`.
fn local(component: &str, site: &str) -> String {
    format!("{component}\nexport function App() {{ return <div>{site}</div>; }}")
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
        // The build's marker attested (`@static`, the analysis's): only it passes a value as it
        // is (N1); any other comment leaves the value behind its getter (M13). The same shapes
        // with the marker unattested: `marker_cases`.
        ("twin static-marked child", app("const g = (x) => x;", "<Show when={false}>{/*@static*/ g(\"@a\")}</Show>"), vec!["a - -"]),
        ("twin static-marked child, spaced", app("const g = (x) => x;", "<Show when={false}>{/* @static */ g(\"@a\")}</Show>"), vec!["a - -"]),
        ("twin static-marked child, then a note", app("const g = (x) => x;", "<Show when={false}>{/*@static*/ /* note */ g(\"@a\")}</Show>"), vec!["a - -"]),
        ("twin static-marked child, in parentheses", app("const g = (x) => x;", "<Show when={false}>{(/*@static*/ g(\"@a\"))}</Show>"), vec!["a - -"]),
        ("twin static-marked fallback", app("const g = (x) => x;", "<Show when={true} fallback={/*@static*/ g(\"@a\")}><i /></Show>"), vec!["a - -"]),
        ("@once-marked child, not the build's marker", app("const g = (x) => x;", "<Show when={false}>{/*@once*/ g(\"@a\")}</Show>"), vec!["a D D"]),
        ("@once-marked child, spaced", app("const g = (x) => x;", "<Show when={false}>{/* @once */ g(\"@a\")}</Show>"), vec!["a D D"]),
        ("a note, then the marker (the first of the run counts)", app("const g = (x) => x;", "<Show when={false}>{/* note */ /*@static*/ g(\"@a\")}</Show>"), vec!["a D D"]),
        ("a note", app("const g = (x) => x;", "<Show when={false}>{/* note */ g(\"@a\")}</Show>"), vec!["a D D"]),
        ("a line comment", app("const g = (x) => x;", "<Show when={false}>{// static\n g(\"@a\")}</Show>"), vec!["a D D"]),
        ("a comment inside the call", app("const g = (x) => x;", "<Show when={false}>{g(/* note */ \"@a\")}</Show>"), vec!["a D D"]),
        ("a comment before the braces", app("const g = (x) => x;", "<Show when={false}>{/* note */}{g(\"@a\")}</Show>"), vec!["a D D"]),
        ("an @once-marked fallback", app("const g = (x) => x;", "<Show when={true} fallback={/*@once*/ g(\"@a\")}><i /></Show>"), vec!["a D D"]),
        // D2: a certain throw ends the path.
        ("null.x", helper("null.x; void \"@a\";"), vec!["a D D (every build - -)"]),
        ("null[k]", helper("(null)[0]; void \"@a\";"), vec!["a D D (every build - -)"]),
        ("undefined.x", helper("undefined.x; void \"@a\";"), vec!["a D D (every build - -)"]),
        ("void null.x", helper("void null.x; void \"@a\";"), vec!["a D D (every build - -)"]),
        ("typeof null.x", helper("typeof null.x; void \"@a\";"), vec!["a D D (every build - -)"]),
        ("null.x in an argument", helper("console.log(null.x, () => \"@a\"); void \"@b\";"), vec!["a D D (every build - -)", "b D D (every build - -)"]),
        ("twin null?.x", helper("null?.x; void \"@a\";"), vec!["a - -"]),
        ("twin typeof undeclared", helper("typeof undeclared; void \"@a\";"), vec!["a - -"]),
        ("twin undefined declared", helper("const undefined = { x: 1 }; undefined.x; void \"@a\";"), vec!["a - -"]),
        ("twin null.x in an arm", helper("const c = Math.random() > 2; c ? null.x : 0; void \"@a\";"), vec!["a - -"]),
        ("twin null.x in a callback", helper("const g = () => { null.x; }; void \"@a\";"), vec!["a - -"]),
        ("twin null.x in a class field", helper("class K { x = null.x; } void \"@a\";"), vec!["a - -"]),
        ("twin null.x in a for-in target", helper("for (null.x.y in {}) {} void \"@a\";"), vec!["a - -"]),
        ("twin null.x in a destructuring target", helper("[null.x.y] = [Math.random() < 2 ? \"@a\" : 0];"), vec!["a - -"]),
        ("twin null.x in a native element", "export function App() { return <div>{null.x}{\"@a\"}</div>; }".to_owned(), vec!["a - -"]),
        ("twin null.x caught", helper("try { null.x; } catch {} void \"@a\";"), vec!["a - -"]),
        ("null.x in try", helper("try { null.x; void \"@a\"; } catch {} void \"@b\";"), vec!["a D D (every build - -)", "b - -"]),
        // Not a TDZ read: Vite's default build (Rolldown) deletes it, and what follows runs.
        ("twin TDZ", helper("x; void \"@a\"; let x = 1;"), vec!["a - -"]),
        ("twin TDZ in a block", helper("{ typeof x; void \"@a\"; const x = 1; }"), vec!["a - -"]),
        ("twin a helper whose TDZ read throws", "function boom() { x(); const x = () => 1; }\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin a module whose TDZ read throws at load", "export function App() { void \"@a\"; return <p />; }\n{ y; let y; }".to_owned(), vec!["a - -"]),
        ("twin TDZ in a function called later", helper("const g = () => x; let x = 1; g(); void \"@a\";"), vec!["a - -"]),
        ("twin a parameter default naming the body's binding", "const x = 0;\nfunction f(a = (x, (() => { void \"@a\"; })())) { let x = 1; return a; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("delete null.x", helper("delete null.x; void \"@a\";"), vec!["a D D (every build - -)"]),
        ("twin TDZ in a namespace", "namespace N { x; void \"@a\"; export const x = 1; }\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("twin TDZ at the module's scope", "x; void \"@a\"; let x = 1;\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        // A member read of a binding in its temporal dead zone, written before the binding in
        // the code of the function whose scope holds it: every build keeps it (Vite's default
        // and esbuild's minifiers keep a property read; a top-level binding a bundler lowers
        // to `var` is `undefined` there, and its member read throws as well), and no optimizer
        // folds the binding's value into it (none, `null`, an object, an array, a function, a
        // class).
        ("TDZ member read", helper("x.y; void \"@a\"; let x = { y: 1 };"), vec!["a D D (every build - -)"]),
        ("TDZ computed member read", helper("x[\"y\"]; void \"@a\"; const x = { y: 1 };"), vec!["a D D (every build - -)"]),
        ("TDZ member read under typeof", helper("typeof x.y; void \"@a\"; const x = {};"), vec!["a D D (every build - -)"]),
        ("TDZ method call", helper("x.y(); void \"@a\"; const x = { y() {} };"), vec!["a D D (every build - -)"]),
        ("TDZ member read of a let with none", helper("x.y; void \"@a\"; let x;"), vec!["a D D (every build - -)"]),
        ("TDZ member read of null", helper("x.y; void \"@a\"; const x = null;"), vec!["a D D (every build - -)"]),
        ("TDZ member read in a block", helper("{ x.y; void \"@a\"; const x = {}; } void \"@b\";"), vec!["a D D (every build - -)", "b D D (every build - -)"]),
        ("TDZ member read in a labelled block", helper("l: { x.y; void \"@a\"; let x = {}; }"), vec!["a D D (every build - -)"]),
        ("TDZ member read in a switch case before the declaring case", helper("switch (1) { case 1: x.y; void \"@a\"; case 2: let x = {}; }"), vec!["a D D (every build - -)"]),
        // A binding declared in a loop: TypeScript's or Babel's ES5 output keeps one `var`
        // across the iterations, so the second one reads the first one's object.
        ("twin TDZ member read in a loop's body", helper("for (const i of [1, 2]) { x.y; void \"@a\"; let x = {}; }"), vec!["a - -"]),
        ("twin TDZ member read in a loop, skipped the first time", helper("for (const i of [0, 1]) { if (i) { x.y; void \"@a\"; } let x = {}; }"), vec!["a - -"]),
        ("twin TDZ member read in a while loop", helper("let i = 0; while (i < 2) { if (i++) { x.y; void \"@a\"; } let x = {}; }"), vec!["a - -"]),
        ("twin TDZ member read in a for loop's switch", helper("for (let i = 0; i < 2; i++) { switch (i) { case 1: x.y; void \"@a\"; } const x = {}; }"), vec!["a - -"]),
        ("TDZ member read in a loop of a binding declared after it", helper("for (const i of [1]) { x.y; void \"@a\"; } const x = {};"), vec!["a D D (every build - -)"]),
        ("TDZ member read at the module's scope", "x.y; void \"@a\"; let x = {};\nexport function App() { return <p />; }".to_owned(), vec!["a D D (every build - -)"]),
        // Twins: an initializer a minifier inlines (Vite's default build turns
        // `w.length; const w = "abc"` into nothing), a read after the declaration, in a nested
        // function (it throws only where called before the declaration), optional, of a
        // `var` or a function declaration (hoisted), caught, in a namespace (lowered to a
        // property its other blocks may set).
        ("twin TDZ member read of a primitive", helper("x.length; void \"@a\"; const x = \"abc\";"), vec!["a - -"]),
        ("twin TDZ member read of a number", helper("x.y; void \"@a\"; const x = 1;"), vec!["a - -"]),
        // SWC's minifier deletes a member read of an array, a function or an arrow, and
        // `delete` of a member of an object; terser's (default options) any member read of a
        // class declaration (held on their output, 2026-12-08).
        ("twin TDZ member read of an array", helper("x.length; void \"@a\"; const x = [1];"), vec!["a - -"]),
        ("twin TDZ member read of a function", helper("g.name; void \"@a\"; const g = () => 1;"), vec!["a - -"]),
        ("twin TDZ member read of a function expression", helper("g.name; void \"@a\"; const g = function () {};"), vec!["a - -"]),
        ("twin TDZ member read of a class", helper("K.name; void \"@a\"; class K {}"), vec!["a - -"]),
        ("twin TDZ member read of a class expression", helper("K.name; void \"@a\"; const K = class {};"), vec!["a - -"]),
        ("twin TDZ member read under delete", helper("delete x.y; void \"@a\"; const x = {};"), vec!["a - -"]),
        ("twin TDZ member read deep under delete", helper("delete x.y.z; void \"@a\"; const x = {};"), vec!["a - -"]),
        ("twin TDZ member read of an alias", helper("const w = {}; { x.y; void \"@a\"; const x = w; }"), vec!["a - -"]),
        ("twin member read after the declaration", helper("let x = { y: 1 }; x.y; void \"@a\";"), vec!["a - -"]),
        ("twin TDZ member read in a nested function", helper("const g = () => x.y; void \"@a\"; let x = {};"), vec!["a - -"]),
        ("twin TDZ member read in a nested function called before", helper("const g = () => x.y; g(); void \"@a\"; let x = {};"), vec!["a - -"]),
        ("twin TDZ optional member read", helper("x?.y; void \"@a\"; let x = {};"), vec!["a - -"]),
        ("twin member read of a var before it", helper("x.y; void \"@a\"; var x = {};"), vec!["a - -"]),
        ("twin member read of a function declaration before it", helper("g.y; void \"@a\"; function g() {}"), vec!["a - -"]),
        ("twin TDZ member read caught", helper("try { x.y; let x = {}; } catch {} void \"@a\";"), vec!["a - -"]),
        ("twin TDZ member read in an arm", helper("if (Math.random() > 2) { x.y; } void \"@a\"; let x = {};"), vec!["a - -"]),
        ("twin TDZ member read in a later case", helper("switch (Math.random()) { case 0: let x = {}; break; case 1: x.y; void \"@a\"; }"), vec!["a - -"]),
        ("twin TDZ member read in a class field", helper("class C { z = x.y; } void \"@a\"; const x = {};"), vec!["a - -"]),
        ("twin TDZ member read in a parameter default naming the body's binding", "const x = { y: 1 };\nfunction f(a = (x.y, (() => { void \"@a\"; })())) { let x = {}; return a; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin TDZ member read in an arrow's parameter default", "const x = { y: 1 };\nconst f = (a = x.y) => { void \"@a\"; let x = {}; return a; };\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin TDZ member read of a binding in an outer function", "function f() { const g = () => { x.y; void \"@a\"; }; const x = {}; g(); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("throwing helper", "const boom = () => { throw new Error(\"boom\"); };\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D"]),
        ("throwing helper declared after", "function f() { boom(); void \"@a\"; }\nfunction boom() { null.x; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D (every build - -)"]),
        ("throwing helper, an expression body", "const boom = () => null.x;\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D (every build - -)"]),
        ("twin helper that may return", "const boom = (c) => { if (c) return 1; throw new Error(\"boom\"); };\nfunction f() { boom(true); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin async helper", "const boom = async () => { throw new Error(\"boom\"); };\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin reassigned helper", "let boom = () => { throw new Error(\"boom\"); };\nboom = () => 0;\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin a helper holding a directive", "function boom() { \"use server\"; throw new Error(\"boom\"); }\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin two levels", "const boom = () => { throw new Error(\"boom\"); };\nconst wrap = () => { boom(); };\nfunction f() { wrap(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("throwing IIFE", helper("(() => { throw new Error(\"boom\"); })(); void \"@a\";"), vec!["a D D"]),
        // In a `console` call's arguments: a build dropping `console` deletes the call, arguments
        // and all (terser's `drop_console`, esbuild's and Oxc's `drop`; review of #390).
        ("throwing helper in a console call", "const boom = () => { throw new Error(\"boom\"); };\nfunction f() { console.log(boom()); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D (every build - -)"]),
        ("throwing IIFE in a console call", helper("console[\"warn\"]((() => { throw new Error(\"boom\"); })()); void \"@a\";"), vec!["a D D (every build - -)"]),
        ("throwing helper after a console call", "const boom = () => { throw new Error(\"boom\"); };\nfunction f() { console.log(1); boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D"]),
        ("twin throwing IIFE caught", helper("try { (() => { throw new Error(\"boom\"); })(); } catch {} void \"@a\";"), vec!["a - -"]),
        ("a call after the throw never runs", "const g = () => { void \"@a\"; };\nfunction f() { null.x; g(); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D (every build - -)"]),
        // A component tag that certainly throws (one defined in a function: solid-refresh may
        // register a top-level one, and its proxy runs it in a memo).
        ("throwing tag before a sibling", "export function App() { const Boom = () => { throw new Error(\"boom\"); };\nconst C = () => { void \"@a\"; return <i />; };\nreturn <div><Boom /><C /></div>; }".to_owned(), vec!["a D D"]),
        ("throwing tag in a component's children", "export function App() { const Boom = () => { throw new Error(\"boom\"); };\nconst C = () => { void \"@a\"; return <i />; };\nreturn <Show when={true}><Boom />x<C /></Show>; }".to_owned(), vec!["a D D"]),
        ("throwing tag as a statement", "export function App() { const Boom = () => { throw new Error(\"boom\"); }; const b = <Boom />; void \"@a\"; return b; }".to_owned(), vec!["a D D"]),
        ("twin throwing tag after", "export function App() { const Boom = () => { throw new Error(\"boom\"); };\nconst C = () => { void \"@a\"; return <i />; };\nreturn <div><C /><Boom /></div>; }".to_owned(), vec!["a - -"]),
        ("twin throwing tag in another parent", "export function App() { const Boom = () => { throw new Error(\"boom\"); };\nconst C = () => { void \"@a\"; return <i />; };\nreturn <div><p><Boom /></p><C /></div>; }".to_owned(), vec!["a - -"]),
        ("twin a top-level throwing tag (refresh)", "const Boom = () => { throw new Error(\"boom\"); };\nconst C = () => { void \"@a\"; return <i />; };\nexport function App() { return <div><Boom /><C /></div>; }".to_owned(), vec!["a - -"]),
        ("twin a top-level throwing component called (refresh)", "function Boom() { throw new Error(\"boom\"); }\nfunction f() { Boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("a top-level throwing helper, lower case", "function boom() { throw new Error(\"boom\"); }\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D"]),
        // A module that throws at load, where no bundler is attested: webpack under its defaults
        // hands a later import the exports of a module that threw (`load_cases` under Vite).
        ("twin module throws at load, no bundler attested", "export function App() { void \"@a\"; return <p />; }\nnull.x;".to_owned(), vec!["a - -"]),
        // D3: a local component that never reads a prop: what the render site puts behind its
        // getter never runs; what it passes as it is runs where the element is built.
        ("wrapper drops children", local("const W = (props) => <div />;", "<W><i>{\"@a\"}</i></W>"), vec!["a D D"]),
        ("twin wrapper reads children", local("const W = (props) => <div>{props.children}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("unread prop", local("const W = (props) => <div>{props.x}</div>;", "<W k={<i>{\"@a\"}</i>} x={1} />"), vec!["a D D"]),
        ("twin read prop", local("const W = (props) => <div>{props.k}</div>;", "<W k={<i>{\"@a\"}</i>} x={1} />"), vec!["a - -"]),
        ("unread prop read optionally elsewhere", local("const W = (props) => <div>{props?.x}</div>;", "<W k={<i>{\"@a\"}</i>} />"), vec!["a D D"]),
        ("twin a static child, passed as it is", local("const W = (props) => <div />;", "<W>{\"@a\"}</W>"), vec!["a - -"]),
        ("twin a static prop, passed as it is", local("const W = (props) => <div />;", "<W k={\"@a\"} />"), vec!["a - -"]),
        ("twin an assignment child, passed as it is", local("let v;\nconst W = (props) => <div />;", "<W>{v = \"@a\"}</W>"), vec!["a - -"]),
        ("two children, one static", local("const W = (props) => <div />;", "<W>{\"@a\"}<i /></W>"), vec!["a D D"]),
        ("a function child passed as it is, never called", local("const W = (props) => <div />;", "<W>{() => \"@a\"}</W>"), vec!["a D D"]),
        ("twin a function child called", local("const W = (props) => <div>{props.children()}</div>;", "<W>{() => \"@a\"}</W>"), vec!["a - -"]),
        ("a dynamic child, a call", local("const g = (x) => x;\nconst W = (props) => <div />;", "<W>{g(\"@a\")}</W>"), vec!["a D D"]),
        ("twin a dynamic child marked static", local("const g = (x) => x;\nconst W = (props) => <div />;", "<W>{/*@static*/ g(\"@a\")}</W>"), vec!["a - -"]),
        ("a dynamic child, a comment not the build's marker", local("const g = (x) => x;\nconst W = (props) => <div />;", "<W>{/*@once*/ g(\"@a\")}</W>"), vec!["a D D"]),
        ("a children attribute", local("const W = (props) => <div />;", "<W children={<i>{\"@a\"}</i>} />"), vec!["a D D"]),
        ("no parameter", local("function W() { return <div />; }", "<W><i>{\"@a\"}</i></W>"), vec!["a D D"]),
        ("twin no parameter, reading arguments", local("function W() { return <div>{arguments[0].children}</div>; }", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("an arrow with no parameter", local("const W = () => <div />;", "<W><i>{\"@a\"}</i></W>"), vec!["a D D"]),
        ("a pattern", local("const W = ({ x }) => <div>{x}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a D D"]),
        ("twin a pattern naming children", local("const W = ({ children }) => <div>{children}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a pattern with a rest", local("const W = ({ x, ...rest }) => <div>{rest.children}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a pattern with a computed key", local("const k = \"children\";\nconst W = ({ [k]: c }) => <div>{c}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("a read in an effect counts", local("const W = (props) => { solid.createEffect(() => props.children, () => {}); return <div />; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin children() helper", local("const W = (props) => { const c = solid.children(() => props.children); return <div>{c()}</div>; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin props spread", local("const W = (props) => <div {...props} />;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin props merged", local("const W = (props) => { const p = solid.merge({ x: 1 }, props); return <div>{p.x}</div>; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a method called on props", local("const W = (props) => <div>{props.render()}</div>;", "<W render={function () { return this.children; }}><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a computed key", local("const W = (props) => <div>{props[\"children\"]}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin destructured in the body", local("const W = (props) => { const { children } = props; return <div>{children}</div>; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin destructured in the body, another key", local("const W = (props) => { const { x } = props; return <div>{x}</div>; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a non-null assertion", local("const W = (props) => <div>{props!.children}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a member tag", local("const W = (props) => <props.children />;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin read in a nested function's default", local("const W = (props) => { const g = (c = props.children) => c; return <div>{g()}</div>; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a call through the method", local("const W = (props) => <div>{[].forEach.call([1], () => props.children)}</div>;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin an alias", local("const W = (props) => { const p = props; return <div>{p.children}</div>; };", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a spread at the site", local("const W = (props) => <div />;", "<W {...{ x: 1 }}><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a ref, applied where built", local("const W = (props) => <div />;", "<W ref={(el) => \"@a\"} />"), vec!["a - -"]),
        ("rendered at two sites, none reads", local("const W = (props) => <div />;", "<W><i>{\"@a\"}</i></W><W><b>{\"@b\"}</b></W>"), vec!["a D D", "b D D"]),
        ("twin rendered at two sites, it reads", local("const W = (props) => <div>{props.children}</div>;", "<W><i>{\"@a\"}</i></W><W><b>{\"@b\"}</b></W>"), vec!["a - -", "b - -"]),
        ("escaping: each site has its own props", local("export const W = (props) => <div />;", "<W><i>{\"@a\"}</i></W>"), vec!["a D D"]),
        // Rendered only through an alias, its parameter is not `Tracked::Props`: not read.
        ("twin through an alias of the binding", local("const W = (props) => <div />;\nconst V = W;", "<V><i>{\"@a\"}</i></V>"), vec!["a - -"]),
        ("an alias, the parameter rendered by its own tag too", local("const W = (props) => <div />;\nconst V = W;", "<W /><V><i>{\"@a\"}</i></V>"), vec!["a D D"]),
        ("an alias, no parameter", local("const W = () => <div />;\nconst V = W;", "<V><i>{\"@a\"}</i></V>"), vec!["a D D"]),
        ("twin a reassigned binding", local("let W = (props) => <div />;\nW = (props) => props.children;", "<W><i>{\"@a\"}</i></W>"), vec!["a - -"]),
        ("twin a parameter's component", "export function App(props) { const W = props.as; return <div><W><i>{\"@a\"}</i></W></div>; }".to_owned(), vec!["a - -"]),
        ("what only the dead getter runs", local("const g = () => { void \"@a\"; return 1; };\nconst W = (props) => <div />;", "<W><b>{g()}</b></W>"), vec!["a D D"]),
        // D4: an empty array literal's method never calls its function argument.
        ("[].forEach", helper("[].forEach(() => { void \"@a\"; });"), vec!["a D D"]),
        ("[].map", helper("[].map(function () { void \"@a\"; });"), vec!["a D D"]),
        ("[].filter", helper("[].filter((x) => \"@a\");"), vec!["a D D"]),
        ("[].some", helper("[].some((x) => \"@a\");"), vec!["a D D"]),
        ("[].every", helper("[].every((x) => \"@a\");"), vec!["a D D"]),
        ("[].find", helper("[].find((x) => \"@a\");"), vec!["a D D"]),
        ("[].findIndex", helper("[].findIndex((x) => \"@a\");"), vec!["a D D"]),
        ("[].findLast", helper("[].findLast((x) => \"@a\");"), vec!["a D D"]),
        ("[].findLastIndex", helper("[].findLastIndex((x) => \"@a\");"), vec!["a D D"]),
        ("[].flatMap", helper("[].flatMap((x) => \"@a\");"), vec!["a D D"]),
        ("[].sort", helper("[].sort((x, y) => \"@a\");"), vec!["a D D"]),
        ("[].toSorted", helper("[].toSorted((x, y) => \"@a\");"), vec!["a D D"]),
        ("[].reduce with an initial value", helper("[].reduce((x, y) => \"@a\", 0);"), vec!["a D D"]),
        ("[].reduceRight with an initial value", helper("[].reduceRight((x, y) => \"@a\", 0);"), vec!["a D D"]),
        ("twin [].reduce without one (it throws)", helper("[].reduce((x, y) => \"@a\");"), vec!["a - -"]),
        ("twin a non-empty array", helper("[1].forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin a holey array", helper("[,].forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin another method", helper("[].push(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin a binding holding an empty array", helper("const xs = [];\nxs.forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin Array.prototype written", format!("Array.prototype.forEach = function (f) {{ f(); }};\n{}", helper("[].forEach(() => { void \"@a\"; });")), vec!["a - -"]),
        ("the callback's argument runs, the callback not", helper("[].forEach(() => { void \"@a\"; }, \"@b\");"), vec!["a D D", "b - -"]),
        ("a helper only the callback calls", "const g = () => { void \"@a\"; };\nfunction f() { [].forEach(() => g()); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D"]),
        ("twin [].forEach.call on another array", helper("[].forEach.call([1], () => { void \"@a\"; });"), vec!["a - -"]),
        ("twin a computed method", helper("[][\"forEach\"](() => { void \"@a\"; });"), vec!["a - -"]),
        ("([] as number[]).map", helper("([] as number[]).map((x) => \"@a\");"), vec!["a D D"]),
        // M10, S8: a `let` function value overwritten before any read never runs.
        ("let overwritten before the call", helper("let g = () => { void \"@a\"; };\ng = () => {};\ng();"), vec!["a D D"]),
        ("twin let not overwritten", helper("let g = () => { void \"@a\"; };\ng();"), vec!["a - -"]),
        ("twin let called before the overwrite", helper("let g = () => { void \"@a\"; };\ng();\ng = () => {};"), vec!["a - -"]),
        ("twin let read by the overwrite", helper("let g = () => { void \"@a\"; };\ng = [g][0];\ng();"), vec!["a - -"]),
        ("twin let read by a hoisted declaration", helper("let g = () => { void \"@a\"; };\ng = h();\nfunction h() { return g; }\ng();"), vec!["a - -"]),
        ("twin let read by a closure written before", helper("const k = () => g;\nlet g = () => { void \"@a\"; };\ng = k();\ng();"), vec!["a - -"]),
        ("twin let overwritten with a compound operator", helper("let g: any = () => { void \"@a\"; };\ng ||= () => {};\ng();"), vec!["a - -"]),
        ("a component binding replaced before its render", "export function App() { let C = (props: any) => { void \"@a\"; return <p />; };\nC = () => <p />;\nreturn <C label=\"x\" />; }".to_owned(), vec!["a D D"]),
        ("twin a component binding rendered before its replacement", "export function App() { let C = (props: any) => { void \"@a\"; return <p />; };\nconst el = <C label=\"x\" />;\nC = () => <p />;\nreturn el; }".to_owned(), vec!["a - -"]),
        ("twin let at the top level named like a component", "let G = () => { void \"@a\"; };\nG = () => {};\nG();\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("let at the top level", "let g = () => { void \"@a\"; };\ng = () => {};\ng();\nexport function App() { return <p />; }".to_owned(), vec!["a D D"]),
        ("twin let exported", "export let g = () => { void \"@a\"; };\ng = () => {};\ng();\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("twin let exported by a specifier", "let g = () => { void \"@a\"; };\ng = () => {};\nexport { g };\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("let overwritten, recursion in its own body", helper("let g = () => { void \"@a\"; g(); };\ng = () => {};\ng();"), vec!["a D D"]),
        ("let overwritten in a loop's body", helper("for (const x of [1]) { let g = () => { void \"@a\"; };\ng = () => {};\ng(); }"), vec!["a D D"]),
        ("twin let overwritten in a switch case", helper("switch (1) { case 1: let g = () => { void \"@a\"; };\ng = () => {};\ng(); }"), vec!["a - -"]),
        ("what only the overwritten value calls", "const k = () => { void \"@a\"; };\nfunction f() { let g = () => k(); g = () => {}; g(); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a D D"]),
        // A named function expression that saves itself hands itself out: never dead.
        ("twin a named function expression saving itself", "let save: any;\nfunction f() { let g = function h() { save = h; void \"@a\"; };\ng = () => {};\ng(); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin a named function expression saving itself, never called", "let save: any;\nconst g = function h() { save = h; void \"@a\"; };\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("a named function expression, its name unused", helper("let g = function h() { void \"@a\"; };\ng = () => {};\ng();"), vec!["a D D"]),
        // M10, S9: an own method replaced by a function that ignores its parameters.
        ("own forEach replaced", helper("const xs = [0];\nxs.forEach = () => {};\nxs.forEach(() => { void \"@a\"; });"), vec!["a D D"]),
        ("twin own forEach not replaced", helper("const xs = [0];\nxs.forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin the replacement reads its parameter", helper("const xs = [0];\nxs.forEach = (cb: any) => cb();\nxs.forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin the replacement a function (arguments)", helper("const xs = [0];\nxs.forEach = function () { arguments[0](); } as any;\nxs.forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin the replacement's default", helper("const xs = [0];\nxs.forEach = (cb: any = 0) => {};\nxs.forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin the replaced method deleted", helper("const xs: any = [0];\nxs.forEach = () => {};\ndelete xs.forEach;\nxs.forEach(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin another method called", helper("const xs = [0];\nxs.forEach = () => {};\nxs.map(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin a name Array.prototype lacks", helper("const xs: any = [0];\nxs.each = () => {};\nxs.each(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin a prototype redefined in the module", format!("Object.defineProperty(Array.prototype, \"forEach\", {{ set() {{}} }});\n{}", helper("const xs = [0];\nxs.forEach = () => {};\nxs.forEach(() => { void \"@a\"; });")), vec!["a - -"]),
        ("twin a frozen prototype", format!("Object.freeze(Array.prototype);\n{}", helper("const xs = [0];\nxs.forEach = () => {};\nxs.forEach(() => { void \"@a\"; });")), vec!["a - -"]),
        ("twin the array exported", "export const xs = [0];\nxs.forEach = () => {};\nxs.forEach(() => { void \"@a\"; });\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("own call replaced", helper("const g = () => { void \"@a\"; };\ng.call = (() => {}) as any;\ng.call(null);"), vec!["a D D"]),
        ("twin own call not replaced", helper("const g = () => { void \"@a\"; };\ng.call(null);"), vec!["a - -"]),
        ("twin own call replaced, the function called too", helper("const g = () => { void \"@a\"; };\ng.call = (() => {}) as any;\ng.call(null);\ng();"), vec!["a - -"]),
        ("twin own call replaced, constructed", helper("const g: any = function () { void \"@a\"; };\ng.call = (() => {}) as any;\nnew g.call();"), vec!["a - -"]),
        ("an object's own method replaced", helper("const o = { m(a: any) { void \"@a\"; } };\no.m = () => {};\no.m(() => { void \"@b\"; });"), vec!["a D D", "b D D"]),
        ("twin a callback saving itself", "let save: any;\nfunction f() { const xs = [0];\nxs.forEach = () => {};\nxs.forEach(function h() { save = h; void \"@a\"; }); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin an object's method saving itself", "let save: any;\nfunction f() { const o = { m: function h() { save = h; void \"@a\"; } };\no.m = () => {};\no.m(); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin a top-level function named like a component, call replaced", "const G = () => { void \"@a\"; };\nG.call = (() => {}) as any;\nG.call(null);\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("a top-level function, call replaced", "const g = () => { void \"@a\"; };\ng.call = (() => {}) as any;\ng.call(null);\nexport function App() { return <p />; }".to_owned(), vec!["a D D"]),
        ("twin a name the object lacks", helper("const o: any = { n() {} };\no.m = () => {};\no.m(() => { void \"@a\"; });"), vec!["a - -"]),
        ("a call of the replaced method in an export", "const xs = [0];\nxs.forEach = () => {};\nexport const y = xs.forEach(() => { void \"@a\"; });\nexport function App() { return <p />; }".to_owned(), vec!["a D D"]),
        ("twin an object's other method called", helper("const o: any = { m(a: any) { a(); } };\no.n = () => {};\no.m(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin an object with a spread", helper("const o: any = { ...{}, m(a: any) { void \"@a\"; } };\no.m = () => {};\no.m(1);"), vec!["a - -"]),
        ("twin an object's accessor", helper("const o: any = { m(a: any) { void \"@a\"; }, set m(v: any) {} };\no.m = () => {};\no.m(1);"), vec!["a - -"]),
        ("twin an object's computed key", helper("const k = \"m\";\nconst o: any = { [k]: (a: any) => a(), m() {} };\no.m = () => {};\no.m(() => { void \"@a\"; });"), vec!["a - -"]),
        ("twin an object's prototype key", helper("const o: any = { __proto__: null, m(a: any) { void \"@a\"; } };\no.m = () => {};\no.m(1);"), vec!["a - -"]),
        ("twin the object let", helper("let o: any = { m(a: any) { void \"@a\"; } };\no.m = () => {};\no.m(1);"), vec!["a - -"]),
        // M10, S3: a generator whose call result is dropped never runs its body.
        ("generator called, its result dropped", helper("function* g() { void \"@a\"; }\ng();"), vec!["a D D"]),
        ("async generator called, its result dropped", helper("async function* g() { void \"@a\"; }\ng();"), vec!["a D D"]),
        ("generator expression called, its result dropped", helper("const g = function* () { void \"@a\"; };\ng?.();"), vec!["a D D"]),
        ("twin generator spread", helper("function* g() { void \"@a\"; }\n[...g()];"), vec!["a - -"]),
        ("twin generator iterated", helper("function* g() { void \"@a\"; }\nfor (const x of g()) {}"), vec!["a - -"]),
        ("twin generator assigned", helper("function* g() { void \"@a\"; }\nconst it = g();\nit.next();"), vec!["a - -"]),
        ("twin generator returned", "function* g() { void \"@a\"; }\nfunction f() { return g(); }\nexport function App() { f(); return <p />; }".to_owned(), vec!["a - -"]),
        ("twin generator passed", helper("function* g() { void \"@a\"; }\nconsole.log(g());"), vec!["a - -"]),
        ("twin generator delegated", helper("function* g() { void \"@a\"; }\nfunction* h() { yield* g(); }\n[...h()];"), vec!["a - -"]),
        ("twin generator member", helper("function* g() { void \"@a\"; }\ng().next();"), vec!["a - -"]),
        ("twin generator void", helper("function* g() { void \"@a\"; }\nvoid g();"), vec!["a - -"]),
        ("twin generator exported", "export function* g() { void \"@a\"; }\ng();\nexport function App() { return <p />; }".to_owned(), vec!["a - -"]),
        ("twin generator with a default, its default runs", helper("function* g(x = \"@b\") { void \"@a\"; }\ng();"), vec!["b - -", "a - -"]),
        ("twin generator with a pattern", helper("function* g({ x }: any) { void \"@a\"; }\ng({});"), vec!["a - -"]),
        ("generator never called", helper("function* g() { void \"@a\"; }"), vec!["a D D (reach D D)"]),
        ("async function never called", helper("async function g() { void \"@a\"; await 0; void \"@b\"; }"), vec!["a D D (reach D D)", "b D D (reach D D)"]),
        ("twin async function called, its result dropped", helper("async function g() { void \"@a\"; await 0; void \"@b\"; }\ng();"), vec!["a - -", "b - -"]),
        ("async function called only on a dead path", helper("async function g() { void \"@a\"; }\nif (false) g();"), vec!["a D D"]),
    ]
}

/// D2's module load, each case under a host that attests Vite (`support::vite_render`): a
/// module whose body never completes has its exports dead only where it is in no import cycle.
fn load_cases() -> Vec<(&'static str, String, Vec<&'static str>)> {
    vec![
        ("module throws at load", "export function App() { void \"@a\"; return <p />; }\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        ("module throws at load on the server", "export function App() { void \"@a\"; return <p />; }\nif (isServer) throw new Error(\"client only\");".to_owned(), vec!["a - D"]),
        ("twin module that loads", "export function App() { void \"@a\"; return <p />; }\nnull?.x;".to_owned(), vec!["a - -"]),
        ("twin export called before the throw", "export function App() { void \"@a\"; return <p />; }\nApp();\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin export passed before the throw", "export function App() { void \"@a\"; return <p />; }\nsetTimeout(App);\nnull.x;".to_owned(), vec!["a - -"]),
        // ... in no import cycle (it imports only Solid's packages here), whatever the export's
        // form: nothing reads a binding of a module whose body never completes.
        ("module throws at load: export default function", "export default function () { void \"@a\"; return <p />; }\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        ("module throws at load: export const arrow", "export const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        ("module throws at load: export { f }", "function f() { void \"@a\"; }\nexport { f };\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        ("module throws at load: what only an export calls", "function g() { void \"@a\"; }\nexport function App() { g(); return <p />; }\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        ("module throws at load: a type-only import", "import type { T } from './b';\nexport type { U } from './b';\nexport function App() { void \"@a\"; return <p />; }\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        ("module throws at load: a dynamic import", "export function App() { void \"@a\"; return <p />; }\nimport('./b');\nnull.x;".to_owned(), vec!["a D D (every build - -)"]),
        // Twins: a module that may be in an import cycle. Another module of the cycle evaluates
        // first: it may call a hoisted function before the body throws, or defer a call past a
        // declaration the body evaluates (`solid_equiv`'s `dead_cycle_runs_an_export`).
        ("twin a cycle: export function", "import './b';\nexport function App() { void \"@a\"; return <p />; }\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle: export default function", "import { b } from './b';\nexport default function () { void \"@a\"; return <p />; }\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle: export const arrow", "import * as b from './b';\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle: export { f }", "import b from './b';\nfunction f() { void \"@a\"; }\nexport { f };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle: what only an export calls", "import './b';\nfunction g() { void \"@a\"; }\nexport function App() { g(); return <p />; }\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle: a hoisted export written after the throw", "import './b';\nnull.x;\nexport function App() { void \"@a\"; return <p />; }".to_owned(), vec!["a - -"]),
        ("twin a cycle by a re-export", "export * from './b';\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle by a named re-export", "export { y } from './b';\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle by import = require", "import b = require('./b');\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle by a type-specifier import (kept as a side effect)", "import { type T } from './b';\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle by an eager glob", "import.meta.glob('./*.tsx', { eager: true });\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle by a require call (webpack)", "const b = require('./b');\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a cycle by a webpack context", "import.meta.webpackContext('./', { mode: 'sync' });\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        ("twin a stylesheet, no bundler known", "import './a.css';\nexport const C = () => { void \"@a\"; return <p />; };\nnull.x;".to_owned(), vec!["a - -"]),
        // A cycle reads only what the body creates: a function written after the throw is never
        // created, the binding left uninitialized (calling it throws a `ReferenceError`).
        // M10 widens no certain throw (D2, so ruling L's blockers stay its own): a value
        // overwritten, a replaced method or a dropped generator call is never a throwing step.
        ("twin a throwing value overwritten before the call (loads)", "export function App() { void \"@a\"; return <p />; }\nlet t = () => { throw 0; };\nt = () => {};\nt();".to_owned(), vec!["a - -"]),
        ("twin a throwing overwrite, not a certain throw (D2 unchanged)", "export function App() { void \"@a\"; return <p />; }\nlet t = () => {};\nt = () => { throw 0; };\nt();".to_owned(), vec!["a - -"]),
        ("twin a throwing generator, its result dropped (loads)", "export function App() { void \"@a\"; return <p />; }\nfunction* t() { throw 0; }\nt();".to_owned(), vec!["a - -"]),
        ("a cycle: an export const arrow after the throw", "import './b';\nnull.x;\nexport const C = () => { void \"@a\"; return <p />; };".to_owned(), vec!["a D D (every build - -)"]),
    ]
}

/// The static marker unattested (W4): any comment right before a value may be the build's
/// marker, a free string, so the value is taken as passed as it is. Each case: the answers
/// unattested, then attested (`@static`, the analysis's own), where only the marker counts.
fn marker_cases() -> Vec<(&'static str, String, &'static str, &'static str)> {
    let g = "const g = (x) => x;";
    vec![
        (
            "marked child",
            app(g, "<Show when={false}>{/*@once*/ g(\"@a\")}</Show>"),
            "a - -",
            "a D D",
        ),
        (
            "marked child, spaced",
            app(g, "<Show when={false}>{/* @once */ g(\"@a\")}</Show>"),
            "a - -",
            "a D D",
        ),
        (
            "marked child, then a note",
            app(
                g,
                "<Show when={false}>{/*@once*/ /* note */ g(\"@a\")}</Show>",
            ),
            "a - -",
            "a D D",
        ),
        (
            "marked child, after a note",
            app(
                g,
                "<Show when={false}>{/* note */ /*@once*/ g(\"@a\")}</Show>",
            ),
            "a - -",
            "a D D",
        ),
        (
            "a note, which may be the compiler's marker",
            app(g, "<Show when={false}>{/* note */ g(\"@a\")}</Show>"),
            "a - -",
            "a D D",
        ),
        (
            "a line comment",
            app(g, "<Show when={false}>{// static\n g(\"@a\")}</Show>"),
            "a - -",
            "a D D",
        ),
        (
            "the analysis's own marker",
            app(g, "<Show when={false}>{/*@static*/ g(\"@a\")}</Show>"),
            "a - -",
            "a - -",
        ),
        (
            "a comment inside the call",
            app(g, "<Show when={false}>{g(/* note */ \"@a\")}</Show>"),
            "a D D",
            "a D D",
        ),
        (
            "a comment before the braces",
            app(g, "<Show when={false}>{/* note */}{g(\"@a\")}</Show>"),
            "a D D",
            "a D D",
        ),
        (
            "marked fallback",
            app(
                g,
                "<Show when={true} fallback={/*@once*/ g(\"@a\")}><i /></Show>",
            ),
            "a - -",
            "a D D",
        ),
        // A local component's unread prop (D3), under the same getter condition.
        (
            "an unread prop, a note before it",
            format!(
                "{g}\n{}",
                local(
                    "const Row = (props) => <i>{props.a}</i>;",
                    "<Row a={1} b={/* note */ g(\"@a\")} />"
                )
            ),
            "a - -",
            "a D D",
        ),
        (
            "an unread prop, the marker before it",
            format!(
                "{g}\n{}",
                local(
                    "const Row = (props) => <i>{props.a}</i>;",
                    "<Row a={1} b={/*@static*/ g(\"@a\")} />"
                )
            ),
            "a - -",
            "a - -",
        ),
    ]
}

#[test]
fn dead_answers_by_marker_attestation() {
    let mut failures = Vec::new();
    for (name, body, unattested, attested) in marker_cases() {
        for (marker, expected) in [(false, unattested), (true, attested)] {
            let found = answers_attested(&body, &RenderConfig::UNKNOWN, false, marker);
            if found != [expected] {
                failures.push(format!(
                    "{name} (marker attested: {marker}): found {found:?}, expected {expected}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// D2's premise withdrawn (W5, M13): where the host says the production build may delete an
/// unused property read (`RenderConfig::property_reads_kept` known `false`), a read of `null` or
/// `undefined` is no certain throw; known `true` or unknown, the premise stands for silencing.
/// The reading proving consumers take (#390) keeps a read of `null` only where it is known
/// `true`, and a member read in a temporal dead zone nowhere.
#[test]
fn dead_null_reads_follow_the_optimizer() {
    let bodies = [
        helper("null.x; void \"@a\";"),
        helper("(null)[0]; void \"@a\";"),
        helper("undefined.x; void \"@a\";"),
        helper("void null.x; void \"@a\";"),
        helper("typeof null.x; void \"@a\";"),
        "export function App() { void \"@a\"; return <p />; }\nnull.x;".to_owned(),
        // A member read in a temporal dead zone rests on the same premise.
        helper("x.y; void \"@a\"; let x = {};"),
        helper("x.y; void \"@a\"; const x = null;"),
    ];
    let mut failures = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        let tdz = index >= 6;
        // The reading proving consumers take (`CheckCx::dead_in_every_build`): a read of `null`
        // only where the host attests the build keeps it, a temporal dead zone never.
        for (kept, want) in [
            (Known::Unknown, "a D D (every build - -)"),
            (
                Known::Known(true),
                if tdz {
                    "a D D (every build - -)"
                } else {
                    "a D D"
                },
            ),
            (Known::Known(false), "a - -"),
        ] {
            let render = RenderConfig {
                property_reads_kept: kept.clone(),
                ..support::vite_render()
            };
            let found = answers_under(body, &render);
            let want = vec![want];
            if found != want {
                failures.push(format!(
                    "{body} under {kept:?}: found {found:?}, expected {want:?}"
                ));
            }
        }
    }
    // Every other certain throw stays: a function that never returns, an explicit `throw`.
    let render = RenderConfig {
        property_reads_kept: Known::Known(false),
        ..RenderConfig::UNKNOWN
    };
    for body in [
        helper("throw 0; void \"@a\";"),
        "function boom() { throw 0; }\nfunction f() { boom(); void \"@a\"; }\nexport function App() { f(); return <p />; }".to_owned(),
    ] {
        let found = answers_under(&body, &render);
        if found.len() != 1 || !found[0].starts_with("a D D") {
            failures.push(format!("{body}: found {found:?}, expected a D D"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn dead_answers() {
    let mut failures = Vec::new();
    let vite = support::vite_render();
    let cases = cases()
        .into_iter()
        .map(|case| (case, &RenderConfig::UNKNOWN));
    for ((name, body, expected), render) in
        cases.chain(load_cases().into_iter().map(|case| (case, &vite)))
    {
        let found = answers_under(&body, render);
        if found != expected {
            failures.push(format!("{name}: found {found:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Under the host's pass (`Called::find_every`'s views of a module with server functions): the
/// client never runs an extracted function's body (its reference fetches), nor what only that body
/// calls; on the server an extracted function runs whenever a reference from either build is
/// called, so nothing it calls is ruled out there, even where the mode facts rule out its
/// creation in the server build. `CheckCx::reach` reads the pass too (`Modes::find_extracted`):
/// `Never` in an extracted body in the client build, and in the server build only where neither
/// build creates the function (the mode facts; it reads no call graph there).
#[test]
fn dead_in_server_function_modules() {
    let app = "export function App() { return <p />; }";
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "a server function in an uncalled arrow",
            format!("const never = () => {{ function get() {{ \"use server\"; return 1; }} void \"@a\"; }};\n{app}"),
            vec!["a D D"],
        ),
        (
            "the body of a server function",
            format!("export async function load() {{ \"use server\"; void \"@a\"; }}\n{app}"),
            vec!["a D - (reach D -)"],
        ),
        (
            "a helper only a server function calls",
            format!("function helper() {{ void \"@a\"; }}\nexport async function load() {{ \"use server\"; helper(); }}\n{app}"),
            vec!["a D -"],
        ),
        (
            "twin a helper the component calls too",
            "function helper() { void \"@a\"; }\nexport async function load() { \"use server\"; helper(); }\nexport function App() { helper(); return <p />; }".to_owned(),
            vec!["a - -"],
        ),
        (
            "a helper only a client-created server function calls",
            "function helper() { void \"@a\"; }\nexport function App() { if (!isServer) { const f = async () => { \"use server\"; helper(); }; f(); } return <p />; }".to_owned(),
            vec!["a D -"],
        ),
        (
            "a server function in a helper only server code calls",
            format!("function helper() {{ function inner() {{ \"use server\"; return 1; }} void \"@a\"; return inner(); }}\nexport async function load() {{ \"use server\"; return helper(); }}\n{app}"),
            vec!["a D -"],
        ),
        (
            "a server function never created, nothing it calls ruled out on the server",
            format!("function helper() {{ void \"@a\"; }}\nconst never = () => {{ const f = async () => {{ \"use server\"; helper(); }}; }};\n{app}"),
            vec!["a D -"],
        ),
        // The body of a server function the client alone creates: the server runs it on the
        // client's fetch, whatever condition the creation sits under (review of #265/#266).
        // `CheckCx::reach` agrees (the server runs the body on the client's fetch): not `Never` on the server, `Never` on the client.
        (
            "a body created under !isServer",
            "export function App() { if (!isServer) { const f = async () => { \"use server\"; void \"@a\"; }; f(); } return <p />; }".to_owned(),
            vec!["a D - (reach D -)"],
        ),
        (
            "a nested function's body in a body created under !isServer",
            "export function App() { if (!isServer) { const f = async () => { \"use server\"; const g = async () => { void \"@b\"; }; await g(); void \"@a\"; }; f(); } return <p />; }".to_owned(),
            vec!["b D - (reach D -)", "a D - (reach D -)"],
        ),
        (
            "the body's own isServer guard in a body created under !isServer",
            "export function App() { if (!isServer) { const f = async () => { \"use server\"; if (!isServer) { void \"@a\"; } void \"@b\"; }; f(); } return <p />; }".to_owned(),
            // `CheckCx::reach` reads the body's own condition on the server; the dead fact
            // does not (its server answer in the body is not the mode facts').
            vec!["a D - (reach D D)", "b D - (reach D -)"],
        ),
        (
            "twin a body created under isServer",
            "export function App() { if (isServer) { const f = async () => { \"use server\"; void \"@a\"; }; f(); } return <p />; }".to_owned(),
            vec!["a D - (reach D -)"],
        ),
        (
            "twin a body created in neither build",
            "export function App() { if (false) { const f = async () => { \"use server\"; void \"@a\"; }; f(); } return <p />; }".to_owned(),
            vec!["a D D (reach D D)"],
        ),
        (
            "twin a body created only in a function nothing calls",
            format!("const never = () => {{ if (!isServer) {{ const f = async () => {{ \"use server\"; void \"@a\"; }}; f(); }} }};\n{app}"),
            // `CheckCx::reach` reads no call graph in such a module: the server answer is the
            // mode facts' (the client creates it wherever its holder runs).
            vec!["a D D (reach D -)"],
        ),
        (
            "twin a module-level directive (not read)",
            "\"use server\";\nconst never = () => { void \"@a\"; };\nexport async function load() { return 1; }".to_owned(),
            vec!["a - -"],
        ),
        (
            "twin \"use client\" written (not read)",
            format!("const never = () => {{ function get() {{ \"use server\"; return 1; }} void \"@a\"; }};\nconst c = \"use client\";\n{app}"),
            vec!["a - -"],
        ),
    ];
    let mut failures = Vec::new();
    for (name, body, expected) in cases {
        let found = answers_with_pass(&body);
        if found != expected {
            failures.push(format!("{name}: found {found:?}, expected {expected:?}"));
        }
    }
    // Without the host's directive the module is not read.
    let unknown = format!(
        "const never = () => {{ function get() {{ \"use server\"; return 1; }} void \"@a\"; }};\n{app}"
    );
    if answers(&unknown) != ["a - -"] {
        failures.push(format!("unknown directive: {:?}", answers(&unknown)));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Compares, at every offset of the module, `CheckCx::reach` with the mode facts
/// (`CheckCx::modes`) outside the bodies of the functions the host's pass extracts; reports each
/// offset where they differ.
struct Outside;

impl Check for Outside {
    fn rule(&self) -> &'static str {
        "test/reach-outside"
    }
    fn description(&self) -> &'static str {
        "reach outside extracted bodies"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let extracted = cx.server_functions("use server").to_vec();
        let calls = cx.calls();
        let bodies: Vec<(u32, u32)> = calls
            .functions()
            .iter()
            .filter(|info| info.node.is_some_and(|node| extracted.contains(&node)))
            .map(|info| (info.span.start, info.span.end))
            .collect();
        let source = cx.source();
        let mut found = Vec::new();
        for offset in 0..source.len() as u32 {
            if !source.is_char_boundary(offset as usize)
                || bodies.iter().any(|&(start, end)| {
                    offset < end && offset >= start && cx.modes().in_body(start, offset)
                })
            {
                continue;
            }
            let span = Span::new(offset, offset + 1);
            if cx.reach(span) != cx.modes().of(span) {
                found.push(offset);
            }
        }
        assert!(!extracted.is_empty() || bodies.is_empty());
        for offset in found {
            cx.report(Span::new(offset, offset + 1), "differs", Vec::new());
        }
    }
}

/// Outside the extracted bodies (their heads included), `CheckCx::reach` in a module the host's
/// pass extracts functions from answers what the mode facts do: a write in a body (a local of
/// its own, module state) entangles nothing the mode facts do not (review of fact C's
/// `CheckCx::reach`).
#[test]
fn reach_outside_server_function_bodies_is_the_mode_facts() {
    let shapes = [
        "export const App = (props) => (props.on ? <div draggable={true} /> : null);\nexport async function save() { \"use server\"; let n = 0; n++; return n; }",
        "let saved = 0;\nexport const App = (props) => (props.on ? <p /> : null);\nexport async function save() { \"use server\"; saved++; return saved; }",
        "export function App(props) { if (!isServer) { const f = async () => { \"use server\"; let n = 0; n++; if (props.x) n--; return n; }; f(); } if (props.on) { void 1; } return <p />; }",
        "let x = 0;\nif (!isServer) x = 1;\nexport const App = (props) => (props.on ? <p /> : null);\nexport async function save() { \"use server\"; var v = 1; delete globalThis.y; return v; }",
        "export function make() { return async () => { \"use server\"; let n = 0; n += 1; return n; }; }\nexport const App = (props) => (props.on && typeof document !== \"undefined\" ? <p /> : null);",
    ];
    let render = RenderConfig {
        server_directive: Known::Known(Some("use server".to_owned())),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    for body in shapes {
        let source = format!("{IMPORTS}{body}");
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let differs = solid_check::run(
            &module,
            &facts,
            None,
            &options,
            &[RuleSetting::new(&Outside, Severity::Warning)],
        );
        assert!(differs.is_empty(), "{source}: {differs:?}");
    }
}

/// D2's module load under the host (`CheckCx::sealed`): a module whose body never completes has
/// its exports dead only where the host attests Vite (whose loaders rethrow a module that
/// threw: webpack under its defaults hands a later import its exports) with Solid's own
/// renderer (under a custom one the compiler imports the project's renderer module into every
/// module with JSX), not for a test runner's module, and the module imports only Solid's
/// packages, proven. A stylesheet or an asset may be a script: Vite resolves `./theme.css` to
/// `./theme.css.ts` where no `theme.css` exists, and an alias may send `./logo.svg` to one
/// (review of round 2, run under Vite 8.4.1: the script imports the module back and calls `C`).
#[test]
fn unloaded_module_under_the_host() {
    let vite = support::vite_render();
    let bundled = RenderConfig {
        aliases: Known::Known(Vec::new()),
        ..vite.clone()
    };
    let aliased = RenderConfig {
        aliases: Known::Known(vec![Alias::Opaque]),
        ..vite.clone()
    };
    let logo_alias = RenderConfig {
        aliases: Known::Known(vec![Alias::Text {
            find: "./logo.svg".to_owned(),
            replacement: "/src/b.js".to_owned(),
        }]),
        ..vite.clone()
    };
    let mode = |generate| RenderConfig {
        generate: Known::Known(generate),
        ..vite.clone()
    };
    let (web, ssr, universal, dynamic) = (
        mode(OutputMode::Web),
        mode(OutputMode::Ssr),
        mode(OutputMode::Universal),
        mode(OutputMode::Dynamic(vec!["div".to_owned()])),
    );
    let unknown_mode = RenderConfig {
        generate: Known::Unknown,
        ..vite.clone()
    };
    let webpack = support::dom_render();
    let tail = "export const C = () => { void \"@a\"; return <p />; };\nnull.x;";
    let boxed = "export function C() { void \"@a\"; return <box />; }\nnull.x;";
    let cases: [(&str, &RenderConfig, bool, String, &str); 18] = [
        // A read of `null` ends the module's body: not in every build (the host does not
        // attest that its optimizer keeps it), so the proving reading stays live.
        (
            "Vite, the DOM",
            &vite,
            false,
            tail.to_owned(),
            "a D D (every build - -)",
        ),
        (
            "Vite, both builds",
            &web,
            false,
            tail.to_owned(),
            "a D D (every build - -)",
        ),
        (
            "Vite, the server",
            &ssr,
            false,
            tail.to_owned(),
            "a D D (every build - -)",
        ),
        (
            "twin a stylesheet, bundled",
            &bundled,
            false,
            format!("import './a.css';\n{tail}"),
            "a - -",
        ),
        (
            "twin a CSS module, bundled",
            &bundled,
            false,
            format!("import styles from './a.module.css';\n{tail}"),
            "a - -",
        ),
        (
            "twin an asset, bundled",
            &bundled,
            false,
            format!("import logo from './logo.svg';\n{tail}"),
            "a - -",
        ),
        (
            "twin an aliased asset, bundled",
            &logo_alias,
            false,
            format!("import logo from './logo.svg';\n{tail}"),
            "a - -",
        ),
        (
            "a type-only import of a stylesheet, bundled (erased)",
            &bundled,
            false,
            format!("import type {{ Theme }} from './theme.css';\n{tail}"),
            "a D D (every build - -)",
        ),
        (
            "twin a script, bundled",
            &bundled,
            false,
            format!("import './b';\n{tail}"),
            "a - -",
        ),
        (
            "twin a stylesheet, no bundler known",
            &vite,
            false,
            format!("import './a.css';\n{tail}"),
            "a - -",
        ),
        (
            "twin Solid aliased away",
            &aliased,
            false,
            tail.to_owned(),
            "a - -",
        ),
        // Blocker 2: no bundler attested (webpack keeps a module that threw).
        (
            "twin no bundler attested",
            &RenderConfig::UNKNOWN,
            false,
            tail.to_owned(),
            "a - -",
        ),
        (
            "twin a DOM compile, no Vite attested",
            &webpack,
            false,
            tail.to_owned(),
            "a - -",
        ),
        (
            "twin a test runner's module",
            &vite,
            true,
            tail.to_owned(),
            "a - -",
        ),
        // Blocker 1: the compiler's runtime import names a project's renderer.
        (
            "twin a universal renderer",
            &universal,
            false,
            boxed.to_owned(),
            "a - -",
        ),
        (
            "twin a dynamic renderer",
            &dynamic,
            false,
            boxed.to_owned(),
            "a - -",
        ),
        (
            "twin no output mode known",
            &unknown_mode,
            false,
            boxed.to_owned(),
            "a - -",
        ),
        (
            "twin a custom renderer, no host",
            &RenderConfig::UNKNOWN,
            false,
            boxed.to_owned(),
            "a - -",
        ),
    ];
    let mut failures = Vec::new();
    for (name, render, test_module, body, expected) in cases {
        let found = answers_hosted(&body, render, test_module);
        if found != [expected] {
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
        local("const W = (props) => <div />;", "<W><i>{\"@a\"}</i></W>"),
        helper("[].forEach(() => { void \"@a\"; });"),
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
    // The closed world (M10): n values overwritten, n methods replaced and n generators whose
    // result is dropped, in one body, each binding read twice after its replacement.
    let closed = |n: usize| {
        let shapes: String = (0..n)
            .map(|k| {
                let reads = format!("g{k}();").repeat(2);
                let calls = format!("o{k}.m(() => 0);").repeat(2);
                format!(
                    "let g{k} = () => {{ void \"@g{k}\"; }}; g{k} = () => {{}}; {reads}\nconst o{k} = {{ m() {{ void \"@o{k}\"; }} }}; o{k}.m = () => {{}}; {calls}\nfunction* y{k}() {{ void \"@y{k}\"; }} y{k}();\n"
                )
            })
            .collect();
        format!("function f() {{\n{shapes}}}\nexport function App() {{ f(); return <p />; }}")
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
        ("dead: n closed-world shapes", 32, &closed),
    ] {
        assert_linear(name, n, prepare, |source| {
            let found = answers(source);
            assert!(found.iter().all(|line| both_dead(line)), "{found:?}");
        });
    }
    assert_eq!(answers(&nested(256)), ["a - -"], "past the depth gate");
}

/// The cost of the slots a local component never reads (D3) and of an empty array's callbacks
/// (D4): one walk recording the parameters, one pass per component over its parameter's uses,
/// a lookup per attribute; F4 asked once.
#[test]
fn dead_slots_is_linear() {
    use support::scaling::assert_linear;
    // n components, none reading, each rendered once with a dynamic child.
    let components = |n: usize| {
        let components: String = (0..n)
            .map(|k| format!("const W{k} = (props) => <i>{{props.x}}</i>;\n"))
            .collect();
        let sites: String = (0..n)
            .map(|k| format!("<W{k}><b>{{\"@w{k}\"}}</b></W{k}>"))
            .collect();
        format!("{components}{}", app("", &sites))
    };
    // One component reading n keys, rendered at n sites, each with a read prop and an unread
    // one: the keys are found once, not per site.
    let wide = |n: usize| {
        let reads: String = (0..n).map(|k| format!("{{props.r{k}}}")).collect();
        let sites: String = (0..n)
            .map(|k| format!("<W r{k}={{1}} u{k}={{<b>{{\"@u{k}\"}}</b>}} />"))
            .collect();
        format!("const W = (props) => <i>{reads}</i>;\n{}", app("", &sites))
    };
    // n empty arrays' callbacks in one function.
    let arrays = |n: usize| {
        let calls: String = (0..n)
            .map(|k| format!("[].forEach(() => {{ void \"@f{k}\"; }});"))
            .collect();
        helper(&calls)
    };
    for (name, n, prepare) in [
        (
            "dead: n components that never read",
            32,
            &components as &dyn Fn(usize) -> String,
        ),
        ("dead: n sites of one component reading n keys", 32, &wide),
        ("dead: n empty arrays' callbacks", 32, &arrays),
    ] {
        assert_linear(name, n, prepare, |source| {
            let found = answers(source);
            assert!(found.iter().all(|line| both_dead(line)), "{found:?}");
        });
    }
}

/// The cost of certain throws (D2): two walks and the call graph, linear whatever the number of
/// throwing helpers, of siblings after a throwing tag, or of reads of `null`.
#[test]
fn dead_throws_is_linear() {
    use support::scaling::assert_linear;
    // n helpers that throw, each called by its own function, a marker after each call.
    let helpers = |n: usize| {
        let mut source = String::new();
        for k in 0..n {
            source.push_str(&format!(
                "const boom{k} = () => {{ null.x; }};\nfunction f{k}() {{ boom{k}(); void \"@h{k}\"; }}\n"
            ));
        }
        let calls: String = (0..n).map(|k| format!("f{k}();")).collect();
        format!("{source}export function App() {{ {calls} return <p />; }}")
    };
    // A tag that throws, then n component siblings, each holding a marker.
    let siblings = |n: usize| {
        let components: String = (0..n)
            .map(|k| format!("const C{k} = () => {{ void \"@c{k}\"; return <i />; }};\n"))
            .collect();
        let tags: String = (0..n).map(|k| format!("<C{k} />")).collect();
        format!(
            "export function App() {{ const Boom = () => {{ throw new Error(\"boom\"); }};\n{components}return <div><Boom />{tags}</div>; }}"
        )
    };
    // n reads of `null`, each followed by a marker, in one function.
    let reads = |n: usize| {
        let reads: String = (0..n)
            .map(|k| format!("null.x{k}; void \"@t{k}\";"))
            .collect();
        format!("function f() {{ {reads} }}\nexport function App() {{ f(); return <p />; }}")
    };
    for (name, n, prepare) in [
        (
            "dead: n throwing helpers",
            32,
            &helpers as &dyn Fn(usize) -> String,
        ),
        ("dead: n siblings after a throwing tag", 32, &siblings),
        ("dead: n reads of null", 32, &reads),
    ] {
        assert_linear(name, n, prepare, |source| {
            let found = answers(source);
            assert!(found.iter().all(|line| both_dead(line)), "{found:?}");
        });
    }
}
