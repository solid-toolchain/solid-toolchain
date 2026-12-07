//! Fact M2, events never delivered (`CheckCx::never_delivered`, `solid_semantic::delivery`):
//! each basis it claims, beside a twin one token apart it does not; the reach gate; the host's
//! builds; the cost. `solid_equiv`'s `delivery` runs both under jsdom and Solid 2.0.4.

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// Reports `key Y` (never delivered) or `key -` for each handler written
/// `name={() => m("key")}`, in source order.
struct Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "test/never-delivered"
    }
    fn description(&self) -> &'static str {
        "the never-delivered fact at each marked handler"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("={() => m(\"") {
            let equals = at + offset;
            let start = source[..equals]
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == ':'))
                .unwrap()
                + 1;
            let key_start = equals + "={() => m(\"".len();
            let key_end = source[key_start..].find('"').unwrap() + key_start;
            let end = key_end + "\")}".len();
            let span = Span::new(start as u32, end as u32);
            let answer = if cx.never_delivered(span) { 'Y' } else { '-' };
            found.push(format!("{} {answer}", &source[key_start..key_end]));
            at = end;
        }
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

const DOM: RenderConfig = RenderConfig {
    generate: Known::Known(OutputMode::Dom),
    hydratable: Known::Known(false),
    ..RenderConfig::UNKNOWN
};

