//! `solid/reactivity`'s stale captures (`solid_semantic::snapshots`) against Solid 2.0.4: every
//! kind of code the rule reports a capture in, and the important ones it leaves alone, each with
//! every source the fact proves (a prop, a prop through `merge`, a signal, a store's member, a
//! memo, a value computed from a signal), run by this compiler.
//!
//! Each probe is a component `Probe` that reads its source once (`const id = …`) and uses `id` in
//! one kind of code; `App` renders `<Probe p={s()} />`. The module writes the sources once, from
//! a timer, after the first render settles (`"OLD"` becomes `"NEW"`); every probe's later code
//! runs after that write (a click, a timer of 5 ms, the disposal, an effect or a memo that runs
//! again). What `id` holds when that code runs shows in the DOM or in `log("read " + …)`. An
//! observer's callback is not probed: the harness stubs the host's observers, which never call
//! back (`solid_check/tests/reactivity.rs` holds the rule's answer).
//!
//! - **Reported**: the rule reports `id` at its use, of the kind the probe names, and its fix
//!   (the first suggestion) reads the source there. The capture is stale and the fix is fresh:
//!   `NEW` never shows in the original's runs, and shows in the fixed one's (the fresh client,
//!   the hydrating client); the first render is the same (the DOM at mount, the server's
//!   markup, plain and hydratable, and what hydration reuses of it).
//! - **Silent**: the rule reports nothing, and the source read at the use by hand (`R`) runs the
//!   same as the capture: no difference anywhere (the code runs before the write, or never
//!   again).
//!
//! The production build runs through the equivalence harness (DOM, SSR, hydratable SSR,
//! hydration: `runner/run.cjs`); the development build through `runner/dev_writes.cjs` (the
//! fresh client: the module's `after()` writes the sources, then clicks what `Probe` rendered;
//! the disposal and the host's timers follow), with the same verdicts.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, CaseResult, Config, Mode, run, runner_dir};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// A source the capture reads: what it declares first, and the read.
struct Source {
    name: &'static str,
    declare: &'static str,
    read: &'static str,
}

const SOURCES: &[Source] = &[
    Source {
        name: "prop",
        declare: "",
        read: "props.p",
    },
    Source {
        name: "merged",
        declare: "const merged = merge({ q: 1 }, props);",
        read: "merged.p",
    },
    Source {
        name: "signal",
        declare: "",
        read: "s()",
    },
    Source {
        name: "store",
        declare: "",
        read: "st.v",
    },
    Source {
        name: "memo",
        declare: "",
        read: "mm()",
    },
    Source {
        name: "derived",
        declare: "",
        read: "`#${s()}`",
    },
];

/// What the rule must say about a probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expect {
    /// Reported, its message naming this kind.
    Reported(&'static str),
    Silent,
}

/// A probe: the kind of code, `Probe`'s body after the capture (it reads `id`), the verdict.
struct Probe {
    name: &'static str,
    body: &'static str,
    expect: Expect,
}

const fn reported(name: &'static str, phrase: &'static str, body: &'static str) -> Probe {
    Probe {
        name,
        body,
        expect: Expect::Reported(phrase),
    }
}

const fn silent(name: &'static str, body: &'static str) -> Probe {
    Probe {
        name,
        body,
        expect: Expect::Silent,
    }
}

