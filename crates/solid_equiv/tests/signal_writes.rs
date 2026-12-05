//! Whether a signal or a store can change (`solid_semantic::Calls::changes`: a setter's use
//! that can run and may write another value) against Solid 2.0.4, through the rules whose
//! precision rests on it: `solid/components-return-once` (#160, #162) and `solid/reactivity`'s
//! snapshots, with the readers that must not let a source that never changes hide a changing
//! one beside it (#166 B1, B2).
//!
//! Each probe is a module whose `App` either returns early on a condition (side A) against
//! deciding the branch inside JSX (side B), or holds a read in a `const` it renders (side A)
//! against rendering the read in place (side B). Each is run by this compiler in the fresh client
//! (DOM, with the harness's update step), the server (SSR, hydratable SSR) and the client
//! hydrating its own server's HTML. Timers the harness fires once the first render settles run
//! whatever writes the module schedules.
//!
//! - **Never changes** (silent, no difference anywhere): no setter, a setter nothing names, a
//!   setter used only in a function nothing runs (no site, a site only in such a function, a
//!   timer scheduled only there, a component nothing renders), or only ever given the literal
//!   the signal was created with (a plain `createSignal`, no options); a read a test on such a
//!   signal skips by its known literal (`a() || m()` with `a` holding `true`).
//! - **Changes** (reported, side A stale in the DOM): a write of another value from a timer,
//!   from a function a timer runs (directly or through another function), under a condition on
//!   data, with the initial literal and then another, through a function the setter is passed
//!   to, only in the client build (`!isServer`), in a `finally` after a `return`, in a
//!   declaration hoisted past a `return`, in a `switch` case reached by fallthrough; a
//!   changing read beside or behind a narrowed source (one whose setter has uses, none of which
//!   can run and write another value: a memo `a() ? b() : 0`, a condition `a() || m()` or
//!   `(a() + zero()) || b()`, a snapshot `a() + m()`: the reviews of #166); and the reads of a
//!   component declared after a folded early return (hoisted, it runs from the `return`).
//! - **Reported, not stale** (a conservative report): a write only a branch the constants never
//!   take holds, or one after a `return` (the mode reachability is not asked: its cost bought no
//!   corpus answer); a branch a narrowed source decides that never runs (`a() ?? b()`, `a`
//!   holding `0`: `main`'s report, kept).
//! - **Silent and stale, as on `main`** (a follow-up): a branch a known literal of a source no
//!   writer is named for always takes (`createSignal(true)`'s `a() ? b() : 0`). A source no
//!   writer is named for decides nothing here, so a branch it guards stays conditional, as
//!   `main` keeps it: right for `a() ?? b()` and `false ? b() : 0` (#166 round 2, 3 and 4).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const CRO: &str = "solid/components-return-once";
const REACTIVITY: &str = "solid/reactivity";

/// How `App` uses the probe's expression.
#[derive(Clone, Copy)]
enum Shape {
    /// Side A returns early on it; side B decides the branch inside JSX.
    Return,
    /// Side A holds it in a `const` it renders; side B renders it in place.
    Snapshot,
    /// [`Shape::Return`] and [`Shape::Snapshot`] in a component `Inner` declared after `App`'s
    /// own code (`local`, which ends in an early `return <Inner />`): hoisted, it runs from
    /// there (#166 round 2, 1).
    HoistedReturn,
    HoistedSnapshot,
}

/// A probe: its name, the module's declarations, `App`'s own, the expression `App` uses and
/// how, the rule asked, whether it reports side A, and whether side A is stale in the DOM.
struct Probe {
    name: &'static str,
    declarations: &'static str,
    local: &'static str,
    condition: &'static str,
    shape: Shape,
    rule: &'static str,
    reported: bool,
    stale: bool,
}

const IMPORTS: &str = r#"import { createSignal, createStore, createMemo } from "solid-js";
import { isServer } from "@solidjs/web";
"#;

