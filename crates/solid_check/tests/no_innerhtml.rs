//! `solid/no-innerhtml`: dangerous values, children conflicts, text written as HTML and React's
//! `dangerouslySetInnerHTML`, decided from the text fact (`CheckCx::written`), the render facts'
//! content writers and fates, the printed text (`print::markup_text`, `children_markup`) and
//! TypeScript's verdict on the attribute (`Ask::Rejected`). The runtime premises (what Solid 2.0.4 writes
//! in the DOM, SSR and hydration) are `solid_equiv/tests/no_innerhtml.rs`; the fixes are held to
//! the runtime by the fix check (`solid_fuzz`).

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;
use support::{BUILT_INS, dom_render, spans};

const RULE: &str = "solid/no-innerhtml";

/// Where the rule runs: the file's dialect, what the host knows of TypeScript's coverage and of
/// the output mode, and the type layer's answers (`None`: no layer).
#[derive(Clone)]
struct Setup {
    dialect: SourceType,
    programs: TypeScope,
    generate: Option<OutputMode>,
    accepted: Option<Answer>,
    /// A project host read the Vite config that compiles the file (`RenderConfig::vite_env`).
    vite: bool,
    /// The host compiles the module with this compiler after the checks (`Host::compiles`).
    compiles: bool,
    /// A client-only build: no server render, no hydration.
    client_only: bool,
    /// The host attests the native `@solidjs/compiler` 2.0.3 (`RenderConfig::native_compiler`).
    native: bool,
}

/// A `.jsx` file no TypeScript program checks, compiled for the DOM, no type layer.
const JSX: Setup = Setup {
    dialect: SourceType::jsx(),
    programs: TypeScope::Unchecked,
    generate: Some(OutputMode::Dom),
    accepted: None,
    vite: false,
    compiles: false,
    client_only: false,
    native: false,
};

/// [`JSX`] where the host attests Vite compiles it.
const VITE: Setup = Setup { vite: true, ..JSX };

/// A `.tsx` file, compiled for the DOM, with no type layer.
const TSX: Setup = Setup {
    dialect: SourceType::tsx(),
    programs: TypeScope::Unknown,
    generate: Some(OutputMode::Dom),
    accepted: None,
    vite: false,
    compiles: false,
    client_only: false,
    native: false,
};

/// [`VITE`] with `@solidjs/vite-plugin`'s default compiler, the native `@solidjs/compiler`
/// 2.0.3, attested.
const NATIVE: Setup = Setup {
    native: true,
    ..VITE
};

/// [`JSX`] compiled by this compiler after the checks (a transform with checks): a quoted
/// attribute's text is what this compiler emits for it.
const OURS: Setup = Setup {
    compiles: true,
    ..JSX
};

/// [`JSX`] in a client-only build (no server render, no hydration).
const CLIENT: Setup = Setup {
    client_only: true,
    ..JSX
};

/// [`CLIENT`] under the native compiler: the overwrite's report needs a compiler attested
/// (review 10 of lane B, B8: a Babel transform may rewrite the attribute).
const CLIENT_NATIVE: Setup = Setup {
    client_only: true,
    ..NATIVE
};

/// A `.tsx` file, the type layer saying TypeScript accepts the attribute.
const TYPED: Setup = Setup {
    accepted: Some(Answer::Yes),
    ..TSX
};

fn run(setup: &Setup, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, setup.dialect)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let built_ins: Vec<String> = BUILT_INS.iter().map(|name| (*name).to_owned()).collect();
    let render = match setup.generate.clone() {
        Some(mode) => RenderConfig {
            generate: Known::Known(mode),
            vite_env: if setup.vite {
                Known::Known(true)
            } else {
                Known::Unknown
            },
            hydratable: if setup.client_only {
                Known::Known(false)
            } else {
                Known::Unknown
            },
            server_render: if setup.client_only {
                Known::Known(false)
            } else {
                Known::Unknown
            },
            native_compiler: if setup.native {
                Known::Known(true)
            } else {
                Known::Unknown
            },
            ..dom_render()
        },
        None => RenderConfig::UNKNOWN,
    };
    let options = AnalysisOptions {
        built_ins: &built_ins,
        universal: setup.generate == Some(OutputMode::Universal),
        host: Host {
            programs: setup.programs,
            render: &render,
            compiles: setup.compiles,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
        &solid_check::Shared::default(),
    );
    let mut diagnostics = checked.diagnostics;
    for case in &checked.pending {
        let resolved = case.resolve(|question| {
            // TypeScript's codes over the whole attribute: the only question the rule asks.
            let text = &source[question.span.start as usize..question.span.end as usize];
            assert!(
                ["innerHTML", "prop:innerHTML", "dangerouslySetInnerHTML"]
                    .iter()
                    .any(|name| text.starts_with(name)),
                "asked at {text:?}"
            );
            match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), [2322]);
                    match setup.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                other => panic!("asked {other:?}"),
            }
        });
        diagnostics.extend(resolved.iter().cloned());
    }
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    diagnostics
}

/// The kind of each report, by its message.
fn kind(message: &str) -> &'static str {
    if message.starts_with("The innerHTML attribute is dangerous") {
        "dangerous"
    } else if message.starts_with("The innerHTML attribute should not be used")
        && message.ends_with("which never show.")
    {
        "overwritten"
    } else if message.starts_with("The innerHTML attribute should not be used") {
        "conflict"
    } else if message.starts_with("The string passed to innerHTML") {
        "not-html"
    } else if message.starts_with("The dangerouslySetInnerHTML") {
        "react"
    } else {
        panic!("{message}")
    }
}

/// `(kind, span text, first fix applied or "")` per diagnostic.
fn reports(setup: &Setup, source: &str) -> Vec<(&'static str, String, String)> {
    let diagnostics = run(setup, source);
    let texts = spans(source, &diagnostics);
    diagnostics
        .iter()
        .zip(texts)
        .map(|(diagnostic, text)| {
            let fixed = diagnostic
                .suggestions
                .first()
                .map(|suggestion| suggestion.apply(source))
                .unwrap_or_default();
            (kind(&diagnostic.message), text.to_owned(), fixed)
        })
        .collect()
}

/// The kinds reported on `jsx` (an `App`'s body).
fn kinds(setup: &Setup, jsx: &str) -> Vec<&'static str> {
    reports(setup, &module(jsx))
        .into_iter()
        .map(|(kind, ..)| kind)
        .collect()
}

const PRELUDE: &str = r#"import { createSignal } from "solid-js";
import { marked } from "marked";
import { ICON } from "./icons";
const [c] = createSignal(false);
const H = "<b>x</b>";
const TEXT = "plain";
const ICONS = { home: "<svg/>", away: "<i/>" };
const DEEP = { nested: { away: "<i/>" } };
const NESTED = { home: "<svg/>", inner: { on: true }, f() {} };
const KEPT = { home: "<svg/>" };
keep(KEPT);
const ICONS_W = { home: "<svg/>" };
export const write = (html) => { ICONS_W.home = "" + html; };
let mutable = "<b>m</b>";
export const setMutable = (html) => { mutable = html; };
"#;

fn module(jsx: &str) -> String {
    format!("{PRELUDE}export const App = (props) => {jsx};\n")
}

fn reported(setup: &Setup, jsx: &str, expected: &[&str]) {
    assert_eq!(kinds(setup, jsx), expected, "{jsx}");
}

fn silent(setup: &Setup, jsx: &str) {
    reported(setup, jsx, &[]);
}

#[test]
fn dangerous_values() {
    for jsx in [
        "<div innerHTML={props.html} />",
        "<div innerHTML={marked(props.body)} />",
        "<div innerHTML={`<p>${props.name}</p>`} />",
        "<div innerHTML={\"<p>\" + props.name} />",
        "<div innerHTML={c() ? H : props.html} />",
        "<div innerHTML={props.html || H} />",
        "<div innerHTML={props.html ?? H} />",
        "<div innerHTML={mutable} />",
        // Written somewhere with a value built from anything.
        "<div innerHTML={ICONS_W.home} />",
        // An import is not provably constant: the constants do not read other modules.
        "<div innerHTML={ICON} />",
        // An array literal holding anything but literals, or read deeper than once.
        "<div innerHTML={[H, props.html][0]} />",
        // JSX: a component renders anything, and the server writes an element's markup raw.
        "<div innerHTML={c() ? <Box /> : <i />} />",
        "<div innerHTML={props.html ?? <b />} />",
        "<i prop:innerHTML={props.html} />",
        "<svg innerHTML={props.html} />",
        // The module's own data literal passed on: code of the module may write through what
        // it is given (an alias, a call), so the read is a member of open data, as on main.
        "<div innerHTML={KEPT.home} />",
        "<div innerHTML={NESTED.inner} />",
        "<div innerHTML={c() ? H : KEPT.home} />",
    ] {
        reported(&JSX, jsx, &["dangerous"]);
    }
}