const PROBES: &[Probe] = &[
    reported(
        "handler",
        "this event handler runs later",
        r#"return <button onClick={() => log("read " + id)}>x</button>;"#,
    ),
    reported(
        "bound handler",
        "this event handler runs later",
        r#"const onClick = () => log("read " + id);
  return <button onClick={onClick}>x</button>;"#,
    ),
    reported(
        "handler's helper",
        "this event handler runs later",
        r#"const send = () => log("read " + id);
  return <button onClick={() => send()}>x</button>;"#,
    ),
    reported(
        "timer",
        "this timer callback runs later",
        r#"setTimeout(() => log("read " + id), 5);
  return <i />;"#,
    ),
    reported(
        "timer in onSettled",
        "this timer callback runs later",
        r#"onSettled(() => { setTimeout(() => log("read " + id), 5); });
  return <i />;"#,
    ),
    reported(
        "cleanup",
        "this cleanup runs later",
        r#"onCleanup(() => log("read " + id));
  return <i />;"#,
    ),
    reported(
        "effect",
        "this effect runs again later",
        r#"createEffect(() => s(), () => { log("read " + id); });
  return <i />;"#,
    ),
    reported(
        "untracked in a memo that re-runs",
        "this computation runs again later",
        r#"const m = createMemo(() => s() && untrack(() => (log("read " + id), 1)));
  return <i>{m()}</i>;"#,
    ),
    reported(
        "memo",
        "this computation re-runs only on what it tracks",
        r#"const m = createMemo(() => "m:" + id);
  return <i>{m()}</i>;"#,
    ),
    reported(
        "derived signal",
        "this computation re-runs only on what it tracks",
        r#"const [d] = createSignal(() => "d:" + id);
  return <i>{d()}</i>;"#,
    ),
    reported(
        "function child",
        "this function child re-runs only on what it tracks",
        r#"return <p>{() => "p:" + id}</p>;"#,
    ),
    reported(
        "jsx",
        "this JSX shows it once",
        r#"return <i title={id}>{id}</i>;"#,
    ),
    silent(
        "untrack in the body",
        r#"untrack(() => log("read " + id));
  return <i />;"#,
    ),
    silent(
        "iife",
        r#"(() => log("read " + id))();
  return <i />;"#,
    ),
    silent(
        "microtask",
        r#"queueMicrotask(() => log("read " + id));
  return <i />;"#,
    ),
    silent(
        "effect whose compute never re-runs",
        r#"createEffect(() => 0, () => { log("read " + id); });
  return <i />;"#,
    ),
    silent(
        "onSettled",
        r#"onSettled(() => log("read " + id));
  return <i />;"#,
    ),
    silent(
        "cleanup of a root disposed at once",
        r#"createRoot((dispose) => { onCleanup(() => log("read " + id)); dispose(); });
  return <i />;"#,
    ),
    silent("ref", r#"return <i ref={() => log("read " + id)} />;"#),
    silent(
        "untracked in a memo that never re-runs",
        r#"const m = createMemo(() => untrack(() => (log("read " + id), 1)));
  return <i>{m()}</i>;"#,
    ),
];

/// What a silent probe reads where the capture would never change: a signal nothing writes.
const UNCHANGING: Source = Source {
    name: "unchanging",
    declare: "",
    read: "k()",
};

const PRELUDE: &str = r#"import { createSignal, createMemo, createEffect, createStore, createRoot, onCleanup, onSettled, untrack, merge } from "solid-js";
import { log } from "solid-equiv";
const [s, setS] = createSignal("OLD");
const [st, setSt] = createStore({ v: "OLD" });
const [k] = createSignal("K");
const mm = createMemo(() => s() + "!");
"#;

/// The module: the probe's component with the capture, its uses written `written` (`id`, or
/// the source read at the use, as the fix writes it).
fn module(source: &Source, probe: &Probe, written: &str) -> String {
    let body = probe.body.replace("id", written);
    format!(
        "{PRELUDE}{}\nfunction Probe(props) {{\n  {}\n  const id = {};\n  {body}\n}}\nexport const App = () => <Probe p={{s()}} />;\n",
        WRITE_LATER, source.declare, source.read
    )
}

/// The production harness: one write of every source, after the first render settles.
const WRITE_LATER: &str = r#"setTimeout(() => { setS("NEW"); setSt((d) => { d.v = "NEW"; }); });"#;

/// The read inlined where the probe uses `id`, as a fix writes a derived one.
fn inlined(source: &Source) -> String {
    if source.read.starts_with('`') {
        format!("({})", source.read)
    } else {
        source.read.to_owned()
    }
}

fn rule(source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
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
    let check = solid_check::rule("solid/reactivity").unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    )
}

fn input(name: &str, source: &str) -> Input {
    Input {
        path: format!("stale-captures/{name}.jsx").into(),
        filename: format!("{name}.jsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    }
}

/// `source` (side A) against `other` (side B), as one case.
fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let mut case = CaseInput::single(input(name, source));
    case.variants = Some([[None, None], [Some(input(name, other)), None]]);
    case
}

/// Every entry of the runs whose name starts with `run`.
fn entries<'l>(logs: &'l serde_json::Value, run: &str) -> Vec<&'l str> {
    logs.as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| name.starts_with(run))
        .flat_map(|(_, lines)| lines.as_array().into_iter().flatten())
        .filter_map(|line| line.as_str())
        .collect()
}

/// The first entry starting with `prefix` of the runs whose name starts with `run`.
fn first<'l>(logs: &'l serde_json::Value, run: &str, prefix: &str) -> Option<&'l str> {
    entries(logs, run)
        .into_iter()
        .find_map(|line| line.strip_prefix(prefix))
}

