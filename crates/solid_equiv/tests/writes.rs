//! Effective writes (research F2, `CheckCx::flips`) against Solid 2.0.4.
//!
//! Each probe is a module whose component (`App`, or the probe's owner) declares the signal
//! `open` and renders `{open() ? "yes" : "no"}`. The harness compiles it with this compiler for
//! the DOM (`client`) and DOM hydratable (`hydrate`) builds, renders `App` into the document,
//! flushes and reads the text, then does what the browser, a user's mouse and the host's event
//! loop do: fires `error` for each `<img src="data:,">` (jsdom loads no image); on `#t`, when
//! there is one, `pointerdown`, `mousedown` unless `pointerdown` was canceled (Pointer Events
//! §11.1), a task, then `pointerup`, `mouseup` and `click` (`HTMLElement.click()`: none on a
//! disabled control) only while `#t` is connected and drawn; lets a timer task run, flushes,
//! and reads the text again. The branch flipped when the first read says `no` and the second
//! `yes`. "Drawn" is the footer's model of layout, which jsdom has none of: not `hidden`, and
//! not inside `canvas`, `meter` or `progress` (fallback or widget content, never drawn).
//!
//! Wherever the fact answers yes, the branch must flip in every build and environment (the
//! premise holds in the harness: the component stays mounted and receives the click). The
//! `None` traps show why the fact declines: the branch never flips (a value held, a disabled
//! control, a listener stopped by a `ref`, a replaced timer, a callback that throws first, a
//! write netted back, a component never mounted), or flips before the read (a write first,
//! through the body or a non-root element's `ref` and `flush`). The calibration pairs differ by
//! one token. What jsdom cannot show (layout: `hidden`, `inert`, a closed `<dialog>`; inline
//! string handlers, which `runScripts: "outside-only"` never runs) is the unit tests' only
//! (`solid_semantic/tests/writes.rs`).
//!
//! The extension's probes ([`choices_hold_at_runtime`]: derived accessors, a run that returns
//! early, `CheckCx::flips_choice`) also need the early return never rendered after the flip:
//! Solid 2.0.4 runs a component once, so the `return` its first run took stays.
//!
//! The consumers' probes ([`consumers_hold_at_runtime`]): `solid/components-return-once` and
//! `solid/prefer-structured-class` reading a derived accessor's call through F2 (fact C7). Each
//! report there must hold in all six runs: an early return's text stays while the same
//! decision written in JSX flips (stale), a class attribute's value changes after the click
//! (computed again).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use solid_semantic::writes::Via;

const HEADER: &str = "import { createSignal, flush, Show } from \"solid-js\";\n";

/// Before the compiled probe: the host's timer, kept for the harness's own wait (a probe may
/// replace the global one).
const PRELUDE: &str = "const __wait = ((timer) => (ms) => new Promise((resolve) => timer(resolve, ms)))(globalThis.setTimeout);\n";

/// After the compiled probe: call its `installReadHook` export when it has one (the importer's
/// entry point, before the render), render `App` with the props `__PROPS__` (`{}` unless the
/// probe gives a parent's), read, click `#t`, let a task run, read again. A render or flush that
/// throws is marked (`render:`, `flush:`) and the click still delivered: a probe that does not
/// flip shows it is Solid's doing, not the harness's.
const FOOTER: &str = r#"
import { createComponent as __cc, flush as __fl } from "solid-js";
import { render as __render, isServer as __isServer } from "@solidjs/web";
// Every element's class attribute, in document order (`prefer-structured-class`'s probes).
const __classes = () => [...document.querySelectorAll("[class]")].map((e) => e.getAttribute("class")).join("|");
globalThis.done = (async () => {
  try {
    if (typeof installReadHook === "function") installReadHook();
    // A render or first flush that throws is recorded, and the click still delivered.
    try { __render(() => __cc(App, __PROPS__), document.body); } catch (e) { m("render:" + (e && e.message)); }
    try { __fl(); } catch (e) { m("flush:" + (e && e.message)); }
    m("before:" + document.body.textContent);
    m("before-class:" + __classes());
    m("before-html:" + document.body.innerHTML);
    // The browser fails to load each <img src="data:,"> and fires `error` (jsdom loads none).
    document.querySelectorAll("img").forEach((i) => i.dispatchEvent(new Event("error")));
    await __wait(0);
    const t = document.getElementById("t");
    // Layout jsdom lacks: no pointer reaches an element not drawn.
    const drawn = () => t.isConnected && !t.closest("[hidden], canvas, meter, progress");
    if (t) {
      // What a mouse does on t, in order: pointerdown; mousedown unless pointerdown was
      // canceled; pointerup, mouseup and click on t only while t is drawn.
      const opts = { bubbles: true, cancelable: true, composed: true, button: 0 };
      const pd = new MouseEvent("pointerdown", opts);
      if (drawn()) t.dispatchEvent(pd);
      if (!pd.defaultPrevented && drawn()) t.dispatchEvent(new MouseEvent("mousedown", opts));
      await __wait(0);
      if (drawn()) {
        t.dispatchEvent(new MouseEvent("pointerup", opts));
        if (!pd.defaultPrevented) t.dispatchEvent(new MouseEvent("mouseup", opts));
        t.click();
      }
    }
    await __wait(10);
    try { __fl(); } catch (e) { m("flush2:" + (e && e.message)); }
    m("after:" + document.body.textContent);
    m("after-class:" + __classes());
    m("after-html:" + document.body.innerHTML);
  } catch (error) {
    m("error:" + (error && error.message));
  }
})();
"#;

/// [`FOOTER`] for a real hydration: `hydrate` the server's markup in `#root` (`modes.cjs`).
fn rehydrate_footer() -> String {
    FOOTER
        .replace("render as __render", "hydrate as __render")
        .replace("document.body);", "document.getElementById(\"root\"));")
}

/// The SSR hydratable build's footer: the same entry point and props, rendered to a string
/// (`html:` and the markup) that the client then hydrates.
const SERVER_FOOTER: &str = r#"
import { createComponent as __cc } from "solid-js";
import { renderToString as __rts, isServer as __isServer } from "@solidjs/web";
try {
  if (typeof installReadHook === "function") installReadHook();
  m("html:" + __rts(() => __cc(App, __PROPS__)));
} catch (error) {
  m("error:" + (error && error.message));
}
"#;

/// A probe: its name, the owner's name, the module after [`HEADER`], the fact's answer (`L`,
/// `T` or `-`), and whether the branch flips after the read.
struct Probe {
    name: &'static str,
    owner: &'static str,
    module: String,
    fact: char,
    flips: bool,
}

/// `App` declaring `open`, `before` in its body, returning `template` (`OPEN`: the decision).
fn app(before: &str, template: &str) -> String {
    let template = template.replace("OPEN", "{open() ? \"yes\" : \"no\"}");
    format!(
        "export function App() {{\nconst [open, setOpen] = createSignal(false);\n{before}\nreturn {template};\n}}"
    )
}

const BUTTON: &str =
    "<div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div>";

const SPAN: &str = "<div><span id=\"t\" onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>";