/// Review of #73/#65, blockers 1 and 3: an export or an escape never masks a write of the
/// module, and a numeric key is never spelled by Rust's float formatting. Each module is
/// reported on main and was silent on 7b34d563; `solid_equiv/tests/no_innerhtml.rs` renders
/// the caller's markup for each under Solid 2.0.4.
#[test]
fn a_write_of_the_module_is_reported_whatever_else_the_data_does() {
    for source in [
        // Exported, and written from a prop.
        "export const data = { body: \"<b>initial</b>\" };\nfunction Sink(props) {\n  data.body = props.body;\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        // Written after the export, the export statement first.
        "const data = { body: \"<b>initial</b>\" };\nexport { data };\nfunction Sink(props) {\n  data.body = props.body;\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        // `Object.assign` from a prop, exported or not.
        "export const data = { body: \"<b>initial</b>\" };\nfunction Sink(props) {\n  Object.assign(data, { body: props.body });\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        "const data = { body: \"<b>initial</b>\" };\nfunction Sink(props) {\n  Object.assign(data, { body: props.body });\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        // Written through an alias, behind a numeric key JavaScript spells
        // `1000000000000000.2` (Rust's shortest digits break the tie to `...0.3`).
        "const data = { 1000000000000000.25: { html: \"<b>initial</b>\" } };\nconst member = data[\"1000000000000000.2\"];\nfunction Sink(props) {\n  member.html = props.html;\n  return <div innerHTML={data[\"1000000000000000.2\"].html} />;\n}\nexport function App() { return <Sink html=\"<i>changed</i>\" />; }\n",
        // The reverse spelling: a string key, a numeric lookup.
        "const data = { \"1000000000000000.2\": { html: \"<b>initial</b>\" } };\nconst member = data[1000000000000000.25];\nfunction Sink(props) {\n  member.html = props.html;\n  return <div innerHTML={data[\"1000000000000000.2\"].html} />;\n}\nexport function App() { return <Sink html=\"<i>changed</i>\" />; }\n",
        // Round 2: exported and written with a primitive made from a prop.
        "export const data = { body: \"<b>initial</b>\" };\nfunction Sink(props) {\n  data.body = `${props.body}`;\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        "export const data = { body: \"<b>initial</b>\" };\nfunction Sink(props) {\n  data.body = \"\" + props.body;\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        "export const data = { body: \"\" };\nfunction Sink(props) {\n  data.body += props.body;\n  return <div innerHTML={data.body} />;\n}\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        "const data = { body: \"<b>initial</b>\" };\nfunction Sink(props) {\n  data[\"body\"] = `${props.body}`;\n  return <div innerHTML={data.body} />;\n}\nexport { data };\nexport function App() { return <Sink body=\"<i>from caller</i>\" />; }\n",
        // Exported and passed on to an alias that is written.
        "export const data = { inner: { html: \"<b>initial</b>\" } };\nconst member = data.inner;\nfunction Sink(props) {\n  member.html = props.html;\n  return <div innerHTML={data.inner.html} />;\n}\nexport function App() { return <Sink html=\"<i>changed</i>\" />; }\n",
    ] {
        let found: Vec<_> = reports(&JSX, source)
            .into_iter()
            .map(|(kind, text, _)| (kind, text))
            .collect();
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(found[0].0, "dangerous", "{source}: {found:?}");
    }
}

#[test]
fn static_values() {
    for jsx in [
        "<div innerHTML=\"<b>a</b>\" />",
        "<div innerHTML={H} />",
        "<div innerHTML={`<b>${H}</b>`} />",
        "<div innerHTML={c() ? \"<b>a</b>\" : \"<i>b</i>\"} />",
        // `&&` gives its left side only when falsy: `false`, `0`, `""`...
        "<div innerHTML={c() && \"<b>a</b>\"} />",
        "<div innerHTML={props.show && H} />",
        // Closed data no code writes (`Calls::data`), however deep.
        "<div innerHTML={ICONS.home} />",
        "<div innerHTML={DEEP.nested.away} />",
        "<div innerHTML={ICONS[props.key]} />",
        // #65 item 1: per key, a primitive beside a nested object or a function.
        "<div innerHTML={NESTED.home} />",
        "<div innerHTML={NESTED[\"home\"]} />",
        // One read of an array of literals written in place (sol-pr20's tuple, with no type).
        "<div innerHTML={[\"<b>x</b>\", \"<i>x</i>\"][0]} />",
        "<div innerHTML={[\"<b>x</b>\", \"<i>x</i>\"][props.i]} />",
        // Bare, empty, JSX: no string the program does not write.
        "<div innerHTML />",
        "<div innerHTML={null} />",
        // A component's prop.
        "<Box innerHTML={props.html} />",
    ] {
        silent(&JSX, jsx);
    }
}

/// Ruling P: a value is static when every value it can give is a literal this module writes,
/// through bindings nothing outside the module can reach: a signal, a store, a local function
/// or a forwarded prop (`solid_semantic::module_closed`, `CheckCx::written`). Each shape has
/// escape twins below, reported. `solid_equiv/tests/no_innerhtml.rs`
/// (`module_closed_literals`) renders the shapes and the twins a single module can run in
/// every build.
const CLOSED_PRELUDE: &str = "import { createSignal, createStore, unwrap, snapshot, lazy } from \"solid-js\";\nimport { Dynamic } from \"@solidjs/web\";\n";

fn closed_kinds(body: &str) -> Vec<&'static str> {
    let source = format!("{CLOSED_PRELUDE}{body}\n");
    reports(&JSX, &source)
        .into_iter()
        .map(|(kind, ..)| kind)
        .collect()
}

/// The module-closed shapes of ruling P (gaps-no-innerhtml's five false positives and the
/// forwarded prop), each silent.
pub(crate) const MODULE_CLOSED: &[&str] = &[
    // A signal: seed and every write a literal, the setter only ever called.
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div onClick={() => setHtml(\"<i>b</i>\")} innerHTML={html()} />;",
    // No setter bound, or bound and never used.
    "const [html] = createSignal(\"<b>a</b>\");\nexport const App = () => <div innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div innerHTML={html()} />;",
    // A number signal in a template: digits.
    "const [count, setCount] = createSignal(0);\nexport const App = () => <div onClick={() => setCount(1)} innerHTML={`<b>${count()}</b>`} />;",
    // A store with no setter, read at a key of its literal.
    "const [store] = createStore({ html: \"<b>s</b>\", n: 1 });\nexport const App = () => <div innerHTML={store.html} />;",
    // A local function whose every return is a literal (a fall-through is `undefined`).
    "const pick = (key) => { if (key === \"a\") return \"<b>a</b>\"; return `<i>b</i>`; };\nexport const App = (props) => <div innerHTML={pick(props.key)} />;",
    "function pick(key) { switch (key) { case 1: return \"<b>a</b>\"; } }\nexport const App = (props) => <div innerHTML={pick(props.key)} />;",
    "const pick = () => \"<b>a</b>\";\nexport const App = () => <div innerHTML={pick()} />;",
    // A forwarded prop every tag of the module gives as such a value.
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport const App = () => <main><Html content=\"<b>x</b>\" /><Html content={\"<i>y</i>\"} /></main>;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nfunction Html(props) { return <div innerHTML={props.content} />; }\nexport const App = () => <main onClick={() => setHtml(\"<i>b</i>\")}><Html content={html()} /></main>;",
    // M9: a signal seeded and written with primitives the constants know, not only literals.
    "const A = \"<b>a</b>\";\nconst B = `<i>${A}</i>`;\nconst [html, setHtml] = createSignal(A);\nexport const App = (props) => <div onClick={() => setHtml(props.on ? A : B)} innerHTML={html()} />;",
    "const SEED = \"<b>a</b>\";\nconst [html, setHtml] = createSignal(SEED, { equals: false });\nexport const App = () => <div onClick={() => setHtml(SEED + \"<i>b</i>\")} innerHTML={html()} />;",
    // M9: a setterless store whose literal holds primitives the constants know, a shorthand.
    "const HTML = \"<b>s</b>\";\nconst [store] = createStore({ html: `<p>${HTML}</p>`, n: 2 });\nexport const App = () => <div innerHTML={store.html} />;",
    "const html = \"<b>s</b>\";\nconst [store] = createStore({ html });\nexport const App = () => <div innerHTML={store.html} />;",
    // M9: a closed function returning the constants' text, a closed signal's read, a closed
    // store's member, or a template of them.
    "const A = \"<b>a</b>\";\nconst pick = (key) => key ? A : `<i>${A}</i>`;\nexport const App = (props) => <div innerHTML={pick(props.key)} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nfunction pick(on) { if (on) return html(); return \"<i>b</i>\"; }\nexport const App = (props) => <div onClick={() => setHtml(\"<u>c</u>\")} innerHTML={pick(props.on)} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nconst pick = () => `<p>${store.html}</p>`;\nexport const App = () => <div innerHTML={pick()} />;",
    // M9: a prop forwarded through two components, every outer tag giving a closed value.
    "function Html(props) { return <div innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = () => <main><Card body=\"<b>x</b>\" /><Card body={\"<i>y</i>\"} /></main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nfunction Page(props) { return <Card body={props.text} />; }\nexport const App = () => <Page text=\"<b>x</b>\" />;",
];

/// The escape twins of [`MODULE_CLOSED`], one change each (ruling P's "where it is false"):
/// each reported.
pub(crate) const MODULE_OPEN: &[&str] = &[
    // The setter escapes: a prop, an export, a ref, an alias, `.call`.
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst Editor = (p) => <input onInput={(e) => p.onChange(e.target.value)} />;\nexport const App = () => <main><Editor onChange={setHtml} /><div innerHTML={html()} /></main>;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport { setHtml };\nexport const App = () => <div innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div ref={setHtml} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst set = setHtml;\nexport const App = (props) => <div onClick={() => set(props.x)} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = (props) => <div onClick={() => setHtml.call(null, props.x)} innerHTML={html()} />;",
    // A write of anything but a literal, an updater, no argument.
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = (props) => <div onClick={() => setHtml(props.x)} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div onClick={async () => setHtml(await (await fetch(\"/x\")).text())} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = (props) => <div onClick={() => setHtml((p) => p + props.x)} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div onClick={() => setHtml(() => \"<i>b</i>\")} innerHTML={html()} />;",
    // M9: a seed or a write the constants do not know as a primitive: a `let`, a template
    // with a dynamic part, a `const` bound to a function (an updater), an array (its text is
    // `Array.prototype`'s), a call of a replaceable built-in.
    "let A = \"<b>a</b>\";\nconst [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = (props) => <div onClick={() => { A = props.x; setHtml(A); }} innerHTML={html()} />;",
    "let SEED = \"<b>a</b>\";\nexport const App = (props) => { SEED = props.x; const [html] = createSignal(SEED); return <div innerHTML={html()} />; };",
    "const A = \"<b>a</b>\";\nconst [html, setHtml] = createSignal(A);\nexport const App = (props) => <div onClick={() => setHtml(`${A}${props.x}`)} innerHTML={html()} />;",
    "let x = \"\";\nconst UPDATE = () => x;\nconst [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = (props) => <div onClick={() => { x = props.x; setHtml(UPDATE); }} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nArray.prototype.toString = function () { return location.hash; };\nexport const App = () => <div onClick={() => setHtml([\"<b>a</b>\"])} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div onClick={() => setHtml(String(1))} innerHTML={html()} />;\nglobalThis.String = () => location.hash;",
    // M9: the setter stored in an object or an array, then called from there.
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst o = { setHtml };\nexport const App = (props) => <div onClick={() => o.setHtml(props.x)} innerHTML={html()} />;",
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst list = [setHtml];\nexport const App = (props) => <div onClick={() => list[0](props.x)} innerHTML={html()} />;",
    // The tuple held whole, a rest, a `let`.
    "const pair = createSignal(\"<b>a</b>\");\nexport const App = () => <div innerHTML={pair[0]()} />;",
    "const [html, ...rest] = createSignal(\"<b>a</b>\");\nexport const App = () => <div innerHTML={html()} />;",
    "let [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = () => <div innerHTML={html()} />;",
    // The function form (derived), a seed that is no literal, an options spread.
    "export const App = (props) => { const [html] = createSignal(() => props.x); return <div innerHTML={html()} />; };",
    "export const App = (props) => { const [html] = createSignal(props.x); return <div innerHTML={html()} />; };",
    "const opts = [{}];\nconst [html] = createSignal(\"<b>a</b>\", ...opts);\nexport const App = () => <div innerHTML={html()} />;",
    // A store whose setter is bound, or whose raw object is shared or re-wrapped.
    "const [store, setStore] = createStore({ html: \"<b>s</b>\" });\nexport const App = (props) => <div onClick={() => setStore(\"html\", props.x)} innerHTML={store.html} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nexport const App = (props) => <div onClick={() => { unwrap(store).html = props.x; }} innerHTML={store.html} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nexport const App = (props) => <div onClick={() => { snapshot(store).html = props.x; }} innerHTML={store.html} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nconst [again, setAgain] = createStore(store);\nexport const App = (props) => <div onClick={() => setAgain(\"html\", props.x)} innerHTML={store.html} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nexport { store };\nexport const App = () => <div innerHTML={store.html} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nconst RAW = Symbol.for(\"raw\");\nexport const App = (props) => <div onClick={() => { const raw = store[RAW]; raw.html = props.x; }} innerHTML={store.html} />;",
    // A literal with a getter, a computed key, `__proto__`, a spread; a key it does not hold.
    "export const App = (props) => { const [store] = createStore({ html: props.x }); return <div innerHTML={store.html} />; };",
    "export const App = (props) => { const [store] = createStore({ get html() { return props.x; } }); return <div innerHTML={store.html} />; };",
    "const K = \"html\";\nexport const App = (props) => { const [store] = createStore({ [K]: props.x }); return <div innerHTML={store.html} />; };",
    "export const App = (props) => { const [store] = createStore({ __proto__: { html: props.x } }); return <div innerHTML={store.html} />; };",
    "export const App = (props) => { const [store] = createStore({ ...props.x }); return <div innerHTML={store.html} />; };",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nexport const App = () => <div innerHTML={store.other} />;",
    // M9: a store's value the constants do not know as a primitive (a `let` in shorthand, an
    // array), or a nested object (not followed: `store.a.html` is no key of the literal).
    "let html = \"<b>s</b>\";\nexport const App = (props) => { html = props.x; const [store] = createStore({ html }); return <div innerHTML={store.html} />; };",
    "const [store] = createStore({ html: [\"<b>s</b>\"] });\nArray.prototype.toString = function () { return location.hash; };\nexport const App = () => <div innerHTML={store.html} />;",
    "const [store] = createStore({ a: { html: \"<b>s</b>\" } });\nexport const App = () => <div innerHTML={store.a.html} />;",
    // M9: a function returning an open signal's read, a store's member its literal does not
    // hold, a `let`, a template with a parameter in it.
    "const [html, setHtml] = createSignal(\"<b>a</b>\");\nconst pick = () => html();\nexport const App = (props) => <div onClick={() => setHtml(props.x)} innerHTML={pick()} />;",
    "const [store] = createStore({ html: \"<b>s</b>\" });\nconst pick = () => store.other;\nexport const App = () => <div innerHTML={pick()} />;",
    "let A = \"<b>a</b>\";\nconst pick = () => A;\nexport const App = (props) => { A = props.x; return <div innerHTML={pick()} />; };",
    "const A = \"<b>a</b>\";\nconst pick = (x) => `${A}${x}`;\nexport const App = (props) => <div innerHTML={pick(props.x)} />;",
    // M9: a prop forwarded through two components, an outer tag giving another value, a
    // spread, the outer component exported or given as a value.
    "function Html(props) { return <div innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = (props) => <main><Card body=\"<b>x</b>\" /><Card body={props.x} /></main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = (props) => <Card body=\"<b>x</b>\" {...props} />;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport function Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = () => <Card body=\"<b>x</b>\" />;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nexport const App = (props) => <main><Card body=\"<b>x</b>\" /><Dynamic component={Card} body={props.x} /></main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nfunction Card(props) { return <section><Html content={props.body} /></section>; }\nfunction Page(props) { return <Card body={props.text} />; }\nexport const App = (props) => <Page text={props.x} />;",
    // A function returning anything but a literal, `async`, exported, written, redeclared.
    "const pick = (props) => props.x;\nexport const App = (props) => <div innerHTML={pick(props)} />;",
    "const pick = (props) => { if (props.a) return \"<b>a</b>\"; return props.x; };\nexport const App = (props) => <div innerHTML={pick(props)} />;",
    "export const pick = () => \"<b>a</b>\";\nexport const App = () => <div innerHTML={pick()} />;",
    "export function pick() { return \"<b>a</b>\"; }\nexport const App = () => <div innerHTML={pick()} />;",
    "function pick() { return \"<b>a</b>\"; }\nexport const App = (props) => { pick = () => props.x; return <div innerHTML={pick()} />; };",
    "let pick = () => \"<b>a</b>\";\nexport const App = () => <div innerHTML={pick()} />;",
    "const pick = async () => \"<b>a</b>\";\nexport const App = () => <div innerHTML={pick()} />;",
    "function* pick() { return \"<b>a</b>\"; }\nexport const App = () => <div innerHTML={pick()} />;",
    // A forwarded prop's component exported, given as a value, a site with a spread or
    // another value, a `mergeProps` default.
    "export function Html(props) { return <div innerHTML={props.content} />; }\nexport const App = () => <Html content=\"<b>x</b>\" />;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport const App = (props) => <main><Html content=\"<b>x</b>\" /><Dynamic component={Html} content={props.x} /></main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport const App = (props) => <main><Html content=\"<b>x</b>\" {...props} /></main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport const App = (props) => <main><Html content=\"<b>x</b>\" /><Html content={props.x} /></main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport const App = (props) => <main><Html content=\"<b>x</b>\" />{Html({ content: props.x })}</main>;",
    "function Html(props) { return <div innerHTML={props.content} />; }\nexport const Lazy = lazy(async () => ({ default: Html }));\nexport const App = () => <Html content=\"<b>x</b>\" />;",
];

#[test]
fn module_closed_literals_are_static() {
    for body in MODULE_CLOSED {
        assert_eq!(closed_kinds(body), [] as [&str; 0], "{body}");
    }
}

/// Review of P (nit): a setter's write is a literal through parentheses and TypeScript's
/// wrappers, or no argument at all (`undefined`); a wrapper over anything else stays open.
#[test]
fn a_setter_write_through_typescript_wrappers() {
    let kinds_of = |write: &str| -> Vec<&'static str> {
        let source = format!(
            "// @ts-nocheck\n{CLOSED_PRELUDE}const [html, setHtml] = createSignal(\"<b>a</b>\");\nexport const App = (props: any) => <div onClick={{() => {write}}} innerHTML={{html()}} />;\n"
        );
        reports(&TSX, &source)
            .into_iter()
            .map(|(kind, ..)| kind)
            .collect()
    };
    // The report itself, in this setup.
    let probe = format!(
        "// @ts-nocheck\n{CLOSED_PRELUDE}export const App = (props: any) => <div innerHTML={{props.x}} />;\n"
    );
    assert_eq!(reports(&TSX, &probe).len(), 1, "{probe}");
    for write in [
        "setHtml(\"<i>b</i>\" as string)",
        "setHtml(\"<i>b</i>\" satisfies string)",
        "setHtml((\"<i>b</i>\")!)",
        "setHtml((`<i>b</i>`))",
        "setHtml()",
    ] {
        assert_eq!(kinds_of(write), [] as [&str; 0], "{write}");
    }
    for write in [
        "setHtml(props.x as string)",
        "setHtml(props.x satisfies string)",
        "setHtml(props.x!)",
        "setHtml((() => \"<i>b</i>\") as any)",
        "setHtml(\"<i>b</i>\", props.x)",
        "setHtml(...[props.x])",
        "new (setHtml as any)(props.x)",
    ] {
        assert_eq!(kinds_of(write), ["dangerous"], "{write}");
    }
    // M9: TypeScript's `import x = setHtml` alias, then a write through it.
    let alias = format!(
        "// @ts-nocheck\n{CLOSED_PRELUDE}const [html, setHtml] = createSignal(\"<b>a</b>\");\nimport set = setHtml;\nexport const App = (props: any) => <div onClick={{() => set(props.x)}} innerHTML={{html()}} />;\n"
    );
    assert_eq!(reports(&TSX, &alias).len(), 1, "{alias}");
}

/// M9: a forwarded prop that rests on itself (two components forwarding to each other) is
/// not proven closed: the least fixpoint gives it nothing.
#[test]
fn a_forwarding_cycle_is_not_closed() {
    let cycle = "function A(p) { return <section><B c={p.c} /></section>; }\nfunction B(p) { return <div innerHTML={p.c}><A c={p.c} /></div>; }\nexport const App = () => <A c=\"<b>x</b>\" />;";
    assert_eq!(closed_kinds(cycle), ["dangerous"], "{cycle}");
}

#[test]
fn values_that_leave_the_module_stay_dangerous() {
    for body in MODULE_OPEN {
        assert_eq!(closed_kinds(body), ["dangerous"], "{body}");
    }
    // An opaque module: `eval` may rebind anything, the facts answer nothing (as on main).
    let opaque = "const [html, setHtml] = createSignal(\"<b>a</b>\");\neval(\"\");\nexport const App = (props) => <div innerHTML={html() + props.x} />;";
    assert_eq!(closed_kinds(opaque), [] as [&str; 0], "{opaque}");
}

#[test]
fn a_universal_renderer_is_not_reported() {
    let universal = Setup {
        generate: Some(OutputMode::Universal),
        ..JSX
    };
    silent(&universal, "<div innerHTML={props.html} />");
    // An unknown output mode is the compiler's default.
    let unknown = Setup {
        generate: None,
        ..JSX
    };
    reported(&unknown, "<div innerHTML={props.html} />", &["dangerous"]);
}

/// sol-pr20-r2 1: a type says what the program claims of a value, not where it comes from.
/// Every way to give outside text a literal type is reported where TypeScript accepts the
/// attribute; the rule asks no type of the value (`run` panics on any other question).
#[test]
fn a_type_proves_nothing() {
    let lies: &[(&str, &str)] = &[
        // The review's reproducers.
        ("", r#"<div innerHTML={props.html as "<i>trusted</i>"} />"#),
        (
            "const input: any = (globalThis as any).input;\nconst trusted: \"<i>trusted</i>\" = input;\n",
            "<div innerHTML={trusted} />",
        ),
        (
            "import { read } from \"./declared\";\n",
            "<div innerHTML={read()} />",
        ),
        // Their siblings: every other assertion, annotation and declaration.
        (
            "",
            r#"<div innerHTML={props.html as unknown as "<i>x</i>"} />"#,
        ),
        ("", r#"<div innerHTML={props.html as any} />"#),
        (
            "",
            r#"<div innerHTML={(props.html as any) satisfies "<i>x</i>"} />"#,
        ),
        ("", r#"<div innerHTML={props.html!} />"#),
        ("", r#"<div innerHTML={[props.html] as const} />"#),
        ("", r#"<div innerHTML={([props.html] as const)[0]} />"#),
        (
            "",
            r#"<div innerHTML={({ html: props.html } as const).html} />"#,
        ),
        (
            "const cast = <T,>(value: unknown) => value as T;\n",
            r#"<div innerHTML={cast<"<i>x</i>">(props.html)} />"#,
        ),
        (
            "function pick(key: \"a\"): \"<i>a</i>\";\nfunction pick(key: string): string;\nfunction pick(key: string): string { return (globalThis as any)[key]; }\n",
            r#"<div innerHTML={pick("a")} />"#,
        ),
        (
            "declare const AMBIENT: \"<i>x</i>\";\n",
            "<div innerHTML={AMBIENT} />",
        ),
        (
            "declare function ambient(): \"<i>x</i>\";\n",
            "<div innerHTML={ambient()} />",
        ),
        (
            "let narrowed: \"<i>x</i>\" = (globalThis as any).input;\n",
            "<div innerHTML={narrowed} />",
        ),
        (
            "const typed: { html: \"<i>x</i>\" } = (globalThis as any).input;\n",
            "<div innerHTML={typed.html} />",
        ),
        (
            "enum Markup { A = \"<i>x</i>\" }\nconst from: Markup = (globalThis as any).input;\n",
            "<div innerHTML={from} />",
        ),
        // An imported value, whatever its module's types say (an augmentation, a `.d.ts`).
        ("", "<div innerHTML={ICON} />"),
        ("", r#"<div innerHTML={ICON as "<i>x</i>"} />"#),
        // A literal-typed prop: its caller may have cast.
        (
            "",
            r#"<div innerHTML={(props as { variant: "<i>a</i>" | "<b>b</b>" }).variant} />"#,
        ),
    ];
    for (prelude, jsx) in lies {
        let source = format!("{PRELUDE}{prelude}export const App = (props) => {jsx};\n");
        let found: Vec<&str> = reports(&TYPED, &source)
            .into_iter()
            .map(|(kind, ..)| kind)
            .collect();
        assert_eq!(found, ["dangerous"], "{prelude}{jsx}");
    }
    // JSDoc types in a checked JavaScript file prove as little.
    let checked_js = Setup {
        dialect: SourceType::jsx(),
        programs: TypeScope::Checked,
        ..TYPED
    };
    for (prelude, jsx) in [
        (
            "/** @type {\"<i>x</i>\"} */\nconst typed = globalThis.input;\n",
            "<div innerHTML={typed} />",
        ),
        (
            "",
            "<div innerHTML={/** @type {\"<i>x</i>\"} */ (props.html)} />",
        ),
        (
            "/** @returns {\"<i>x</i>\"} */\nconst read = () => globalThis.input;\n",
            "<div innerHTML={read()} />",
        ),
    ] {
        let source = format!("{PRELUDE}{prelude}export const App = (props) => {jsx};\n");
        assert_eq!(run(&checked_js, &source).len(), 1, "{prelude}{jsx}");
    }
    // What the constants prove needs no type, whatever is written around it.
    for jsx in [
        r#"<div innerHTML={(["<b>x</b>", "<i>x</i>"] as const)[0]} />"#,
        r#"<div innerHTML={H as string} />"#,
        r#"<div innerHTML={(ICONS as { home: string }).home} />"#,
        r#"<div innerHTML={"<b>x</b>" as const} />"#,
        r#"<div innerHTML={H satisfies string} />"#,
    ] {
        silent(&TYPED, jsx);
    }
}

/// Where the facts say nothing of where a value comes from (`Written::Unknown`), nothing is
/// reported (#73, #65): it may well be text the program writes.
#[test]
fn what_the_facts_do_not_answer_is_not_reported() {
    // An opaque module (`eval`): every value is unknown, a constant's too.
    let opaque =
        format!("{PRELUDE}eval(\"\");\nexport const App = (props) => <div innerHTML={{H}} />;\n");
    assert!(run(&JSX, &opaque).is_empty());
    // The module's own data literal, exported, that the module neither passes on nor writes:
    // another module may write it, so it stays reported, as on main (review round 2 of
    // #73/#65).
    let exported = format!(
        "{PRELUDE}export const SHARED = {{ home: \"<svg/>\" }};\nexport const App = (props) => <div innerHTML={{SHARED.home}} />;\n"
    );
    assert_eq!(run(&JSX, &exported).len(), 1);
    // Beside a value from elsewhere, still reported.
    let beside = format!(
        "{PRELUDE}export const SHARED = {{ home: \"<svg/>\" }};\nexport const App = (props) => <div innerHTML={{c() ? SHARED.home : props.html}} />;\n"
    );
    assert_eq!(run(&JSX, &beside).len(), 1);
    // A string written in place is no expression the rule asks about.
    let literal = format!(
        "{PRELUDE}eval(\"\");\nexport const App = (props) => <div innerHTML=\"<b>x</b>\" />;\n"
    );
    assert!(run(&JSX, &literal).is_empty());
    // sol-pr20-r2's follow-up: a text too long for the constants hides no dynamic operand, and
    // is itself text the program writes.
    let long = format!("\"{}\"", "<b>a</b>".repeat(1_100));
    reported(
        &JSX,
        &format!("<div innerHTML={{{long} + marked(props.body)}} />"),
        &["dangerous"],
    );
    reported(
        &JSX,
        &format!("<div innerHTML={{`${{{long}}}${{props.html}}`}} />"),
        &["dangerous"],
    );
    silent(&JSX, &format!("<div innerHTML={{{long}}} />"));
    silent(&JSX, &format!("<div innerHTML={{{long} + H}} />"));
    let bound = format!(
        "{PRELUDE}const LONG = {long};\nexport const App = (props) => <div innerHTML={{LONG}} />;\n"
    );
    assert!(run(&JSX, &bound).is_empty());
    let bound = format!(
        "{PRELUDE}const LONG = {long};\nexport const App = (props) => <div innerHTML={{LONG + props.html}} />;\n"
    );
    assert_eq!(run(&JSX, &bound).len(), 1);
}

/// sol-pr20 (TS2322 duplicated): where TypeScript may check the file, nothing is reported unless
/// it is known to accept the value.
#[test]
fn nothing_typescript_rejects() {
    let rejected = Setup {
        accepted: Some(Answer::No),
        ..TYPED
    };
    let source = "<div innerHTML={props.html} />";
    silent(&TSX, source);
    silent(&rejected, source);
    reported(&TYPED, source, &["dangerous"]);
    let html = "export const View = (html: () => string) => <div innerHTML={html} />;\n";
    assert!(run(&rejected, html).is_empty());
    assert!(run(&TSX, html).is_empty());
    // sol-pr20-r2 5: the conflict goes through the same gate.
    let html =
        "export const View = (html: () => string) => <div innerHTML={html}><b>kid</b></div>;\n";
    assert!(run(&rejected, html).is_empty());
    assert!(run(&TSX, html).is_empty());
    // Dangerous; no conflict: what a value from elsewhere prints is not known.
    assert_eq!(run(&TYPED, html).len(), 1);
    let conflict = "<div innerHTML={H}><b>kid</b></div>";
    silent(&TSX, conflict);
    silent(&rejected, conflict);
    reported(&TYPED, conflict, &["conflict"]);
    // A string written in place is a value TypeScript takes: reported unless it is known to
    // reject the attribute.
    let in_place = "<div innerHTML=\"<b>x</b>\"><b>kid</b></div>";
    reported(&TSX, in_place, &["conflict"]);
    reported(&TYPED, in_place, &["conflict"]);
    silent(&rejected, in_place);
    // An element TypeScript does not know (TS2339 at the tag) is another finding: the report
    // on the attribute stands.
    reported(&TSX, "<invalidtag innerHTML=\"hello\" />", &["not-html"]);
}

/// Reported only where the two contents are proven to differ (#73): what the children print is
/// known (`children_markup`), and every value `innerHTML` can hold leaves other content
/// (`print::content_differs`).
#[test]
fn children_conflicts() {
    for jsx in [
        "<div innerHTML=\"<b>x</b>\">{null}</div>",
        "<div innerHTML=\"<b>x</b>\">{false}</div>",
        "<div innerHTML=\"<b>x</b>\">{TEXT}</div>",
        "<div innerHTML={undefined}><b>kid</b></div>",
        "<div innerHTML={undefined}>{null}</div>",
        "<div innerHTML=\"<b>x</b>\" children={null} />",
        "<div innerHTML=\"<b>x</b>\" children=\"plain\" />",
        "<div innerHTML={c() ? \"<b>x</b>\" : null}><b>y</b></div>",
        "<p innerHTML=\"x\">y</p>",
        "<section innerHTML=\"x\"><b>y</b></section>",
        "<span innerHTML=\"x\"><b>y</b></span>",
        // A `ref` elsewhere does not count (the element's own does: below).
        "<div><i ref={props.ref} /><div innerHTML=\"<b>x</b>\"><b>kid</b></div></div>",
        // The browser drops `textContent` beside JSX children, and writes innerHTML.
        "<div innerHTML=\"<b>x</b>\" textContent=\"t\"><b>kid</b></div>",
        "<div textContent=\"t\" innerHTML=\"<b>x</b>\"><b>kid</b></div>",
        // sol-pr20-r2 7: `""` and `null` clear the children in the browser; the server keeps
        // them.
        "<div innerHTML=\"\"><b>kid</b></div>",
        "<div innerHTML={null}><b>kid</b></div>",
        "<div innerHTML=\"\">kid</div>",
        // Markup that is not what the children write.
        "<div innerHTML=\"<b>x</b>\"><b>y</b></div>",
        "<div innerHTML=\"<i>x</i>\"><b>x</b></div>",
        "<div innerHTML=\"<b>x</b>\"><b>x</b> </div>",
        // Only the last of repeated attributes is the browser's.
        "<div innerHTML=\"<b>x</b>\" innerHTML=\"<i>y</i>\"><b>kid</b></div>",
        // #236: no rebuilt formatting element makes these agree. A copy wraps the children's
        // text whole (another text, an element that is no formatting one, children holding an
        // element); a phrasing element's own start tag rebuilds the copy around the element,
        // not inside it.
        "<div innerHTML=\"<b>y</b>\">x</div>",
        "<div innerHTML=\"<span>x</span>\">x</div>",
        "<div innerHTML=\"<b>x</b>\">x<i>y</i></div>",
        "<div innerHTML=\"x\"><b>x</b></div>",
        "<span innerHTML=\"<b>x</b>\">x</span>",
        "<b innerHTML=\"<i>x</i>\">x</b>",
        "<section><i innerHTML={\"<b>\"} /><span innerHTML=\"<b>x</b>\">x</span></section>",
    ] {
        let found = kinds(&JSX, jsx);
        assert!(found.contains(&"conflict"), "{jsx}: {found:?}");
    }
    let found = reports(&JSX, &module("<div innerHTML={H}><b>kid</b></div>"));
    assert_eq!(found[0].1, "innerHTML={H}");
    // No fix: the children render.
    assert_eq!(found[0].2, "");
    // One report per element, on the attribute the browser keeps.
    let found = reports(
        &JSX,
        &module("<div innerHTML=\"<b>x</b>\" innerHTML=\"<i>y</i>\"><b>kid</b></div>"),
    );
    let conflicts: Vec<_> = found
        .iter()
        .filter(|(kind, ..)| *kind == "conflict")
        .collect();
    assert_eq!(conflicts.len(), 1, "{found:?}");
    assert_eq!(conflicts[0].1, "innerHTML=\"<i>y</i>\"");
}

#[test]
fn contents_that_agree_are_not_conflicts() {
    for jsx in [
        // #73: `""` and `null` beside children that render nothing, and the same text.
        "<div innerHTML=\"\">{null}</div>",
        "<div innerHTML=\"\">{false}</div>",
        "<div innerHTML=\"\">{true}</div>",
        "<div innerHTML={null}>{null}</div>",
        "<div innerHTML=\"\" children={null} />",
        "<div innerHTML=\"x\">{\"x\"}</div>",
        "<div innerHTML={7}>7</div>",
        "<div innerHTML={undefined}>undefined</div>",
        "<div innerHTML=\"<b>x</b>\"><b>x</b>{null}</div>",
        // A number the constants fold into a string is spelled as JavaScript spells it: the
        // even digit of a tie (`format_number`; Rust's own digits give `...0.3`).
        "<div innerHTML={`${1000000000000000.25}`}>1000000000000000.2</div>",
        // The server writes innerHTML: white space across lines and a comment are no children.
        "<div innerHTML=\"<b>x</b>\">\n</div>",
        "<div innerHTML=\"<b>x</b>\">{/* c */}</div>",
        // sol-pr20 (content agrees).
        "<div innerHTML=\"\">\n</div>",
        "<div children={null} innerHTML=\"<b>kept</b>\" />",
        // Bare: an attribute, not content; `false` folds away (the browser writes nothing).
        "<div innerHTML><b>kid</b></div>",
        "<div innerHTML={false}><b>kid</b></div>",
        // sol-pr20-r2 7: the same markup as the children write, and its siblings.
        "<div innerHTML=\"<b>x</b>\"><b>x</b></div>",
        "<div innerHTML={H}><b>x</b></div>",
        "<div innerHTML=\"hello\">hello</div>",
        "<p innerHTML=\"a <b>x</b> and <i>y</i> z\">a <b>x</b> and <i>y</i> z</p>",
        "<div innerHTML=\"<b>x</b>\">\n  <b>x</b>\n</div>",
        "<div innerHTML=\"<span></span>\"><span /></div>",
        // `""` and `null` beside children that print nothing.
        "<div innerHTML=\"\">{\"\"}</div>",
        "<div innerHTML={null}>{\"\"}</div>",
        // A later child property is the browser's last writer.
        "<div innerHTML=\"<b>x</b>\" prop:innerHTML=\"<i>y</i>\"><b>kid</b></div>",
        // A spread may write the content.
        "<div {...props} innerHTML=\"<b>x</b>\"><b>kid</b></div>",
        // A component's.
        "<Box innerHTML=\"<b>x</b>\"><b>kid</b></Box>",
    ] {
        let found = kinds(&JSX, jsx);
        assert!(!found.contains(&"conflict"), "{jsx}: {found:?}");
    }
}

/// #73: where the facts do not prove what one side prints, the contents may agree, and nothing
/// is reported (some of these differ at runtime: `solid_equiv/tests/no_innerhtml.rs` records
/// which).
#[test]
fn contents_not_proven_to_differ_are_not_conflicts() {
    for jsx in [
        // A value from elsewhere: it may print what the children print.
        "<div innerHTML={props.html}><b>kid</b></div>",
        // An expression child, a component, a `children` attribute that renders something:
        // the browser inserts them beside `innerHTML`.
        "<div innerHTML=\"<b>x</b>\">{props.kid}</div>",
        "<div innerHTML={null}>{props.kid}</div>",
        "<div innerHTML=\"\"><b>kid</b>{props.kid}</div>",
        "<div innerHTML=\"\">{undefined}</div>",
        "<div innerHTML=\"\">{c() && \"x\"}</div>",
        "<div innerHTML=\"<b>x</b>\"><Box>k</Box></div>",
        "<div innerHTML=\"<b>x</b>\" children={props.kid} />",
        "<div innerHTML=\"\" children={props.kid} />",
        "<div innerHTML=\"<b>x</b>\" children={<b>x</b>} />",
        "<div innerHTML=\"<b>x</b>\" children=\"<b>x</b>\" />",
        "<div innerHTML={H}>{H}</div>",
        // Markup outside the grammar both sides are proven in: nested, attributed, another
        // spelling, an element with parsing rules of its own, a reference.
        "<div innerHTML=\"<b><i>x</i></b>\"><b><i>x</i></b></div>",
        "<div innerHTML=\"<b>x</b>\"><b class=\"c\">x</b></div>",
        "<div innerHTML='<b class=\"a\">x</b>'><b class=\"a\">x</b></div>",
        "<div innerHTML=\"<b >x</b>\"><b>x</b></div>",
        "<div innerHTML=\"<a>x</a>\"><a>x</a></div>",
        "<div innerHTML=\"a &amp; b\">a &amp; b</div>",
        // An element whose content the parser does not read as ordinary content.
        "<table innerHTML=\"<b>x</b>\"><b>x</b></table>",
        // Review of #73, blocker 2: each reported on 7b34d563, and each renders the same tree
        // in the fresh DOM, the parsed SSR and the hydrated DOM under Solid 2.0.4
        // (`solid_equiv/tests/no_innerhtml.rs`). The parser drops a `<pre>`'s leading newline
        // (and a `<textarea>`'s, a `<listing>`'s); a `<select>` drops the tags its options hold;
        // a number's text is JavaScript's, not Rust's; a `ref` may write the content itself.
        "<pre innerHTML=\"<b>same</b>\">{\"\\n\"}<b>same</b></pre>",
        "<pre innerHTML=\"x\">y</pre>",
        "<listing innerHTML=\"x\">y</listing>",
        "<select><option innerHTML=\"same\"><span>same</span></option></select>",
        "<select><div innerHTML=\"same\"><span>same</span></div></select>",
        "<div innerHTML={1000000000000000.25}>1000000000000000.2</div>",
        "<div innerHTML={7}>8</div>",
        "<div innerHTML={0}>{null}</div>",
        "<div innerHTML=\"0\">{0}</div>",
        "<div innerHTML=\"<i>html</i>\" ref={el => { el.innerHTML = \"<b>kid</b>\"; }}><b>kid</b></div>",
        "<div ref={props.ref} innerHTML=\"<b>x</b>\"><b>kid</b></div>",
        // Genuine conflicts the narrower grammar drops (lost recall, by design).
        "<div innerHTML=\"\"><b><i>child</i></b></div>",
        "<div innerHTML=\"<p>html</p>\"><b>child</b></div>",
        // One outcome prints what the children print; a boolean outcome.
        "<div innerHTML={c() ? \"<b>y</b>\" : null}><b>y</b></div>",
        "<div innerHTML={c() && \"<b>a</b>\"}><b>y</b></div>",
        // #236: a formatting element raw markup earlier in the document left in the list of
        // active formatting elements is rebuilt around the server's children (`x` builds
        // `<b>x</b>`), in this module or from another one rendered before it.
        "<section><i innerHTML={\"<b>\"} /><div innerHTML=\"<b>x</b>\">x</div></section>",
        "<section><i innerHTML={\"<u>\"} /><p innerHTML={\"<u>y</u>\"}>y</p></section>",
        "<div innerHTML=\"<b>x</b>\">x</div>",
        "<p innerHTML=\"<strong>a b</strong>\">a b</p>",
        "<h2 innerHTML=\"<em>t</em>\">{\"t\"}</h2>",
        "<div innerHTML=\"<code></code>\">{null}</div>",
        "<div innerHTML={c() ? \"<i>x</i>\" : \"<b>y</b>\"}>x</div>",
    ] {
        let found = kinds(&JSX, jsx);
        assert!(!found.contains(&"conflict"), "{jsx}: {found:?}");
    }
}

#[test]
fn text_written_as_html() {
    let found = reports(&JSX, &module("<p innerHTML=\"Hello\" />"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "not-html");
    assert!(found[0].2.contains("<p textContent=\"Hello\" />"));
    let found = reports(&JSX, &module("<p innerHTML={5} />"));
    assert!(found[0].2.contains("<p textContent={5} />"), "{found:?}");
    let found = reports(&JSX, &module("<p innerHTML={`plain`} class=\"c\" />"));
    assert!(found[0].2.contains("textContent={`plain`}"), "{found:?}");
    // Reported, no fix: another writer of the content, or code that may run with the element
    // before the write (sol-pr20-r2 4: a `ref`, a directive or a spread on it, on an ancestor,
    // a sibling or anywhere in the module; a value written in an effect).
    for jsx in [
        "<p innerHTML=\"Hello\" textContent=\"t\" />",
        "<p {...props} innerHTML=\"Hello\" />",
        "<p innerHTML=\"Hello\" children={props.kid} />",
        "<p ref={props.ref} innerHTML=\"Hello\" />",
        "<p innerHTML=\"Hello\" ref={props.ref} />",
        "<p innerHTML=\"Hello\" ref={(el) => el} />",
        "<p innerHTML=\"Hello\" ref={[props.a, props.b]} />",
        "<p innerHTML=\"Hello\" ref={props.directive(1)} />",
        "<section ref={props.ref}><p innerHTML=\"Hello\" /></section>",
        "<section><i ref={props.ref} /><p innerHTML=\"Hello\" /></section>",
        "<section><p innerHTML=\"Hello\" /><i ref={props.ref} /></section>",
        "<section {...props}><p innerHTML=\"Hello\" /></section>",
        "<section><my-el /><p innerHTML=\"Hello\" /></section>",
        "<><p innerHTML=\"Hello\" /><Box ref={props.ref} /><i ref={props.ref} /></>",
        "<p innerHTML={c() ? \"x\" : \"x\"} />",
        "<p innerHTML={props.c ? \"x\" : \"x\"} />",
    ] {
        let found = reports(&JSX, &module(jsx));
        let text = found.iter().find(|(kind, ..)| *kind == "not-html");
        assert!(
            matches!(text, Some((_, _, fix)) if fix.is_empty()),
            "{jsx}: {found:?}"
        );
    }
    for jsx in [
        // Markup, or a reference the parser may read.
        "<p innerHTML=\"a &amp; b\" />",
        "<p innerHTML=\"a < b\" />",
        // Falsy: a hydratable server writes a falsy `textContent` as a space.
        "<p innerHTML=\"\" />",
        "<p innerHTML={0} />",
        // The parser rewrites a carriage return.
        "<p innerHTML={\"a\\rb\"} />",
        // Not ordinary content.
        "<table innerHTML=\"x\" />",
        "<template innerHTML=\"x\" />",
        "<style innerHTML=\"x\" />",
        "<my-el innerHTML=\"x\" />",
        // Booleans and nullish values render nothing.
        "<p innerHTML={true} />",
    ] {
        let found = kinds(&JSX, jsx);
        assert!(!found.contains(&"not-html"), "{jsx}: {found:?}");
    }
    // A `ref` in another component of the module reaches any element of it.
    let elsewhere = format!(
        "{PRELUDE}export const Other = (props) => <i ref={{props.ref}} />;\nexport const App = (props) => <p innerHTML=\"Hello\" />;\n"
    );
    let found = reports(&JSX, &elsewhere);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].0, found[0].2.as_str()), ("not-html", ""));
    // A string written in place is reported in a checked file with no type layer (TypeScript
    // takes it); a number only where TypeScript is known to accept it.
    reported(&TSX, "<p innerHTML=\"Hello\" />", &["not-html"]);
    silent(&TSX, "<p innerHTML={5} />");
}

/// #361: a quoted attribute's text is the compiler's to read. This compiler and the official
/// `@solidjs/compiler` decode its character references and keep its backslashes; so does
/// `@solidjs/babel-plugin` 2.0.3 in SSR and wherever the value lands in a template, a spread or
/// a component's props. In DOM mode Babel prints the attribute's source text as the JavaScript
/// string of a property it writes (`_el$.innerHTML = "\x3cb\x3ex"`): its escapes are decoded
/// (`<b>x`, markup) and its references are not (`&#72;ello`, which `innerHTML` reads as
/// `Hello` and `textContent` writes as written). `@solidjs/vite-plugin` compiles with Babel, and
/// no host attests which compiler builds the module, unless it is this one (`Host::compiles`).
/// So where the text holds a backslash or a reference the reports that read its value ("not
/// HTML", the conflict) are made only under this compiler. Braces hold a JavaScript string,
/// the same under every compiler.
#[test]
fn quoted_attributes_and_javascript_expressions_follow_their_own_string_syntax() {
    for jsx in [
        r#"<p innerHTML="\x3cb\x3ex" />"#,
        r#"<p innerHTML="\u003cb\u003ex" />"#,
        r#"<p innerHTML="\u{3c}b\u{3e}x" />"#,
        r#"<p innerHTML="\074b\076x" />"#,
        r#"<p innerHTML="a\nb" />"#,
        "<p innerHTML=\"a\\\nb\" />",
        r#"<p innerHTML='\"' />"#,
        r#"<p innerHTML="&#92;x3cb>" />"#,
        r#"<p innerHTML="&#72;ello" />"#,
    ] {
        silent(&JSX, jsx);
        reported(&OURS, jsx, &["not-html"]);
    }
    // Under this compiler the fix keeps what the element shows; under Babel's DOM output
    // `textContent="&#72;ello"` would show the reference as written.
    let source = module(r#"<p innerHTML="&#72;ello" />"#);
    assert_eq!(
        reports(&OURS, &source),
        [(
            "not-html",
            r#"innerHTML="&#72;ello""#.to_owned(),
            module(r#"<p textContent="&#72;ello" />"#)
        )],
    );
    for jsx in [
        r#"<p innerHTML={"\x3cb\x3ex"} />"#,
        r#"<p innerHTML={"\u003cb\u003ex"} />"#,
        r#"<p innerHTML={"\u{3c}b\u{3e}x"} />"#,
        r#"<p innerHTML="&lt;b&gt;x" />"#,
    ] {
        silent(&JSX, jsx);
        silent(&OURS, jsx);
    }
    // A conflict that holds under this compiler (`\x41` against `A`) but not under Babel's
    // DOM output, which writes `A`.
    let conflict = r#"<p innerHTML="\x41">A</p>"#;
    assert!(!kinds(&JSX, conflict).contains(&"conflict"));
    assert!(kinds(&OURS, conflict).contains(&"conflict"));
    let conflict = r#"<p innerHTML="&#65;">B</p>"#;
    assert!(!kinds(&JSX, conflict).contains(&"conflict"));
    assert!(kinds(&OURS, conflict).contains(&"conflict"));
}

#[test]
fn quoted_attribute_values_are_bounded_after_entity_decoding() {
    let encoded = "&#97;".repeat(2_000);
    let jsx = format!(r#"<p innerHTML="{encoded}" />"#);
    reported(&OURS, &jsx, &["not-html"]);
}

#[test]
fn react_form() {
    // sol-pr20-r2 2: reported, never fixed (the migration parses an inert attribute's text as
    // content, which the element's context decides).
    for jsx in [
        r#"<div dangerouslySetInnerHTML={{ __html: "<b>x</b>" }} />"#,
        "<div dangerouslySetInnerHTML={{ __html: H }} />",
        r#"<table dangerouslySetInnerHTML={{ __html: "<p>moved</p>" }} />"#,
        r#"<img dangerouslySetInnerHTML={{ __html: "<b>x</b>" }} />"#,
        "<div dangerouslySetInnerHTML={{ __html: props.html }} />",
        "<div dangerouslySetInnerHTML={{ __html: H }}><b>kid</b></div>",
        "<div dangerouslySetInnerHTML={props.html} />",
        "<div dangerouslySetInnerHTML />",
    ] {
        let found = reports(&JSX, &module(jsx));
        assert_eq!(found.len(), 1, "{jsx}: {found:?}");
        assert_eq!((found[0].0, found[0].2.as_str()), ("react", ""), "{jsx}");
    }
    // TypeScript reports TS2322 there: nothing in a file it may check, unless it accepts it.
    silent(
        &TSX,
        r#"<div dangerouslySetInnerHTML={{ __html: "<b>x</b>" }} />"#,
    );
    reported(
        &TYPED,
        r#"<div dangerouslySetInnerHTML={{ __html: "<b>x</b>" }} />"#,
        &["react"],
    );
}

/// #263, ruling M: reported unless the facts prove the element is never built
/// (`CheckCx::dead`); the conflict where the client build never builds it, the other kinds
/// where neither build does. Each dead form has a twin a token apart that runs, reported.
/// `solid_equiv/tests/no_innerhtml.rs` (`dead_forms_never_build_the_sink`) runs each.
#[test]
fn code_that_never_runs_is_not_reported() {
    const SINKS: [(&str, &str); 5] = [
        ("dangerous", "<div innerHTML={props.html} />"),
        ("dangerous", "<div prop:innerHTML={props.html} />"),
        ("conflict", "<div innerHTML=\"<b>x</b>\"><i>kid</i></div>"),
        ("not-html", "<div innerHTML=\"plain\" />"),
        ("react", "<div dangerouslySetInnerHTML={{ __html: H }} />"),
    ];
    let kinds_in = |setup: &Setup, shape: &str, sink: &str| -> Vec<&'static str> {
        let body = shape.replace("SINK", sink);
        let source = format!(
            "import {{ Show }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nconst H = \"<b>x</b>\";\n{body}\n"
        );
        reports(setup, &source)
            .into_iter()
            .map(|(kind, ..)| kind)
            .collect()
    };
    let lets = |test: &str| {
        format!(
            "export const App = (props) => {{ let v = \"none\"; {test} v = SINK; return <main>{{v}}</main>; }};"
        )
    };
    // (shape, the kinds it reports of [dangerous, `prop:` dangerous, conflict, not-html, react]).
    let shapes: Vec<(String, [bool; 5])> = vec![
        (lets("if (false)"), [false; 5]),
        (lets("if (true)"), [true; 5]),
        ("export const App = (props) => <main><Show when={false}>{SINK}</Show></main>;".into(), [false; 5]),
        ("export const App = (props) => <main><Show when={true}>{SINK}</Show></main>;".into(), [true; 5]),
        ("function unused(props) { return SINK; }\nexport const App = (props) => <main />;".into(), [false; 5]),
        ("export function used(props) { return SINK; }\nexport const App = (props) => <main />;".into(), [true; 5]),
        ("export const App = (props) => { let v = \"none\"; const f = () => { null.x; v = SINK; }; try { f(); } catch {} return <main>{v}</main>; };".into(), [false; 5]),
        ("export const App = (props) => { let v = \"none\"; const f = () => { void null; v = SINK; }; try { f(); } catch {} return <main>{v}</main>; };".into(), [true; 5]),
        // An empty array's callback (D4) needs `Array.prototype` intact (F4). The plain
        // JSX string, React's inert attribute and markup-free text spelled in place (#232
        // part A) leave it intact; markup or a value not spelled in place may run code.
        ("export const App = (props) => <main>{[].map(() => SINK)}</main>;".into(), [true, true, true, false, false]),
        ("export const App = (props) => <main>{[1].map(() => SINK)}</main>;".into(), [true; 5]),
        ("const W = (p) => <p />;\nexport const App = (props) => <main><W>{SINK}</W></main>;".into(), [false; 5]),
        ("const W = (p) => <p>{p.children}</p>;\nexport const App = (props) => <main><W>{SINK}</W></main>;".into(), [true; 5]),
        // A module that throws at load, where no bundler is attested: webpack under its
        // defaults hands a later import the exports of a module that threw (`throws_at_load`).
        ("export function C(props) { return SINK; }\nnull.x;".into(), [true; 5]),
        // #355: a native element's `children` attribute it does not render (beside JSX
        // children, or shadowed by a later one) is dropped unevaluated by every build, with a
        // component only it renders; the one it renders is built.
        ("export const App = (props) => <main children={SINK}>real</main>;".into(), [false; 5]),
        ("export const App = (props) => <main children={SINK} />;".into(), [true; 5]),
        ("export const App = (props) => <main children={SINK} children={null} />;".into(), [false; 5]),
        ("export const App = (props) => <main children={null} children={SINK} />;".into(), [true; 5]),
        ("export const App = (props) => <main children={(void 0, SINK)}>real</main>;".into(), [false; 5]),
        ("const W = (p) => SINK;\nexport const App = (props) => <main children={<W />}>real</main>;".into(), [false; 5]),
        ("const W = (p) => SINK;\nexport const App = (props) => <main children={<W />} />;".into(), [true; 5]),
        // Not dropped by every build: beside children that render nothing (official 2.0.3 drops
        // it, ours renders it), a bare `children` after it (official's server drops it), a
        // spread (the DOM's `spread` takes it as a prop), a component's (a prop).
        ("export const App = (props) => <main children={SINK}>{/* c */}</main>;".into(), [true; 5]),
        ("export const App = (props) => <main children={SINK} children />;".into(), [true; 5]),
        ("export const App = (props) => <main {...props} children={SINK}>real</main>;".into(), [true; 5]),
        ("const W = (p) => <p />;\nexport const App = (props) => <W children={SINK}>real</W>;".into(), [false; 5]),
        // A component's `ref` that is no ref target (not a function, an array, a call, `this`,
        // an identifier or a member): every build drops it unevaluated, as official 2.0.3 and
        // the Babel plugin do; one it applies is built.
        ("const W = (p) => <p />;\nexport const App = (props) => <W ref={SINK} />;".into(), [false; 5]),
        ("const W = (p) => <p />;\nexport const App = (props) => <W ref={(0, SINK)} />;".into(), [false; 5]),
        ("const W = (p) => <p />;\nexport const App = (props) => <W ref={props.c ? SINK : undefined} />;".into(), [false; 5]),
        ("const W = (p) => <p />;\nexport const App = (props) => <W {...props} ref={SINK} />;".into(), [false; 5]),
        ("const W = (p) => <p />;\nexport const App = (props) => <W ref={[SINK]} />;".into(), [true; 5]),
        // Never built by the client: the conflict and `prop:innerHTML` (the browser's writes)
        // are not reported, the rest is (the server prints it).
        (lets("if (isServer)"), [true, false, false, true, true]),
        (lets("if (!isServer)"), [true; 5]),
    ];
    for (shape, expected) in &shapes {
        for ((kind, sink), reported) in SINKS.iter().zip(expected) {
            let expected: &[&str] = if *reported { &[*kind] } else { &[] };
            assert_eq!(kinds_in(&JSX, shape, sink), expected, "{shape} with {sink}");
        }
    }
    // A module that throws at load, where the host attests Vite (whose loaders rethrow a module
    // that threw) and the module imports only Solid's packages, is never imported: its exports
    // never run. One that imports a module of the project may be in an import cycle, whose other
    // module runs first and may call the export (a hoisted function before the throw, an arrow
    // in a deferred call): reported (`solid_equiv`'s `dead_cycle_runs_an_export`).
    for (shape, reported) in [
        ("export function C(props) { return SINK; }\nnull.x;", false),
        ("export const C = (props) => SINK;\nnull.x;", false),
        (
            "import \"./b\";\nexport function C(props) { return SINK; }\nnull.x;",
            true,
        ),
        (
            "import \"./b\";\nexport const C = (props) => SINK;\nnull.x;",
            true,
        ),
    ] {
        for (kind, sink) in SINKS {
            let expected: &[&str] = if reported { &[kind] } else { &[] };
            assert_eq!(
                kinds_in(&VITE, shape, sink),
                expected,
                "Vite: {shape} with {sink}"
            );
        }
    }
}

/// sol-pr20 (pragmas): TypeScript reads the last leading pragma, the whole name, only in line
/// comments, before the first token (a directive prologue included).
#[test]
fn pragmas_as_typescript_reads_them() {
    let view =
        "export const View = () => <div dangerouslySetInnerHTML={{ __html: \"<b>x</b>\" }} />;\n";
    let unchecked = format!("// @ts-nocheck\n{view}");
    assert_eq!(run(&TSX, &unchecked).len(), 1, "{unchecked}");
    for pragma in [
        "// @ts-nocheck\n// @ts-check\n",
        "/* @ts-nocheck */\n",
        "// @ts-nocheck-reason\n",
        "\"use strict\";\n// @ts-nocheck\n",
    ] {
        let source = format!("{pragma}{view}");
        assert!(run(&TSX, &source).is_empty(), "{source}");
    }
}

#[test]
fn linear() {
    let check = |source: &String| run(&JSX, source).len();
    assert_linear(
        "no-innerhtml: innerHTML elements",
        1_000,
        |n| {
            let elements: String = (0..n)
                .map(|i| match i % 4 {
                    0 => format!("<p innerHTML={{props.h{i}}} />"),
                    1 => format!("<p innerHTML=\"text {i}\" />"),
                    2 => format!("<p innerHTML={{c() ? H : ICONS.home}}><b>{i}</b></p>"),
                    _ => "<p dangerouslySetInnerHTML={{ __html: H }} />".to_owned(),
                })
                .collect();
            module(&format!("<div>{elements}</div>"))
        },
        check,
    );
    // #316: in an opaque module, n exported components each holding sinks and nested
    // functions: the exports found once, each sink two binary searches.
    assert_linear(
        "no-innerhtml: global reads in an opaque module",
        500,
        |n| {
            let components: String = (0..n)
                .map(|i| {
                    format!(
                        "export const C{i} = () => {{ const f = () => 1; const g = () => 2; return <div><p innerHTML={{location.hash + \"{i}\"}} /><p innerHTML={{`${{window.name}}`}} /></div>; }};\n"
                    )
                })
                .collect();
            format!("eval(\"1\");\n{components}")
        },
        |source| {
            let found = run(&JSX, source).len();
            assert!(found > 0);
            found
        },
    );
    // #73: proven conflicts, each element's markup and value compared once.
    assert_linear(
        "no-innerhtml: proven conflicts",
        1_000,
        |n| {
            let elements: String = (0..n)
                .map(|i| format!("<p innerHTML=\"<b>x{i}</b>\">y {i}<i>z</i>{{null}}</p>"))
                .collect();
            module(&format!("<div>{elements}</div>"))
        },
        check,
    );
    assert_linear(
        "no-innerhtml: children of one element",
        2_000,
        |n| {
            let children: String = (0..n)
                .map(|i| format!("<b>{i}</b>{{props.k{i}}}"))
                .collect();
            module(&format!("<div innerHTML={{props.html}}>{children}</div>"))
        },
        check,
    );
    // A left chain within the depth gate, then past it (the constants opaque, `CheckCx::depth`:
    // nothing is known of where the value comes from, so nothing is reported). Each prefix's
    // text is kept by node: from n = 10 it is short enough to be copied whole (#87: the copy
    // is now bounded by the part it adds).
    for (n, reported) in [(10, 1), (50, 1), (300, 0)] {
        let chain = |n: usize| {
            let chain: String = (0..n).map(|i| format!("\"a{i}\" + ")).collect();
            module(&format!("<div innerHTML={{{chain}props.x}} />"))
        };
        assert_eq!(run(&JSX, &chain(n)).len(), reported);
        assert_linear("no-innerhtml: a long chain of constants", n, chain, check);
    }
    // sol-pr20 (quadratic fold): right-nested, as deep as the parser takes in a debug build.
    assert_linear(
        "no-innerhtml: a right-nested chain of constants",
        60,
        |n| {
            let chain: String = (0..n).map(|i| format!("\"a{i}\" + (")).collect();
            let close: String = ")".repeat(n);
            module(&format!("<div innerHTML={{{chain}props.x{close}}} />"))
        },
        check,
    );
    // sol-pr20-r2 6: repeated attributes beside a child (the conflict is asked once per
    // element), as markup, as text and as dynamic values.
    for (name, attribute) in [
        ("markup", "innerHTML=\"<i>a</i>\""),
        ("text", "innerHTML=\"text\""),
        ("dynamic", "innerHTML={props.html}"),
        ("react", "dangerouslySetInnerHTML={{ __html: H }}"),
        ("prop", "prop:innerHTML={H}"),
    ] {
        for child in ["<b>x</b>", ""] {
            assert_linear(
                &format!("no-innerhtml: repeated attributes ({name}, child {child:?})"),
                500,
                |n| {
                    let attributes = format!(" {attribute}").repeat(n);
                    module(&format!("<main{attributes}>{child}</main>"))
                },
                check,
            );
        }
    }
    assert_linear(
        "no-innerhtml: repeated children attributes",
        500,
        |n| {
            let attributes = " children={props.kid}".repeat(n);
            module(&format!("<main innerHTML=\"<i>a</i>\"{attributes} />"))
        },
        check,
    );
    assert_linear(
        "no-innerhtml: children that are the innerHTML's markup",
        500,
        |n| {
            let children = "<b>x</b>".repeat(n);
            module(&format!("<main innerHTML=\"{children}\">{children}</main>"))
        },
        check,
    );
    // Nested elements each with `innerHTML` and children: each asks what two levels print
    // (as deep as the parser takes in a debug build).
    assert_linear(
        "no-innerhtml: nested conflicts",
        12,
        |n| {
            module(&format!(
                "{}<b>x</b>{}",
                "<div innerHTML=\"<b>x</b>\">".repeat(n),
                "</div>".repeat(n)
            ))
        },
        check,
    );
    // Ruling P: closed signals, stores, functions and forwarded props, each sink's leaf
    // judged against facts found once per module; many tags of one forwarding component.
    let closed_check = |source: &String| closed_kinds(source).len();
    let closed_module = |n: usize| {
        let mut body = String::new();
        for i in 0..n {
            body.push_str(&format!(
                    "const [s{i}, set{i}] = createSignal(\"<b>{i}</b>\");\nconst [t{i}] = createStore({{ h: \"<i>{i}</i>\" }});\nconst f{i} = () => \"<u>{i}</u>\";\nfunction C{i}(props) {{ return <p innerHTML={{props.h}} />; }}\n"
                ));
        }
        let sinks: String = (0..n)
                .map(|i| format!("<p onClick={{() => set{i}(\"x\")}} innerHTML={{s{i}() + t{i}.h + f{i}()}} /><C{i} h={{s{i}()}} /><C{i} h=\"<b/>\" />"))
                .collect();
        format!("{body}export const App = () => <div>{sinks}</div>;")
    };
    assert_eq!(closed_check(&closed_module(4)), 0, "{}", closed_module(4));
    assert_linear(
        "no-innerhtml: module-closed literals",
        300,
        closed_module,
        closed_check,
    );
    let forwarding = |n: usize| {
        let tags: String = (0..n)
            .map(|i| format!("<Html content={{\"<b>{i}</b>\"}} a{i}={{{i}}} />"))
            .collect();
        format!(
            "function Html(props) {{ return <p innerHTML={{props.content}} />; }}\nexport const App = () => <div>{tags}</div>;"
        )
    };
    assert_eq!(closed_check(&forwarding(4)), 0, "{}", forwarding(4));
    // Review of P, B1: many sinks of one forwarding component, beside as many of its tags:
    // each sink's leaf asks the component's sites once in all, not once per leaf.
    let sinks_and_tags = |n: usize| {
        let sinks: String = (0..n).map(|_| "<p innerHTML={props.c} />").collect();
        let tags: String = (0..n).map(|_| "<Html c=\"<b/>\" />").collect();
        format!(
            "function Html(props) {{ return <div>{sinks}</div>; }}\nexport const App = () => <div>{tags}</div>;"
        )
    };
    assert_eq!(closed_check(&sinks_and_tags(4)), 0, "{}", sinks_and_tags(4));
    assert_linear(
        "no-innerhtml: sinks of a forwarding component beside its tags",
        1_000,
        sinks_and_tags,
        closed_check,
    );
    assert_linear(
        "no-innerhtml: tags of one forwarding component",
        1_000,
        forwarding,
        closed_check,
    );
    assert_linear(
        "no-innerhtml: spreads",
        1_000,
        |n| {
            let spreads: String = (0..n).map(|i| format!(" {{...props.s{i}}}")).collect();
            module(&format!(
                "<div{spreads} innerHTML=\"<b>x</b>\"><b>kid</b></div>"
            ))
        },
        check,
    );
}

/// Whole modules each fix applies to (the fix check, `solid_fuzz`, reads every string literal
/// of these tests as a module): one report each, with its fix.
const FIXED: &[&str] = &[
    "export const A = () => <p innerHTML=\"Hello\" />;\n",
    "export const A = () => <span innerHTML={\"a > b\"} />;\n",
    "export const A = () => <td innerHTML={`cell`} />;\n",
    "export const A = (props) => <p id={props.id} innerHTML={-1.5} />;\n",
    "export const A = () => <svg innerHTML=\"text\" />;\n",
];

/// The fix-offer gate (#232 part A): F4 takes only markup-free text or a number spelled in
/// place in `innerHTML` for no code; a binding's value (`innerHTML={T}`) leaves the module
/// opaque, and the fix is withheld (the report stays).
#[test]
fn a_binding_in_innerhtml_withholds_the_fix() {
    let source = "const T = \"plain\";\nexport const A = () => <h1 innerHTML={T} class=\"t\" />;\n";
    let diagnostics = run(&JSX, source);
    assert_eq!(diagnostics.len(), 1, "{source}: {diagnostics:#?}");
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
}

#[test]
fn every_fix_applies_once() {
    for source in FIXED {
        let diagnostics = run(&JSX, source);
        assert_eq!(diagnostics.len(), 1, "{source}: {diagnostics:#?}");
        let fix = diagnostics[0].suggestions.first().expect("a fix");
        let fixed = fix.apply(source);
        assert!(run(&JSX, &fixed).is_empty(), "{fixed}");
    }
}

/// The kinds reported on a whole module (not wrapped by [`module`]).
fn module_kinds(setup: &Setup, source: &str) -> Vec<&'static str> {
    reports(setup, source)
        .into_iter()
        .map(|(kind, ..)| kind)
        .collect()
}

fn opaque_eval_reports(eval: &str) -> Vec<&'static str> {
    module_kinds(
        &JSX,
        &format!("{eval}\nexport const C = () => <div innerHTML={{location.hash}} />;\n"),
    )
}

#[test]
fn opaque_eval_var_is_silent() {
    assert!(opaque_eval_reports(r#"eval("var location = 1");"#).is_empty());
}

#[test]
fn opaque_eval_function_is_silent() {
    assert!(opaque_eval_reports(r#"eval("function location(){}");"#).is_empty());
}

#[test]
fn opaque_eval_non_literal_is_silent() {
    assert!(opaque_eval_reports("eval(s);").is_empty());
}

#[test]
fn opaque_eval_literal_reports() {
    assert_eq!(opaque_eval_reports(r#"eval("1");"#), ["dangerous"]);
}

#[test]
fn opaque_eval_lexical_declaration_is_silent() {
    // Only code that cannot certainly throw counts as inert; a declaration is not admitted
    // (`eval("let x; let x;")` throws, so would a strict-mode early error in one).
    assert!(opaque_eval_reports(r#"eval("let x = 1");"#).is_empty());
}

#[test]
fn opaque_eval_that_may_throw_is_silent() {
    // A throwing string stops the module before the export runs (#316 review follow-up).
    for source in [
        r#"eval("throw 1");"#,
        r#"eval("null.x");"#,
        r#"eval("010");"#,
        r#"eval("u"); let u;"#,
        r#"const f = () => { throw 1 }; eval("f()");"#,
    ] {
        assert_eq!(opaque_eval_reports(source), [] as [&str; 0], "{source}");
    }
}

#[test]
fn opaque_eval_checks_all_calls_and_parses_the_cooked_source() {
    for source in [
        r#"eval("if (true) { function location() {} }");"#,
        r#"eval("class Location {}");"#,
        r#"eval("for (var location of []) {}");"#,
        r#"eval("\x76ar location = 1");"#,
        r#"eval(`var location = 1`);"#,
        r#"eval("var {");"#,
        r#"eval("eval(code)");"#,
        r#"eval("with ({}) {}");"#,
        r#"eval("1"); eval(s);"#,
        r#"eval(s); eval("1");"#,
        r#"eval("1"); const run = () => eval(s);"#,
        r#"(0, eval)("var location = 1");"#,
        r#"(0, eval)(s);"#,
        r#"(eval(s), eval)("1");"#,
        r#"eval("1", eval(s));"#,
        r#"eval("1"); eval`1`;"#,
        // Declarations are not admitted as inert (they may throw).
        r#"eval("const x = 'var'; /* function f() {} */ x");"#,
        r#"eval("1"); (0, eval)(`let x = 1`);"#,
        r#"eval("1"); new Function(s);"#,
        r#"eval("1"); const run = eval; run(s);"#,
        r#"eval("1"); globalThis["eval"](s);"#,
    ] {
        assert_eq!(opaque_eval_reports(source), [] as [&str; 0], "{source}");
    }
    for source in [r#"eval(`1`);"#, r#"(0, eval)("1");"#, r#"eval?.("1");"#] {
        assert_eq!(opaque_eval_reports(source), ["dangerous"], "{source}");
    }
}

#[test]
fn opaque_eval_deep_source_is_silent() {
    let malformed = format!(r#"eval("{}");"#, "[".repeat(512));
    assert!(opaque_eval_reports(&malformed).is_empty());

    let source = format!(r#"eval("{}1{}");"#, "(".repeat(10_000), ")".repeat(10_000));
    assert!(opaque_eval_reports(&source).is_empty());
}

#[test]
fn opaque_eval_report_is_local_to_the_module_and_has_no_fix() {
    let sinks = r#"export const C = () => <div><div innerHTML={location.hash} /><div innerHTML={window.name} /></div>;"#;
    let safe = format!("eval(\"1\");\n{sinks}");
    let unknown = format!("{sinks}\neval(s);");
    for source in [&safe, &unknown, &safe] {
        let diagnostics = run(&JSX, source);
        assert_eq!(diagnostics.len(), if source == &safe { 2 } else { 0 });
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.suggestions.is_empty())
        );
    }
}

/// #316: literal evals that cannot declare in sloppy code keep the global-read report on
/// reachable elements of exported functions.
#[test]
fn an_opaque_module_keeps_a_value_read_from_a_global() {
    for source in [
        // The issue's reproducer.
        "eval(\"1\");\nexport const C = () => <div innerHTML={window.location.hash} />;\n",
        "export const C = () => <div innerHTML={location.hash} />;\neval(\"1\");\n",
        "eval(\"1\");\nexport const C = function () { const x = 1; return <div innerHTML={document.cookie} />; };\n",
        "eval(\"1\");\nexport default function () { return <main><div innerHTML={payload} /></main>; }\n",
        "eval(\"1\");\nexport default () => <div prop:innerHTML={location.hash} />;\n",
        "eval(\"1\");\nconst C = () => <div innerHTML={location?.hash} />;\nexport { C };\n",
        "eval(\"1\");\nconst C = () => <div innerHTML={window[\"name\"]} />;\nexport default C;\n",
        "eval(\"1\");\nexport const C = () => <div innerHTML={\"<p>\" + location.hash} />;\n",
        "eval(\"1\");\nexport const C = () => <div innerHTML={`<p>${location.hash}</p>`} />;\n",
        "eval(\"1\");\nexport const C = () => <div innerHTML={(0, location.hash)} />;\n",
        // A literal condition still folds.
        "eval(\"1\");\nexport const C = () => <div>{true && <div innerHTML={location.hash} />}</div>;\n",
    ] {
        assert_eq!(module_kinds(&JSX, source), ["dangerous"], "{source}");
    }
    // `.tsx`: the wrappers TypeScript adds run nothing.
    let typed =
        "eval(\"1\");\nexport const C = () => <div innerHTML={(location as any).hash!} />;\n";
    assert_eq!(module_kinds(&TYPED, typed), ["dangerous"], "{typed}");
}

/// #316: what stays silent in an opaque module: whatever rests on a claim `eval` may break, or
/// on facts the module's opacity hides (a `const`'s value, the call graph, a condition).
#[test]
fn an_opaque_module_withdraws_what_eval_may_break() {
    for source in [
        // Eval can declare within a function too in sloppy output. A reference to eval can escape.
        "export const C = () => { eval(\"var location = { hash: '' }\"); return <div innerHTML={location.hash} />; };",
        "const ev = globalThis.eval; const eval2 = ev;\nexport const C = () => <div innerHTML={(eval, location.hash)} />;\n",
        "import { location } from \"./html\";\neval(\"1\");\nexport const C = () => <div innerHTML={location.hash} />;\n",
        // The module's own text, a parameter, a `let`, a call, an import.
        "const H = \"<b>x</b>\";\neval(\"1\");\nexport const C = () => <div innerHTML={H} />;\n",
        "eval(\"1\");\nexport const C = (props) => <div innerHTML={props.html} />;\n",
        "let h = \"<b>x</b>\";\neval(\"1\");\nexport const C = () => <div innerHTML={h} />;\n",
        "eval(\"1\");\nexport const C = () => <div innerHTML={decodeURIComponent(location.hash)} />;\n",
        "import { html } from \"./html\";\neval(\"1\");\nexport const C = () => <div innerHTML={html} />;\n",
        "import styles from \"./a.module.css\";\neval(\"1\");\nexport const C = () => <div innerHTML={styles.home} />;\n",
        // Globals no program writes, and `arguments`.
        "eval(\"1\");\nexport const C = () => <div innerHTML={undefined} />;\n",
        "eval(\"1\");\nexport const C = () => <div innerHTML={NaN} />;\n",
        "eval(\"1\");\nexport function C() { return <div innerHTML={arguments[0]} />; }\n",
        // A condition the opaque constants do not fold (a `const` would, eval or not).
        "const OFF = false;\neval(\"1\");\nexport const C = () => <div>{OFF && <div innerHTML={location.hash} />}</div>;\n",
        "const OFF = false;\neval(\"1\");\nexport const C = () => <div innerHTML={OFF ? location.hash : \"\"} />;\n",
        "eval(\"1\");\nexport const C = () => <div innerHTML={location.hash || \"\"} />;\n",
        "const OFF = false;\neval(\"1\");\nexport function C() { if (OFF) return null; return <div innerHTML={location.hash} />; }\n",
        // A literal condition that rules it out.
        "eval(\"1\");\nexport const C = () => <div>{false && <div innerHTML={location.hash} />}</div>;\n",
        // In a component's children: the component decides whether to read them.
        "import { Show } from \"solid-js\";\neval(\"1\");\nexport const C = () => <Show when={false}><div innerHTML={location.hash} /></Show>;\n",
        // A function the module does not export (it may never be called), a nested one, a
        // class's field, a default.
        "eval(\"1\");\nconst C = () => <div innerHTML={location.hash} />;\n",
        "eval(\"1\");\nexport const C = () => { const f = () => <div innerHTML={location.hash} />; return null; };\n",
        "eval(\"1\");\nexport const C = () => { class K { x = <div innerHTML={location.hash} />; } return null; };\n",
        "eval(\"1\");\nexport const C = (x = <div innerHTML={location.hash} />) => null;\n",
        // An exported binding the module writes, or one that is no `const`.
        "eval(\"1\");\nexport function C() { return <div innerHTML={location.hash} />; }\nC = () => null;\n",
        "eval(\"1\");\nexport let C = () => <div innerHTML={location.hash} />;\n",
        // A function declaration: a string `eval` runs may rebind it (`C = () => null`), and
        // the importers read the binding (or its value when `export default C;` runs).
        "eval(\"1\");\nexport function C() { return <div innerHTML={location.hash} />; }\n",
        "eval(\"C = () => null\");\nexport function C() { return <div innerHTML={location.hash} />; }\n",
        "eval(\"1\");\nfunction C() { return <div innerHTML={location.hash} />; }\nexport { C };\n",
        "eval(\"1\");\nfunction C() { return <div innerHTML={location.hash} />; }\nexport default C;\n",
        "eval(\"1\");\nexport default function C() { return <div innerHTML={location.hash} />; }\n",
        // A generator's body runs only as its iterator is driven.
        "eval(\"1\");\nexport const C = function* () { yield <div innerHTML={location.hash} />; };\n",
        "eval(\"1\");\nexport default function* () { yield <div innerHTML={location.hash} />; }\n",
        // After a call of a local function that always throws: certain had `eval` left its
        // binding as written, undecided otherwise (a `const` no string rebinds, a declaration
        // one may).
        "const boom = () => { throw new Error(); };\neval(\"1\");\nexport const C = () => { boom(); return <div innerHTML={location.hash} />; };\n",
        "function boom() { throw new Error(); }\neval(\"1\");\nexport const C = () => { boom(); return <div innerHTML={location.hash} />; };\n",
        "const boom = () => { throw new Error(); };\neval(\"1\");\nboom();\nexport const C = () => <div innerHTML={location.hash} />;\n",
        // After a throw at the module's top level: its body never completes.
        "eval(\"1\");\nexport const C = () => <div innerHTML={location.hash} />;\nthrow new Error();\n",
        // At the module's top level.
        "eval(\"1\");\nexport const node = <div innerHTML={location.hash} />;\n",
        // A void element's children never build.
        "eval(\"1\");\nexport const C = () => <input><div innerHTML={location.hash} /></input>;\n",
    ] {
        assert!(module_kinds(&JSX, source).is_empty(), "{source}");
    }
    // A possible classic script (no `import` nor `export`): sloppy code, where a direct eval
    // may declare a `var` that shadows the global, and `with`.
    for source in [
        "function C() { eval(\"var location = { hash: '' }\"); return <div innerHTML={location.hash} />; }\n",
        "function C() { with ({ location: { hash: \"\" } }) { return <div innerHTML={location.hash} />; } }\n",
    ] {
        let allocator = Allocator::default();
        let parsed = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).is_ok();
        if parsed {
            assert!(module_kinds(&JSX, source).is_empty(), "{source}");
        }
    }
}

/// #316 review probes: declarations a sloppy direct eval hoists into the calling scope,
/// further evaluation and the literal bound all withhold the report.
#[test]
fn opaque_eval_sloppy_declarations_and_the_bound() {
    let at_bound = format!(r#"eval("{}1");"#, " ".repeat(255));
    let past_bound = format!(r#"eval("{}1");"#, " ".repeat(256));
    // The bound counts decoded bytes: 101 of them here.
    let escaped = format!(r#"eval("{}1");"#, r"\x20".repeat(100));
    for source in [
        r#"eval("try { var location = 1 } catch (e) {}");"#,
        r#"eval("try {} catch (e) { var e = 1 }");"#,
        r#"eval("switch (1) { case 1: var location }");"#,
        r#"eval("if (1) function location() {}");"#,
        r#"eval("l: function location() {}");"#,
        r#"eval("async function location() {}");"#,
        r#"eval("for (var k in {}) ;");"#,
        r#"eval("\u0076ar location = 1");"#,
        r#"eval("v\u{61}r location = 1");"#,
        r#"eval(`${"var location = 1"}`);"#,
        r#"eval(String.raw`var location = 1`);"#,
        r#"eval("eval('1')");"#,
        r#"eval("1 <!-- x\nvar location = 1");"#,
        r#"eval("1\n--> x\nvar location = 1");"#,
        r#"eval("() => { var location }");"#,
        r#"eval("1" + "");"#,
        r#"eval();"#,
        r#"eval("1"); window.eval("1");"#,
        r#"eval("1"); eval?.(s);"#,
        r#"eval("1"); Function("1");"#,
        past_bound.as_str(),
    ] {
        assert_eq!(opaque_eval_reports(source), [] as [&str; 0], "{source}");
    }
    for source in [r#"eval('1');"#, at_bound.as_str(), escaped.as_str()] {
        assert_eq!(opaque_eval_reports(source), ["dangerous"], "{source}");
    }
}

/// In a client-only build the browser's `innerHTML` replaces the static children its template
/// holds: they never show (eslint-plugin-solid 0.20.1's invalid #5, #6, #7; twins C2-009 to
/// C2-011). Only where every value leaves another tree than the children (`same_tree`).
#[test]
fn static_children_overwritten_in_a_client_only_build() {
    for jsx in [
        "<div prop1 prop2={2} innerHTML=\"<p>Hello</p><p>world!</p>\"><p>Child element content</p></div>",
        "<div prop1 prop2={2} innerHTML=\"<p>Hello</p><p>world!</p>\">\n  <p>Child element content 1</p>\n  <p>Child element context 2</p>\n</div>",
        "<div prop1 prop2={2} innerHTML=\"<p>Hello</p><p>world!</p>\">{\"Child text content\"}</div>",
        "<div innerHTML={H}><span>a<b>b</b><br /></span><div><p>c<img /></p></div></div>",
    ] {
        reported(&CLIENT_NATIVE, jsx, &["overwritten"]);
        // Not where a server may render or the client hydrate: the conflict's own grammar.
        silent(&JSX, jsx);
    }
    // The conflict's grammar reports this one where a server may render; in a client-only
    // build `main`'s conflict report stays (review 10 of lane B, B9: the overwrite only adds).
    reported(
        &CLIENT_NATIVE,
        "<p innerHTML=\"<b>x</b>\"><em>kid</em> text</p>",
        &["conflict"],
    );
    reported(
        &JSX,
        "<p innerHTML=\"<b>x</b>\"><em>kid</em> text</p>",
        &["conflict"],
    );
    for jsx in [
        // No children, or the same tree.
        "<div innerHTML=\"<p>Hello</p>\" />",
        "<div innerHTML=\"<p>kid</p>\"><p>kid</p></div>",
        "<div innerHTML={\"<p>kid</p>\"}><p>kid</p></div>",
        // A value written in an effect (not final in the render facts' confident core), from
        // elsewhere (reported as dangerous, not as a conflict), or unknown.
        "<section innerHTML={c() ? \"<b>x</b>\" : null}><p>kid</p></section>",
        "<div innerHTML={props.html}><p>kid</p></div>",
        // Children that are not all static: an expression the browser inserts beside it, a
        // component, attributes.
        "<div innerHTML=\"<b>x</b>\">{props.kid}</div>",
        "<div innerHTML=\"<b>x</b>\"><Child /></div>",
        "<div innerHTML=\"<b>x</b>\"><p class=\"k\">kid</p></div>",
        // Something else may write the content: a ref, a spread.
        "<div ref={props.ref} innerHTML=\"<b>x</b>\"><p>kid</p></div>",
        "<div {...props} innerHTML=\"<b>x</b>\"><p>kid</p></div>",
        // A context whose parsing is not ordinary.
        "<table innerHTML=\"<tr></tr>\"><tbody></tbody></table>",
        "<textarea innerHTML=\"x\"><b>y</b></textarea>",
        "<textarea innerHTML=\"a&amp;b\">y</textarea>",
        "<option innerHTML=\"<b>x</b>\">kid</option>",
        // A child the parser may move out of the element (a block in a `p`, a list item, a
        // link), or that is not written into the template (an expression rendering nothing:
        // the compiler still emits its `insert`, after the property write).
        "<p innerHTML=\"<b>x</b>\"><div>kid</div></p>",
        "<p innerHTML=\"<b>x</b>\"><span><p>kid</p></span></p>",
        // An open `p` around the host (review 3 of lane B, B5): the `div` closes it and leaves.
        "<div><p><span innerHTML=\"x\"><div>y</div></span></p></div>",
        "<div innerHTML=\"<b>x</b>\"><ul><li>a</li></ul></div>",
        "<div innerHTML=\"<b>x</b>\"><a>kid</a></div>",
        "<div innerHTML=\"<b>x</b>\">kid{null}</div>",
        "<div innerHTML=\"<b>x</b>\"><i>{false}</i></div>",
        // Not `innerHTML` (the compiler drops `textContent` beside children), or a property
        // spelling.
        "<div textContent=\"x\"><p>kid</p></div>",
        "<div prop:innerHTML=\"<b>x</b>\"><p>kid</p></div>",
        // Text the parser decodes or rewrites.
        "<div innerHTML=\"<b>x</b>\">a &amp; b</div>",
    ] {
        let found = kinds(&CLIENT_NATIVE, jsx);
        assert!(!found.contains(&"overwritten"), "{jsx}: {found:?}");
    }
}

/// Review B4: the template's parser reads a `<pre>`'s, a `<listing>`'s (and a `<textarea>`'s)
/// children after the start tag, which drops one leading newline; `innerHTML`'s fragment parse
/// in the element keeps one (twins `jsx-pre`, `jsx-pre-different`, and the `<div>` and `<pre>`
/// controls, Solid 2.0.4 under jsdom, both compilers). A line feed in the value is the
/// property's text as it is.
#[test]
fn a_leading_newline_in_the_children_of_pre_review_b4() {
    for jsx in [
        "<pre innerHTML=\"<b>x</b>\">{\"\\n\"}<b>x</b></pre>",
        "<listing innerHTML=\"<b>x</b>\">{\"\\n\"}<b>x</b></listing>",
        "<PRE innerHTML=\"<b>x</b>\">{\"\\n\"}<b>x</b></PRE>",
        "<textarea innerHTML=\"x\">{\"\\n\"}x</textarea>",
        "<textarea innerHTML=\"x\">{\"\\nx\"}</textarea>",
        "<pre innerHTML={\"\\n<b>x</b>\"}>{\"\\n\\n\"}<b>x</b></pre>",
        "<listing innerHTML=\"<b>x</b>\">{\"\\n\"}<b>x</b></listing>",
        "<div innerHTML={\"\\n<b>x</b>\"}>{\"\\n\"}<b>x</b></div>",
        // A carriage return, which the parser normalizes: not judged.
        "<div innerHTML={\"\\r<b>x</b>\"}><b>x</b></div>",
    ] {
        let found = kinds(&CLIENT, jsx);
        assert!(
            !found.contains(&"overwritten") && !found.contains(&"conflict"),
            "{jsx}: {found:?}"
        );
    }
    // Reported (where both builds' facts are known, the conflict's report comes first), under
    // an attested compiler (review 10 of lane B, B8).
    for jsx in [
        "<pre innerHTML={\"\\n<b>x</b>\"}>{\"\\n\"}<b>x</b></pre>",
        "<pre innerHTML={\"\\n<b>x</b>\"}><b>x</b></pre>",
        "<div innerHTML={\"\\n<b>x</b>\"}><b>x</b></div>",
        "<pre innerHTML=\"<b>y</b>\">{\"\\n\"}<b>x</b></pre>",
        // Second re-review of B (twin `jsx-leading-newlines`, jsdom, dev and prod): the value's
        // newline stays, the children's goes, in a `<textarea>` and a `<listing>` too.
        "<textarea innerHTML={\"\\nx\"}>{\"\\nx\"}</textarea>",
        // Its RCDATA text replaced by other text (twin `textarea-overwrite`: `textContent` and
        // `value` are `x`, both compilers, dev and prod).
        "<textarea innerHTML=\"x\">y</textarea>",
        "<listing innerHTML={\"\\n<b>x</b>\"}>{\"\\n\"}<b>x</b></listing>",
    ] {
        let found = kinds(&CLIENT_NATIVE, jsx);
        assert!(
            found.contains(&"overwritten") || found.contains(&"conflict"),
            "{jsx}: {found:?}"
        );
    }
}

/// Review 3 of lane B, F1: a `<textarea>`'s RCDATA compared as the parsers decode it, the
/// compiler's template text (JSX text as written, a folded insert or a default value escaped)
/// and the server's (raw, a default escaped), a promoted default value a content source.
#[test]
fn textarea_rcdata_and_default_values_review3_f1() {
    // Reported: the texts differ once decoded.
    for jsx in [
        "<textarea innerHTML=\"x\">y</textarea>",
        "<textarea innerHTML=\"x\">&amp;</textarea>",
        "<textarea innerHTML=\"<b>x</b>\">y</textarea>",
        "<textarea innerHTML=\"x\" defaultValue=\"y\" />",
        "<textarea innerHTML={\"\\nx\"}>{\"\\nx\"}</textarea>",
    ] {
        for setup in [&JSX, &CLIENT_NATIVE] {
            let found = kinds(setup, jsx);
            assert!(
                found.contains(&"conflict") || found.contains(&"overwritten"),
                "{jsx}: {found:?}"
            );
        }
    }
    // Silent: the same text once decoded, no text to overwrite, or a text the facts do not know.
    for jsx in [
        "<textarea innerHTML=\"x\">x</textarea>",
        "<textarea innerHTML=\"&amp;\">&amp;</textarea>",
        "<textarea innerHTML=\"x\" defaultValue=\"x\" />",
        "<textarea innerHTML=\"x\">{\"x\"}</textarea>",
        "<textarea innerHTML=\"&lt;\">{\"<\"}</textarea>",
        "<textarea innerHTML=\"x\">{y()}</textarea>",
        "<textarea innerHTML=\"x\" />",
        "<textarea innerHTML=\"\" />",
    ] {
        for setup in [&JSX, &CLIENT] {
            let found = kinds(setup, jsx);
            assert!(
                !found.contains(&"conflict") && !found.contains(&"overwritten"),
                "{jsx}: {found:?}"
            );
        }
    }
}

/// Review 4 of lane B, R4-B1 and R4-F1: what a compiler writes for a folded `<textarea>` default
/// value and a quoted `innerHTML`'s text. `@solidjs/babel-plugin` 2.0.3 collapses the folded
/// value's whitespace and keeps a quoted text's references raw; this compiler and the native
/// `@solidjs/compiler` 2.0.3 (`@solidjs/vite-plugin` 3.0.x's default) keep the value raw and
/// decode the references (twins `crates/solid_equiv/tests/native_compiler.rs`). With no
/// compiler attested, a value the collapse changes is not compared; under ours or the native
/// one, both read as ours.
#[test]
fn compiler_dependent_texts_review4() {
    for jsx in [
        r#"<textarea innerHTML="x" defaultValue={"\n\nx"} />"#,
        r#"<textarea innerHTML={" x "} defaultValue={"  x  "} />"#,
        r#"<textarea innerHTML={"a b"} defaultValue={"a\n   b"} />"#,
        r#"<textarea innerHTML="x" defaultValue={"a\u00a0b"} />"#,
    ] {
        for setup in [
            &JSX,
            &VITE,
            &CLIENT,
            &Setup {
                client_only: true,
                ..VITE
            },
        ] {
            assert_eq!(kinds(setup, jsx), Vec::<&str>::new(), "{jsx}");
        }
        let ours = kinds(&OURS, jsx);
        assert!(!ours.is_empty(), "{jsx}");
        assert_eq!(kinds(&NATIVE, jsx), ours, "{jsx}");
        assert_eq!(
            kinds(
                &Setup {
                    client_only: true,
                    ..NATIVE
                },
                jsx
            ),
            kinds(
                &Setup {
                    client_only: true,
                    ..OURS
                },
                jsx
            ),
            "{jsx}"
        );
    }
    // A single space between non-space characters: every compiler writes it as is.
    let plain = r#"<textarea innerHTML="x" defaultValue={"a b"} />"#;
    assert_eq!(kinds(&CLIENT_NATIVE, plain), ["overwritten"]);
    // Review 10 of lane B, B8: no compiler attested (a Babel transform may drop the
    // attribute): no overwrite proven.
    assert_eq!(kinds(&CLIENT, plain), Vec::<&str>::new());
    // R4-F1: a quoted text holding a reference reads as ours under the native compiler (it
    // decodes `&amp;lt;` to `&lt;`, which the textarea's RCDATA reads as `<`).
    for (jsx, expected) in [
        (r#"<textarea innerHTML="&amp;lt;">&lt;</textarea>"#, &[][..]),
        (
            r#"<textarea innerHTML="&amp;lt;">x</textarea>"#,
            &["conflict"][..],
        ),
    ] {
        assert_eq!(kinds(&VITE, jsx), Vec::<&str>::new(), "{jsx}");
        assert_eq!(kinds(&OURS, jsx), expected, "{jsx}");
        assert_eq!(kinds(&NATIVE, jsx), expected, "{jsx}");
    }
}