/// The probes, each source with each probe (and the unchanging source with each silent one):
/// (name, source, probe, the original, the fixed or hand-written read).
fn cases() -> Vec<(String, &'static Source, &'static Probe, String, String)> {
    let mut cases = Vec::new();
    for probe in PROBES {
        let sources: Vec<&Source> = match probe.expect {
            Expect::Reported(_) => SOURCES.iter().collect(),
            Expect::Silent => SOURCES.iter().chain([&UNCHANGING]).collect(),
        };
        for source in sources {
            let name = format!("{} / {}", probe.name, source.name);
            let original = module(source, probe, "id");
            let other = module(source, probe, &inlined(source));
            cases.push((name, source, probe, original, other));
        }
    }
    // The unchanging source with every reported kind: silent too.
    for probe in PROBES
        .iter()
        .filter(|probe| matches!(probe.expect, Expect::Reported(_)))
    {
        let name = format!("{} / {}", probe.name, UNCHANGING.name);
        let original = module(&UNCHANGING, probe, "id");
        let other = module(&UNCHANGING, probe, &inlined(&UNCHANGING));
        cases.push((name, &UNCHANGING, probe, original, other));
    }
    cases
}

/// What the rule must say of a case: the unchanging source is never reported.
fn expected(source: &Source, probe: &Probe) -> Expect {
    if source.name == UNCHANGING.name {
        Expect::Silent
    } else {
        probe.expect
    }
}

