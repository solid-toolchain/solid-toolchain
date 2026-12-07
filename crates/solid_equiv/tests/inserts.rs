//! Fact M6, piece P4 (`solid_semantic::executes`, `Chains::inserted`): in the client build, a
//! node inside an insert container of a native template runs once everything the template's
//! code runs before that insert completes, against Solid 2.0.4.
//!
//! Each probe renders `App` (an exported component: the lifetime premise) and asks
//! `CheckCx::executes` at each marker `S(key)` (`(__s_<key> = 1)`), in a component `C` the
//! insert renders or in the insert's own expression. Wherever the fact says `Proven` in the
//! client build, the marker must run in every client run: compiled by this compiler and by
//! `@solidjs/babel-plugin` 2.0.3 (`runner/babel.cjs`), each in the DOM build and the DOM
//! hydratable build run fresh, and this compiler's hydratable build hydrating the markup its SSR
//! hydratable build rendered (a real hydration), in production and in development. Every
//! probe declares the fact's answers and what ran (`R` every run, `-` none, `~` some), so a
//! guard taken out shows as a proven marker that did not run.
//!
//! The host attests the DOM output, and either the effect wrapper (`effectWrapper` on: the
//! template's dynamic attributes are computed after its inserts) or nothing about it, in which
//! case the probe is compiled with `effectWrapper: false` (each dynamic attribute is then set
//! where its element is bound, before the inserts after it).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::executes::Exec;
use solid_semantic::host::{Build, Host, Known, OutputMode, RenderConfig};

const HEADER: &str = "import { createSignal, onSettled } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\nfunction boom() { throw new Error(\"boom\"); }\nconst retFn = () => () => { throw new Error(\"f\"); };\nconst sp = { get title() { throw new Error(\"sp\"); } };\nconst o = { valueOf() { throw new Error(\"v\"); } };\nconst [cond, setCond] = createSignal(false);\nfunction Boom() { throw new Error(\"Boom\"); }\n";

