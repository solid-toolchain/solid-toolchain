//! `solid/no-store-mutation-outside-setter` against Solid 2.0.4: every shape the rule reports,
//! and the important ones it leaves alone, compiled for the DOM by this compiler and run in
//! jsdom against Solid's browser entries, in development and production
//! (`runner/store_writes.cjs`).
//!
//! Each probe exports `App` (a native element with `data-probe`, which the runner clicks from
//! its own stack, as a browser's dispatch starts) and `result()`, the probed value read at the
//! end of the run, after the clicks, the timers and a flush. The probe declares that value when
//! its write is ignored and when it lands; the runtime must give the declared one in both
//! builds. The rule runs on each probe (unchecked JavaScript, a project's client build): a report must
//! be a write the runtime ignored, with development's `STORE_WRITE_OUTSIDE_SETTER` warning, and
//! every probe's report must be the declared one.
//!
//! Fact C4's by-name timer callbacks (#83) too, and the implementer checklist's classes
//! against them: a function never invoked (S3: never registered, a generator, an `async`
//! callback stuck before the write), the closed world on function values (S8: a named
//! function expression that hands itself to a setter, `arguments`, an exported or `let`
//! callback, a second use through an alias), a replaced built-in (S9: `globalThis.setTimeout`).
//! The rule is a client build's only (a server's store is a plain object), so no server or
//! hydration run applies.
//!
//! Handlers are never reported: a handler dispatched synchronously inside a setter's callback
//! (`setState(() => button.click())`, `form.requestSubmit()`) runs inside it, and its write
//! lands there. Nor is a `markRaw` root, or a timer the module may replace.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{AskRedirects, Build, Host, RenderConfig, TypeScope};

const RULE: &str = "solid/no-store-mutation-outside-setter";

/// (name, source, whether the rule reports it, `result()` when the write is ignored and when it
/// lands: the probe must give `ignored` when reported).
struct Probe {
    name: &'static str,
    source: &'static str,
    reported: bool,
    /// The value `result()` gives in both builds.
    value: &'static str,
    /// Whether that value is the write having landed.
    landed: bool,
}

const PROBES: &[Probe] = &[
    // Reported: the module body's own code (owner ruling O7; eslint-plugin-solid 0.20.1's
    // invalid cases, twins C2-013 to C2-015).
    Probe {
        name: "module body assignment through an import alias",
        source: r#"import { createStore as makeStore } from "solid-js";
const [store, setStore] = makeStore({ count: 0 });
store.count = 5;
export const App = () => <p />;
export const result = () => store.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "module body update",
        source: r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ count: 0 });
store.count++;
export const App = () => <p />;
export const result = () => store.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "module body delete",
        source: r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ count: 0 });
delete store.count;
export const App = () => <p />;
export const result = () => store.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    // The deep path is reported where nothing may change the store before the write (review 4
    // of lane B): `result` reads it only once an importer calls it, and the runtime ignores it.
    Probe {
        name: "module body deep path read elsewhere",
        source: r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ nested: { deep: { value: 0 } } });
store.nested.deep.value = 1;
export const App = () => <p />;
export const result = () => store.nested.deep.value;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    // Reported: writes after a first one (a store write outside a setter completes), in a
    // loop's first iteration, and logical assignments whose read returns a seed's literal
    // that does not short-circuit. Each write is ignored: the values stay the seed's.
    Probe {
        name: "module body writes after a write",
        source: r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ count: 0, flag: false, items: [1] });
store.count = 5;
store.flag = true;
delete store.items;
export const App = () => <p />;
export const result = () => [store.count, store.flag, store.items.length];"#,
        reported: true,
        value: "[0,false,1]",
        landed: false,
    },
    // Reported, each: an update and a compound write whose reads return a seed's literal
    // (Solid 2.0.4's `get` trap, untracked, no node), then the writes after them.
    Probe {
        name: "module body writes after an update and a compound write",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ a: 0, b: 0, c: 1, d: "" });