fn probes() -> Vec<Probe> {
    let probe = |name, module: String, fact, flips| Probe {
        name,
        owner: "App",
        module,
        fact,
        flips,
    };
    let timer = |before: &str| app(before, "<p>OPEN</p>");
    vec![
        // Yes: the branch flips after the read.
        probe("a click listener", app("", BUTTON), 'L', true),
        probe(
            "a listener's block body",
            app("", "<div><button id=\"t\" onClick={function () { setOpen(true); }}>x</button><p>OPEN</p></div>"),
            'L',
            true,
        ),
        probe(
            "on the root",
            app("", "<button id=\"t\" onClick={() => setOpen(true)}>OPEN</button>"),
            'L',
            true,
        ),
        probe(
            "in a fragment",
            app("", "<><p>OPEN</p><span id=\"t\" onClick={() => setOpen(true)}>x</span></>"),
            'L',
            true,
        ),
        probe(
            "numbers",
            app("", BUTTON)
                .replace("createSignal(false)", "createSignal(0)")
                .replace("setOpen(true)", "setOpen(1)"),
            'L',
            true,
        ),
        probe("setTimeout", timer("setTimeout(() => setOpen(true));"), 'T', true),
        probe("setTimeout with 0", timer("setTimeout(() => setOpen(true), 0);"), 'T', true),
        probe("queueMicrotask", timer("queueMicrotask(() => { setOpen(true); });"), 'T', true),
        // Calibration: one token apart.
        probe(
            "calibration: the value held",
            app("", BUTTON).replace("setOpen(true)", "setOpen(false)"),
            '-',
            false,
        ),
        probe(
            "calibration: disabled",
            app("", BUTTON).replace("<button ", "<button disabled "),
            '-',
            false,
        ),
        probe(
            "calibration: the same truthiness",
            app("", BUTTON).replace("setOpen(true)", "setOpen(0)"),
            '-',
            false,
        ),
        // Traps: never flips.
        probe(
            "an ancestor's ref stops the click",
            app("", BUTTON).replace(
                "<div>",
                "<div ref={(el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true)}>",
            ),
            '-',
            false,
        ),
        probe(
            "a descendant stops the click",
            app("", "<div><button onClick={() => setOpen(true)}><span id=\"t\" onClick={(e) => e.stopPropagation()}>x</span></button><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "netted back",
            app("", "<div><button id=\"t\" onClick={() => { setOpen(true); setOpen(false); }}>x</button><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "setTimeout replaced",
            format!("globalThis.setTimeout = () => 0;\n{}", timer("setTimeout(() => setOpen(true));")),
            '-',
            false,
        ),
        probe(
            "a callback that throws first",
            timer("setTimeout(() => { missing(); setOpen(true); });"),
            '-',
            false,
        ),
        probe(
            "a cleared handle",
            timer("const h = setTimeout(() => setOpen(true)); clearTimeout(h);"),
            '-',
            false,
        ),
        Probe {
            name: "a component never mounted",
            owner: "Panel",
            module: format!(
                "{}\nexport function App() {{ const p = <Panel />; return <p>out</p>; }}",
                app("", BUTTON).replace("export function App()", "function Panel()")
            ),
            fact: '-',
            flips: false,
        },
        Probe {
            name: "the module's own condition the write falsifies",
            owner: "Panel",
            module: format!(
                "let peek = () => false;\n{}\nexport function App() {{ const p = <Panel />; return <Show when={{!peek()}}>{{p}}</Show>; }}",
                app("peek = open;", BUTTON).replace("export function App()", "function Panel()")
            ),
            fact: '-',
            flips: false,
        },
        // Round 1's review: another listener of the template stops the write's (R1–R6), content
        // never drawn (C1), a write due in 24.8 days (T1); each with its live twin.
        probe("control: a span", app("", SPAN), 'L', true),
        probe(
            "R1 an ancestor's pointerdown removes the target",
            app("", "<div onPointerDown={(e) => e.target.remove()}><span id=\"t\" onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "R2 the element's own pointerdown removes it",
            app("", "<div><span id=\"t\" onPointerDown={(e) => e.currentTarget.remove()} onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "R3 an ancestor's pointerdown hides the target",
            app("", "<div onPointerDown={(e) => { e.target.hidden = true; }}><span id=\"t\" onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "R4 a canceled pointerdown, the write on mousedown",
            app("", "<div onPointerDown={(e) => e.preventDefault()}><span id=\"t\" onMouseDown={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "R4 twin: mousedown alone",
            app("", "<div><span id=\"t\" onMouseDown={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            'L',
            true,
        ),
        probe(
            "R5 an ancestor's mousedown disables the button",
            app("", "<div onMouseDown={(e) => { e.target.disabled = true; }}><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "R6 a sibling img's error removes the parent",
            app("", "<div><img src=\"data:,\" onError={(e) => e.currentTarget.parentNode.remove()} /><span id=\"t\" onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "R6 twin: the img without its listener",
            app("", "<div><img src=\"data:,\" /><span id=\"t\" onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            'L',
            true,
        ),
        probe(
            "C1 canvas fallback",
            app("", "<div><canvas><span id=\"t\" onClick={() => setOpen(true)}>x</span></canvas><p>OPEN</p></div>"),
            '-',
            false,
        ),
        probe(
            "C1 twin: the span after the canvas",
            app("", "<div><canvas></canvas><span id=\"t\" onClick={() => setOpen(true)}>x</span><p>OPEN</p></div>"),
            'L',
            true,
        ),
        probe(
            "T1 a write due in 24.8 days",
            timer("setTimeout(() => setOpen(true), 2147483647);"),
            '-',
            false,
        ),
        // Traps: written before the read.
        probe("a write first, flushed", app("setOpen(true); flush();", BUTTON), '-', false),
        probe(
            "a non-root element writes first, with flush",
            // `mouseenter` is bound on the element itself (not delegated): a dispatch reaches it
            // while the element is still detached, before the read below it.
            app("", "<div><button onMouseEnter={() => setOpen(true)} ref={(el) => { el.dispatchEvent(new MouseEvent(\"mouseenter\")); flush(); }}>x</button><p>OPEN</p></div>"),
            '-',
            false,
        ),
    ]
}

/// The fact's answer for `open` and the owner `owner` of `source`.
fn answer(source: &str, owner: &'static str) -> char {
    answers(source, owner).0
}

/// [`answer`], and whether `flips_choice` answers too (it implies `flips`).
fn answers(source: &str, owner: &'static str) -> (char, bool) {
    struct Ask(&'static str);
    impl Check for Ask {
        fn rule(&self) -> &'static str {
            "test/writes"
        }
        fn description(&self) -> &'static str {
            "the effective-writes answer for `open`"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let scoping = &cx.facts.scoping;
            let symbol = |name: &str| {
                scoping
                    .symbol_ids()
                    .find(|&symbol| scoping.symbol_name(symbol) == name)
            };
            let found = match (
                symbol("open"),
                symbol(self.0).and_then(|s| cx.calls().bound(s)),
            ) {
                (Some(getter), Some(owner)) => {
                    let flip = match cx.flips(getter, owner).map(|flip| flip.via) {
                        Some(Via::Listener) => "L",
                        Some(Via::Timer) => "T",
                        Some(Via::ArrayNow) => "A",
                        None => "-",
                    };
                    let chosen = cx.flips_choice(getter, owner);
                    assert!(
                        chosen.is_none() || flip != "-",
                        "flips_choice implies flips"
                    );
                    format!("{flip}{}", if chosen.is_some() { "C" } else { "-" })
                }
                _ => "??".to_owned(),
            };
            cx.report(Span::new(0, 0), found, Vec::new());
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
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
    let check: &'static Ask = Box::leak(Box::new(Ask(owner)));
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(check, Severity::Warning)],
    );
    let message = found
        .first()
        .map(|diagnostic| diagnostic.message.clone())
        .unwrap_or_default();
    let mut chars = message.chars();
    (chars.next().unwrap_or('?'), chars.next() == Some('C'))
}

const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// One run's marks: the DOM build rendering (`client`), the DOM hydratable build rendering
/// fresh (`hydrate`), the DOM hydratable build hydrating the SSR hydratable build's markup
/// (`rehydrate`, when asked; empty otherwise), and the errors.
struct Ran {
    client: Vec<String>,
    hydrate: Vec<String>,
    rehydrate: Vec<String>,
    errors: Vec<String>,
}

/// Each build's marks and errors, per probe and environment, `App` rendered with `{}`.
fn run(probes: &[(String, String)]) -> Vec<Ran> {
    let probes: Vec<(String, String, &str)> = probes
        .iter()
        .map(|(name, source)| (name.clone(), source.clone(), "{}"))
        .collect();
    run_with(&probes, false)
}

/// [`run`], each probe with the props `App` is rendered with, and with `rehydrate` a real
/// hydration of the server's markup too.
fn run_with(probes: &[(String, String, &str)], rehydrate: bool) -> Vec<Ran> {
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (name, source, props) in probes {
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let compile =
                |mode: Mode, footer: &str| match backend.compile(name, "probe.tsx", source, mode) {
                    Ok(code) => format!("{PRELUDE}{code}{}", footer.replace("__PROPS__", props)),
                    Err(error) => panic!("{name}: compile: {error}"),
                };
            let mut case = serde_json::json!({
                "key": name,
                "env": env,
                "client": compile(Mode::Dom, FOOTER),
                "hydrate": compile(Mode::DomHydratable, FOOTER),
                // The server build renders nothing a user clicks: not asked.
                "server": "0;",
            });
            if rehydrate {
                case["ssr"] = compile(Mode::SsrHydratable, SERVER_FOOTER).into();
                case["rehydrate"] = compile(Mode::DomHydratable, &rehydrate_footer()).into();
            }
            input.push(case);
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
    let strings = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    results
        .iter()
        .map(|result| Ran {
            client: strings(result, "client"),
            hydrate: strings(result, "hydrate"),
            rehydrate: strings(result, "rehydrate"),
            errors: strings(result, "errors"),
        })
        .collect()
}

/// Whether a build's marks show the branch flipping after the read: in the page's text, or in
/// its markup (an attribute's value: `title={open() ? "yes" : "no"}`).
fn flipped(marks: &[String]) -> bool {
    let read = |prefix: &str| {
        marks
            .iter()
            .find_map(|mark| mark.strip_prefix(prefix).map(str::to_owned))
    };
    let flips = |before: &str, after: &str| match (read(before), read(after)) {
        (Some(before), Some(after)) => {
            before.contains("no")
                && !before.contains("yes")
                && after.contains("yes")
                && !after.contains("no")
        }
        _ => false,
    };
    flips("before:", "after:") || flips("before-html:", "after-html:")
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn flips_hold_at_runtime() {
    let probes = probes();
    let prepared: Vec<(String, String)> = probes
        .iter()
        .map(|probe| (probe.name.to_owned(), format!("{HEADER}{}", probe.module)))
        .collect();
    let ran = run(&prepared);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut yes = 0;
    for (index, (probe, (_, source))) in probes.iter().zip(&prepared).enumerate() {
        let fact = answer(source, probe.owner);
        yes += usize::from(fact != '-');
        if fact != probe.fact {
            failures.push(format!(
                "{}: the fact says {fact}, declared {}",
                probe.name, probe.fact
            ));
        }
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        let mut flips = Vec::new();
        for ran in runs {
            if ran.errors.iter().any(|error| error.starts_with("bundle")) {
                failures.push(format!("{}: {:?}", probe.name, ran.errors));
            }
            flips.push(flipped(&ran.client));
            flips.push(flipped(&ran.hydrate));
        }
        let always = flips.iter().all(|&flip| flip);
        let never = flips.iter().all(|&flip| !flip);
        if (probe.flips && !always) || (!probe.flips && !never) {
            failures.push(format!(
                "{}: flips {flips:?}, declared {}: {:?}",
                probe.name,
                probe.flips,
                runs.iter()
                    .map(|ran| (&ran.client, &ran.hydrate, &ran.errors))
                    .collect::<Vec<_>>()
            ));
        }
        if fact != '-' && !always {
            failures.push(format!(
                "{}: proven, and the branch did not flip",
                probe.name
            ));
        }
        table.push(format!(
            "{} | fact {fact} | runtime {} | client {:?}",
            probe.name,
            if always { "flips" } else { "no flip" },
            runs[0].client
        ));
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(yes >= 12, "{yes} yes answers");
}

/// A probe of the fact's extension (derived accessors, a run that returns early,
/// `flips_choice`): its name, the module after [`HEADER`] (`App`'s; `OPEN` reads the signal,
/// an early return renders `early`), `flips`' and `flips_choice`'s answers, and whether the
/// branch flips after the read with the early return never rendered: Solid 2.0.4 runs a
/// component once, so the return its first run took stays, whatever the signal becomes (the
/// bug `solid/components-return-once` reports).
struct Choice {
    name: &'static str,
    module: String,
    fact: char,
    chooses: bool,
    /// `None`: in some builds only (a development hook).
    flips: Option<bool>,
    /// The props `App` is rendered with: `{}`, or an unseen parent's.
    props: &'static str,
    /// The fact answers under a premise the probe breaks (an unseen parent's getter that
    /// throws): a yes that does not flip is the premise's, declared.
    premise: bool,
}

/// `App` declaring `open` and, where `body` calls it, its derived accessor `on`, then `body`.
fn early(body: &str) -> String {
    let on = if body.contains("on()") {
        "const on = () => open();\n"
    } else {
        ""
    };
    format!(
        "export function App(props) {{\nconst [open, setOpen] = createSignal(false);\n{on}{}\n}}",
        body.replace("OPEN", "{open() ? \"yes\" : \"no\"}")
    )
}

/// The template the first run takes.
const TAKEN: &str =
    "return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div>;";

fn choices() -> Vec<Choice> {
    let choice = |name, module: String, fact, chooses, flips| Choice {
        name,
        module,
        fact,
        chooses,
        flips: Some(flips),
        props: "{}",
        premise: false,
    };
    let with = |before: &str| early(&format!("{before}\n{TAKEN}"));
    vec![
        // The consumers' rows, and each yes's twin one token apart.
        choice(
            "the template reads `on()`",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>{on() ? \"yes\" : \"no\"}</p></div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "twin: `let on`",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>{on() ? \"yes\" : \"no\"}</p></div>;")
                .replace("const on", "let on"),
            '-',
            false,
            true,
        ),
        // #282: a void element's children are dropped in every build (as the official compiler
        // drops them): the read in one never happens, nothing flips, and the server's markup
        // hydrates.
        choice(
            "#282 the read in a void element's child",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><br>OPEN</br></div>;"),
            '-',
            false,
            false,
        ),
        choice(
            "#282 the read in a void element's grandchild",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><img><b>OPEN</b></img></div>;"),
            '-',
            false,
            false,
        ),
        choice(
            "#282 twin: the read after the void element",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><br />OPEN</div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "#282 twin: after a void element's dropped child",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><input>{open() ? \"in\" : \"out\"}</input><p>OPEN</p></div>;"),
            'L',
            false,
            true,
        ),
        choice("`const x = open();` first", with("const x = open();"), 'L', false, true),
        choice("twin: `open(1)`", with("const x = open(1);"), '-', false, true),
        choice("`if (props.x) { … }` first", with("if (props.x) { const y = 1; }"), 'L', false, true),
        choice("twin: `props?.x`", with("if (props?.x) { const y = 1; }"), '-', false, true),
        choice("`if (open()) return`", with("if (open()) return <b>early</b>;"), 'L', true, true),
        choice("twin: `open(1)` in the test", with("if (open(1)) return <b>early</b>;"), '-', false, true),
        choice("`if (on()) return`", with("if (on()) return <b>early</b>;"), 'L', true, true),
        choice(
            "twin: `let on` in the test",
            with("if (on()) return <b>early</b>;").replace("const on", "let on"),
            '-',
            false,
            true,
        ),
        choice(
            "`if (!open())` returns the template",
            early(&format!("if (!open()) {TAKEN}\nreturn <b>early</b>;")),
            'L',
            true,
            true,
        ),
        choice(
            "twin: the same truthiness",
            early(&format!("if (!open()) {TAKEN}\nreturn <b>early</b>;")).replace("setOpen(true)", "setOpen(0)"),
            '-',
            false,
            false,
        ),
        choice(
            "`if … else`",
            early(&format!("if (open()) return <b>early</b>;\nelse {TAKEN}")),
            'L',
            true,
            true,
        ),
        choice(
            "twin: disabled",
            early(&format!("if (open()) return <b>early</b>;\nelse {TAKEN}")).replace("<button ", "<button disabled "),
            '-',
            false,
            false,
        ),
        choice(
            "a timer, the early return first",
            early("if (open()) return <b>early</b>;\nsetTimeout(() => setOpen(true));\nreturn <p>OPEN</p>;"),
            'T',
            true,
            true,
        ),
        choice(
            "twin: a delay past 10 s",
            early("if (open()) return <b>early</b>;\nsetTimeout(() => setOpen(true), 10001);\nreturn <p>OPEN</p>;"),
            '-',
            false,
            false,
        ),
        choice("the accessor used twice", early("if (on()) return <b>early</b>;\nreturn <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>{on() ? \"yes\" : \"no\"}</p></div>;"), 'L', true, true),
        // F2-b: an attribute's read, computed as the element is created (the compiler's
        // render effect, or the server's markup hydrated); `!!`; `+` and comparisons of
        // primitives. Each yes with its twin one token apart.
        choice(
            "a read only in an attribute",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p title={open() ? \"yes\" : \"no\"}>p</p></div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "twin: the read in the attribute's `?:` branch",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p title={props.x ? open() : \"no\"}>p</p></div>;"),
            '-',
            false,
            false,
        ),
        // The review of #297 (B1): the compiler drops every attribute but the last of a name,
        // unevaluated; the last one counts.
        choice(
            "twin: a read only in a repeated title",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p title={open() ? \"yes\" : \"no\"} title=\"x\">p</p></div>;"),
            '-',
            false,
            false,
        ),
        choice(
            "a read in the last of two titles",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p title=\"x\" title={open() ? \"yes\" : \"no\"}>p</p></div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "a derived read only in a class",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p class={`c ${on() ? \"yes\" : \"no\"}`}>p</p></div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "twin: the class's value held",
            early("return <div><button id=\"t\" onClick={() => setOpen(false)}>x</button><p class={`c ${on() ? \"yes\" : \"no\"}`}>p</p></div>;"),
            '-',
            false,
            false,
        ),
        choice(
            "a read only in the root's attribute",
            early("return <button id=\"t\" data-state={\"is \" + (open() ? \"yes\" : \"no\")} onClick={() => setOpen(true)}>x</button>;"),
            'L',
            false,
            true,
        ),
        choice(
            "twin: disabled",
            early("return <button id=\"t\" disabled data-state={\"is \" + (open() ? \"yes\" : \"no\")} onClick={() => setOpen(true)}>x</button>;"),
            '-',
            false,
            false,
        ),
        choice(
            "`+` in a child",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>{\"is \" + (open() ? \"yes\" : \"no\")}</p></div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "twin: `+` of an object",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>{\"is \" + (open() ? \"yes\" : \"no\") + {}}</p></div>;"),
            '-',
            false,
            true,
        ),
        choice(
            "`===` in a child",
            early("return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>{open() === false ? \"no\" : \"yes\"}</p></div>;"),
            'L',
            false,
            true,
        ),
        choice(
            "`<` in the accessor's body, a timer",
            early("setTimeout(() => setOpen(true));\nreturn <p>{on() ? \"no\" : \"yes\"}</p>;")
                .replace("() => open()", "() => open() < 1"),
            'T',
            false,
            true,
        ),
        choice(
            "twin: a delay past 10 s",
            early("setTimeout(() => setOpen(true), 10001);\nreturn <p>{on() ? \"no\" : \"yes\"}</p>;")
                .replace("() => open()", "() => open() < 1"),
            '-',
            false,
            false,
        ),
        choice("`if (!!open()) return`", with("if (!!open()) return <b>early</b>;"), 'L', true, true),
        choice("twin: `!!open(1)`", with("if (!!open(1)) return <b>early</b>;"), '-', false, true),
        // F2-a: a returned conditional the signal decides (`?:`, `&&`, `||`, through `!`): the
        // compiler leaves it plain JavaScript, so the first run's branch stays. Each yes with
        // its twin one token apart.
        choice(
            "a returned `?:`",
            early("return open() ? <b>early</b> : <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div>;"),
            'L',
            true,
            true,
        ),
        choice(
            "twin: the same truthiness",
            early("return open() ? <b>early</b> : <div><button id=\"t\" onClick={() => setOpen(0)}>x</button><p>OPEN</p></div>;"),
            '-',
            false,
            false,
        ),
        choice(
            "a returned `?:` through the accessor's `!`",
            early("return !on() ? <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div> : <b>early</b>;"),
            'L',
            true,
            true,
        ),
        choice(
            "a nested returned `?:`",
            early("return open() ? <b>early</b> : !open() ? <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div> : null;"),
            'L',
            true,
            true,
        ),
        choice(
            "twin: disabled",
            early("return open() ? <b>early</b> : !open() ? <div><button id=\"t\" disabled onClick={() => setOpen(true)}>x</button><p>OPEN</p></div> : null;"),
            '-',
            false,
            false,
        ),
        choice(
            "a returned `!x && …`, a timer",
            early("setTimeout(() => setOpen(true));\nreturn !open() && <p>OPEN</p>;"),
            'T',
            true,
            true,
        ),
        choice(
            "twin: a delay past 10 s",
            early("setTimeout(() => setOpen(true), 10001);\nreturn !open() && <p>OPEN</p>;"),
            '-',
            false,
            false,
        ),
        choice(
            "a listener only in the branch not taken writes too",
            early("return open() ? <b onClick={() => setOpen(true)}>early</b> : <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div>;"),
            'L',
            true,
            true,
        ),
        choice(
            "an early `return null`",
            early("if (open()) return null;\nreturn <div><button id=\"t\" onClick={() => setOpen(true)}>x</button><p>OPEN</p></div>;"),
            'L',
            true,
            true,
        ),
        // Traps: the runtime does not flip after the read, or the run takes another return.
        choice("a write in the run", with("setOpen(true); flush(); if (open()) return <b>early</b>;"), '-', false, false),
        choice(
            "the write in the early return's listener",
            early("if (open()) return <div><button id=\"t\" onClick={() => setOpen(true)}>x</button></div>;\nreturn <p>OPEN</p>;"),
            '-',
            false,
            false,
        ),
        choice(
            "a non-root element writes first, with flush",
            early("if (on()) return <b>early</b>;\nreturn <div><button onMouseEnter={() => setOpen(true)} ref={(el) => { el.dispatchEvent(new MouseEvent(\"mouseenter\")); flush(); }}>x</button><p>OPEN</p></div>;"),
            '-',
            false,
            false,
        ),
        choice(
            "an ancestor's ref stops the click",
            with("if (on()) return <b>early</b>;").replace(
                "<div>",
                "<div ref={(el) => el.addEventListener(\"click\", (e) => e.stopPropagation(), true)}>",
            ),
            '-',
            false,
            false,
        ),
        choice(
            "a merged props object whose getter throws",
            with("const p = merge(props, { get x() { throw new Error(\"x\"); } }); if (p.x) return <b>early</b>;"),
            '-',
            false,
            false,
        ),
        // The extension's review (`sol-f2-extension.md`). 1: a first-flush effect stops the
        // click's write (Solid's write hook throws before the write stages) or removes the
        // listener's element by its window name; the twin's effect does nothing.
        choice(
            "an effect installs a write hook",
            format!(
                "import {{ createEffect, setWriteHook }} from \"solid-js\";\n{}",
                with("createEffect(() => 0, () => setWriteHook(() => { throw Error(\"write stopped\"); }));\nif (on()) return <b>early</b>;")
            ),
            '-',
            false,
            false,
        ),
        choice(
            "an effect removes the named button",
            format!(
                "import {{ createEffect }} from \"solid-js\";\n{}",
                with("createEffect(() => 0, () => t.remove());\nif (on()) return <b>early</b>;")
            ),
            '-',
            false,
            false,
        ),
        choice(
            "twin: an effect that does nothing",
            format!(
                "import {{ createEffect }} from \"solid-js\";\n{}",
                with("createEffect(() => 0, () => {});\nif (on()) return <b>early</b>;")
            ),
            'L',
            true,
            true,
        ),
        // 2: an export installs a read hook that throws, called before the render: the first
        // read throws in development (Solid 2.0.4's `devRead`); production ignores the hook.
        Choice {
            name: "an exported read-hook installer",
            module: format!(
                "import {{ setReadWatch }} from \"solid-js\";\nexport function installReadHook() {{ setReadWatch(() => {{ throw Error(\"read stopped\"); }}); }}\n{}",
                with("if (on()) return <b>early</b>;")
            ),
            fact: '-',
            chooses: false,
            flips: None,
            props: "{}",
            premise: false,
        },
        // 3: an unseen parent's getter that throws on the client (`isServer` false): the
        // premise, vouched for (ruling P2); a parent of the module's own is unit-tested
        // (`solid_semantic`'s `the_review_repros`: no bundle resolves an import of itself).
        Choice {
            name: "premise: an unseen parent's getter throws on the client",
            module: with("if (props.name) { const y = 1; }\nif (on()) return <b>early</b>;"),
            fact: 'L',
            chooses: true,
            flips: Some(false),
            props: "{ get name() { if (!__isServer) throw Error(\"client prop\"); return false; } }",
            premise: true,
        },
        choice(
            "twin: the parent's getter returns",
            with("if (props.name) { const y = 1; }\nif (on()) return <b>early</b>;"),
            'L',
            true,
            true,
        ),
        // Round 2 (`opus-f2-extension-round2.md`): a callback's parameters run as Solid calls it
        // at the first flush; a default that throws halts the reactive system (no flip).
        Choice {
            name: "an effect's parameter default throws",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect(() => 0, (v, x = boom()) => {});\nif (on()) return <b>early</b>;")
            ),
            fact: '-',
            chooses: false,
            flips: Some(false),
            props: "{}",
            premise: false,
        },
        Choice {
            name: "twin: a plain second parameter",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect(() => 0, (v, x) => {});\nif (on()) return <b>early</b>;")
            ),
            fact: 'L',
            chooses: true,
            flips: Some(true),
            props: "{}",
            premise: false,
        },
        Choice {
            name: "an effect's parameter destructures null",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect(() => null, ({ a }) => {});\nif (on()) return <b>early</b>;")
            ),
            fact: '-',
            chooses: false,
            flips: Some(false),
            props: "{}",
            premise: false,
        },
        Choice {
            name: "twin: the value bound plainly",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect(() => null, (a) => {});\nif (on()) return <b>early</b>;")
            ),
            fact: 'L',
            chooses: true,
            flips: Some(true),
            props: "{}",
            premise: false,
        },
        Choice {
            name: "a tagged template in a parameter default",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect(() => 0, (v, x = boom`x`) => {});\nif (on()) return <b>early</b>;")
            ),
            fact: '-',
            chooses: false,
            flips: Some(false),
            props: "{}",
            premise: false,
        },
        Choice {
            name: "a compute half's parameter default throws",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect((x = boom()) => 0, () => {});\nif (on()) return <b>early</b>;")
            ),
            fact: '-',
            chooses: false,
            flips: None,
            props: "{}",
            premise: false,
        },
        Choice {
            name: "twin: the compute half's plain parameter",
            module: format!(
                "import {{ createEffect }} from \"solid-js\";\nfunction boom() {{ throw Error(\"boom\"); }}\n{}",
                with("createEffect((x) => 0, () => {});\nif (on()) return <b>early</b>;")
            ),
            fact: 'L',
            chooses: true,
            flips: Some(true),
            props: "{}",
            premise: false,
        },
        // A microtask that throws: recorded by the runner (`modes.cjs`), not its crash. Its
        // registration returns (F1-T, the client build), so the early return is reached and
        // chosen; the throw comes later, in the job.
        choice(
            "a microtask throws",
            with("queueMicrotask(() => { throw Error(\"mq\"); });\nif (on()) return <b>early</b>;"),
            'L',
            true,
            true,
        ),
        choice(
            "a promise reaction throws",
            with("Promise.resolve().then(() => { throw Error(\"p\"); });\nif (on()) return <b>early</b>;"),
            'L',
            true,
            true,
        ),
        // 4: a dead derived call is no read: nothing reads the signal before the write.
        choice(
            "a dead derived call",
            early("if (false) on();\nreturn <div><button id=\"t\" onClick={() => setOpen(true)}>x</button></div>;"),
            '-',
            false,
            false,
        ),
    ]
}

/// Whether a build's marks show the branch flipping after the read, the early return never
/// rendered.
fn chose(marks: &[String]) -> bool {
    flipped(marks)
        && marks
            .iter()
            .all(|mark| !mark.contains("early") && !mark.starts_with("error:"))
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn choices_hold_at_runtime() {
    let choices = choices();
    let prepared: Vec<(String, String, &str)> = choices
        .iter()
        .map(|probe| {
            let header = if probe.module.contains("merge(") {
                HEADER.replace("import {", "import { merge,")
            } else {
                HEADER.to_owned()
            };
            (
                probe.name.to_owned(),
                format!("{header}{}", probe.module),
                probe.props,
            )
        })
        .collect();
    // Every build: DOM, DOM hydratable rendering fresh, and the SSR hydratable build's markup
    // hydrated; each in production and development.
    let ran = run_with(&prepared, true);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    for (index, (probe, (_, source, _))) in choices.iter().zip(&prepared).enumerate() {
        let (fact, chooses) = answers(source, "App");
        if fact != probe.fact || chooses != probe.chooses {
            failures.push(format!(
                "{}: the fact says {fact} {chooses}, declared {} {}",
                probe.name, probe.fact, probe.chooses
            ));
        }
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        let mut flips = Vec::new();
        for ran in runs {
            // A server render that throws leaves nothing to hydrate (`ssr: no html`): no flip.
            if ran.errors.iter().any(|error| error.starts_with("bundle")) {
                failures.push(format!("{}: {:?}", probe.name, ran.errors));
            }
            flips.push(chose(&ran.client));
            flips.push(chose(&ran.hydrate));
            flips.push(chose(&ran.rehydrate));
        }
        let always = flips.iter().all(|&flip| flip);
        let never = flips.iter().all(|&flip| !flip);
        let held = match probe.flips {
            Some(true) => always,
            Some(false) => never,
            None => !always && !never,
        };
        if !held {
            failures.push(format!(
                "{}: flips {flips:?}, declared {:?}: {:?}",
                probe.name,
                probe.flips,
                runs.iter()
                    .map(|ran| (&ran.client, &ran.hydrate, &ran.rehydrate, &ran.errors))
                    .collect::<Vec<_>>()
            ));
        }
        if fact != '-' && !always && !probe.premise {
            failures.push(format!(
                "{}: proven, and the branch did not flip",
                probe.name
            ));
        }
        table.push(format!(
            "{} | fact {fact}{} | runtime {} | flips (client, hydrate, rehydrate) x (prod, dev) {flips:?} | rehydrate {:?}",
            probe.name,
            if chooses { "C" } else { "-" },
            if always {
                "flips, early return never rendered"
            } else if never {
                "no flip"
            } else {
                "flips in some builds"
            },
            runs[0].rehydrate
        ));
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A consumer's probe ([`consumers_hold_at_runtime`]): the rule, side A (the module as written),
/// side B (`components-return-once`: the same decision written in JSX; none for a class),
/// whether the rule reports side A, and the runtime verdict declared: stale (`Some(true)`:
/// side A's text stays while side B flips; a class computed again), not (`Some(false)`), or
/// mixed across builds (`None`).
struct Consumer {
    name: &'static str,
    rule: &'static str,
    module: String,
    jsx: Option<String>,
    reported: bool,
    stale: Option<bool>,
}

const CRO: &str = "solid/components-return-once";
const PSC: &str = "solid/prefer-structured-class";

/// `App` declaring `b` and its derived accessor `open`, `body` its statements.
fn derived(accessor: &str, body: &str) -> String {
    format!(
        "export function App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => {accessor};\n{body}\n}}"
    )
}

/// An early return on `test` (side A) and its decision in JSX (side B), `before` the final
/// return in both.
fn early_pair(
    accessor: &str,
    test: &str,
    early: &str,
    before: &str,
    last: &str,
) -> (String, String) {
    (
        derived(
            accessor,
            &format!("if ({test}) return {early};\n{before}\nreturn {last};"),
        ),
        derived(
            accessor,
            &format!("{before}\nreturn <>{{{test} ? {early} : {last}}}</>;"),
        ),
    )
}

/// A final `return` of `value` (side A) and of `value` in a fragment (side B), `before` it in
/// both.
fn final_pair(accessor: &str, before: &str, value: &str) -> (String, String) {
    (
        derived(accessor, &format!("{before}\nreturn {value};")),
        derived(accessor, &format!("{before}\nreturn <>{{{value}}}</>;")),
    )
}

/// 17 exported components beside `App`, each creating a signal it renders: a module past the
/// 16 primitive calls #288 bounded F2's questions to.
fn crowd() -> String {
    (0..17)
        .map(|index| {
            format!(
                "export function P{index}() {{\nconst [s, setS] = createSignal({index});\nreturn <p>{{s()}}</p>;\n}}\n"
            )
        })
        .collect()
}

/// `App` declaring `b`, `c` and `d` and four derived accessors (`open`, `shut` of `b`, `on` of
/// `c`, `up` of `d`), `body` its statements.
fn three_signals(body: &str) -> String {
    format!(
        "export function App() {{\nconst [b, setB] = createSignal(false);\nconst [c, setC] = createSignal(false);\nconst [d, setD] = createSignal(false);\nconst open = () => b();\nconst shut = () => !b();\nconst on = () => c();\nconst up = () => d();\n{body}\n}}"
    )
}

/// `El` declaring `o` and its derived accessor `on`, returning a `div` whose class is `class`
/// and whose children are `children`.
fn classed(accessor: &str, class: &str, children: &str) -> String {
    format!(
        "export function App() {{\nconst [o, setO] = createSignal(false);\nconst on = () => {accessor};\nreturn <div class={{{class}}}>{children}</div>;\n}}"
    )
}

fn consumers() -> Vec<Consumer> {
    let cro = |name, (module, jsx): (String, String), reported, stale| Consumer {
        name,
        rule: CRO,
        module,
        jsx: Some(jsx),
        reported,
        stale,
    };
    let psc = |name, module: String, reported, stale| Consumer {
        name,
        rule: PSC,
        module,
        jsx: None,
        reported,
        stale,
    };
    let no = "<b id=\"t\" onClick={() => setB(true)}>no</b>";
    let class = "`btn ${on() ? \"active\" : \"\"}`";
    let button = "<button id=\"t\" onClick={() => setO(true)}>x</button>{on() ? \"y\" : \"n\"}";
    vec![
        // Reported: F2 proves the choice flips, the two returns render different tags.
        cro(
            "cro: a listener",
            early_pair("b()", "open()", "<i>yes</i>", "", no),
            true,
            Some(true),
        ),
        cro(
            "cro: the accessor negates",
            early_pair(
                "!b()",
                "open()",
                "<i id=\"t\" onClick={() => setB(true)}>no</i>",
                "",
                "<b>yes</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: the test negates",
            early_pair(
                "b()",
                "!open()",
                "<i id=\"t\" onClick={() => setB(true)}>no</i>",
                "",
                "<b>yes</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a nested listener",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "",
                "<b><u id=\"t\" onClick={() => setB(true)}>no</u></b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a timer",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "setTimeout(() => setB(true));",
                "<b>no</b>",
            ),
            true,
            Some(true),
        ),
        // The fix gate's `Later`: a timer the early return's block registers (no fix).
        cro(
            "cro: a timer in the early return's block",
            (
                derived(
                    "!b()",
                    "if (open()) {\nsetTimeout(() => setB(true));\nreturn <p>no</p>;\n}\nreturn <section>yes</section>;",
                ),
                derived(
                    "!b()",
                    "setTimeout(() => setB(true));\nreturn <>{open() ? <p>no</p> : <section>yes</section>}</>;",
                ),
            ),
            true,
            Some(true),
        ),
        // Past the 16 primitive calls #288 asked F2 in (17 exported components beside `App`,
        // each with its signal): F2's questions share one visit of the module.
        cro(
            "cro: past 16 primitive calls",
            {
                let (a, b) = early_pair("b()", "open()", "<i>yes</i>", "", no);
                (format!("{a}\n{}", crowd()), format!("{b}\n{}", crowd()))
            },
            true,
            Some(true),
        ),
        // Four accessors over three signals, each signal in a guard (#288 asked of two): `shut`'s
        // branch is taken, `open`'s the other run's; `on`'s and `up`'s questions decline.
        cro(
            "cro: three signals in guards",
            (
                three_signals(
                    "if (open()) return <i>yes</i>;\nif (shut()) return <s id=\"t\" onClick={() => setB(true)}>no</s>;\nif (on()) return <u onClick={() => setC(true)}>on</u>;\nif (up()) return <em onClick={() => setD(true)}>up</em>;\nreturn <b>last</b>;",
                ),
                three_signals(
                    "return <>{open() ? <i>yes</i> : shut() ? <s id=\"t\" onClick={() => setB(true)}>no</s> : on() ? <u onClick={() => setC(true)}>on</u> : up() ? <em onClick={() => setD(true)}>up</em> : <b>last</b>}</>;",
                ),
            ),
            true,
            Some(true),
        ),
        // Silent: F2 declines (each with its runtime).
        cro(
            "cro: the same truthiness written",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "",
                "<b id=\"t\" onClick={() => setB(0)}>no</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: an ancestor writes it back",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "",
                "<b onClick={() => setB(false)}><u id=\"t\" onClick={() => setB(true)}>no</u></b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: disabled",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "",
                "<button id=\"t\" disabled onClick={() => setB(true)}>no</button>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: written and flushed first",
            {
                let (a, b) = early_pair("b()", "open()", "<i>yes</i>", "", no);
                let first =
                    |side: String| side.replace("const open", "setB(true);\nflush();\nconst open");
                (first(a), first(b))
            },
            false,
            Some(false),
        ),
        // F2-b: `!!`, and `+` and a comparison of primitives in the template taken.
        cro(
            "cro: `!!open()`",
            early_pair("b()", "!!open()", "<i>yes</i>", "", no),
            true,
            Some(true),
        ),
        cro(
            "cro: `!!open()`, the same truthiness",
            early_pair(
                "b()",
                "!!open()",
                "<i>yes</i>",
                "",
                "<b id=\"t\" onClick={() => setB(0)}>no</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: `+` and `===` in the template taken",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "",
                "<b id=\"t\" title={'n: ' + (b() === false)} onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: `+` of an object",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "",
                "<b id=\"t\" title={'n: ' + (b() === false) + {}} onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(true),
        ),
        // A text-free branch: side B's markup changes (`changed`).
        cro(
            "cro: the other return has no text",
            early_pair("b()", "open()", "<br />", "", no),
            true,
            Some(true),
        ),
        // F2-c (M17): one tag, the two returns' static markup different.
        cro(
            "cro: one tag",
            early_pair("b()", "open()", "<b>yes</b>", "", no),
            true,
            Some(true),
        ),
        // Silent: one tag and the same markup (not stale); a part not static (stale, F2-c
        // declines: recall).
        // F2-c: one tag, the class tokens differ (reported); white space the compiler
        // collapses (not stale), or the page may not show, a class's order or repeats (the DOM
        // changes, nothing a style selects or a reader sees: silent by the owner's ruling).
        cro(
            "cro: one tag, class tokens",
            early_pair(
                "b()",
                "open()",
                "<b class=\"yes\">x</b>",
                "",
                "<b id=\"t\" class=\"no\" onClick={() => setB(true)}>x</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: one tag, a class's space run",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\" class=\"x  y\" onClick={() => setB(true)}>no</b>",
                "",
                "<b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: one tag, a class's NBSP",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\" class=\"x\u{a0}y\" onClick={() => setB(true)}>no</b>",
                "",
                "<b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: one tag, a class's edge space",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\" class=\"x y \" onClick={() => setB(true)}>no</b>",
                "",
                "<b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(true),
        ),
        cro(
            "cro: one tag, a class repeated",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\" class=\"x x\" onClick={() => setB(true)}>no</b>",
                "",
                "<b id=\"t\" class=\"x\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(true),
        ),
        cro(
            "cro: one tag, a class's order",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\" class=\"y x\" onClick={() => setB(true)}>no</b>",
                "",
                "<b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(true),
        ),
        cro(
            "cro: one tag, a title's edge space",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\" title=\"a \" onClick={() => setB(true)}>no</b>",
                "",
                "<b id=\"t\" title=\"a\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: one tag, text's edge space",
            early_pair(
                "b()",
                "open()",
                "<b id=\"t\">no </b>",
                "",
                "<b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(true),
        ),
        cro(
            "cro: one tag, the same markup",
            early_pair("b()", "open()", "<b id=\"t\">no</b>", "", no),
            false,
            Some(false),
        ),
        cro(
            "cro: one tag, a part not static",
            early_pair("b()", "open()", "<b>{\"yes\"}</b>", "", no),
            false,
            Some(true),
        ),
        // F2-a: a final `return` of a conditional the signal decides, through a derived
        // accessor (side B: the same expression in a fragment, which the compiler memoizes).
        cro(
            "cro: a returned `?:`",
            final_pair(
                "b()",
                "",
                "open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `?:`, the same truthiness",
            final_pair(
                "b()",
                "",
                "open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(0)}>no</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: the returned `?:` in a fragment",
            {
                let (_, fragment) = final_pair(
                    "b()",
                    "",
                    "open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(true)}>no</b>",
                );
                (fragment.clone(), fragment)
            },
            false,
            Some(false),
        ),
        cro(
            "cro: a returned `?:` under `as`",
            final_pair(
                "b()",
                "",
                "(open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(true)}>no</b>) as any",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a nested returned `?:`",
            final_pair(
                "b()",
                "",
                "open() ? <i>yes</i> : !open() ? <b id=\"t\" onClick={() => setB(true)}>no</b> : null",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `?:` with a `null` branch",
            final_pair(
                "b()",
                "",
                "open() ? null : <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `!x && …`",
            final_pair(
                "b()",
                "",
                "!open() && <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `!x && …`, disabled",
            final_pair(
                "b()",
                "",
                "!open() && <button id=\"t\" disabled onClick={() => setB(true)}>no</button>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: a returned `&&`, a timer",
            final_pair(
                "b()",
                "setTimeout(() => setB(true));",
                "open() && <b>yes</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `&&`, a delay past 10 s",
            final_pair(
                "b()",
                "setTimeout(() => setB(true), 10001);",
                "open() && <b>yes</b>",
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: a returned `!x || …`",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "!open() || <b id=\"t\" onClick={() => setB(false)}>no</b>",
                );
                let start =
                    |side: String| side.replace("createSignal(false)", "createSignal(true)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        // M17: `||` returning the signal's own value once it is written, the setter's literal
        // read (`true` renders nothing; `'yes'` text); twin: a string that may be markup on the
        // server (silent, stale).
        cro(
            "cro: a returned `x || …`",
            final_pair(
                "b()",
                "",
                "open() || <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `x || …`, written text",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() || <b id=\"t\" onClick={() => setB('yes')}>no</b>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal('')");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `x || …`, written markup",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() || <b id=\"t\" onClick={() => setB('<i>yes</i>')}>no</b>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal('')");
                (start(a), start(b))
            },
            false,
            Some(true),
        ),
        // M17: `??`, the getter's nullishness selecting; twin: neither literal nullish
        // (`false ?? …` is `false` before and after: not stale).
        cro(
            "cro: a returned `??`",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() ?? <b id=\"t\" onClick={() => setB('yes')}>no</b>",
                );
                let start =
                    |side: String| side.replace("createSignal(false)", "createSignal(null)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `??`, neither nullish",
            final_pair(
                "b()",
                "",
                "open() ?? <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            false,
            Some(false),
        ),
        // M17: a setter use that never runs in the run: a listener of the early return it
        // skips; a write under `if (false)`. Twins: a write in the branch the run takes, or
        // under `if (true)` (F2 declines).
        cro(
            "cro: a listener of the early return skipped",
            early_pair(
                "b()",
                "open()",
                "<i onClick={() => setB(true)}>yes</i>",
                "",
                no,
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a write in the branch taken",
            (
                derived(
                    "b()",
                    &format!(
                        "if (!open()) setB(true);\nif (open()) return <i>yes</i>;\nreturn {no};"
                    ),
                ),
                derived(
                    "b()",
                    &format!(
                        "if (!open()) setB(true);\nreturn <>{{open() ? <i>yes</i> : {no}}}</>;"
                    ),
                ),
            ),
            false,
            Some(false),
        ),
        cro(
            "cro: a write under `if (false)`",
            (
                derived(
                    "b()",
                    &format!(
                        "if (false) setB(true);\nif (open()) return <i>yes</i>;\nreturn {no};"
                    ),
                ),
                derived(
                    "b()",
                    &format!("if (false) setB(true);\nreturn <>{{open() ? <i>yes</i> : {no}}}</>;"),
                ),
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a write under `if (true)`",
            (
                derived(
                    "b()",
                    &format!("if (true) setB(true);\nif (open()) return <i>yes</i>;\nreturn {no};"),
                ),
                derived(
                    "b()",
                    &format!("if (true) setB(true);\nreturn <>{{open() ? <i>yes</i> : {no}}}</>;"),
                ),
            ),
            false,
            Some(false),
        ),
        // M17: an accessor nothing names; twin: one a timer calls.
        cro(
            "cro: an accessor nothing names",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "const unused = () => b();",
                no,
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: an accessor a timer calls",
            early_pair(
                "b()",
                "open()",
                "<i>yes</i>",
                "const unused = () => b();\nsetTimeout(unused);",
                no,
            ),
            false,
            Some(true),
        ),
        cro(
            "cro: a listener in the branch not taken",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() ? <i id=\"t\" onClick={() => setB(1)}>yes</i> : <b id=\"t\" onClick={() => setB(1)}>no</b>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal(0)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        cro(
            "cro: a listener in the branch not taken, another literal",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() ? <i id=\"t\" onClick={() => setB(1)}>yes</i> : <b id=\"t\" onClick={() => setB(0)}>no</b>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal(0)");
                (start(a), start(b))
            },
            false,
            Some(false),
        ),
        // The review of F2-a's runtime rows (`opus-f2a-returned-conditional.md`).
        cro(
            "cro: a returned `&&`, a microtask",
            final_pair(
                "b()",
                "queueMicrotask(() => setB(true));",
                "open() && <b>yes</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `?:` against `0`",
            final_pair(
                "b()",
                "",
                "open() ? 0 : <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: a nested `?:`, the selected branch nested",
            final_pair(
                "b()",
                "",
                "open() ? <i>yes</i> : open() ? null : <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        cro(
            "cro: `0 && …`, a timer",
            {
                let (a, b) =
                    final_pair("b()", "setTimeout(() => setB(1));", "open() && <b>yes</b>");
                let start = |side: String| side.replace("createSignal(false)", "createSignal(0)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        cro(
            "cro: `'' && …`, a timer",
            {
                let (a, b) = final_pair(
                    "b()",
                    "setTimeout(() => setB('x'));",
                    "open() && <b>yes</b>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal('')");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        cro(
            "cro: a returned `?:` against text",
            final_pair(
                "b()",
                "",
                "open() ? 'yes' : <b id=\"t\" onClick={() => setB(true)}>no</b>",
            ),
            true,
            Some(true),
        ),
        // The review's finding: `1 && …` written `0` (reported, the fragment fix only), and its
        // boolean twin (both fixes): `and_fixes_render_what_the_expression_means`.
        cro(
            "cro: `1 && …` written `0`",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() && <b id=\"t\" onClick={() => setB(0)}>yes</b>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal(1)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        cro(
            "cro: `true && …` written `false`",
            {
                let (a, b) = final_pair(
                    "b()",
                    "",
                    "open() && <b id=\"t\" onClick={() => setB(false)}>yes</b>",
                );
                let start =
                    |side: String| side.replace("createSignal(false)", "createSignal(true)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        // The fix reproduction's `Choice` (`crates/solid_fuzz/fixes/`), as written there.
        cro(
            "cro: the reproduction's final conditional",
            {
                let (a, b) = final_pair(
                    "!b()",
                    "",
                    "open() ? <b id=\"t\" onClick={() => setB(1)}>no</b> : <i onClick={() => setB(1)}>yes</i>",
                );
                let start = |side: String| side.replace("createSignal(false)", "createSignal(0)");
                (start(a), start(b))
            },
            true,
            Some(true),
        ),
        // An early return of a primitive (F2's `Returned::primitive`).
        cro(
            "cro: an early `return null`",
            early_pair("b()", "open()", "null", "", no),
            true,
            Some(true),
        ),
        cro(
            "cro: an early `return null`, the same truthiness",
            early_pair(
                "b()",
                "open()",
                "null",
                "",
                "<b id=\"t\" onClick={() => setB(0)}>no</b>",
            ),
            false,
            Some(false),
        ),
        // M17: an accessor nothing names beside the one read; twin: one a timer calls.
        psc(
            "psc: an accessor nothing names",
            classed("o()", class, button)
                .replace("const on = ", "const unused = () => o();\nconst on = "),
            true,
            Some(true),
        ),
        psc(
            "psc: an accessor a timer calls",
            classed("o()", class, button).replace(
                "const on = ",
                "const unused = () => o();\nsetTimeout(unused);\nconst on = ",
            ),
            false,
            Some(true),
        ),
        // Prefer-structured-class: the class computed again after the click.
        psc(
            "psc: a listener",
            classed("o()", class, button),
            true,
            Some(true),
        ),
        psc(
            "psc: the accessor negates",
            classed("!o()", class, button),
            true,
            Some(true),
        ),
        psc(
            "psc: a direct child read",
            classed(
                "o()",
                class,
                "<button id=\"t\" onClick={() => setO(true)}>x</button>{o() ? \"y\" : \"n\"}",
            ),
            true,
            Some(true),
        ),
        psc(
            "psc: the value held",
            classed("o()", class, &button.replace("setO(true)", "setO(false)")),
            false,
            Some(false),
        ),
        psc(
            "psc: an ancestor writes it back",
            classed("o()", class, button)
                .replace("<div class", "<div onClick={() => setO(false)} class"),
            false,
            Some(false),
        ),
        psc(
            "psc: past 16 primitive calls",
            format!("{}\n{}", classed("o()", class, button), crowd()),
            true,
            Some(true),
        ),
        // F2-b: the class the only read (computed as the element is created), `+` and
        // comparisons of primitives; each with its twin one token apart.
        psc(
            "psc: no child read",
            classed(
                "o()",
                class,
                "<button id=\"t\" onClick={() => setO(true)}>x</button>",
            ),
            true,
            Some(true),
        ),
        psc(
            "psc: no child read, the value held",
            classed(
                "o()",
                class,
                "<button id=\"t\" onClick={() => setO(false)}>x</button>",
            ),
            false,
            Some(false),
        ),
        psc(
            "psc: `+`",
            classed(
                "o()",
                "'btn ' + (on() ? 'active' : '')",
                "<button id=\"t\" onClick={() => setO(true)}>x</button>",
            ),
            true,
            Some(true),
        ),
        psc(
            "psc: `+`, disabled",
            classed(
                "o()",
                "'btn ' + (on() ? 'active' : '')",
                "<button id=\"t\" disabled onClick={() => setO(true)}>x</button>",
            ),
            false,
            Some(false),
        ),
        psc(
            "psc: a comparison in the accessor",
            classed(
                "o() === false",
                "`btn ${on() ? 'off' : 'on'}`",
                "<button id=\"t\" onClick={() => setO(true)}>x</button>",
            ),
            true,
            Some(true),
        ),
        psc(
            "psc: a comparison, an ancestor writes it back",
            classed(
                "o() === false",
                "`btn ${on() ? 'off' : 'on'}`",
                "<button id=\"t\" onClick={() => setO(true)}>x</button>",
            )
            .replace("<div class", "<div onClick={() => setO(false)} class"),
            false,
            Some(false),
        ),
    ]
}

/// How many diagnostics `rule` reports on `source`, under a DOM compile's host with the effect
/// wrapper on (whether it hydrates not known).
fn rule_reports(source: &str, rule: &str) -> usize {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        effect_wrapper: Known::Known(true),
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
    let check = solid_check::rule(rule).expect("the rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(check, Severity::Warning)],
    )
    .len()
}

/// A mark's value.
fn mark<'m>(marks: &'m [String], prefix: &str) -> Option<&'m str> {
    marks.iter().find_map(|mark| mark.strip_prefix(prefix))
}

/// Whether side A's text stayed (`no` before and after, never `yes`) in a build: the branch
/// taken stays (its attributes may follow the signal).
fn held(marks: &[String]) -> bool {
    matches!((mark(marks, "before:"), mark(marks, "after:")), (Some(before), Some(after))
        if before == after && before.contains("no") && !before.contains("yes"))
}

/// Whether side B switched to a branch with no text (`<br />`, a hidden `input`) in a build:
/// its text, `no` before, is gone after, and its markup changed. An attribute of the same
/// branch following the signal changes neither the text nor, alone, this answer.
fn changed(marks: &[String]) -> bool {
    matches!((mark(marks, "before:"), mark(marks, "after:")), (Some(before), Some(""))
        if before.contains("no"))
        && matches!((mark(marks, "before-html:"), mark(marks, "after-html:")), (Some(before), Some(after))
            if before != after)
}

/// Whether side A's text stayed what both sides first rendered while side B's changed, in a
/// build (a branch with no text first: `open() && <b>yes</b>`).
fn still(a: &[String], b: &[String]) -> bool {
    matches!(
        (mark(a, "before:"), mark(a, "after:"), mark(b, "before:"), mark(b, "after:")),
        (Some(a0), Some(a1), Some(b0), Some(b1)) if a0 == a1 && a0 == b0 && b1 != b0
    )
}

/// Whether side A's classes stayed while side B's changed, in a build (two returns of one tag
/// that differ by a class: the text alone shows nothing).
fn kept_class(a: &[String], b: &[String]) -> bool {
    matches!(
        (mark(a, "before-class:"), mark(a, "after-class:"), mark(b, "before-class:"), mark(b, "after-class:")),
        (Some(a0), Some(a1), Some(b0), Some(b1)) if a0 == a1 && !a0.is_empty() && a0 == b0 && b1 != b0
    )
}

/// Whether a class attribute changed between the two reads in a build.
fn reclassed(marks: &[String]) -> bool {
    matches!((mark(marks, "before-class:"), mark(marks, "after-class:")), (Some(before), Some(after))
        if before != after && !before.is_empty())
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn consumers_hold_at_runtime() {
    let consumers = consumers();
    let mut prepared: Vec<(String, String, &str)> = Vec::new();
    for probe in &consumers {
        prepared.push((
            format!("{} A", probe.name),
            format!("{HEADER}{}", probe.module),
            "{}",
        ));
        if let Some(jsx) = &probe.jsx {
            prepared.push((format!("{} B", probe.name), format!("{HEADER}{jsx}"), "{}"));
        }
    }
    // Every build: DOM, DOM hydratable rendering fresh, and the SSR hydratable build's markup
    // hydrated; each in production and development.
    let ran = run_with(&prepared, true);
    let builds = |index: usize| &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut at = 0;
    for probe in &consumers {
        let source = &prepared[at].1;
        let reported = rule_reports(source, probe.rule) > 0;
        if reported != probe.reported {
            failures.push(format!(
                "{}: reported {reported}, declared {}",
                probe.name, probe.reported
            ));
        }
        let a = builds(at);
        let mut verdicts = Vec::new();
        for ran in a {
            if ran.errors.iter().any(|error| error.starts_with("bundle")) {
                failures.push(format!("{}: {:?}", probe.name, ran.errors));
            }
        }
        if probe.jsx.is_some() {
            let b = builds(at + 1);
            for (a, b) in a.iter().zip(b) {
                for (a, b) in [
                    (&a.client, &b.client),
                    (&a.hydrate, &b.hydrate),
                    (&a.rehydrate, &b.rehydrate),
                ] {
                    verdicts.push(
                        (held(a) && (flipped(b) || changed(b))) || still(a, b) || kept_class(a, b),
                    );
                }
            }
            at += 2;
        } else {
            for ran in a {
                for marks in [&ran.client, &ran.hydrate, &ran.rehydrate] {
                    verdicts.push(reclassed(marks));
                }
            }
            at += 1;
        }
        let always = verdicts.iter().all(|&stale| stale);
        let never = verdicts.iter().all(|&stale| !stale);
        let held = match probe.stale {
            Some(true) => always,
            Some(false) => never,
            None => !always && !never,
        };
        if !held {
            failures.push(format!(
                "{}: stale {verdicts:?}, declared {:?}: {:?}",
                probe.name,
                probe.stale,
                a.iter()
                    .map(|ran| (&ran.client, &ran.hydrate, &ran.rehydrate, &ran.errors))
                    .collect::<Vec<_>>()
            ));
        }
        if reported && !always {
            failures.push(format!(
                "{}: reported, and not stale in every build",
                probe.name
            ));
        }
        table.push(format!(
            "{} | {} | reported {reported} | stale (client, hydrate, rehydrate) x (prod, dev) {verdicts:?}",
            probe.name, probe.rule
        ));
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The fixes `rule` offers on `source` (each suggestion applied alone): its message and the
/// fixed source.
fn rule_fixes(source: &str, rule: &str) -> Vec<(String, String)> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        effect_wrapper: Known::Known(true),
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
    let check = solid_check::rule(rule).expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(check, Severity::Warning)],
    );
    diagnostics
        .iter()
        .flat_map(|diagnostic| &diagnostic.suggestions)
        .map(|suggestion| {
            let mut fixed = source.to_owned();
            let mut edits: Vec<_> = suggestion.edits.iter().collect();
            edits.sort_by_key(|edit| std::cmp::Reverse(edit.span.start));
            for edit in edits {
                fixed.replace_range(
                    edit.span.start as usize..edit.span.end as usize,
                    &edit.replacement,
                );
            }
            (suggestion.message.clone(), fixed)
        })
        .collect()
}

/// The review of F2-a: `components-return-once`'s `<Show>` fix for a returned `left && right`
/// must render what the expression means (its fragment fix, `<>{left && right}</>`) after
/// every change, not only at first: `{0 && x}` renders `0` where `<Show when={0}>` renders
/// nothing, a difference the fix check's first-render contract does not see. Each row: the
/// module (after [`HEADER`]), whether the rule offers `<Show>`, and the left and right as a
/// hand-written `<Show>` would use them. Every offered fix renders what the fragment renders
/// before and after the click, in all six builds; a hand-written `<Show>` differs from it
/// after the click exactly where the rule withholds the fix.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn and_fixes_render_what_the_expression_means() {
    let module = |first: &str, write: &str, accessor: &str, left: &str| {
        format!(
            "export function App() {{\nconst [b, setB] = createSignal({first});\nconst open = () => {accessor};\nreturn {left} && <b id=\"t\" onClick={{() => setB({write})}}>yes</b>;\n}}"
        )
    };
    let right = "<b id=\"t\" onClick={() => setB(WRITE)}>yes</b>";
    // (name, first literal, written literal, accessor body, left, Show offered)
    let rows = [
        (
            "the review's input: `1`, written `0`",
            "1",
            "0",
            "b()",
            "open()",
            false,
        ),
        (
            "twin: `true`, written `false`",
            "true",
            "false",
            "b()",
            "open()",
            true,
        ),
        (
            "a direct read: `1`, written `0`",
            "1",
            "0",
            "b()",
            "b()",
            false,
        ),
        (
            "twin: a direct read of `true`",
            "true",
            "false",
            "b()",
            "b()",
            true,
        ),
        (
            "the accessor negates",
            "false",
            "true",
            "!b()",
            "open()",
            true,
        ),
        ("a comparison", "1", "0", "b()", "b() > 0", true),
    ];
    let mut prepared: Vec<(String, String, &str)> = Vec::new();
    let mut layout = Vec::new();
    let mut failures = Vec::new();
    for (name, first, write, accessor, left, show) in rows {
        let source = format!("{HEADER}{}", module(first, write, accessor, left));
        let fixes = rule_fixes(&source, CRO);
        let offered = fixes.iter().any(|(message, _)| message.contains("<Show>"));
        if offered != show {
            failures.push(format!("{name}: <Show> offered {offered}, declared {show}"));
        }
        let Some((_, fragment)) = fixes
            .iter()
            .find(|(message, _)| message.contains("fragment"))
        else {
            failures.push(format!("{name}: no fragment fix: {fixes:?}"));
            continue;
        };
        let hand = source.replace(
            &format!("return {left} && {};", right.replace("WRITE", write)),
            &format!(
                "return <Show when={{{left}}}>{}</Show>;",
                right.replace("WRITE", write)
            ),
        );
        assert_ne!(hand, source, "{name}: the hand-written <Show>");
        let start = prepared.len();
        prepared.push((format!("{name}: fragment"), fragment.clone(), "{}"));
        prepared.push((format!("{name}: hand-written <Show>"), hand, "{}"));
        for (message, fixed) in fixes
            .iter()
            .filter(|(message, _)| !message.contains("fragment"))
        {
            prepared.push((format!("{name}: {message}"), fixed.clone(), "{}"));
        }
        layout.push((name, show, start, prepared.len()));
    }
    let ran = run_with(&prepared, true);
    let builds = |index: usize| &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
    let text = |marks: &[String]| {
        (
            mark(marks, "before:").map(str::to_owned),
            mark(marks, "after:").map(str::to_owned),
        )
    };
    let mut table = Vec::new();
    for (name, show, start, end) in layout {
        let fragment = builds(start);
        let mut hand_differs = Vec::new();
        for (index, (label, _, _)) in prepared.iter().enumerate().take(end).skip(start + 1) {
            for (reference, other) in fragment.iter().zip(builds(index)) {
                for (a, b) in [
                    (&reference.client, &other.client),
                    (&reference.hydrate, &other.hydrate),
                    (&reference.rehydrate, &other.rehydrate),
                ] {
                    let same = text(a) == text(b);
                    if index == start + 1 {
                        hand_differs.push(!same);
                    } else if !same {
                        failures.push(format!(
                            "{}: renders {:?}, the fragment {:?}",
                            label,
                            text(b),
                            text(a)
                        ));
                    }
                }
            }
        }
        // The hand-written `<Show>` differs in every build exactly where the fix is withheld.
        if hand_differs.contains(&show) {
            failures.push(format!(
                "{name}: hand-written <Show> differs {hand_differs:?}, <Show> offered {show}"
            ));
        }
        table.push(format!("{name} | <Show> offered {show} | hand-written <Show> differs after the click {hand_differs:?}"));
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