const PROBES: &[Probe] = &[
    // Never changes.
    Probe {
        name: "no-setter",
        declarations: r#"const [s] = createSignal(false);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-never-named",
        declarations: r#"const [s, setS] = createSignal(false);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-in-uncalled-function",
        declarations: r#"const [s, setS] = createSignal(false);
function never() { setS(true); }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-in-dead-branch",
        declarations: r#"const DEBUG = false;
const [s, setS] = createSignal(false);
if (DEBUG) setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-dead-branch-of-a-timer",
        declarations: r#"const DEBUG = false;
const [s, setS] = createSignal(false);
setTimeout(() => { if (DEBUG) setS(true); });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-function-called-from-dead-branch",
        declarations: r#"const DEBUG = false;
const [s, setS] = createSignal(false);
function write() { setS(true); }
function both() { write(); }
if (DEBUG) both();"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-uncalled-functions-chain",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { setS(true); }
function caller() { write(); }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "timer-scheduled-in-uncalled-function",
        declarations: r#"const [s, setS] = createSignal(false);
function later() { setTimeout(() => setS(true)); }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "writes-initial-boolean",
        declarations: r#"const [s, setS] = createSignal(false);
setTimeout(() => setS(false));
setTimeout(() => { setS(false); });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "writes-initial-string",
        declarations: r#"const [s, setS] = createSignal("a");
setTimeout(() => setS("a"));"#,
        condition: r#"s() === "b""#,
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "writes-initial-number",
        declarations: r#"const [s, setS] = createSignal(0);
setTimeout(() => setS(0));"#,
        condition: "s() > 0",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "store-setter-in-uncalled-function",
        declarations: r#"const [st, setSt] = createStore({ on: false });
function never() { setSt((d) => { d.on = true; }); }"#,
        condition: "st.on",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "setter-after-a-return",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { return; setS(true); }
setTimeout(write);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    Probe {
        name: "setter-in-a-component-nothing-renders",
        declarations: r#"const [s, setS] = createSignal(false);
function Unused() { setS(true); return null; }"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // Changes.
    Probe {
        name: "finally-after-a-return",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { try { return 1; } finally { setS(true); } }
setTimeout(() => write());"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "hoisted-after-a-return",
        declarations: r#"const [s, setS] = createSignal(false);
function outer() { return inner(); function inner() { setS(true); } }
setTimeout(() => outer());"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "switch-fallthrough",
        declarations: r#"const MODE = 2;
const [s, setS] = createSignal(false);
setTimeout(() => { switch (MODE) { case 2: case 1: setS(true); } });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "timer-writes-another-value",
        declarations: r#"const [s, setS] = createSignal(false);
setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "timer-runs-the-function",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { setS(true); }
setTimeout(write);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "timer-runs-a-caller",
        declarations: r#"const [s, setS] = createSignal(false);
function write() { setS(true); }
function caller() { write(); }
setTimeout(caller);"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "branch-on-data",
        declarations: r#"const [s, setS] = createSignal(false);
if (Math.random() >= 0) setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "initial-then-another",
        declarations: r#"const [s, setS] = createSignal(false);
setTimeout(() => { setS(false); setS(true); });"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "initial-text-differs",
        declarations: r#"const [s, setS] = createSignal(0);
setTimeout(() => setS(1));"#,
        condition: "s() > 0",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "setter-passed-on",
        declarations: r#"const [s, setS] = createSignal(false);
function apply(set) { set(true); }
setTimeout(() => apply(setS));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "store-written-by-a-timer",
        declarations: r#"const [st, setSt] = createStore({ on: false });
setTimeout(() => setSt((d) => { d.on = true; }));"#,
        condition: "st.on",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "client-only-write",
        declarations: r#"const [s, setS] = createSignal(false);
if (!isServer) setTimeout(() => setS(true));"#,
        condition: "s()",
        local: "",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-unc-cond",
        declarations: "",
        local: r#"const [a, setA] = createSignal(true);
function never() { setA(false); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() ? b() : 0);"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-ini-cond",
        declarations: "",
        local: r#"const [a, setA] = createSignal(true);
setTimeout(() => setA(true));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() ? b() : 0);"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-unc-if",
        declarations: "",
        local: r#"const [a, setA] = createSignal(true);
function never() { setA(false); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => { if (!a()) return 0; return b(); });"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-uncalled-a-first",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() + m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-initial-a-first",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() + m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "cro-or",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() || m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "cro-cond",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? 1 : m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "memo-setterless-cond",
        declarations: "",
        local: r#"const [a] = createSignal(true);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() ? b() : 0);"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "snap-setterless-cond",
        declarations: "",
        local: r#"const [a] = createSignal(0);
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? 1 : m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    Probe {
        name: "memo-known-skip",
        declarations: "",
        local: r#"const [a] = createSignal(true);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => a() || b());"#,
        condition: r#"n()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "cro-known-skip",
        declarations: "",
        local: r#"const [a] = createSignal(0);
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? m() : 1"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "snap-known-skip",
        declarations: "",
        local: r#"const [a] = createSignal(0);
const [b, setB] = createSignal(0);
const m = createMemo(() => b() * 2);
setTimeout(() => setB(1));"#,
        condition: r#"a() ? m() : 1"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    // #166 round 2. 1: a component declared after a folded early return is hoisted and runs.
    Probe {
        name: "hoisted-cro",
        declarations: "",
        local: r#"const [ready] = createSignal(true);
const [n, setN] = createSignal(0);
setTimeout(() => setN(1));
if (ready()) return <Inner />;"#,
        condition: "n()",
        shape: Shape::HoistedReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "hoisted-cro-uncalled",
        declarations: "",
        local: r#"const [ready, setReady] = createSignal(true);
function never() { setReady(false); }
const [n, setN] = createSignal(0);
setTimeout(() => setN(1));
if (ready()) return <Inner />;"#,
        condition: "n()",
        shape: Shape::HoistedReturn,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "hoisted-snap",
        declarations: "",
        local: r#"const [ready] = createSignal(true);
const [n, setN] = createSignal(0);
setTimeout(() => setN(1));
if (ready()) return <Inner />;"#,
        condition: "n()",
        shape: Shape::HoistedSnapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // 2: a narrowed operand beside an unknown one still decides the branch it guards.
    Probe {
        name: "cro-compound-left",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
function zero() { return 0; }"#,
        condition: "(a() + zero()) || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "cro-compound-right",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
function zero() { return 0; }"#,
        condition: "(zero() + a()) || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // 3: a source no writer is named for decides nothing (`main`'s answer, here right).
    Probe {
        name: "snap-setterless-coalesce",
        declarations: "",
        local: r#"const [a] = createSignal(0, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() ?? b()",
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "cro-setterless-or",
        declarations: "",
        local: r#"const [a] = createSignal(true, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // A narrowed decider keeps `main`'s report, here conservative (`b` never runs).
    Probe {
        name: "snap-narrowed-coalesce",
        declarations: "",
        local: r#"const [a, setA] = createSignal(0, {});
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() ?? b()",
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: false,
    },
    // 4: a subscription to a source no writer is named for adds no branch's read.
    Probe {
        name: "memo-dead-branch",
        declarations: "",
        local: r#"const [a] = createSignal(0, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const n = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: "n()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
];

/// Sides A and B ([`Shape`]).
fn sides(probe: &Probe) -> (String, String) {
    let Probe {
        declarations,
        local,
        condition,
        shape,
        ..
    } = probe;
    let head = format!("{IMPORTS}{declarations}\nexport function App() {{\n{local}\n");
    match shape {
        Shape::Return => (
            format!("{head}  if ({condition}) return <i>yes</i>;\n  return <b>no</b>;\n}}\n"),
            format!("{head}  return <>{{{condition} ? <i>yes</i> : <b>no</b>}}</>;\n}}\n"),
        ),
        Shape::Snapshot => (
            format!("{head}  const x = {condition};\n  return <p>{{x}}</p>;\n}}\n"),
            format!("{head}  return <p>{{{condition}}}</p>;\n}}\n"),
        ),
        Shape::HoistedReturn => (
            format!(
                "{head}  function Inner() {{\n    if ({condition}) return <i>yes</i>;\n    return <b>no</b>;\n  }}\n  return null;\n}}\n"
            ),
            format!(
                "{head}  function Inner() {{\n    return <>{{{condition} ? <i>yes</i> : <b>no</b>}}</>;\n  }}\n  return null;\n}}\n"
            ),
        ),
        Shape::HoistedSnapshot => (
            format!(
                "{head}  function Inner() {{\n    const x = {condition};\n    return <p>{{x}}</p>;\n  }}\n  return null;\n}}\n"
            ),
            format!(
                "{head}  function Inner() {{\n    return <p>{{{condition}}}</p>;\n  }}\n  return null;\n}}\n"
            ),
        ),
    }
}

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer.
fn rule(id: &str, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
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
    let check = solid_check::rule(id).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("signal-writes/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_source_changes_only_by_a_write_that_runs() {
    let mut failures = Vec::new();
    let sides: Vec<(String, String)> = PROBES.iter().map(sides).collect();
    for (probe, (early, _)) in PROBES.iter().zip(&sides) {
        let found = rule(probe.rule, early);
        if found.is_empty() == probe.reported {
            failures.push(format!(
                "{}: expected {}, got {found:#?}",
                probe.name,
                if probe.reported { "a report" } else { "none" }
            ));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let cases: Vec<CaseInput> = PROBES
        .iter()
        .zip(&sides)
        .map(|(probe, (early, inline))| pair(probe.name, early, inline))
        .collect();
    for (probe, result) in PROBES.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{}: crashed: {:?}", probe.name, result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!(
                "{}: nothing rendered: {}",
                probe.name, result.stats
            ));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        let stale = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if probe.stale != stale || (!probe.stale && !result.differences.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.stale {
                    "a stale DOM"
                } else {
                    "no difference"
                },
                result.differences
            ));
        }
    }
    eprintln!("signal-writes: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
