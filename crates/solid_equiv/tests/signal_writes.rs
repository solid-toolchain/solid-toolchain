//! Whether a plain signal nothing writes is answered so (`solid_semantic::Calls::never`,
//! `Never::Inert`: its setter has uses, none of which can run and write another value) against
//! Solid 2.0.4, through
//! the two diagnostics that ask it of a lone read: `solid/components-return-once`'s early return
//! whose whole test is one read of such a signal (`if (s()) return …`, #160, #162) and
//! `solid/reactivity`'s snapshot of exactly that read (`const x = s()`). Every other reader
//! keeps `Calls::changes`, `main`'s answer (a setter with any use is `Changes::Shown`), so a source that
//! never changes never hides a changing read beside or behind it (the reviews of #166).
//!
//! Each probe is a module whose `App` either returns early on a condition (side A) against
//! deciding the branch inside JSX (side B), or holds a read in a `const` it renders (side A)
//! against rendering the read in place (side B). Each is run by this compiler in the fresh client
//! (DOM, with the harness's update step), the server (SSR, hydratable SSR) and the client
//! hydrating its own server's HTML. Timers the harness fires once the first render settles run
//! whatever writes the module schedules.
//!
//! - **Narrowed** (silent, no difference anywhere): a lone read of a plain `createSignal` whose
//!   setter is used only in a function nothing runs (no site, a site only in such a function, a
//!   timer scheduled only there, a component nothing renders), or only ever given the literal
//!   the signal was created with (no options); `!s()` and `s() === literal` too. Silent as on
//!   `main`: no setter, or a setter nothing names.
//! - **Changes** (reported, side A stale in the DOM): a write of another value from a timer,
//!   from a function a timer runs (directly or through another function), under a condition on
//!   data, with the initial literal and then another, through a function the setter is passed
//!   to, only in the client build (`!isServer`), in a `finally` after a `return`, in a
//!   declaration hoisted past a `return`, in a `switch` case reached by fallthrough; a derived
//!   signal, optimistic signal or store (a function given: never narrowed, #166 round 3, 1);
//!   and every changing read beside or behind a narrowed signal, which keeps `main`'s answer (a
//!   memo `a() ? b() : 0`, conditions `a() || m()`, `(a() + zero()) || b()`, `a() || (hold() ||
//!   b())`, snapshots `a() + m()`, `a() + (hold() ? 0 : b())`: the reviews of #166), and the
//!   reads of a component declared after an early return.
//! - **Reported, not stale** (a conservative report, as on `main`): a write only a branch the
//!   constants never take holds, or one after a `return` (#173); a narrowed signal's read that
//!   is not alone (`a() ?? b()`, `a` holding `0`: `b` never runs), read through a `const`
//!   (`const on = a(); if (on)`), or compared otherwise than strictly with a literal (`s() >
//!   0`); a store's setter used only in a function nothing runs; a snapshot of a derived
//!   signal's read.
//! - **Silent and stale, as on `main`** (follow-ups): a branch a known literal always takes
//!   (`createSignal(true)`'s `a() ? b() : 0`), a memo's early return (`if (!a()) return 0;
//!   return b();`), the sum of a memo that never changes and one that does (`m() + n()`), a
//!   source with no write shown holding `false` before `||` (`a() || b()`: `b` always runs).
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

const IMPORTS: &str = r#"import { createSignal, createStore, createMemo, createOptimistic } from "solid-js";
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
        reported: true,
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
        reported: true,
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
        reported: false,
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
    // #166 round 4: the lone reads that ask `Calls::never`.
    Probe {
        name: "lone-not-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }"#,
        condition: r#"!a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-strict-equal-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal("dark");
setTimeout(() => setA("dark"));"#,
        condition: r#"a() === "dark""#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-snapshot-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-snapshot-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "lone-through-a-const",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const on = a();"#,
        condition: r#"on"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: false,
    },
    // #166 round 3, 1: a derived signal, optimistic signal or store changes with what its
    // function reads, whatever its setter does: never narrowed.
    Probe {
        name: "derived-signal",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [a, setA] = createSignal(() => b() > 0);
function never() { setA(true); }"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "derived-signal-snapshot",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [a, setA] = createSignal(() => b() > 0);
function never() { setA(true); }"#,
        condition: r#"a()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: false,
    },
    Probe {
        name: "derived-optimistic",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [a, setA] = createOptimistic(() => b() > 0);
function never() { setA(true); }"#,
        condition: r#"a()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "derived-store",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [st, setSt] = createStore((d) => { d.on = b() > 0; }, { on: false });
function never() { setSt((d) => { d.on = true; }); }"#,
        condition: r#"st.on"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // 2: a second short-circuit keeps the live read (`main`'s answer).
    Probe {
        name: "nested-or-hold-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() || (hold() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "nested-or-hold-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() || (hold() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "nested-or-zero",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
function zero() { return 0; }"#,
        condition: r#"a() || (zero() || b())"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    Probe {
        name: "nested-or-memo",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { b(); return 0; });"#,
        condition: r#"(a() || m()) || b()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: true,
        stale: true,
    },
    // 3: a snapshot's branch keeps its live sibling read (`main`'s answer).
    Probe {
        name: "snap-branch-hold-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() + (hold() ? 0 : b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-branch-hold-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const [hold, setHold] = createSignal(0, {});"#,
        condition: r#"a() + (hold() ? 0 : b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    Probe {
        name: "snap-branch-true",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: r#"a() + (true && b())"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: true,
        stale: true,
    },
    // 4: a memo's dead branch adds no read (`main`'s answer).
    Probe {
        name: "memo-dead-branch-snap-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memo-dead-branch-cro-uncalled",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
function never() { setA(1); }
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memo-dead-branch-snap-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: false,
    },
    Probe {
        name: "memo-dead-branch-cro-initial",
        declarations: r#""#,
        local: r#"const [a, setA] = createSignal(0);
setTimeout(() => setA(0));
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => { a(); return false ? b() : 0; });"#,
        condition: r#"m()"#,
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: false,
    },
    // 5: no report beyond `main`'s: a snapshot over a memo that never changes and one that
    // does is silent, as on `main` (stale: a follow-up).
    Probe {
        name: "memos-unchanging-and-changing",
        declarations: r#""#,
        local: r#"const [b, setB] = createSignal(0);
setTimeout(() => setB(1));
const m = createMemo(() => 0);
const n = createMemo(() => b());"#,
        condition: r#"m() + n()"#,
        shape: Shape::Snapshot,
        rule: REACTIVITY,
        reported: false,
        stale: true,
    },
    // Research 2.2: a source with no write shown (`Changes::Never` here, `Changes::NotShown`
    // for an optimistic or a derived one) holding `false` decides `a() || b()`: `b` runs on
    // every evaluation, but a read behind `||` is no evidence, so the early return is silent,
    // as on `main` (stale: a follow-up of the first-witness summary, research C1, 2.9).
    Probe {
        name: "cro-setterless-false-or",
        declarations: "",
        local: r#"const [a] = createSignal(false, {});
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
    },
    Probe {
        name: "cro-optimistic-false-or",
        declarations: "",
        local: r#"const [a] = createOptimistic(false);
const [b, setB] = createSignal(0);
setTimeout(() => setB(1));"#,
        condition: "a() || b()",
        shape: Shape::Return,
        rule: CRO,
        reported: false,
        stale: true,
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