store.a++;
store.b = 2;
store.c += 2;
store.d ||= "x";
export const App = () => <p>{store.a}</p>;
export const result = () => [store.a, store.b, store.c, store.d];"#,
        reported: true,
        value: "[0,0,1,\"\"]",
        landed: false,
    },
    Probe {
        name: "module body writes in loops entered at once",
        source: r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ a: 0, b: 0, c: 0, d: 0 });
for (const k of [1]) { store.a = k; }
export const App = () => <p />;
export const result = () => [store.a, store.b, store.c, store.d];
for (let i = 0; i < 2; i++) { store.b = 1; }
while (true) { store.c = 1; break; }
do { store.d = 1; } while (false);"#,
        reported: true,
        value: "[0,0,0,0]",
        landed: false,
    },
    Probe {
        name: "module body logical assignments that write",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ flag: false, on: true, none: null, zero: 0, str: "" });
store.flag ||= true;
export const App = () => <p />;
export const result = () => [store.flag, store.on, store.none, store.zero, store.str];
store.on &&= false;
store.none ??= 1;
store.zero ||= 1;
store.str ||= "x";"#,
        reported: true,
        value: "[false,true,null,0,\"\"]",
        landed: false,
    },
    // Silent: a logical assignment that short-circuits writes nothing.
    Probe {
        name: "module body logical assignment that short-circuits",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ on: true });
store.on ||= false;
export const App = () => <p />;
export const result = () => store.on;"#,
        reported: false,
        value: "true",
        landed: true,
    },
    // Silent: the setter form at module level lands.
    Probe {
        name: "module body setter",
        source: r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ count: 0 });
