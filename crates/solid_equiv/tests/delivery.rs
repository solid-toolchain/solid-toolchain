//! Fact M2, events never delivered (`CheckCx::never_delivered`) against Solid 2.0.4 under jsdom.
//!
//! Each probe is compiled by this compiler for the DOM (`generate: "dom"`, not hydratable: the
//! host the facts are asked under), rendered into the body, and then, after one more task (a
//! probe's own timers and microtasks first), every element of the document gets each of a list
//! of user-interaction events, as close to a user's as jsdom allows (`runner/modes.cjs` runs
//! it, in production and in development). Every handler is written `name={() => m("key")}`.
//! A handler the fact claims must never run; a twin (`T`) the fact does not claim must run, so
//! each probe can tell; `U` is unclaimed with no runtime expectation.
//!
//! **Where jsdom is not a browser**, and what the emulation does instead:
//!
//! - jsdom has no hit-testing and does not implement `inert`: the harness emulates HTML's rule
//!   (an inert node is absent for targeting user interaction, `pointer-events: none`) by
//!   sending each event to the nearest ancestor outside every inert subtree. The run shows the
//!   compiled DOM holds the `inert` where the fact reads it, and that Solid's delegation then
//!   never reaches the handler; it does not show a browser's hit-testing.
//! - A user's click is `el.click()`, which jsdom (as HTML's `click()`) makes a no-op on a
//!   disabled form control, its own `disabled` or a disabled `fieldset`'s outside the legend.
//!   A browser's own suppression of a user's click is the same rule (HTML: "must prevent any
//!   click events that are queued on the user interaction task source"), not run here. Other
//!   events are dispatched (`dispatchEvent`, bubbling): jsdom delivers them to a disabled
//!   control as Chrome does to some of them, which is why the fact claims only `click` there
//!   (Solid's own delegated `eventHandler` still skips a node whose `disabled` is true: a
//!   delegated `onMouseDown` on a disabled button does not run here either, `U`).
//! - Focus: `focus()` then `blur()`, which jsdom refuses on a disabled control and on an
//!   element that is not focusable; key events are dispatched at the (emulated) target.
//! - A detached element gets nothing: nothing can target it, and the harness walks the
//!   document.
//!
//! A probe named `novalidate:` is compiled with `validate: false`, which emits a template the
//! parser repairs; the facts are asked with the compile's layout lent
//! (`solid_compile::verdicts::layout`), which withholds a basis resting on such a tree. Its
//! render may throw (the repaired tree breaks the compiled walk): expected there.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting, Shared};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// (name, module, each handler's expectation in source order: `C` claimed, never runs; `T` a
/// twin, not claimed, runs; `U` not claimed, not run-checked).
type Probe = (&'static str, &'static str, &'static [char]);

const PROBES: &[Probe] = &[
    // A disabled control: `click`.
    (
        "own disabled",
        r#"export function App() { return <button disabled onClick={() => m("a")}>Go</button>; }"#,
        &['C'],
    ),
    (
        "twin: dynamic disabled",
        r#"const d = () => false;
export function App() { return <button disabled={d()} onClick={() => m("a")}>Go</button>; }"#,
        &['T'],
    ),
    (
        "disabled=\"false\" is disabled",
        r#"export function App() { return <button disabled="false" onClick={() => m("a")}>Go</button>; }"#,
        &['C'],
    ),
    (
        "disabled input, enabled twin",
        r#"export function App() { return <div><input disabled onClick={() => m("a")} /><input onClick={() => m("b")} /></div>; }"#,
        &['C', 'T'],
    ),
    (
        "other events on a disabled button",
        r#"export function App() { return <button disabled onMouseDown={() => m("a")} onMouseEnter={() => m("b")}>Go</button>; }"#,
        &['U', 'U'],
    ),
    (
        "twin: a child element",
        r#"export function App() { return <button disabled onClick={() => m("a")}><span>Go</span></button>; }"#,
        &['U'],
    ),
    (
        "twin: a spread enables it",
        r#"export function App() { return <button disabled {...{ disabled: false }} onClick={() => m("a")}>Go</button>; }"#,
        &['T'],
    ),
    (
        "twin: a ref enables it",
        r#"export function App() { return <button disabled ref={(el) => { el.disabled = false; }} onClick={() => m("a")}>Go</button>; }"#,
        &['T'],
    ),
    (
        "twin: the document reaches it",
        r#"export function App() { queueMicrotask(() => document.querySelector("button")?.removeAttribute("disabled")); return <button disabled onClick={() => m("a")}>Go</button>; }"#,
        &['T'],
    ),
    (
        "twin: a dispatching ref (Solid's delegation still skips a disabled node)",
        r#"export function App() { return <button disabled ref={(el) => { setTimeout(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true }))); }} onClick={() => m("a")}>Go</button>; }"#,
        &['U'],
    ),
    (
        "twin: a held JSX value is its element",
        r#"export function App() { const b = <button disabled onClick={() => m("a")}>Go</button>; b.disabled = false; return b; }"#,
        &['T'],
    ),
    (
        "a form's handlers read data, a named one, a component's",
        r#"const keep = (x) => {};
function handle(e) { e.stopPropagation(); }
const W = (p) => <i>{p.label}</i>;
export function App() { return <form onSubmit={(e) => e.preventDefault()}><input onInput={(e) => keep(e.currentTarget.value)} /><W label="w" onPick={(v) => keep(v)} /><div onMouseOver={handle}><button disabled onClick={() => m("a")}>Go</button><button onClick={() => m("b")}>Go</button></div></form>; }"#,
        &['C', 'T'],
    ),
    // A disabled fieldset.
    (
        "fieldset disabled, legend and twin",
        r#"export function App() { return <div><fieldset disabled><legend><button onClick={() => m("a")}>L</button></legend><div><button onClick={() => m("b")}>Go</button></div></fieldset><fieldset><button onClick={() => m("c")}>Go</button></fieldset></div>; }"#,
        &['T', 'C', 'T'],
    ),
    (
        "twin: a dispatching ref in a disabled fieldset",
        r#"export function App() { return <fieldset disabled><button ref={(el) => { setTimeout(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true }))); }} onClick={() => m("a")}>Go</button></fieldset>; }"#,
        &['T'],
    ),
    // Inert.
    (
        "inert ancestor",
        r#"export function App() { return <div inert><p><button onClick={() => m("a")} onMouseDown={() => m("b")} onKeyDown={() => m("c")} onPointerDown={() => m("d")} onFocus={() => m("e")}>Go</button><b onClick={() => m("f")}>x</b></p></div>; }"#,
        &['U', 'C', 'C', 'C', 'C', 'C'],
    ),
    // A label's activation clicks its control, inert or not (review B2): the button's click
    // is not claimed, and here it runs.
    (
        "twin: a label outside the inert subtree",
        r#"export function App() { return <div><label for="go">Go</label><div inert><button id="go" onClick={() => m("a")} onMouseDown={() => m("b")}>Go</button></div></div>; }"#,
        &['T', 'C'],
    ),
    (
        "own inert, non-delegated",
        r#"export function App() { return <div><span inert onMouseEnter={() => m("a")} onWheel={() => m("b")}>x</span></div>; }"#,
        &['C', 'C'],
    ),
    (
        "twin: no inert",
        r#"export function App() { return <div><p><button onClick={() => m("a")} onMouseDown={() => m("b")} onKeyDown={() => m("c")} onFocus={() => m("e")}>Go</button></p></div>; }"#,
        &['T', 'T', 'T', 'T'],
    ),
    // The top layer (review B5): a modal dialog, opened by a `commandfor` button, leaves the
    // inertness around it and its events bubble to the inert ancestors. jsdom has neither
    // invokers nor a top layer, so the fact's answer is checked: not claimed.
    (
        "a dialog under the inert element",
        r#"export function App() { return <div><div inert onClick={() => m("a")} onKeyDown={() => m("b")} onMouseOver={() => m("c")}><dialog id="d"><p>x</p></dialog></div><button commandfor="d" command="show-modal">Open</button></div>; }"#,
        &['U', 'U', 'U'],
    ),
    (
        "twin: the dialog beside it",
        r#"export function App() { return <div><div inert onClick={() => m("a")} onKeyDown={() => m("b")} onMouseOver={() => m("c")}><p>x</p></div><dialog id="d"><p>x</p></dialog><button commandfor="d" command="show-modal">Open</button></div>; }"#,
        &['C', 'C', 'C'],
    ),
    // Content not written in place (review B7): a `children` attribute Solid inserts, a portal
    // mounted into the element. jsdom has no top layer: the fact's answer is checked.
    (
        "a children attribute",
        r#"export function App() { return <div><div inert onClick={() => m("a")} children={<dialog id="da"><p>x</p></dialog>} /><button commandfor="da" command="show-modal">Open</button></div>; }"#,
        &['U'],
    ),
    (
        "a portal into the element",
        r#"import { Portal } from "@solidjs/web";
export function App() { const d = <div inert onClick={() => m("a")} onWheel={() => m("b")}><p>x</p></div>; return <main>{d}<Portal mount={d}><dialog open>x</dialog></Portal></main>; }"#,
        &['U', 'U'],
    ),
    (
        "twin: the element held, only placed",
        r#"export function App() { const d = <div inert onClick={() => m("a")} onWheel={() => m("b")}><p>x</p></div>; return <main>{d}</main>; }"#,
        &['C', 'C'],
    ),
    (
        "twin: hidden",
        r#"export function App() { return <div hidden><button onClick={() => m("a")}>Go</button></div>; }"#,
        &['T'],
    ),
    (
        "twin: a dispatching ref under inert",
        r#"export function App() { return <div inert><button ref={(el) => { setTimeout(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true }))); }} onClick={() => m("a")}>Go</button></div>; }"#,
        &['T'],
    ),
    (
        "twin: an expression between",
        r#"const B = () => <button onClick={() => m("a")}>Go</button>;
export function App() { return <div inert>{B()}</div>; }"#,
        &['U'],
    ),
    // The layout withholds a basis on a tree the parser repairs (the fact's answer is
    // checked); at runtime the repaired template breaks Solid's own walk at mount (`p`'s first
    // child is gone: it throws), so nothing runs either way.
    (
        "novalidate: the parser moves the block out of the inert p",
        r#"export function App() { return <p inert><div onClick={() => m("a")}>x</div></p>; }"#,
        &['U'],
    ),
    // Never mounted.
    (
        "discarded root",
        r#"export function App() { const unused = <div><button onClick={() => m("a")} onMouseOver={() => m("b")}>Go</button></div>; return <p>shown</p>; }"#,
        &['C', 'C'],
    ),
    (
        "twin: read",
        r#"export function App() { const used = <div><button onClick={() => m("a")} onMouseOver={() => m("b")}>Go</button></div>; return <p>{used}</p>; }"#,
        &['T', 'T'],
    ),
    (
        "twin: a ref mounts it",
        r#"export function App() { const unused = <button ref={(el) => { queueMicrotask(() => document.body.append(el)); }} onClick={() => m("a")}>Go</button>; return <p />; }"#,
        &['T'],
    ),
];

/// After the DOM build: render `App`; after one more task, every user-interaction event on
/// every element (the module documentation).
const CLIENT_FOOTER: &str = r#"
import { createComponent as __cc, flush as __fl } from "solid-js";
import { render as __render } from "@solidjs/web";
try { __render(() => __cc(App, {}), document.body); __fl(); } catch (__e) { m("error:" + (__e && __e.message)); }
globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => {
  const types = ["click", "dblclick", "auxclick", "contextmenu", "mousedown", "mouseup", "mousemove", "mouseover", "mouseout", "mouseenter", "mouseleave", "pointerdown", "pointerup", "pointermove", "pointerover", "pointerout", "touchstart", "touchend", "touchmove", "wheel", "keydown", "keyup", "keypress", "focus"];
  const kind = (type) =>
    type.startsWith("pointer") ? (typeof PointerEvent === "function" ? PointerEvent : MouseEvent)
    : type.startsWith("touch") ? (typeof TouchEvent === "function" ? TouchEvent : UIEvent)
    : type === "wheel" ? (typeof WheelEvent === "function" ? WheelEvent : MouseEvent)
    : type.startsWith("key") ? KeyboardEvent
    : MouseEvent;
  // HTML: an inert node is absent for targeting user interaction; jsdom does not hit-test.
  const hit = (el) => {
    let at = el;
    for (let inert = at.closest("[inert]"); inert; inert = at && at.closest("[inert]")) at = inert.parentElement;
    return at;
  };
  for (const el of Array.from(document.body.querySelectorAll("*"))) {
    for (const type of types) {
      const at = hit(el);
      if (!at) continue;
      try {
        if (type === "click") at.click();
        else if (type === "focus") { at.focus(); at.blur(); }
        else at.dispatchEvent(new (kind(type))(type, { bubbles: !type.endsWith("enter") && !type.endsWith("leave"), cancelable: true, composed: true }));
      } catch (__e) { m("error:" + (__e && __e.message)); }
    }
  }
});
"#;