/// The rule's verdict on `original`, and the source with every fix applied.
fn checked(name: &str, original: &str, expect: Expect, failures: &mut Vec<String>) -> String {
    let found = rule(original);
    match expect {
        Expect::Silent => {
            if !found.is_empty() {
                failures.push(format!(
                    "{name}: silent expected, reported {:?}",
                    found
                        .iter()
                        .map(|diagnostic| &diagnostic.message)
                        .collect::<Vec<_>>()
                ));
            }
            original.to_owned()
        }
        Expect::Reported(phrase) => {
            if found.is_empty()
                || !found
                    .iter()
                    .all(|diagnostic| diagnostic.message.contains(phrase))
            {
                failures.push(format!(
                    "{name}: `{phrase}` expected, reported {:?}",
                    found
                        .iter()
                        .map(|diagnostic| &diagnostic.message)
                        .collect::<Vec<_>>()
                ));
            }
            found
                .iter()
                .rev()
                .fold(original.to_owned(), |code, diagnostic| {
                    diagnostic
                        .suggestions
                        .first()
                        .map_or(code.clone(), |fix| fix.apply(&code))
                })
        }
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn stale_captures_agree_with_the_production_build() {
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 8,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let mut failures = Vec::new();
    let cases = cases();
    let mut inputs = Vec::new();
    for (name, source, probe, original, other) in &cases {
        let expect = expected(source, probe);
        let fixed = checked(name, original, expect, &mut failures);
        let other = match expect {
            Expect::Reported(_) => {
                if &fixed != other {
                    failures.push(format!(
                        "{name}: the fix is not the read at the use\n{fixed}\nexpected\n{other}"
                    ));
                }
                fixed
            }
            Expect::Silent => other.clone(),
        };
        inputs.push(pair(&format!("case-{}", inputs.len()), original, &other));
    }
    let results = run(&inputs, &config);
    let (mut reported, mut silent) = (0usize, 0usize);
    for ((name, source, probe, ..), result) in cases.iter().zip(&results) {
        verdict(name, expected(source, probe), result, &mut failures);
        match expected(source, probe) {
            Expect::Reported(_) => reported += 1,
            Expect::Silent => silent += 1,
        }
    }
    eprintln!("stale captures (production): {reported} reported, {silent} silent");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The runs of one case against its verdict.
fn verdict(name: &str, expect: Expect, result: &CaseResult, failures: &mut Vec<String>) {
    if result.crashed() {
        failures.push(format!("{name}: crashed: {:?}", result.crash));
        return;
    }
    let Some(logs) = result.logs.as_ref() else {
        failures.push(format!("{name}: no logs"));
        return;
    };
    let shows_new = |run: &str| entries(logs, run).iter().any(|line| line.contains("NEW"));
    let errors = |run: &str| {
        entries(logs, run)
            .into_iter()
            .filter(|line| line.starts_with("error "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for side in [
        "client a:dom",
        "client b:dom",
        "hydrate a:domH",
        "hydrate b:domH",
    ] {
        let errors = errors(side);
        if !errors.is_empty() {
            failures.push(format!("{name} ({side}): {errors:?}"));
        }
    }
    match expect {
        Expect::Reported(_) => {
            // Stale: the capture never shows the write; fresh: the fix does.
            for (original, fixed) in [
                ("client a:dom", "client b:dom"),
                ("hydrate a:domH", "hydrate b:domH"),
            ] {
                if shows_new(original) || !shows_new(fixed) {
                    failures.push(format!(
                        "{name}: {original} shows NEW: {}, {fixed}: {}\n{:?}\n{:?}",
                        shows_new(original),
                        shows_new(fixed),
                        entries(logs, original),
                        entries(logs, fixed)
                    ));
                }
            }
            // The same first render.
            for (run, prefix) in [
                ("client", "dom mount: "),
                ("server", "html "),
                ("hydrate", "hydration "),
            ] {
                let a = first(logs, &format!("{run} a:"), prefix);
                let b = first(logs, &format!("{run} b:"), prefix);
                if a != b {
                    failures.push(format!(
                        "{name}: the first render differs ({run}): {a:?} / {b:?}"
                    ));
                }
            }
        }
        Expect::Silent => {
            if !result.differences.is_empty() {
                failures.push(format!(
                    "{name}: the read at the use runs differently: {:?}",
                    result.differences
                ));
            }
        }
    }
}

/// The development build: the same probes, the write from `after()`.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn stale_captures_agree_with_the_development_build() {
    let mut failures = Vec::new();
    let mut runs = Vec::new();
    for (name, source, probe, original, other) in cases() {
        let expect = expected(source, probe);
        let fixed = checked(&name, &original, expect, &mut failures);
        let other = match expect {
            Expect::Reported(_) => fixed,
            Expect::Silent => other,
        };
        runs.push((name, expect, dev(&original), dev(&other)));
    }
    let modules: Vec<(String, String)> = runs
        .iter()
        .enumerate()
        .flat_map(|(index, (_, _, original, other))| {
            [
                (format!("{index}a"), original.clone()),
                (format!("{index}b"), other.clone()),
            ]
        })
        .collect();
    let ran = run_dev(&modules);
    for (index, (name, expect, ..)) in runs.iter().enumerate() {
        let (a, b) = (&ran[2 * index], &ran[2 * index + 1]);
        for (side, ran) in [("original", a), ("other", b)] {
            if !ran.errors.is_empty() {
                failures.push(format!("{name} ({side}): {:?}", ran.errors));
            }
        }
        let new = |ran: &DevRun| ran.trace.iter().any(|line| line.contains("NEW"));
        // The runner flushes synchronously after `after()` (a `flush()` the module does not
        // show), in the task that rendered: a microtask queued in the body runs after that
        // write and reads it. Only a synchronous flush makes it stale (in the production
        // harness, whose write comes from a later task, the capture and the read agree), so the
        // rule is silent on it; here the difference is the expected one.
        if name.starts_with("microtask /") && !name.ends_with("/ unchanging") {
            if !new(b) || new(a) {
                failures.push(format!(
                    "{name}: a microtask after a synchronous flush: the capture should read the old value, the read the new one\n{:?}\n{:?}",
                    a.trace, b.trace
                ));
            }
            continue;
        }
        match expect {
            Expect::Reported(_) => {
                if new(a) || !new(b) {
                    failures.push(format!(
                        "{name}: the original shows NEW: {}, the fix: {}\n{:?}\n{:?}",
                        new(a),
                        new(b),
                        a.trace,
                        b.trace
                    ));
                }
            }
            Expect::Silent => {
                if a.trace != b.trace {
                    failures.push(format!(
                        "{name}: the read at the use runs differently\n{:?}\n{:?}",
                        a.trace, b.trace
                    ));
                }
            }
        }
    }
    eprintln!("stale captures (development): {} cases", runs.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A probe module for the development runner: `log` traces (`__t`), the write in `after()`,
/// then the handler's event on what `App` rendered, and what the rendered tree shows traced
/// before and after the write. The runner renders under `createRoot`, with no container Solid
/// delegates `click` from: the handlers listen to `scroll` there (bound on the element itself),
/// as `pure_writes.rs`'s do.
fn dev(module: &str) -> String {
    let module = module
        .replace("onClick={", "onScroll={")
        .replace(
            "import { log } from \"solid-equiv\";\n",
            "const log = (text) => { __t(text); };\n",
        )
        .replace(WRITE_LATER, "")
        .replace(
            "export const App = () => <Probe p={s()} />;",
            "let shown;\nexport const App = () => (shown = <Probe p={s()} />);\nconst show = (phase) => { const node = shown; if (node instanceof Node) __t(phase + \" \" + node.outerHTML); };\nexport const after = () => { show(\"before\"); setS(\"NEW\"); setSt((d) => { d.v = \"NEW\"; }); flush(); show(\"after\"); if (shown instanceof Node) shown.dispatchEvent(new Event(\"scroll\")); };",
        );
    module.replace("import { createSignal,", "import { flush, createSignal,")
}

struct DevRun {
    trace: Vec<String>,
    errors: Vec<String>,
}

/// The development build's runs (`runner/dev_writes.cjs`), one per module.
fn run_dev(cases: &[(String, String)]) -> Vec<DevRun> {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(key, source)| {
            let probe = backend
                .compile(key, "probe.jsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
            serde_json::json!({ "key": key, "probe": probe })
        })
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("dev_writes.cjs"))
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
        .map(|result| DevRun {
            trace: strings(result, "trace"),
            errors: strings(result, "errors"),
        })
        .collect()
}