setStore((s) => { s.count = 5; });
export const App = () => <p />;
export const result = () => store.count;"#,
        reported: false,
        value: "5",
        landed: true,
    },
    // Reported: a client timer's own code.
    Probe {
        name: "timer update",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
setTimeout(() => { state.count++; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "timer assignment",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
setTimeout(() => { state.count = 5; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "timer compound and logical",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 1, name: "" });
setTimeout(() => { state.count += 2; state.name ||= "x"; });
export const App = () => <p />;
export const result = () => [state.count, state.name];"#,
        // Review B1 / lane B item 1: the write's own read runs first, in a timer; the host here
        // proves the read premise and the store is closed, so the read serves the seed's
        // literal and the first write is reported (the second is not proven to be reached).
        reported: true,
        value: "[1,\"\"]",
        landed: false,
    },
    Probe {
        name: "timer delete",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ flag: true });
setTimeout(() => { delete state.flag; });
export const App = () => <p />;
export const result = () => "flag" in state;"#,
        reported: true,
        value: "true",
        landed: false,
    },
    Probe {
        name: "timer computed key",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const key = "count";
setTimeout(() => { state[key] = 3; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "accessor key",
        source: r#"import { createStore } from "solid-js";
let seen = 0;
const [state] = createStore({ get count() { return seen; }, set count(v) { seen = v; } });
setTimeout(() => { state.count = 6; });
export const App = () => <p />;
export const result = () => seen;"#,
        // Lost with fact F1's filter: an accessor in the seed is not in `completes`' list, so the registration (or
        // the write) may not be reached.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "after the setter returned",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
setTimeout(() => { setState((s) => { s.count = 1; }); state.count = 9; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // Lost with fact F1's filter: the setter's call before the write is not in `completes`' list, so the registration (or
        // the write) may not be reached.
        reported: false,
        value: "1",
        landed: false,
    },
    Probe {
        name: "optimistic store",
        source: r#"import { createOptimisticStore } from "solid-js";
const [state] = createOptimisticStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // Fact F1: its creation completes in the client build (F1-P).
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "derived store",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore((draft) => { draft.seen = true; }, { count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // Fact F1: its creation completes in the client build (F1-P).
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "projection",
        source: r#"import { createProjection } from "solid-js";
const state = createProjection((draft) => { draft.seen = true; }, { count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // Fact F1: its creation completes in the client build (F1-P).
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "shallow store's root",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 }, { shallow: true });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // Fact F1: its creation completes in the client build (F1-P).
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a store without its setter",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "after a derived store whose derive throws",
        source: r#"import { createStore } from "solid-js";
const [broken] = createStore(() => { throw new Error("derive"); }, { n: 0 });
const [state] = createStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "derived optimistic store with options",
        source: r#"import { createOptimisticStore } from "solid-js";
const [state] = createOptimisticStore((draft) => { draft.seen = true; }, { count: 0 }, { key: "id" });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "projection created in the component",
        source: r#"import { createProjection } from "solid-js";
let seen;
export const App = () => { const state = createProjection((draft) => { draft.seen = true; }, { count: 0 }); seen = state; setTimeout(() => { state.count = 2; }); return <p />; };
export const result = () => seen.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a store's development name option",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 }, { name: "s" });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // Not in F1's list: development may convert the name.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a tuple where the module may replace the array iterator",
        source: r#"import { createStore } from "solid-js";
Array.prototype[Symbol.iterator] = Array.prototype[Symbol.iterator];
const [state] = createStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        // F4: not `intact(ArrayProto)`, so the pattern may run the module's iterator.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "@solidjs/signals store",
        source: r#"import { createStore } from "@solidjs/signals";
const [state, setState] = createStore({ count: 0 });
setTimeout(() => { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "timers",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ a: 0, b: 0, c: 0 });
setTimeout(() => { state.a = 1; }, 1);
queueMicrotask(() => { state.b = 1; });
requestAnimationFrame(() => { state.c = 1; });
export const App = () => <p />;
export const result = () => [state.a, state.b, state.c];"#,
        reported: true,
        value: "[0,0,0]",
        landed: false,
    },
    Probe {
        name: "handler written in place",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => state.count++} />;
export const result = () => state.count;"#,
        // Ignored on the browser's dispatch, but a synchronous dispatch inside a setter would
        // land (the next probes): handlers are not reported.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a handler dispatched inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, inside: 0 });
let button;
export const App = () => <>
  <button ref={button} onClick={() => { state.count++; }} />
  <i data-probe onClick={() => setState((s) => { button.click(); s.inside = state.count; })} />
</>;
export const result = () => [state.count, state.inside];"#,
        reported: false,
        // Dispatched inside the setter's callback, the handler's write lands (`inside` reads
        // 1): a handler is never reported.
        value: "[1,1]",
        landed: true,
    },
    Probe {
        name: "a click submitting a form inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ n: 0 });
export const App = () => {
  let form;
  return <>
    <form ref={el => { form = el; }} onSubmit={e => { e.preventDefault(); state.n++; }} />
    <button data-probe type="button" onClick={() => setState(() => { form.requestSubmit(); })} />
  </>;
};
export const result = () => state.n;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    Probe {
        name: "a markRaw root",
        source: r#"import { createStore, markRaw } from "solid-js";
const [state] = createStore(markRaw({ n: 0 }));
setTimeout(() => { state.n++; });
export const App = () => <p />;
export const result = () => state.n;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    Probe {
        name: "a timer global replaced inside the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ n: 0 });
setState(() => {
  const original = globalThis.setTimeout;
  try {
    globalThis.setTimeout = fn => fn();
    setTimeout(() => { state.n++; }, 0);
  } finally {
    globalThis.setTimeout = original;
  }
});
export const App = () => <p />;
export const result = () => state.n;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    // Fact C4 (#83): a timer's callback passed by name, reported; and the implementer
    // checklist's classes, each silent: never invoked (S3), a closed world on function values
    // broken (S8), a replaced built-in (S9).
    Probe {
        name: "a timer's callback by name",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const tick = () => { state.count = 5; };
setTimeout(tick);
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: true,
        value: "0",
        landed: false,
    },
    Probe {
        name: "a click's timer callback by name",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => { const tick = () => { state.count = 7; }; setTimeout(tick); }} />;
export const result = () => state.count;"#,
        // Lost with fact F1's filter: a handler is no entry of executes, so the registration (or
        // the write) may not be reached.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "S3: a by-name function never registered",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
const tick = () => { state.count = 1; };
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "S3: a generator as the timer's callback",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
const tick = function* () { state.count = 1; };
setTimeout(tick);
setTimeout(function* () { state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "S3: an async callback stuck before the write",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
const tick = async () => { await new Promise(() => {}); state.count = 1; };
setTimeout(tick);
setTimeout(async () => { await new Promise(() => {}); state.count = 2; });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "S8: a named timer callback by name that hands itself to a setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
let armed = false;
const fn = function tick() { if (armed) state.count = 17; else { armed = true; setState(() => tick()); } };
setTimeout(fn);
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "17",
        landed: true,
    },
    Probe {
        name: "S8: a named timer callback in place that hands itself to a setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
let armed = false;
setTimeout(function tick() { if (armed) state.count = 18; else { armed = true; setState(() => tick()); } });
export const App = () => <p />;
export const result = () => state.count;"#,
        reported: false,
        value: "18",
        landed: true,
    },
    Probe {
        name: "S8: a timer callback reading arguments",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
const fn = function () { state.count = arguments.length + 19; };
setTimeout(fn);
export const App = () => <p />;
export const result = () => state.count;"#,
        // Declined (`arguments` may hand the function on in sloppy code); ignored here.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "S8: an exported timer callback a setter also runs",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
export const tick = () => { state.count = 22; };
setTimeout(tick);
export const App = () => <button data-probe onClick={() => setState(() => tick())} />;
export const result = () => state.count;"#,
        reported: false,
        value: "22",
        landed: true,
    },
    Probe {
        name: "S8: a let timer callback",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ count: 0 });
let tick = () => { state.count = 23; };
setTimeout(tick);
export const App = () => <p />;
export const result = () => state.count;"#,
        // Declined (`let` may be reassigned); ignored here.
        reported: false,
        value: "0",
        landed: false,
    },
    Probe {
        name: "S8: a second use through an alias",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const tick = () => { state.count = 24; };
const alias = tick;
setTimeout(tick);
export const App = () => <button data-probe onClick={() => setState(() => alias())} />;
export const result = () => state.count;"#,
        reported: false,
        value: "24",
        landed: true,
    },
    Probe {
        name: "S8: a by-name callback the setter also runs",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const tick = () => { state.count = 8; };
setTimeout(tick);
export const App = () => <button data-probe onClick={() => setState(tick)} />;
export const result = () => state.count;"#,
        reported: false,
        value: "8",
        landed: true,
    },
    Probe {
        name: "S9: a replaced setTimeout runs the callback inside a setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
globalThis.setTimeout = (fn) => fn();
const tick = () => { state.count = 25; };
export const App = () => <button data-probe onClick={() => setState(() => { setTimeout(tick); })} />;
export const result = () => state.count;"#,
        reported: false,
        value: "25",
        landed: true,
    },
    // Silent: the write lands.
    Probe {
        name: "draft in the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => setState((s) => { s.count = 1; })} />;
export const result = () => state.count;"#,
        reported: false,
        value: "1",
        landed: true,
    },
    Probe {
        name: "store binding in the setter",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
export const App = () => <button data-probe onClick={() => setState(() => { state.count = 2; })} />;
export const result = () => state.count;"#,
        reported: false,
        value: "2",
        landed: true,
    },
    Probe {
        name: "helper a setter calls",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
function bump() { state.count = 3; }
export const App = () => <button data-probe onClick={() => setState(() => bump())} />;
export const result = () => state.count;"#,
        reported: false,
        value: "3",
        landed: true,
    },
    Probe {
        name: "a function the handler calls, also a setter's",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const bump = () => { state.count = 4; };
export const App = () => <button data-probe onClick={() => setState(bump)} />;
export const result = () => state.count;"#,
        reported: false,
        value: "4",
        landed: true,
    },
    Probe {
        name: "shallow store's raw value",
        source: r#"import { createStore } from "solid-js";
const [state] = createStore({ a: { b: 1 } }, { shallow: true });
export const App = () => <button data-probe onClick={() => { state.a.b = 2; }} />;
export const result = () => state.a.b;"#,
        reported: false,
        value: "2",
        landed: true,
    },
    Probe {
        name: "markRaw value",
        source: r#"import { createStore, markRaw } from "solid-js";
const [state] = createStore({ a: markRaw({ b: 1 }) });
export const App = () => <button data-probe onClick={() => { state.a.b = 2; }} />;
export const result = () => state.a.b;"#,
        reported: false,
        value: "2",
        landed: true,
    },
    Probe {
        name: "a projection's function",
        source: r#"import { createProjection } from "solid-js";
const state = createProjection((draft) => { draft.count = 7; }, { count: 0 });
export const App = () => <p>{state.count}</p>;
export const result = () => state.count;"#,
        reported: false,
        value: "7",
        landed: true,
    },
];

/// The rule's report texts on `source`, as unchecked JavaScript in the client build.
fn reported(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    // The twin's program is the module and Solid 2.0.4: no instrumentation hook anywhere, as
    // the host attests (`uninstrumented`, second re-review of B), so proofs go past a write.
    let render = RenderConfig {
        build: Ok(Build::Client),
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..RenderConfig::UNKNOWN
    };
    let redirects = || Redirected::NONE;
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ask_redirects: Some(AskRedirects(&redirects)),
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("the rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .iter()
    .map(|diagnostic| {
        source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
    })
    .collect()
}

#[derive(Debug)]
struct Ran {
    value: Option<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
}

/// Runs every probe in one build (`runner/store_writes.cjs`).
fn run(dev: bool) -> Vec<Ran> {
    let cases: Vec<(&str, &str)> = PROBES
        .iter()
        .map(|probe| (probe.name, probe.source))
        .collect();
    run_cases(dev, &cases)
}

/// Runs `(name, source)` cases in one build (`runner/store_writes.cjs`).
fn run_cases(dev: bool, cases: &[(&str, &str)]) -> Vec<Ran> {
    let backend = Backend::parse(if dev { "ours+dev=true" } else { "ours" }).unwrap();
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(name, source)| {
            let compiled = backend
                .compile(name, "probe.jsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            serde_json::json!({ "key": name, "probe": compiled, "dev": dev })
        })
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("store_writes.cjs"))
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
            value: result["value"].as_str().map(str::to_owned),
            warnings: strings(result, "warnings"),
            errors: strings(result, "errors"),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_writes_are_ignored_in_both_builds() {
    let mut failures = Vec::new();
    for dev in [false, true] {
        let build = if dev { "development" } else { "production" };
        for (probe, ran) in PROBES.iter().zip(run(dev)) {
            let name = probe.name;
            if !ran.errors.is_empty() {
                failures.push(format!("{name} ({build}): errors {:?}", ran.errors));
            }
            if ran.value.as_deref() != Some(probe.value) {
                failures.push(format!(
                    "{name} ({build}): result {:?}, declared {}",
                    ran.value, probe.value
                ));
            }
            let reports = reported(probe.source);
            if reports.is_empty() == probe.reported {
                failures.push(format!(
                    "{name}: reports {reports:?}, declared {}",
                    probe.reported
                ));
            }
            // A report is a write the runtime ignored, and development says so.
            if probe.reported && !probe.landed && dev && ran.warnings.is_empty() {
                failures.push(format!("{name}: no STORE_WRITE_OUTSIDE_SETTER warning"));
            }
            if probe.reported && probe.landed {
                failures.push(format!("{name}: reported, and the write landed"));
            }
            if !probe.reported && !probe.landed {
                eprintln!("{name}: ignored and silent (a missed report, allowed)");
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Review 4 of lane B: a twin per case, with the exact count of development warnings (one per
/// write the runtime ignored; Solid warns once per target and key, so each case writes a key
/// once), whether the module's evaluation throws, the value read at the
/// end when it does not, and the rule's exact reports, one per warning.
struct Twin {
    name: &'static str,
    source: &'static str,
    reports: &'static [&'static str],
    warnings: usize,
    /// The module's evaluation throws (a `TypeError`) before anything after it.
    throws: bool,
    /// `result()` in both builds, when it does not throw.
    value: &'static str,
}

const REVIEW4: &[Twin] = &[
    // Review 5 of lane B, R5-B7: a bigint result past the engine's bound throws a `RangeError`
    // before the trap writes; the evaluator's arithmetic is checked (no overflow wraps it into
    // a "completes").
    Twin {
        name: "R5-B7 exponent overflowing i128",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ n: 2n, m: 0 });
s.n **= 85070591730234615865843651857942052864n;
s.m = 1;
export const App = () => <p />;
export const result = () => [String(s.n), s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R5-B7 left shift overflowing i128",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ n: 1n, m: 0 });
s.n <<= 170141183460469231731687303715884105727n;
s.m = 1;
export const App = () => <p />;
export const result = () => [String(s.n), s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R5-B7 right shift by a negative overflowing i128",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ n: 1n, m: 0 });
s.n >>= -170141183460469231731687303715884105727n;
s.m = 1;
export const App = () => <p />;
export const result = () => [String(s.n), s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R5-B7 right shift by i128::MIN",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ n: 1n, m: 0 });
s.n >>= -170141183460469231731687303715884105728n;
s.m = 1;
export const App = () => <p />;
export const result = () => [String(s.n), s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R5-B7 zero shifted far completes",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ n: 0n, m: 0 });
s.n <<= 170141183460469231731687303715884105727n;
s.m = 1;
export const App = () => <p />;
export const result = () => [String(s.n), s.m];"#,
        reports: &["s.n", "s.m"],
        warnings: 2,
        throws: false,
        // A write outside the setter warns and is dropped (the store keeps its seed).
        value: "[\"0\",0]",
    },
    // R4-B2: an operation that throws over the seed's literal before the trap writes nothing.
    Twin {
        name: "R4-B2 bigint plus number",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ b: 1n, f: false });
store.b += 1;
store.f = true;
export const App = () => <p />;
export const result = () => [String(store.b), store.f];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R4-B2 number plus bigint",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ n: 0, f: false });
store.n += 1n;
store.f = true;
export const App = () => <p />;
export const result = () => [store.n, store.f];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R4-B2 bigint minus boolean",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ b: 1n, f: false });
store.b -= true;
store.f = true;
export const App = () => <p />;
export const result = () => [String(store.b), store.f];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    // Over a string `+` concatenates; over an object it converts to a string: both complete.
    Twin {
        name: "R4-B2 string plus bigint completes",
        source: r#"import { createStore } from "solid-js";
const [store] = createStore({ s: "a", o: { x: 1 }, f: false });
store.s += 1n;
store.o += 1;
store.f = true;
export const App = () => <p />;
export const result = () => [store.s, typeof store.o, store.f];"#,
        reports: &["store.s", "store.o", "store.f"],
        warnings: 3,
        throws: false,
        value: r#"["a","object",false]"#,
    },
    // R4-F2: a deep write whose whole path is the seed's completes, and what follows runs.
    Twin {
        name: "R4-F2 deep write",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ a: { b: { v: 0 } }, l: [{ v: 0 }], m: 0 });
s.a.b.v = 1;
s.l[0].v = 1;
s.m = 1;
export const App = () => <p />;
export const result = () => [s.a.b.v, s.l[0].v, s.m];"#,
        reports: &["s.a.b.v", "s.l[0].v", "s.m"],
        warnings: 3,
        throws: false,
        value: "[0,0,0]",
    },
    Twin {
        name: "R4-F2 deep write off the seed throws",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ l: [{ v: 0 }], m: 0 });
s.l[1].v = 1;
s.m = 1;
export const App = () => <p />;
export const result = () => [s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    // R4-F3: `-0` and `0n` name the key "0"; "-0" and "00" are keys of their own.
    Twin {
        name: "R4-F3 negative zero and bigint keys",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ 0: { v: 0, w: 0 }, m: 0 });
s[-0].v = 1;
s[0n].w = 2;
s.m = 1;
export const App = () => <p />;
export const result = () => [s[0].v, s[0].w, s.m];"#,
        reports: &["s[-0].v", "s[0n].w", "s.m"],
        warnings: 3,
        throws: false,
        value: "[0,0,0]",
    },
    Twin {
        name: "R4-F3 string negative zero key",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ 0: { v: 0 }, m: 0 });
s["-0"].v = 1;
s.m = 1;
export const App = () => <p />;
export const result = () => [s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
    Twin {
        name: "R4-F3 string double zero key",
        source: r#"import { createStore } from "solid-js";
const [s] = createStore({ 0: { v: 0 }, m: 0 });
s["00"].v = 1;
s.m = 1;
export const App = () => <p />;
export const result = () => [s.m];"#,
        reports: &[],
        warnings: 0,
        throws: true,
        value: "",
    },
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn review4_twins() {
    let cases: Vec<(&str, &str)> = REVIEW4
        .iter()
        .map(|twin| (twin.name, twin.source))
        .collect();
    let mut failures = Vec::new();
    for dev in [false, true] {
        let build = if dev { "development" } else { "production" };
        for (twin, ran) in REVIEW4.iter().zip(run_cases(dev, &cases)) {
            let name = twin.name;
            // The module's evaluation throws (`eval: Cannot mix BigInt…`, `Cannot set
            // properties of undefined`): the runner reads nothing after it.
            let threw = ran.errors.iter().any(|error| error.starts_with("eval: "));
            if threw != twin.throws || ran.errors.len() != usize::from(twin.throws) {
                failures.push(format!("{name} ({build}): errors {:?}", ran.errors));
            }
            if !twin.throws && ran.value.as_deref() != Some(twin.value) {
                failures.push(format!(
                    "{name} ({build}): result {:?}, declared {}",
                    ran.value, twin.value
                ));
            }
            if dev && ran.warnings.len() != twin.warnings {
                failures.push(format!(
                    "{name}: {} warnings, declared {}",
                    ran.warnings.len(),
                    twin.warnings
                ));
            }
        }
    }
    for twin in REVIEW4 {
        let reports = reported(twin.source);
        if reports != twin.reports {
            failures.push(format!("{}: reports {reports:?}", twin.name));
        }
        if twin.reports.len() != twin.warnings {
            failures.push(format!("{}: a report per warning", twin.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Lane B, item 1: main's timer reports of a compound and a logical write, restored where the
/// read is proven. Each store key is read tracked by `App` first (a node exists: core's
/// `read()` serves the timer's read), the setter is never referenced, the key a primitive
/// literal. A report is a write development warns about, once; a logical write that
/// short-circuits writes nothing and warns nothing (silent).
const ITEM1: &[Twin] = &[
    Twin {
        name: "item 1: interval compound over a node",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, list: [1], user: { name: "a" }, flag: true });
setInterval(() => { state.count += 2; }, 10);
export const App = () => <p data-x="">{state.count}{String(state.flag)}</p>;
export const result = () => [state.count, state.flag];"#,
        reports: &["state.count"],
        warnings: 1,
        throws: false,
        value: "[0,true]",
    },
    Twin {
        name: "item 1: interval logical or over a seeded true",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, list: [1], user: { name: "a" }, flag: true });
setInterval(() => { state.flag ||= false; }, 10);
export const App = () => <p data-x="">{state.count}{String(state.flag)}</p>;
export const result = () => [state.count, state.flag];"#,
        reports: &[],
        warnings: 0,
        throws: false,
        value: "[0,true]",
    },
    Twin {
        name: "item 1: interval logical and over a seeded true",
        source: r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0, list: [1], user: { name: "a" }, flag: true });
setInterval(() => { state.flag &&= false; }, 10);
export const App = () => <p data-x="">{state.count}{String(state.flag)}</p>;
export const result = () => [state.count, state.flag];"#,
        reports: &["state.flag"],
        warnings: 1,
        throws: false,
        value: "[0,true]",
    },
    Twin {
        name: "item 1: timeout compound after a tracked read",
        source: r#"import { createStore, createMemo } from "solid-js";
const [state] = createStore({ count: 1 });
setTimeout(() => { state.count -= 1; });
export const App = () => { const doubled = createMemo(() => state.count * 2); return <p>{doubled()}</p>; };
export const result = () => state.count;"#,
        reports: &["state.count"],
        warnings: 1,
        throws: false,
        value: "1",
    },
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn item1_twins() {
    let cases: Vec<(&str, &str)> = ITEM1.iter().map(|twin| (twin.name, twin.source)).collect();
    let mut failures = Vec::new();
    for dev in [false, true] {
        let build = if dev { "development" } else { "production" };
        for (twin, ran) in ITEM1.iter().zip(run_cases(dev, &cases)) {
            let name = twin.name;
            if !ran.errors.is_empty() {
                failures.push(format!("{name} ({build}): errors {:?}", ran.errors));
            }
            if ran.value.as_deref() != Some(twin.value) {
                failures.push(format!(
                    "{name} ({build}): result {:?}, declared {}",
                    ran.value, twin.value
                ));
            }
            if dev && ran.warnings.len() != twin.warnings {
                failures.push(format!(
                    "{name}: {} warnings, declared {}",
                    ran.warnings.len(),
                    twin.warnings
                ));
            }
        }
    }
    for twin in ITEM1 {
        let reports = reported(twin.source);
        if reports != twin.reports {
            failures.push(format!("{}: reports {reports:?}", twin.name));
        }
        if twin.reports.len() != twin.warnings {
            failures.push(format!("{}: a report per warning", twin.name));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// [`ITEM1`] with a server render (`runner/modes.cjs`): each twin compiled for the DOM
/// (`client`: `render`), DOM hydratable (`hydrate`: a fresh `render`; `rehydrate`: `hydrate`
/// over the markup the SSR hydratable build rendered), development and production. Each client
/// run logs the store's value and the paragraph's text once the timers ran, and how many
/// `STORE_WRITE_OUTSIDE_SETTER` warnings development gave: the same as without hydration (a
/// hydration snapshot is served only to a reader under a snapshot scope, never a timer's).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn item1_twins_hydrated() {
    const CLIENT: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { render as __render, hydrate as __hydrate } from \"@solidjs/web\";\nlet __w = 0;\nconst __warn = console.warn;\nconsole.warn = (...a) => { if (a.map(String).join(\" \").includes(\"STORE_WRITE_OUTSIDE_SETTER\")) __w++; };\ntry { @RENDER@; __fl(); } catch (__e) { m(\"error:\" + (__e && __e.message)); } finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 60)).then(() => { __fl(); m(\"v:\" + JSON.stringify(result())); m(\"text:\" + document.querySelector(\"p\").textContent); m(\"warnings:\" + __w); }); }\n";
    const SERVER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { m(\"html:\" + __rts(() => __cc(App, {}))); } catch (__e) { m(\"error:\" + (__e && __e.message)); }\n";
    let mut input = Vec::new();
    for twin in ITEM1 {
        let fresh = CLIENT.replace("@RENDER@", "__render(() => __cc(App, {}), document.body)");
        let hydrate = CLIENT.replace(
            "@RENDER@",
            "__hydrate(() => __cc(App, {}), document.getElementById(\"root\"))",
        );
        for (env, side) in [("production", "ours"), ("development", "ours+dev=true")] {
            let backend = Backend::parse(side).unwrap();
            let compile = |mode: Mode, footer: &str| {
                let code = backend
                    .compile(twin.name, "probe.jsx", twin.source, mode)
                    .unwrap_or_else(|error| panic!("{}: {error}", twin.name));
                format!("{code}{footer}")
            };
            input.push(serde_json::json!({
                "key": twin.name,
                "env": env,
                "client": compile(Mode::Dom, &fresh),
                "hydrate": compile(Mode::DomHydratable, &fresh),
                "server": compile(Mode::Ssr, SERVER),
                "ssr": compile(Mode::SsrHydratable, SERVER),
                "rehydrate": compile(Mode::DomHydratable, &hydrate),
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
    let marks = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    let mut failures = Vec::new();
    for (index, result) in results.iter().enumerate() {
        let twin = &ITEM1[index / 2];
        let env = result["env"].as_str().unwrap();
        let errors = marks(result, "errors");
        if !errors.is_empty() {
            failures.push(format!("{} ({env}): errors {errors:?}", twin.name));
        }
        let warnings = if env == "development" {
            twin.warnings
        } else {
            0
        };
        for build in ["client", "hydrate", "rehydrate"] {
            let ran = marks(result, build);
            let value = format!("v:{}", twin.value);
            let warned = format!("warnings:{warnings}");
            if !ran.contains(&value) || !ran.contains(&warned) {
                failures.push(format!(
                    "{} ({env}, {build}): {ran:?}, declared {value} {warned}",
                    twin.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