/// After the compiled probe: render `App`, flush, log the markers once one more task has run.
const FOOTER: &str = "\nimport { createComponent as __cc, createRoot as __cr, flush as __fl } from \"solid-js\";\ntry { __cr(() => __cc(App, {})); __fl(); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`FOOTER`] for the SSR hydratable build: `App` rendered to a string.
const SSR_FOOTER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { m(\"html:\" + __rts(() => __cc(App, {}))); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`FOOTER`] for the hydration of [`SSR_FOOTER`]'s markup in `#root`.
const REHYDRATE_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { hydrate as __hy } from \"@solidjs/web\";\ntry { __hy(() => __cc(App, {}), document.getElementById(\"root\")); __fl(); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// What the host attests of the effect wrapper, and how the probe is compiled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wrapper {
    /// Attested on, compiled with it on (the default).
    On,
    /// Not attested; compiled with `effectWrapper: false`.
    Off,
    /// Attested on, compiled with `validate: false` (markup the HTML parser rebuilds compiles).
    Unvalidated,
}

/// (name, body after [`HEADER`] with `S(key)` markers, the wrapper, each key's
/// `key client server` answers (`P` proven, `U` not) and what ran in the client runs).
type Probe = (
    &'static str,
    &'static str,
    Wrapper,
    &'static [(&'static str, &'static str)],
);

/// `C`, which the insert renders: the marker `a` (added where the body renders it).
const C: &str = "function C() { S(a); return null; }\n";

const PROBES: &[Probe] = &[
    // ---- Proven: nothing the template runs before the insert may throw.
    (
        "the client half of `!isServer`",
        "export function App() { return <div>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a dynamic attribute before it is computed after the inserts",
        "export function App() { return <div title={null.x}>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a nested element's dynamic attribute before it",
        "export function App() { return <div><span id={null.x} />{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "the insert's own expression",
        "export function App() { return <div title={null.x}>{!isServer ? (S(b), null) : null}</div>; }",
        Wrapper::On,
        &[("b P U", "R")],
    ),
    (
        "literal and native-element inserts before it, an admitted handler",
        "export function App() { return <div onClick={() => null.x}>{\"t\"}{1}{<i />}{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a throwing part after the insert does not stop it",
        "export function App() { return <div>{!isServer ? <C /> : null}{null.x}<span title={null.x} /></div>; }",
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "`!isServer &&`",
        "export function App() { return <div>{!isServer && <C />}</div>; }",
        Wrapper::On,
        &[("a P U", "R")],
    ),
    // ---- Not proven: the design's live twins.
    (
        "an earlier insert throws",
        "export function App() { return <div>{null.x}{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "an earlier insert's value is a function the insert calls",
        "export function App() { return <div>{retFn()}{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "an eager handler on the root throws",
        "export function App() { return <div onClick={boom()}>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a static-marked attribute on the root is eager",
        "export function App() { return <div data-x={/*@static*/ boom()}>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a commented attribute: eager under some marker (here, not: a recall loss)",
        "export function App() { return <div data-x={/* note */ boom()}>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "a non-dynamic attribute is set where its element is bound",
        "export function App() { return <div data-a={-o}>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a spread on a preceding element",
        "export function App() { return <div><span {...sp} />{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a handler read in its temporal dead zone",
        "export function App() { const v = <div onClick={h}>{!isServer ? <C /> : null}</div>; const h = () => 0; return v; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a component before it throws",
        "export function App() { return <div><Boom />{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a step before the template throws",
        "export function App() { null.x; return <div>{!isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "the insert's own steps before it throw",
        "export function App() { const v = <div>{!isServer ? (late, <C />) : null}</div>; const late = 1; return v; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "without the effect wrapper, a dynamic attribute is set before the insert",
        "export function App() { return <div title={null.x}>{!isServer ? <C /> : null}</div>; }",
        Wrapper::Off,
        &[("a U U", "-")],
    ),
    (
        "without the effect wrapper attested, a template with no attribute still runs it",
        "export function App() { return <div>{!isServer ? <C /> : null}</div>; }",
        Wrapper::Off,
        &[("a P U", "R")],
    ),
    (
        "under a `<template>` (not proven; it runs here)",
        "export function App() { return <template><div>{!isServer ? <C /> : null}</div></template>; }",
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "markup the HTML parser rebuilds (`validate: false`: the hydratable walk crashes)",
        "export function App() { return <p><div />{!isServer ? <C /> : null}</p>; }",
        Wrapper::Unvalidated,
        &[("a U U", "~")],
    ),
    (
        "the server half",
        "export function App() { return <div>{isServer ? <C /> : null}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a condition the facts do not decide",
        "export function App() { return <div>{cond() && <C />}</div>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "an accessor that is a function literal (the insert calls it: no call F1 sees)",
        "export function App() { return <div>{() => <C />}</div>; }",
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "inside a component's children (not this piece's)",
        "function Wrap(props) { return null; }\nexport function App() { return <Wrap><div>{!isServer ? <C /> : null}</div></Wrap>; }",
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "in an onSettled callback (an earlier insert creates a render effect there)",
        "export function App() { onSettled(() => { const v = <div>{cond()}{!isServer ? (S(b), null) : null}</div>; }); return <p />; }",
        Wrapper::On,
        &[("b U U", "~")],
    ),
    // ---- Review of P4 (2026-12-07): attribute forms the two compilers order differently from
    // their reading, sibling templates, and hydration of markup the server rendered without it.
    (
        "an `innerHTML` before it (P1 declines it: a recall loss)",
        r#"export function App() { return <div innerHTML={null.x}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "an `<input>`'s `value` and `checked` are computed in the effect",
        r#"export function App() { return <div><input value={null.x} checked={null.y} />{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a `<select>`'s `value` (set after its children: not proven, a recall loss)",
        r#"export function App() { return <select value={null.x}><option />{!isServer ? <C /> : null}</select>; }"#,
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "`class` and `style` objects are computed in the effect",
        r#"export function App() { return <div class={{ a: null.x }} style={{ color: null.y }}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "an SVG element's attribute before it",
        r#"export function App() { return <div><svg><circle r={null.x} /></svg>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a lowercase `onclick` (an effect attribute in Babel: eager here, a recall loss)",
        r#"export function App() { return <div onclick={null.x}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "a `children` attribute is an insert before it",
        r#"export function App() { return <div><span children={boom()} />{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a `new` before it is no dynamic value (eager)",
        r#"export function App() { return <div title={new Boom()}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "an operator's conversion before it is no dynamic value (eager)",
        r#"export function App() { return <div title={o + 1}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a tagged template is dynamic (in the effect)",
        r#"export function App() { return <div title={boom``}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "`instanceof` over identifiers is no dynamic value (eager)",
        r#"export function App() { return <div title={o instanceof o}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "an `in` test is dynamic (in the effect)",
        r#"export function App() { return <div title={o in 1}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "an unresolved global read is no dynamic value (eager)",
        r#"export function App() { return <div title={nope}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a dynamic attribute on an ancestor of its element",
        r#"export function App() { return <div title={null.x}><span>{!isServer ? <C /> : null}</span></div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "an optional call is dynamic (in the effect)",
        r#"export function App() { return <div title={boom?.()}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a real hydration of markup the server rendered without it (it renders an element)",
        r#"function D() { S(a); return <span>d</span>; }
export function App() { return <div>{!isServer ? <D /> : null}<b>after</b></div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a real hydration where the server rendered other markup in its place",
        r#"function D() { S(a); return <span>d</span>; }
export function App() { return <div>{!isServer ? <D /> : <i>srv</i>}<b>{cond() ? 1 : 2}</b></div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a comment between the attribute's name and its value",
        r#"export function App() { return <div title=/* c */{boom()}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "R")],
    ),
    (
        "an earlier template of the function throws",
        r#"export function App() { const t = <p>{null.x}</p>; return <div>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "an earlier template of the same fragment throws",
        r#"export function App() { return <><p>{null.x}</p><div>{!isServer ? <C /> : null}</div></>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a marker comment before the attribute's name does not mark its value",
        r#"export function App() { return <div /*@static*/ title={null.x}>{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "two inserts after a dynamic attribute",
        r#"export function App() { return <div title={null.x}>{!isServer ? <C /> : null}{!isServer ? <C /> : null}</div>; }"#,
        Wrapper::On,
        &[("a P U", "R")],
    ),
    (
        "a component before it in the same container throws",
        r#"function E() { S(a); return null; }
function W() { return <i>{null.x}</i>; }
export function App() { return <div>{!isServer ? <><W /><E /></> : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a component tag before it in an array in the same container throws",
        r#"function E(p) { S(a); return null; }
export function App() { return <div>{!isServer ? [<Boom />, <E />] : null}</div>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a document `<html>` (its hydratable code claims with no template to fall back on)",
        r#"export function App() { return <html><head /><body>{!isServer ? <C /> : null}</body></html>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a document `<head>`",
        r#"export function App() { return <head>{!isServer ? <C /> : null}</head>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
    (
        "a document `<body>`",
        r#"export function App() { return <body>{!isServer ? <C /> : null}</body>; }"#,
        Wrapper::On,
        &[("a U U", "-")],
    ),
];

/// The probe's source the facts read: [`HEADER`], the markers' flags, `C`, the body.
fn source(body: &str) -> (String, Vec<String>) {
    let mut body = if body.contains("<C ") {
        format!("{C}{body}")
    } else {
        body.to_owned()
    };
    let mut keys: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(offset) = body[at..].find("S(") {
        let start = at + offset;
        let end = body[start..].find(')').unwrap() + start;
        let key = body[start + 2..end].to_owned();
        let marker = format!("(__s_{key} = 1)");
        body.replace_range(start..=end, &marker);
        at = start + marker.len();
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let flags: String = keys
        .iter()
        .map(|key| format!("let __s_{key} = 0;\n"))
        .collect();
    (format!("{HEADER}{flags}{body}"), keys)
}

/// The facts' answers at each marker of `source`, `key client server`, under a DOM host that
/// attests the effect wrapper on, or nothing about it.
fn answers(source: &str, wrapper: Wrapper) -> Vec<String> {
    struct Ask;
    impl Check for Ask {
        fn rule(&self) -> &'static str {
            "test/inserts-runtime"
        }
        fn description(&self) -> &'static str {
            "the fact at each marker"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let source = cx.source();
            let mut found = Vec::new();
            let mut at = 0;
            while let Some(offset) = source[at..].find("(__s_") {
                let start = at + offset;
                let end = source[start..].find(')').unwrap() + start + 1;
                let key = &source[start + 5..source[start..].find(' ').unwrap() + start];
                let span = Span::new(start as u32, end as u32);
                let answer = |build: Build| {
                    if cx.executes(span, build) == Exec::Proven {
                        "P"
                    } else {
                        "U"
                    }
                };
                found.push(format!(
                    "{key} {} {}",
                    answer(Build::Client),
                    answer(Build::Server)
                ));
                at = end;
            }
            for message in found {
                cx.report(Span::new(0, 0), message, Vec::new());
            }
        }
    }
    static ASK: Ask = Ask;
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        effect_wrapper: match wrapper {
            Wrapper::On | Wrapper::Unvalidated => Known::Known(true),
            Wrapper::Off => Known::Unknown,
        },
        // A compile's own options: the marker and built-ins are attested (M4).
        static_marker: Known::Known(AnalysisOptions::default().static_marker.to_owned()),
        built_ins: Known::Known(AnalysisOptions::default().built_ins.to_vec()),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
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
        &[RuleSetting::new(&ASK, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

/// Runs the harness's Node script `script` on `input` (its stdin): its stdout.
fn node(script: &str, input: &str) -> Vec<u8> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join(script))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

const ENVIRONMENTS: [(&str, bool); 2] = [("production", false), ("development", true)];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn insert_containers_run_at_their_place_in_the_template() {
    let prepared: Vec<(String, Vec<String>)> =
        PROBES.iter().map(|(_, body, _, _)| source(body)).collect();
    let marks = |keys: &[String]| -> String {
        keys.iter()
            .map(|key| format!("if (__s_{key}) m(\"s:{key}\"); "))
            .collect()
    };
    // The official compiler: each probe, in each environment, fresh and hydratable.
    let mut requests = Vec::new();
    for ((_, _, wrapper, _), (source, _)) in PROBES.iter().zip(&prepared) {
        for (_, dev) in ENVIRONMENTS {
            for hydratable in [false, true] {
                let options = match wrapper {
                    Wrapper::On => serde_json::json!({}),
                    Wrapper::Off => serde_json::json!({ "effectWrapper": false }),
                    Wrapper::Unvalidated => serde_json::json!({ "validate": false }),
                };
                requests.push(serde_json::json!({
                    "source": source, "hydratable": hydratable, "dev": dev, "options": options,
                }));
            }
        }
    }
    let babel: Vec<String> = serde_json::from_slice(&node(
        "babel.cjs",
        &serde_json::to_string(&requests).unwrap(),
    ))
    .unwrap();
    let mut input = Vec::new();
    for (index, ((name, _, wrapper, _), (source, keys))) in PROBES.iter().zip(&prepared).enumerate()
    {
        let marks = marks(keys);
        let fill = |footer: &str| footer.replace("@MARKS@", &marks);
        for (at, (env, dev)) in ENVIRONMENTS.into_iter().enumerate() {
            let mut side = String::from("ours");
            if dev {
                side.push_str("+dev=true");
            }
            match wrapper {
                Wrapper::On => {}
                Wrapper::Off => side.push_str("+effectWrapper="),
                Wrapper::Unvalidated => side.push_str("+validate=false"),
            }
            let backend = Backend::parse(&side).unwrap();
            let compile =
                |mode: Mode, footer: &str| match backend.compile(name, "probe.tsx", source, mode) {
                    Ok(code) => format!("{code}{}", fill(footer)),
                    Err(error) => panic!("{name}: compile: {error}"),
                };
            input.push(serde_json::json!({
                "key": format!("{index}/ours"),
                "env": env,
                "client": compile(Mode::Dom, FOOTER),
                "hydrate": compile(Mode::DomHydratable, FOOTER),
                "server": compile(Mode::Ssr, FOOTER),
                "ssr": compile(Mode::SsrHydratable, SSR_FOOTER),
                "rehydrate": compile(Mode::DomHydratable, REHYDRATE_FOOTER),
            }));
            let official = &babel[index * 4 + at * 2..];
            input.push(serde_json::json!({
                "key": format!("{index}/babel"),
                "env": env,
                "client": format!("{}{}", official[0], fill(FOOTER)),
                "hydrate": format!("{}{}", official[1], fill(FOOTER)),
                "server": "",
            }));
        }
    }
    let results: Vec<serde_json::Value> =
        serde_json::from_slice(&node("modes.cjs", &serde_json::to_string(&input).unwrap()))
            .unwrap();
    let strings = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|item| item.as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut failures = Vec::new();
    let mut table = Vec::new();
    for (index, ((name, _, wrapper, declared), (source, keys))) in
        PROBES.iter().zip(&prepared).enumerate()
    {
        let runs = &results[index * 4..index * 4 + 4];
        for run in runs {
            let errors = strings(run, "errors");
            if errors
                .iter()
                .any(|error| error.starts_with("bundle") || error.contains("compile:"))
            {
                failures.push(format!("{name}: {errors:?}"));
            }
        }
        let found = answers(source, *wrapper);
        let facts: Vec<&str> = declared.iter().map(|(fact, _)| *fact).collect();
        if found != facts {
            failures.push(format!(
                "{name}: the fact says {found:?}, declared {facts:?}"
            ));
        }
        for ((key, answer), (_, runtime)) in keys.iter().zip(&found).zip(declared.iter()) {
            let mark = format!("s:{key}");
            let side = |fields: &[&str]| {
                let mut hits = Vec::new();
                for run in runs {
                    // A real hydration only of markup the server rendered.
                    let rendered = strings(run, "ssr").iter().any(|m| m.starts_with("html:"));
                    for field in fields {
                        if run[*field].is_null()
                            || (*field == "server"
                                && run["key"].as_str().unwrap().ends_with("/babel"))
                            || (*field == "rehydrate" && !rendered)
                        {
                            continue;
                        }
                        hits.push(strings(run, field).contains(&mark));
                    }
                }
                if hits.iter().all(|hit| *hit) {
                    "R"
                } else if hits.iter().any(|hit| *hit) {
                    "~"
                } else {
                    "-"
                }
            };
            let client = side(&["client", "hydrate", "rehydrate"]);
            let server = side(&["server"]);
            let fields: Vec<&str> = answer.split(' ').collect();
            if (fields[1] == "P" && client != "R") || (fields[2] == "P" && server != "R") {
                failures.push(format!(
                    "{name} `{key}`: proven ({answer}) where it did not run everywhere: client {client} server {server}: {runs:?}"
                ));
            }
            if client != *runtime {
                failures.push(format!(
                    "{name} `{key}`: ran {client} in the client, declared {runtime}: {runs:?}"
                ));
            }
            table.push(format!(
                "{name} `{key}` | fact {answer} | runtime client {client} server {server}"
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