fn answers_with(source: &str, render: &RenderConfig) -> Vec<String> {
    let source = format!("declare function m(name: string): void;\n{source}\n");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let options = AnalysisOptions {
        host: Host {
            render,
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

fn answers(source: &str) -> Vec<String> {
    answers_with(source, &DOM)
}

/// `source` as the body of `App`'s returned JSX.
fn app(jsx: &str) -> String {
    format!("export function App() {{ return {jsx}; }}")
}

#[track_caller]
fn check(cases: &[(&str, &[&str])]) {
    let mut failures = Vec::new();
    for (source, expected) in cases {
        let found = answers(source);
        if found != *expected {
            failures.push(format!(
                "{source}\n  found {found:?}, expected {expected:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn a_disabled_control_gets_no_click() {
    let d = "const d = () => false;\n";
    check(&[
        (
            &app(r#"<button disabled onClick={() => m("a")}>Go</button>"#),
            &["a Y"],
        ),
        (
            &app(r#"<button disabled="false" onClick={() => m("a")}>Go</button>"#),
            &["a Y"],
        ),
        (
            &app(r#"<button disabled="" onclick={() => m("a")}>Go</button>"#),
            &["a Y"],
        ),
        (
            &app(r#"<input disabled onClick={() => m("a")} />"#),
            &["a Y"],
        ),
        (
            &app(r#"<select disabled onClick={() => m("a")}></select>"#),
            &["a Y"],
        ),
        (
            &app(r#"<textarea disabled onClick={() => m("a")}>text</textarea>"#),
            &["a Y"],
        ),
        // Twins: a dynamic value, none, another element, another event.
        (
            &format!(
                "{d}{}",
                app(r#"<button disabled={d()} onClick={() => m("a")}>Go</button>"#)
            ),
            &["a -"],
        ),
        (
            &app(r#"<button onClick={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled={undefined} onClick={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled={false} onClick={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<div disabled onClick={() => m("a")}>Go</div>"#),
            &["a -"],
        ),
        (
            &app(r#"<a disabled onClick={() => m("a")}>Go</a>"#),
            &["a -"],
        ),
        (
            &app(r#"<option disabled onClick={() => m("a")}>Go</option>"#),
            &["a -"],
        ),
        (
            &app(r#"<fieldset disabled onClick={() => m("a")}>Go</fieldset>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled onMouseDown={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled onPointerDown={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled onDblClick={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        // A click on a child may be dispatched there; a label elsewhere may name it; one in
        // place activates it.
        (
            &app(r#"<button disabled onClick={() => m("a")}><span>Go</span></button>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled onClick={() => m("a")}>{"Go"}</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<button id="b" disabled onClick={() => m("a")}>Go</button>"#),
            &["a -"],
        ),
        (
            &app(r#"<label>Name <button disabled onClick={() => m("a")}>Go</button></label>"#),
            &["a -"],
        ),
        // Another spelling of the attribute, or a later one, writes the same sink.
        (
            &format!(
                "{d}{}",
                app(r#"<button disabled prop:disabled={d()} onClick={() => m("a")}>Go</button>"#)
            ),
            &["a -"],
        ),
        // SVG content: the parser makes an SVG `button`, with no `disabled`.
        (
            &app(r#"<svg><button disabled onClick={() => m("a")}>Go</button></svg>"#),
            &["a -"],
        ),
    ]);
}

#[test]
fn a_disabled_fieldset_disables_its_controls_outside_its_legend() {
    check(&[
        (
            &app(r#"<fieldset disabled><button onClick={() => m("a")}>Go</button></fieldset>"#),
            &["a Y"],
        ),
        (
            &app(
                r#"<form><fieldset disabled><div><input onClick={() => m("a")} /></div></fieldset></form>"#,
            ),
            &["a Y"],
        ),
        // A fieldset's legend child stays enabled, deeper too; a nested fieldset's legend is
        // not the outer one's (taken for the nearest alone: not claimed).
        (
            &app(
                r#"<fieldset disabled><legend><button onClick={() => m("a")}>Go</button></legend></fieldset>"#,
            ),
            &["a -"],
        ),
        (
            &app(
                r#"<fieldset disabled><legend><b><input onClick={() => m("a")} /></b></legend></fieldset>"#,
            ),
            &["a -"],
        ),
        (
            &app(
                r#"<fieldset disabled><div><legend><input onClick={() => m("a")} /></legend></div></fieldset>"#,
            ),
            &["a Y"],
        ),
        // Twins: no `disabled`, a component between, an expression between.
        (
            &app(r#"<fieldset><button onClick={() => m("a")}>Go</button></fieldset>"#),
            &["a -"],
        ),
        (
            &format!(
                "const W = (p) => p.children;\n{}",
                app(
                    r#"<fieldset disabled><W><button onClick={() => m("a")}>Go</button></W></fieldset>"#
                )
            ),
            &["a -"],
        ),
        (
            &app(r#"<fieldset disabled>{<button onClick={() => m("a")}>Go</button>}</fieldset>"#),
            &["a -"],
        ),
        (
            &app(r#"<fieldset disabled><button onMouseUp={() => m("a")}>Go</button></fieldset>"#),
            &["a -"],
        ),
    ]);
}

#[test]
fn an_inert_subtree_gets_no_user_interaction() {
    let i = "const i = () => true;\n";
    check(&[
        (
            &app(r#"<div inert><b onClick={() => m("a")}>Go</b></div>"#),
            &["a Y"],
        ),
        (
            &app(r#"<div inert><p><span onMouseDown={() => m("a")}>x</span></p></div>"#),
            &["a Y"],
        ),
        (
            &app(
                r#"<section inert=""><input onKeyDown={() => m("a")} onFocus={() => m("b")} /></section>"#,
            ),
            &["a Y", "b Y"],
        ),
        (
            &app(r#"<div inert onPointerDown={() => m("a")} onWheel={() => m("b")}>x</div>"#),
            &["a Y", "b Y"],
        ),
        // Events autofill or the platform may fire: not claimed.
        (
            &app(r#"<div inert><input onInput={() => m("a")} onChange={() => m("b")} /></div>"#),
            &["a -", "b -"],
        ),
        (
            &app(r#"<div inert><img onLoad={() => m("a")} /></div>"#),
            &["a -"],
        ),
        // Twins: no `inert`, `hidden`, a dynamic value, a component or an expression between,
        // the top layer between.
        (
            &app(r#"<div><b onClick={() => m("a")}>Go</b></div>"#),
            &["a -"],
        ),
        (
            &app(r#"<div hidden><b onClick={() => m("a")}>Go</b></div>"#),
            &["a -"],
        ),
        (
            &format!(
                "{i}{}",
                app(r#"<div inert={i()}><b onClick={() => m("a")}>Go</b></div>"#)
            ),
            &["a -"],
        ),
        (
            &app(r#"<div inert>{<b onClick={() => m("a")}>Go</b>}</div>"#),
            &["a -"],
        ),
        (
            &app(r#"<div inert><dialog open><b onClick={() => m("a")}>Go</b></dialog></div>"#),
            &["a -"],
        ),
        (
            &app(
                r#"<div inert><div popover="manual"><b onClick={() => m("a")}>Go</b></div></div>"#,
            ),
            &["a -"],
        ),
        // The parser would move a block out of a `p`: the compile refuses the template
        // (`solid/invalid-markup`), nothing runs. With no layout lent (this host), the render
        // facts' premise stands; a compile's host withholds it (`CheckCx::invalid_templates`).
        (
            &app(r#"<p inert><div onClick={() => m("a")}>x</div></p>"#),
            &["a Y"],
        ),
    ]);
}

/// Review blockers B1–B3 (verified in Chrome): an activation behaviour clicks an inert element
/// with no user's click on it, and an image map's clicks land on an inert `area`. Each input is
/// not claimed; its twin one token apart still is.
#[test]
fn activation_behaviours_and_image_maps_reach_inert_elements() {
    check(&[
        // B1, implicit submission: Enter in a form clicks its default button, inert or not.
        (
            &app(r#"<form><input /><button inert onClick={() => m("a")}>Go</button></form>"#),
            &["a -"],
        ),
        (
            &app(
                r#"<form><input /><div inert><button onClick={() => m("a")}>Go</button></div></form>"#,
            ),
            &["a -"],
        ),
        (
            &app(r#"<form><input /><input type="submit" inert onClick={() => m("a")} /></form>"#),
            &["a -"],
        ),
        (
            &app(r#"<div inert><input type="image" onClick={() => m("a")} /></div>"#),
            &["a -"],
        ),
        (
            &app(
                r#"<form><input /><div inert onClick={() => m("a")}><button>Go</button></div></form>"#,
            ),
            &["a -"],
        ),
        // Twins: no button below, another event.
        (
            &app(r#"<form><input /><div inert><b onClick={() => m("a")}>Go</b></div></form>"#),
            &["a Y"],
        ),
        (
            &app(r#"<form><input /><button inert onMouseDown={() => m("a")}>Go</button></form>"#),
            &["a Y"],
        ),
        // B2, a label clicks its control: around it, `for` from anywhere, a checkbox, bubbling.
        (
            &app(r#"<label>Go <button inert onClick={() => m("a")}>x</button></label>"#),
            &["a -"],
        ),
        (
            &app(
                r#"<div><label for="go">Go</label><button id="go" inert onClick={() => m("a")}>x</button></div>"#,
            ),
            &["a -"],
        ),
        (
            &app(r#"<input type="checkbox" inert onClick={() => m("a")} />"#),
            &["a -"],
        ),
        (
            &app(r#"<div inert onClick={() => m("a")}><input type="checkbox" /></div>"#),
            &["a -"],
        ),
        (
            &app(r#"<div inert onClick={() => m("a")}><p><select></select></p></div>"#),
            &["a -"],
        ),
        (
            &app(
                r#"<div inert><meter onClick={() => m("a")}>x</meter><output onClick={() => m("b")}>x</output><progress onClick={() => m("c")}>x</progress></div>"#,
            ),
            &["a -", "b -", "c -"],
        ),
        // Twins: no labelable element below; another event on one.
        (
            &app(r#"<div inert onClick={() => m("a")}><p><b>x</b></p></div>"#),
            &["a Y"],
        ),
        (
            &app(r#"<input type="checkbox" inert onPointerDown={() => m("a")} />"#),
            &["a Y"],
        ),
        // An access key clicks its element.
        (
            &app(
                r#"<div inert><b accesskey="g" onClick={() => m("a")} onMouseDown={() => m("b")}>x</b></div>"#,
            ),
            &["a -", "b Y"],
        ),
        (
            &app(r#"<div inert onClick={() => m("a")}><b accessKey="g">x</b></div>"#),
            &["a -"],
        ),
        // B3, an image map: its areas take the image's clicks, inert or not.
        (
            &app(
                r#"<map name="m" inert><area onClick={() => m("a")} onMouseDown={() => m("b")} /></map>"#,
            ),
            &["a -", "b -"],
        ),
        (
            &app(r#"<div><area inert onClick={() => m("a")} onMouseDown={() => m("b")} /></div>"#),
            &["a -", "b -"],
        ),
        (
            &app(r#"<div inert><map name="m"><b onMouseDown={() => m("a")}>x</b></map></div>"#),
            &["a -"],
        ),
        (
            &app(r#"<div inert onMouseDown={() => m("a")}><map name="m"><area /></map></div>"#),
            &["a -"],
        ),
        // Twin: no `area` below.
        (
            &app(r#"<div inert onMouseDown={() => m("a")}><span><i>x</i></span></div>"#),
            &["a Y"],
        ),
        // B5, the top layer: a modal dialog (opened by a `commandfor` button, no code) or a
        // popover leaves the inertness around it, and its events bubble to the inert
        // ancestors' handlers. In any case, as HTML lowercases it.
        (
            &app(
                r#"<div><div inert onClick={() => m("a")} onKeyDown={() => m("b")} onMouseOver={() => m("c")} onFocusIn={() => m("d")}><dialog id="d"><p>x</p></dialog></div><button commandfor="d" command="show-modal">Open</button></div>"#,
            ),
            &["a -", "b -", "c -", "d -"],
        ),
        (
            &app(
                r#"<div inert onMouseOver={() => m("a")}><section><p popover="auto" id="p">x</p></section></div>"#,
            ),
            &["a -"],
        ),
        (
            &app(
                r#"<section inert><div onKeyDown={() => m("a")}><diaLog open><b onKeyDown={() => m("b")}>x</b></diaLog></div></section>"#,
            ),
            &["a -", "b -"],
        ),
        (
            &app(r#"<div inert onMouseOver={() => m("a")}><p POPOVER>x</p></div>"#),
            &["a -"],
        ),
        // CSS `interactivity: auto` cannot undo an `inert` (CSS UI 4; Chrome ships it).
        (
            &app(r#"<div inert onClick={() => m("a")}><p style="interactivity: auto">x</p></div>"#),
            &["a Y"],
        ),
        // Twin: the dialog beside the inert element, not under it.
        (
            &app(
                r#"<div><div inert onClick={() => m("a")} onKeyDown={() => m("b")} onMouseOver={() => m("c")} onFocusIn={() => m("d")}><p>x</p></div><dialog id="d"><p>x</p></dialog><button commandfor="d" command="show-modal">Open</button></div>"#,
            ),
            &["a Y", "b Y", "c Y", "d Y"],
        ),
        // A subtree not written in place may hold anything; an empty expression holds nothing.
        (
            &format!(
                "const t = () => 1;\n{}",
                app(r#"<div inert onClick={() => m("a")} onMouseDown={() => m("b")}>{t()}</div>"#)
            ),
            &["a -", "b -"],
        ),
        (
            &format!(
                "const W = () => <i />;\n{}",
                app(r#"<div inert onMouseDown={() => m("a")}><W /></div>"#)
            ),
            &["a -"],
        ),
        (
            &app(r#"<div inert onClick={() => m("a")}>{/* note */}x</div>"#),
            &["a Y"],
        ),
    ]);
}

#[test]
fn jsx_nothing_mounts_gets_no_user_interaction() {
    check(&[
        (
            r#"export function App() { const unused = <button onClick={() => m("a")}>Go</button>; return <p />; }"#,
            &["a Y"],
        ),
        (
            r#"export function App() { const unused = (<div><b onMouseOver={() => m("a")}>x</b></div>); return <p />; }"#,
            &["a Y"],
        ),
        (
            r#"export function App() { <i onClick={() => m("a")} />; return <p />; }"#,
            &["a Y"],
        ),
        (
            r#"export function App() { let unused = <img onLoad={() => m("a")} />; return <p />; }"#,
            &["a -"],
        ),
        // Twins: read, exported, a `var`, a component's root.
        (
            r#"export function App() { const used = <button onClick={() => m("a")}>Go</button>; return <div>{used}</div>; }"#,
            &["a -"],
        ),
        (
            r#"export const unused = <button onClick={() => m("a")}>Go</button>;"#,
            &["a -"],
        ),
        (
            r#"export function App() { var unused = <button onClick={() => m("a")}>Go</button>; return <p />; }"#,
            &["a -"],
        ),
        (
            r#"const W = (p) => <div />;
export function App() { const unused = <W><button onClick={() => m("a")}>Go</button></W>; return <p />; }"#,
            &["a -"],
        ),
    ]);
}

#[test]
fn code_that_may_reach_the_element_withholds_every_answer() {
    let claimed = r#"<div><button disabled onClick={() => m("a")}>Go</button></div>"#;
    assert_eq!(answers(&app(claimed)), ["a Y"]);
    let mut failures = Vec::new();
    for (prefix, inside) in [
        // A spread on the element, or on any native element.
        (
            "",
            r#"<button {...{}} disabled onClick={() => m("a")}>Go</button>"#,
        ),
        (
            "",
            r#"<div {...{}}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        // A `ref` anywhere.
        (
            "",
            r#"<div><b ref={(el) => {}} /><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        // Names that reach or dispatch, as a member, a reference, a key or a string.
        ("queueMicrotask(() => document.body);\n", claimed),
        ("const x = { a: 1 }; x.click?.();\n", claimed),
        ("const x = { a: 1 }; x[\"dispatchEvent\"];\n", claimed),
        ("const { parentNode } = { parentNode: 1 };\n", claimed),
        ("export const f = (n) => n.querySelector;\n", claimed),
        // An event handed on, its receiver, or a handler not written in place.
        (
            "const keep = (e) => {};\n",
            r#"<div onMouseOver={(e) => keep(e)}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "",
            r#"<div onMouseOver={function () { void this; }}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "const make = () => () => {};\nconst h = make();\n",
            r#"<div onMouseOver={h}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "",
            r#"<div onMouseOver={[(d, e) => {}, 1]}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "",
            r#"<div onMouseOver={(...e) => {}}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "",
            r#"<div onMouseOver={({ x }) => {}}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "",
            r#"<div onmouseover="go()"><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        // An event's keys.
        (
            "export const f = (o) => { for (const k in o) {} };\n",
            claimed,
        ),
        // F4: the global object, code from a string, a custom element, a DOM built-in written.
        ("window.x = 1;\n", claimed),
        ("export const f = (s) => setTimeout(s);\n", claimed),
        (
            "",
            r#"<div><x-y /><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        ("HTMLElement.prototype.x = 1;\n", claimed),
        (
            "export const f = (o) => { o.addEventListener = 1; };\n",
            claimed,
        ),
        // A JSX value is its element: written, its attribute removed, its handler read.
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b.disabled = false; return b; })()",
        ),
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[\"disabled\"] = false; return b; })()",
        ),
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b.removeAttribute(\"disabled\"); return b; })()",
        ),
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; void b.$$click; return b; })()",
        ),
        (
            "",
            "(() => { const d = <div inert><b onClick={() => m(\"a\")}>x</b></div>; d.inert = false; return d; })()",
        ),
        // The event's target beyond its data; a named handler that hands its event on, or
        // one not proven a function.
        (
            "const keep = (x) => {};\n",
            r#"<div><input onInput={(e) => keep(e.currentTarget.form)} /><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "const keep = (x) => {};\nfunction handle(e) { keep(e); }\n",
            r#"<div onMouseOver={handle}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "let handle = (e) => {};\n",
            r#"<div onMouseOver={handle}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "import { handle } from \"./h\";\n",
            r#"<div onMouseOver={handle}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        // A selection's or a range's nodes; a `const` string key written.
        ("export const f = (s) => s.anchorNode;\n", claimed),
        (
            "export const f = (r) => r.commonAncestorContainer;\n",
            claimed,
        ),
        (
            "",
            "(() => { const k = \"disabled\"; const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[k] = false; return b; })()",
        ),
        // B6: a key under a template, a TypeScript wrapper, parentheses; one not resolved.
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[`disabled`] = false; return b; })()",
        ),
        (
            "",
            "(() => { const d = <div inert><b onClick={() => m(\"a\")}>x</b></div>; d[`inert`] = false; return d; })()",
        ),
        (
            "const k = \"disabled\";\n",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[k as \"disabled\"] = false; return b; })()",
        ),
        (
            "export const set = (b: HTMLElement, k: string) => { b[k as \"disabled\"] = false; };\n",
            claimed,
        ),
        (
            "let k = \"title\";\n",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[k as \"disabled\"] = false; return b; })()",
        ),
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[(\"disabled\" as const)] = false; return b; })()",
        ),
        (
            "const k = \"disabled\";\n",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[k!] ||= false; return b; })()",
        ),
        (
            "const k = \"disabled\";\n",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[k satisfies string] = false; return b; })()",
        ),
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[`dis${\"abled\"}`] = false; return b; })()",
        ),
        (
            "const keys = [\"disabled\"];\n",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[keys[0]] = false; return b; })()",
        ),
        (
            "",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; b[undefinedKey] = false; return b; })()",
        ),
    ] {
        let source = format!("{prefix}{}", app(inside));
        let found = answers(&source);
        if found != ["a -"] {
            failures.push(format!("{source}\n  found {found:?}"));
        }
    }
    // One token apart: a handler reading its event's static members, other names.
    for (prefix, inside) in [
        (
            "",
            r#"<div onMouseOver={(e) => e.preventDefault()}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        ("const x = { a: 1 }; x.clicks;\n", claimed),
        ("const s = \"targets\";\n", claimed),
        // The target's data; a named handler declared once, reading its event's members; a
        // component's handler prop (it calls it with what it likes, never this module's
        // elements but through code the facts see).
        (
            "const keep = (x) => {};\n",
            r#"<div><input onInput={(e) => keep(e.currentTarget.value)} /><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "function handle(e) { e.stopPropagation(); }\n",
            r#"<div onMouseOver={handle}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "const handle = (e) => e.preventDefault();\n",
            r#"<div onMouseOver={handle}><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "const keep = (x) => {};\nconst W = (p) => <i />;\n",
            r#"<div><W onSelect={(v) => keep(v)} /><button disabled onClick={() => m("a")}>Go</button></div>"#,
        ),
        (
            "",
            "(() => { const k = \"title\"; const o: any = {}; o[k] = \"t\"; return <button disabled onClick={() => m(\"a\")}>Go</button>; })()",
        ),
        // Resolved keys other than these two: a template, a wrapper, a number.
        (
            "const k = \"title\";\n",
            "(() => { const o: any = {}; o[`title`] = \"t\"; o[k as \"title\"] = \"t\"; o[(k)!] = \"t\"; return <button disabled onClick={() => m(\"a\")}>Go</button>; })()",
        ),
        (
            "const xs = [0];\n",
            "(() => { const b = <button disabled onClick={() => m(\"a\")}>Go</button>; xs[0] = 1; return b; })()",
        ),
    ] {
        let source = format!("{prefix}{}", app(inside));
        let found = answers(&source);
        if found != ["a Y"] {
            failures.push(format!("twin: {source}\n  found {found:?}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Review B7 (verified in Chrome with Solid 2.0.4): content may come under an element other
/// than as JSX written in place. A `children` or markup attribute, or an element handed to any
/// code (a portal's `mount`, `insert`, `render`, `append`, a helper, an alias), withholds;
/// an element only returned or written in place as a child keeps its answers.
#[test]
fn content_added_outside_the_written_tree_withholds() {
    let held = |body: &str, prefix: &str| {
        format!(
            "{prefix}export function App() {{ const x = <dialog open><p>x</p></dialog>; const d = <div inert onClick={{() => m(\"a\")}} onAuxClick={{() => m(\"b\")}} onWheel={{() => m(\"c\")}}><p>x</p></div>; {body} }}\n"
        )
    };
    let all = ["a -", "b -", "c -"];
    let insert = "import { insert, render, Portal } from \"@solidjs/web\";\n";
    check(&[
        // a. A `children` attribute: Solid inserts it into the element.
        (
            &app(
                r#"<div><div inert onClick={() => m("a")} children={<dialog id="da"><p>x</p></dialog>} /><button commandfor="da" command="show-modal">Open</button></div>"#,
            ),
            &["a -"],
        ),
        (
            &app(
                r#"<div><label for="c">Go</label><div inert onClick={() => m("a")} children={<input id="c" />} /></div>"#,
            ),
            &["a -"],
        ),
        (
            &app(r#"<div inert onMouseOver={() => m("a")} innerHTML="<dialog open>x</dialog>" />"#),
            &["a -"],
        ),
        (
            &app(
                r#"<div inert onMouseOver={() => m("a")} prop:innerHTML="<dialog open>x</dialog>" />"#,
            ),
            &["a -"],
        ),
        (
            &app(r#"<div inert onMouseOver={() => m("a")}><p prop:popover="auto">x</p></div>"#),
            &["a -"],
        ),
        (
            &app(r#"<button disabled onClick={() => m("a")} children={<b>x</b>} />"#),
            &["a -"],
        ),
        // b. A portal mounted into the element.
        (
            &held(
                "return <main>{d}<Portal mount={d}>{x}</Portal></main>;",
                insert,
            ),
            &all,
        ),
        (
            &held(
                "return <main>{d}<P mount={d}>{x}</P></main>;",
                "import { Portal as P } from \"@solidjs/web\";\n",
            ),
            &all,
        ),
        // c. Code inserting into it, by any name.
        (
            &held(
                "queueMicrotask(() => d.append(x)); return <main>{d}</main>;",
                "",
            ),
            &all,
        ),
        (&held("d.prepend(x); return <main>{d}</main>;", ""), &all),
        (
            &held("d.replaceChildren(x); return <main>{d}</main>;", ""),
            &all,
        ),
        (
            &held(
                "d.insertAdjacentElement(\"beforeend\", x); return <main>{d}</main>;",
                "",
            ),
            &all,
        ),
        (
            &held(
                "d.attachShadow({ mode: \"open\" }).append(x); return <main>{d}</main>;",
                "",
            ),
            &all,
        ),
        (
            &held("insert(d, x); return <main>{d}</main>;", insert),
            &all,
        ),
        (
            &held("render(() => x, d); return <main>{d}</main>;", insert),
            &all,
        ),
        (
            &held(
                "f(d, x); return <main>{d}</main>;",
                "const f = (el: any, c: any) => el[\"app\" + \"end\"](c);\n",
            ),
            &all,
        ),
        (
            &held("const e: any = d; e.add?.(x); return <main>{e}</main>;", ""),
            &all,
        ),
        (&held("return <main>{[d]}</main>;", ""), &all),
        (
            &held(
                "return <main>{d}</main>;",
                "export const g = (n: any, c: any) => n.appendChild(c);\n",
            ),
            &all,
        ),
        // d. A fullscreened descendant escapes to the inert ancestor.
        (
            "export function App() { const p = <p>x</p>; queueMicrotask(() => p.requestFullscreen()); return <div inert onClick={() => m(\"a\")} onKeyDown={() => m(\"b\")}>{p}</div>; }\n",
            &["a -", "b -"],
        ),
        (
            &held(
                "queueMicrotask(() => (d.firstChild as any).requestFullscreen()); return <main>{d}</main>;",
                "",
            ),
            &all,
        ),
        (
            &held(
                "return <main>{d}</main>;",
                "export const fs = (n: any) => n.requestFullscreen();\n",
            ),
            &all,
        ),
        // e. A root returned to a caller that moves content by a `Range`, or locks the pointer.
        (
            "const mk = () => <div inert onClick={() => m(\"a\")}><p>x</p></div>;\nexport function App() { const el = mk(); const r = new Range(); r.selectNodeContents(el); r.insertNode(<dialog id=\"x\" />); return <main>{el}</main>; }\n",
            &["a -"],
        ),
        (
            "const mk = () => <fieldset disabled><button onClick={() => m(\"a\")}>Go</button></fieldset>;\nexport function App() { const f = mk(); const r = new Range(); r.selectNodeContents(f); return <main>{f}{r.extractContents()}</main>; }\n",
            &["a -"],
        ),
        (
            "const mk = () => <div inert onMouseDown={() => m(\"a\")}>x</div>;\nexport function App() { const d = mk(); return <main>{d}<button onClick={() => d.requestPointerLock()}>Lock</button></main>; }\n",
            &["a -"],
        ),
        // Twins: the element only placed, as a child in place or returned.
        (
            "const mk = () => <div inert onClick={() => m(\"a\")}><p>x</p></div>;\nexport function App() { return <main>{mk()}</main>; }\n",
            &["a Y"],
        ),
        (
            &held("return <main>{d}</main>;", ""),
            &["a Y", "b Y", "c Y"],
        ),
        (
            &held("return <main>{true ? d : null}</main>;", ""),
            &["a Y", "b Y", "c Y"],
        ),
        (&held("return d;", ""), &["a Y", "b Y", "c Y"]),
        (
            &held(
                "return <><Show when={true}>{d}</Show>{x}</>;",
                "import { Show } from \"solid-js\";\n",
            ),
            &["a Y", "b Y", "c Y"],
        ),
        (
            &app(
                r#"<div><div inert onClick={() => m("a")} title="kids"><p>x</p></div><button commandfor="da" command="show-modal">Open</button></div>"#,
            ),
            &["a Y"],
        ),
    ]);
}

#[test]
fn every_client_build_the_host_makes_must_agree() {
    let own = app(r#"<button disabled onClick={() => m("a")}>Go</button>"#);
    let tree = app(r#"<div inert><b onClick={() => m("a")}>Go</b></div>"#);
    let unknown_hydration = RenderConfig {
        hydratable: Known::Unknown,
        ..DOM
    };
    let hydratable = RenderConfig {
        hydratable: Known::Known(true),
        ..DOM
    };
    let web = RenderConfig {
        generate: Known::Known(OutputMode::Web),
        ..DOM
    };
    let ssr = RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        ..DOM
    };
    let universal = RenderConfig {
        generate: Known::Known(OutputMode::Universal),
        ..DOM
    };
    // The fresh client, also beside the server build.
    assert_eq!(answers_with(&own, &DOM), ["a Y"]);
    assert_eq!(answers_with(&tree, &DOM), ["a Y"]);
    assert_eq!(answers_with(&own, &web), ["a Y"]);
    assert_eq!(answers_with(&tree, &web), ["a Y"]);
    // A hydrating client adopts the server's markup: no tree is answered there, and an HTML
    // root's own namespace only where its tag decides it.
    assert_eq!(answers_with(&tree, &hydratable), ["a -"]);
    assert_eq!(answers_with(&tree, &unknown_hydration), ["a -"]);
    assert_eq!(answers_with(&own, &hydratable), ["a -"]);
    // No client build, another renderer, an output not known.
    assert_eq!(answers_with(&own, &ssr), ["a -"]);
    assert_eq!(answers_with(&own, &universal), ["a -"]);
    assert_eq!(answers_with(&own, &RenderConfig::UNKNOWN), ["a -"]);
}

mod support;

/// The cost: one walk, one pass over the handlers' parameters, a few lookups per question.
#[test]
fn never_delivered_is_linear() {
    use support::scaling::assert_linear;
    let siblings = |n: usize| {
        let elements: String = (0..n)
            .map(|k| format!(r#"<button disabled onClick={{() => m("a{k}")}}>Go</button><fieldset disabled><input onClick={{() => m("b{k}")}} /></fieldset><div inert onMouseOver={{(e) => e.preventDefault()}}><b onKeyDown={{() => m("c{k}")}}>x</b></div>"#))
            .collect();
        app(&format!("<div>{elements}</div>"))
    };
    let nested = |n: usize| {
        let open = "<div inert><section>".repeat(n);
        let close = "</section></div>".repeat(n);
        app(&format!(
            r#"{open}<b onClick={{() => m("a")}}>x</b>{close}"#
        ))
    };
    let unmounted = |n: usize| {
        let roots: String = (0..n)
            .map(|k| format!(r#"const unused{k} = <i onClick={{() => m("a{k}")}} />;"#))
            .collect();
        format!("export function App() {{ {roots} return <p />; }}")
    };
    // B4: n uses of one named handler, each read once (a handler's references scanned once).
    let named = |n: usize| {
        let uses: String = (0..n)
            .map(|_| "<div onMouseOver={handle}>x</div>")
            .collect();
        format!(
            "function handle(e) {{ e.preventDefault(); }}\n{}",
            app(&format!(
                r#"<div>{uses}<button disabled onClick={{() => m("a")}}>Go</button></div>"#
            ))
        )
    };
    // n elements each held by a binding read once in place.
    let bound = |n: usize| {
        let bindings: String = (0..n)
            .map(|k| format!(r#"const d{k} = <div inert onMouseOver={{(e) => e.preventDefault()}}><b onKeyDown={{() => m("a{k}")}}>x</b></div>; "#))
            .collect();
        let uses: String = (0..n).map(|k| format!("{{d{k}}}")).collect();
        format!("export function App() {{ {bindings}return <main>{uses}</main>; }}")
    };
    for (name, n, prepare) in [
        (
            "never delivered: n siblings",
            32,
            &siblings as &dyn Fn(usize) -> String,
        ),
        ("never delivered: n nested", 8, &nested),
        ("never delivered: n discarded roots", 32, &unmounted),
        ("never delivered: n uses of one named handler", 64, &named),
        ("never delivered: n bindings placed", 32, &bound),
    ] {
        assert_linear(name, n, prepare, |source| {
            let found = answers(source);
            assert!(found.iter().all(|line| line.ends_with(" Y")), "{found:?}");
        });
    }
}