/// The fact's answer at each handler of `source`, in source order: `Y` never delivered.
fn answers(source: &str) -> Vec<char> {
    struct Ask;
    impl Check for Ask {
        fn rule(&self) -> &'static str {
            "test/never-delivered-runtime"
        }
        fn description(&self) -> &'static str {
            "the never-delivered fact at each handler"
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
                let end = source[equals..].find("\")}").unwrap() + equals + 3;
                let span = Span::new(start as u32, end as u32);
                found.push(if cx.never_delivered(span) { "Y" } else { "-" });
                at = end;
            }
            for message in found {
                cx.report(Span::new(0, 0), message, Vec::new());
            }
        }
    }
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        hydratable: Known::Known(false),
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
    static ASK: Ask = Ask;
    solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&ASK, Severity::Warning)],
        &Shared::with_layout(solid_compile::verdicts::layout),
    )
    .diagnostics
    .into_iter()
    .map(|diagnostic| diagnostic.message.chars().next().unwrap())
    .collect()
}

const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn never_delivered_holds_at_runtime() {
    let header = "declare function m(name: string): void;\n";
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (name, body, _) in PROBES {
        let source = format!("{header}{body}\n");
        for (env, side) in ENVIRONMENTS {
            let side = if name.starts_with("novalidate:") {
                format!("{side}+validate=false")
            } else {
                side.to_owned()
            };
            let backend = Backend::parse(&side).unwrap();
            let code = match backend.compile(name, "probe.tsx", &source, Mode::Dom) {
                Ok(code) => format!("{code}{CLIENT_FOOTER}"),
                Err(error) => panic!("{name}: compile: {error}"),
            };
            input.push(serde_json::json!({
                "key": name,
                "env": env,
                "client": code,
                "hydrate": "",
                "server": "",
            }));
        }
    }
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("modes.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut claimed = 0;
    for (index, (name, body, expected)) in PROBES.iter().enumerate() {
        let source = format!("{header}{body}\n");
        let found = answers(&source);
        let wanted: Vec<char> = expected
            .iter()
            .map(|expected| if *expected == 'C' { 'Y' } else { '-' })
            .collect();
        if found != wanted {
            failures.push(format!(
                "{name}: the fact says {found:?}, declared {expected:?}"
            ));
        }
        let keys: Vec<String> = body
            .match_indices("m(\"")
            .map(|(at, _)| {
                let rest = &body[at + 3..];
                rest[..rest.find('"').unwrap()].to_owned()
            })
            .collect();
        for (env_index, (env, _)) in ENVIRONMENTS.iter().enumerate() {
            let result = &results[index * ENVIRONMENTS.len() + env_index];
            let marks: Vec<&str> = result["client"]
                .as_array()
                .unwrap()
                .iter()
                .map(|mark| mark.as_str().unwrap())
                .collect();
            let errors = result["errors"].as_array().unwrap();
            let broken = name.starts_with("novalidate:");
            if !errors.is_empty()
                || (!broken && marks.iter().any(|mark| mark.starts_with("error:")))
            {
                failures.push(format!("{name} ({env}): {errors:?} {marks:?}"));
            }
            for (key, expected) in keys.iter().zip(expected.iter()) {
                let ran = marks.contains(&key.as_str());
                match expected {
                    'C' if ran => failures.push(format!(
                        "{name} ({env}) `{key}`: claimed never delivered, and it ran"
                    )),
                    'T' if !ran => {
                        failures.push(format!("{name} ({env}) `{key}`: a twin, and it never ran"))
                    }
                    _ => {}
                }
                if env_index == 0 {
                    claimed += usize::from(*expected == 'C');
                    table.push(format!("{name} `{key}` | {expected} | ran {ran}"));
                }
            }
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    assert!(claimed >= 14, "{claimed} claimed handlers");
}
