//! `solid/no-store-mutation-outside-setter`'s timer paths against Solid 2.0.4, by the review of
//! the narrowed fact C4 (`reviews/opus-c4-narrowed.md`, its 40 probes as written there) and the
//! revival's self-review (checklist S on the timer paths, the literal one included), compiled
//! for the DOM and run in jsdom against Solid's browser entries, in development and production
//! (`runner/store_writes.cjs`, as `store_writes.rs`).
//!
//! Each probe's store starts at `count: 0` and `result()` reads it at the end of the run. The
//! invariant: a probe the rule reports is a write the runtime ignored — `0` in both builds, no
//! error, and development's `STORE_WRITE_OUTSIDE_SETTER` warning. So every row whose write
//! never ran (no warning) or landed (another value) is silent. The rule runs as a project's
//! client build sees unchecked JavaScript, with the executes filter (research F1). The table is
//! printed (`--nocapture`), one `ROW` line per probe.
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

/// (name, source).
const PROBES: &[(&str, &str)] = &[
    // The review's 40 probes, verbatim.
    (
        "S1 clearTimeout by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nconst id = setTimeout(tick);\nclearTimeout(id);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S1 clearTimeout literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst id = setTimeout(() => { state.count = 1; });\nclearTimeout(id);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S1 after return by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction setup() { const tick = () => { state.count = 1; }; return; setTimeout(tick); }\nsetup();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S1 after return literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction setup() { return; setTimeout(() => { state.count = 1; }); }\nsetup();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S1 if(false) by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nif (false) setTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S1 if(false) literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nif (false) setTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S1 Infinity by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nsetTimeout(tick, Infinity);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S2 TDZ by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\ntry { setTimeout(tick); } catch {}\nconst tick = () => { state.count = 1; };\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S2 throw before by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction setup() { const tick = () => { state.count = 1; }; null.x; setTimeout(tick); }\ntry { setup(); } catch {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 async by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = async () => { state.count = 1; };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 async await by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = async () => { await 0; state.count = 1; };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 generator by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = function* () { state.count = 1; };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 never-called fn timer by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction never() { const tick = () => { state.count = 1; }; setTimeout(tick); }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 never-called fn timer literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction never() { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 never-called microtask by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction never() { const tick = () => { state.count = 1; }; queueMicrotask(tick); }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 microtask by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nqueueMicrotask(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 onCleanup undisposed by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nimport { createRoot, onCleanup } from \"solid-js\";\ncreateRoot(() => { const tick = () => { state.count = 1; }; onCleanup(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 MutationObserver by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nnew MutationObserver(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 destructure default by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst { tick = () => { state.count = 1; } } = { tick: () => {} };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S3 array default by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [tick = () => { state.count = 1; }] = [() => {}];\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S5 same value by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 0; };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S5 same value literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 0; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 tick.call in setter",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 30; };\nsetTimeout(tick);\nexport const go = () => setState(() => { tick.call(null); });\ngo();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 typeof tick",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nif (typeof tick === \"function\") setTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 export specifier + setter",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 31; };\nsetTimeout(tick);\nexport { tick };\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 export default",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nsetTimeout(tick);\nexport default tick;\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 direct eval",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 32; };\nsetTimeout(tick);\nsetState(() => { eval(\"tick()\"); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 self-ref arrow",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet armed = false;\nconst tick = () => { if (armed) state.count = 33; else { armed = true; setState(() => tick()); } };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 arguments in-place fn",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(function () { state.count = 1; });\nfunction f() { return arguments.length; } f();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S8 named fn expr in-place plain",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(function tick() { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 globalThis by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nglobalThis.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 40; }; setTimeout(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 window by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nwindow.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 41; }; setTimeout(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 defaultView by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\ndocument.defaultView.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 42; }; setTimeout(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 defaultView literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\ndocument.defaultView.setTimeout = (fn) => fn();\nsetState(() => { setTimeout(() => { state.count = 43; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 parent by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nparent.setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 44; }; setTimeout(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 Function-this by-name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nFunction(\"return this\")().setTimeout = (fn) => fn();\nsetState(() => { const tick = () => { state.count = 45; }; setTimeout(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "S9 replaced-in-setter control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetState(() => { const tick = () => { state.count = 46; }; setTimeout(tick); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q3 module tick, component registers",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nexport const App2 = () => { setTimeout(tick); return null; };\nApp2();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q3 component tick, handler registers",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App2 = () => { const tick = () => { state.count = 1; }; return () => setTimeout(tick); };\nApp2()();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q3 same function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App2 = () => { const tick = () => { state.count = 1; }; setTimeout(tick); return null; };\nApp2();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // Self-review (checklist S on the timer paths, the literal one included).
    (
        "SR shadowed by a local",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst setTimeout = (f) => f();\nsetState(() => { setTimeout(() => { state.count = 50; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR shadowed by a local, registered at module scope",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nconst setTimeout = (f) => { later = f; };\nsetTimeout(() => { state.count = 51; });\nsetState(() => later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR shadowed by a parameter",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction run(setTimeout) { setTimeout(() => { state.count = 52; }); }\nsetState(() => run((f) => f()));\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR hoisted var, read before its write",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nvar later;\ntry { setTimeout(() => { state.count = 53; }); } catch {}\nsetState(() => later && later());\nvar setTimeout = (f) => { later = f; };\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR hoisted function declaration",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nsetTimeout(() => { state.count = 54; });\nsetState(() => later());\nfunction setTimeout(f) { later = f; }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR optional call",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout?.(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR globalThis, computed key",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nglobalThis[\"set\" + \"Timeout\"] = (f) => { later = f; };\nsetTimeout(() => { state.count = 55; });\nsetState(() => later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR sloppy this, computed key",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nfunction g() { return this; }\nconst k = [\"set\", \"Time\" + \"out\"].join(\"\");\ng()[k] = (f) => { later = f; };\nsetTimeout(() => { state.count = 56; });\nsetState(() => later && later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR destructured computed key, clear",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst k = [\"clear\", \"Time\" + \"out\"].join(\"\");\nfunction g() { return this; }\nconst { [k]: c } = g();\nsetTimeout(() => { state.count = 1; });\nfor (let i = 0; i < 99; i++) c(i);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR clear-all loop",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nfor (let i = 0; i < 99; i++) clearTimeout(i);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR inline script clears",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nconst s = document.createElement(\"script\");\ns.textContent = \"for (let i = 0; i < 99; i++) clear\" + \"Timeout(i)\";\ndocument.head.append(s);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR throws before the write",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { null.x; state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR throws before the write, by name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { null.x; state.count = 1; };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR write, then flush",
        "import { flush } from \"solid-js\";\nimport { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; flush(); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR flush, then write",
        "import { flush } from \"solid-js\";\nimport { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { flush(); state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR write in a setter in the timer",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { setState(() => { state.count = 60; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR literal control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR by-name control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nsetTimeout(tick);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR by-name control, delay",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst tick = () => { state.count = 1; };\nsetInterval(tick, 10);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR component by-name control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App2 = () => { const tick = () => { state.count = 1; }; setTimeout(tick); return <p />; };\nApp2();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR second registration",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => {});\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR registration as an initializer",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst id = setTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR registration before the const (no TDZ: hoisted by a function)",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction go() { setTimeout(tick); }\nconst tick = () => { state.count = 1; };\ngo();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR dead else",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nif (true) {} else setTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR after a throw in try",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\ntry { throw 1; setTimeout(() => { state.count = 1; }); } catch {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR in catch",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\ntry { } catch { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR in a loop that never runs",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfor (const x of []) setTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR local component never rendered",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst Never = () => { setTimeout(() => { state.count = 1; }); return <p />; };\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR Object.defineProperty",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nObject.defineProperty(document.defaultView, \"setTimeout\", { value: (f) => { later = f; } });\nsetTimeout(() => { state.count = 57; });\nsetState(() => later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR Reflect.set",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nReflect.set(document.defaultView, \"setTimeout\", (f) => { later = f; });\nsetTimeout(() => { state.count = 58; });\nsetState(() => later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR Object.assign with a patch",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\nconst patch = { setTimeout: (f) => { later = f; } };\nObject.assign(document.defaultView, patch);\nsetTimeout(() => { state.count = 59; });\nsetState(() => later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR delete the timer",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\ndelete document.defaultView.setTimeout;\ntry { setTimeout(() => { state.count = 1; }); } catch {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR click event view",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet later;\ndocument.addEventListener(\"click\", (e) => { e.view.setTimeout = (f) => { later = f; }; });\ndocument.body.click();\nsetTimeout(() => { state.count = 61; });\nsetState(() => later && later());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR exported component control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => { setTimeout(() => { state.count = 1; }); return <p />; };\nexport const result = () => state.count;",
    ),
    (
        "SR exported component control, by name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => { const tick = () => { state.count = 1; }; setTimeout(tick); return <p />; };\nexport const result = () => state.count;",
    ),
    (
        "SR inline handler string clears",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <img src=\"data:,x\" onerror=\"for (let i = 0; i < 99; i++) clear\\u0054imeout(i)\" />;\nexport const result = () => state.count;",
    ),
    (
        "SR createElement by a computed tag",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nconst tag = [\"scr\", \"ipt\"].join(\"\");\nconst el = document.createElement(tag);\nel.append(\"for (let i = 0; i < 99; i++) clear\" + \"Timeout(i)\");\ndocument.head.append(el);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR same value control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 0; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "SR setInterval control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetInterval(() => { state.count = 1; }, 10);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // A local component given children (`<Child>x</Child>`): its closing tag is part of its
    // element, so the component is an entry of executes (research F1) and its timer's
    // registration runs. Twins a token apart: self-closing (reported), never rendered and under
    // `<Show when={false}>` (silent: the write never runs).
    (
        "CT local component given children, by name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst Child = (props) => { const tick = () => { state.count = 1; }; setTimeout(tick); return <p>{props.children}</p>; };\nexport const App = () => <div><Child>x</Child></div>;\nexport const result = () => state.count;",
    ),
    (
        "CT local component given children, literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst Child = (props) => { setTimeout(() => { state.count = 1; }); return <p>{props.children}</p>; };\nexport const App = () => <div><Child>x</Child></div>;\nexport const result = () => state.count;",
    ),
    (
        "CT self-closing twin",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst Child = (props) => { const tick = () => { state.count = 1; }; setTimeout(tick); return <p>{props.children}</p>; };\nexport const App = () => <div><Child /></div>;\nexport const result = () => state.count;",
    ),
    (
        "CT given children, never rendered",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst Child = (props) => { const tick = () => { state.count = 1; }; setTimeout(tick); return <p>{props.children}</p>; };\nexport const App = () => <div>{[].map(() => <Child>x</Child>)}</div>;\nexport const result = () => state.count;",
    ),
    (
        "CT given children, under Show when false",
        "import { createStore, Show } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst Child = (props) => { const tick = () => { state.count = 1; }; setTimeout(tick); return <p>{props.children}</p>; };\nexport const App = () => <Show when={false}><Child>x</Child></Show>;\nexport const result = () => state.count;",
    ),
    (
        "SR requestAnimationFrame",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nrequestAnimationFrame(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // Ruling E (an importer calls each exported function once the module loaded: `CALLS`).
    (
        "E exported function, literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E exported function, by name",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { const tick = () => { state.count = 1; }; setTimeout(tick); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E exported arrow, interval",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const start = () => { setInterval(() => { state.count = 1; }, 1); };\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E exported function, called in a setter",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E exported function, parameter read after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start(e) { setTimeout(() => { state.count = 1; }); return e; }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin async export",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport async function start() { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin export let written",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport let start = () => { setTimeout(() => { state.count = 1; }); };\nif (false) start = () => {};\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin class method",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport class Api { static start() { setTimeout(() => { state.count = 1; }); } }\nexport const start = () => Api.start();\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin object method",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const api = { start() { setTimeout(() => { state.count = 1; }); } };\nexport const start = () => api.start();\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin anonymous default",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport default function () { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin parameter read before",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start(e) { e.target; setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin this read before",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { this.name; setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin never imported control",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction start() { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    // Ruling E, called from an effect's callback: Solid's primitives depend on the caller.
    (
        "E exported function, called in an effect callback",
        "import { createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin memo before, in an effect callback",
        "import { createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { createMemo(() => 1); setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin memo holding, in an effect callback",
        "import { createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { createMemo(() => { setTimeout(() => { state.count = 1; }); }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin effect before, in an effect callback",
        "import { createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { createEffect(() => 1, () => {}); setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin render effect before, in an effect callback",
        "import { createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { createRenderEffect(() => 1, () => {}); setTimeout(() => { state.count = 1; }); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    (
        "E twin render effect holding, in an effect callback",
        "import { createStore, createMemo, createEffect, createRenderEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function start() { createRenderEffect(() => { setTimeout(() => { state.count = 1; }); }, () => {}); }\nexport const App = () => <p />;\nexport const result = () => state.count;\nexport { setState };",
    ),
    // #274: a module whose code may cancel the timer from a string (F4), or by a route F4
    // leaves to the premise (the rule's kept scan), and each one's reported twin.
    (
        "274 timer given a string, cancelling",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nsetTimeout(\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\");\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin timer given a function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nsetTimeout(() => \"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\");\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 interval given a string, cancelling",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nsetInterval(\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\", 5);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin interval given a function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nsetInterval(() => \"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\", 5);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 javascript: href clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nexport const App = () => <a data-probe href={\"javasc\" + \"ript:for(let i=0;i<1000;i++)clear\" + \"Timeout(i)\"}>x</a>;\nexport const result = () => state.count;",
    ),
    (
        "274 twin hash href clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nexport const App = () => <a data-probe href={\"#\" + \"x\"}>x</a>;\nexport const result = () => state.count;",
    ),
    (
        "274 inline handler attribute clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst b = document.createElement(\"button\");\nb.setAttribute(\"onclick\", [\"for(let i=0;i<1000;i++)clear\", \"Timeout(i)\"].join(\"\"));\ndocument.body.append(b);\nb.click();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // #348: Solid's `spread` of a `const` holding an object literal writes an `on…` string as
    // `setAttribute`'s inline handler, which the runner's click runs (F4 opaque); the twin's
    // `title` writes no code. (A JSX spread does the same on a node cloned from Solid's
    // template: Chromium runs the handler, jsdom 26 does not compile one set before the
    // clone is inserted: `reviews/f4-348-probes/adopt.cjs`.)
    (
        "348 const literal spread, inline handler clicked",
        "import { createStore } from \"solid-js\";\nimport { spread } from \"@solidjs/web\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nconst o = { onclick: [\"for(let i=0;i<1000;i++)clear\", \"Timeout(i)\"].join(\"\"), \"data-probe\": \"\" };\nconst b = document.createElement(\"button\");\nspread(b, o);\ndocument.body.append(b);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "348 twin const literal spread, title clicked",
        "import { createStore } from \"solid-js\";\nimport { spread } from \"@solidjs/web\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nconst o = { title: [\"for(let i=0;i<1000;i++)clear\", \"Timeout(i)\"].join(\"\"), \"data-probe\": \"\" };\nconst b = document.createElement(\"button\");\nspread(b, o);\ndocument.body.append(b);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // #348: Solid's `template` markup is parsed as HTML, which decodes a character reference
    // (`java&#x73;cript:` is `javascript:`, clicked by the runner); the twin's URL is a hash
    // (`#&#x73;ection`).
    (
        "348 template markup's character reference, href clicked",
        "import { createStore } from \"solid-js\";\nimport { template } from \"@solidjs/web\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nconst t = template(\"<a data-probe href=\\\"java&#x73;cript:for(let i=0;i<1000;i++)clear&#x54;imeout(i)\\\">x</a>\");\ndocument.body.append(t());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "348 twin template markup's character reference, hash href clicked",
        "import { createStore } from \"solid-js\";\nimport { template } from \"@solidjs/web\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nconst t = template(\"<a data-probe href=\\\"#&#x73;ection\\\">x</a>\");\ndocument.body.append(t());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin title attribute clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst b = document.createElement(\"button\");\nb.setAttribute(\"title\", [\"for(let i=0;i<1000;i++)clear\", \"Timeout(i)\"].join(\"\"));\ndocument.body.append(b);\nb.click();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 kept computed read reaches a canceller",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst w = document[\"default\" + \"View\"];\nfor (let i = 0; i < 1000; i++) w[\"clear\" + \"Timeout\"](i);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin spelled computed read",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst b = document[\"body\"];\nfor (let i = 0; i < 1000; i++) b.id = \"x\" + i;\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 kept Reflect reaches a canceller",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst w = Reflect.get(document, \"default\" + \"View\");\nconst c = Reflect.get(w, \"clear\" + \"Timeout\");\nfor (let i = 0; i < 1000; i++) Reflect.apply(c, w, [i]);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 kept computed destructuring reaches a canceller",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst { [[\"default\", \"View\"].join(\"\")]: w } = document;\nconst { [[\"clear\", \"Timeout\"].join(\"\")]: c } = w;\nfor (let i = 0; i < 1000; i++) c.call(w, i);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin spelled destructuring",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst { body } = document;\nfor (let i = 0; i < 1000; i++) body.id = \"x\" + i;\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 kept Object.values reaches location",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nObject.values(document)[0].assign(\"javasc\" + \"ript:for(let i=0;i<1000;i++)clear\" + \"Timeout(i)\");\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin Object.keys",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 500);\nconst keys = Object.keys(document);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin counted loop after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nlet total = 0;\nfor (let i = 0; i < 1000; i++) total += i;\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin for-in after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfor (const k in { a: 1, b: 2 }) {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin for-of a literal after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfor (const x of [1, 2]) {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin microtask, once",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst f = () => queueMicrotask(() => {});\nf();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin effect reading, not writing",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\nconst seen = [];\ncreateEffect(() => n(), (v) => { seen.push(v); });\nsetN(1);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin listener, no dispatch",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst el = document.createElement(\"i\");\nel.addEventListener(\"x\", () => queueMicrotask(() => {}));\nel.dispatchEvent(new Event(\"x\"));\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin setter in a handler",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <button data-probe onClick={() => setN(n() + 1)}>{n()}</button>;\nexport const result = () => state.count;",
    ),
    (
        "274 twin observer-free append",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst el = document.createElement(\"i\");\nel.append(\"x\");\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin escaped array element, finite",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst fs = [() => queueMicrotask(() => {})];\nfs[0]();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin escaped self-application, finite",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst f = (g) => queueMicrotask(() => g);\nf(f);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 twin set forEach, deleting",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst s = new Set([0]);\ns.forEach((v) => { s.delete(v); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // F1-T: a registration returns in the client build, so the code after it runs (L1).
    (
        "T L1 second timer, exported component",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function App() { setTimeout(() => {}); setTimeout(() => { state.count = 1; }); return <p />; }\nexport const result = () => state.count;",
    ),
    (
        "T L1 after setInterval",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport function App() { setInterval(() => {}, 1000); setTimeout(() => { state.count = 1; }); return <p />; }\nexport const result = () => state.count;",
    ),
    (
        "T L1 after queueMicrotask",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nqueueMicrotask(() => {});\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "T L1 after Promise.resolve().then",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nPromise.resolve().then(() => {});\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "T twin object delay before",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst o = { valueOf() { throw new Error(\"o\"); } };\ntry { setTimeout(() => {}, o); setTimeout(() => { state.count = 1; }); } catch {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "T twin microtask given no function before",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nvar v;\ntry { queueMicrotask(v); setTimeout(() => { state.count = 1; }); } catch {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // #329: code outside the timer's window (never run, a user's listener, the timer's own
    // code after its write): reported, the write ignored. Their starved twins are in [`STARVED`].
    (
        "329 twin loop in a never-called function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfunction spin() { while (Date.now() > 0) {} }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 twin loop in a click listener, never clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <button onClick={() => { while (Date.now() > 0) {} }}>x</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 twin loop in the timer's own callback, after the write",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; let k = 0; while (k < 3) k++; }, 20);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 twin microtask chain from a click listener, never clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst walk = () => { queueMicrotask(() => walk()); };\nexport const App = () => <button onClick={() => walk()}>x</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 twin setter as a click listener",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <button onClick={setN}>{n()}</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 twin let-bound setter, called",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\nsetN(1);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 twin thenable in a never-called function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfunction never() { return { then(resolve) { resolve(this); } }; }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 twin mutation observer in a click listener, never clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <button onClick={() => { const i = document.createElement(\"i\"); new MutationObserver(() => i.append(\"x\")).observe(i, { childList: true }); i.append(\"x\"); }}>x</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 twin Proxy trap in a never-called function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfunction never() { const p = new Proxy({}, { get(t, k, r) { queueMicrotask(() => r.x); return 1; } }); return p.x; }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 twin component timer, loop in a click listener",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => { setTimeout(() => { state.count = 1; }, 20); return <button onClick={() => { for (const x of document.body.children) x.id; }}>x</button>; };\nexport const result = () => state.count;",
    ),
    // F1-Q: a timer's callback is an F1 entry, entered from the event loop.
    (
        "Q timer entry, literal",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q nested timer inside a timer",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { setTimeout(() => { state.count = 1; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q nested timer inside a microtask",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nqueueMicrotask(() => { setTimeout(() => { state.count = 1; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q nested timer inside a promise reaction",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nPromise.resolve().then(() => { setTimeout(() => { state.count = 1; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q twin nested timer after a throw in the outer callback",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { null.x; setTimeout(() => { state.count = 1; }); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q twin callback throws before the write",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { null.x; state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q twin Promise replaced",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nPromise.resolve = () => ({ then() {} });\nsetTimeout(() => { state.count = 1; });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q twin the global close() before the timer fires",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; });\nclose();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q setInterval runs at least once",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetInterval(() => { state.count = 1; }, 5);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // F1-Q × #329: F1-Q's registrations, each vouched on its own window (never the module's):
    // starving code outside the timer's window, reported and ignored. Their starved twins are
    // in [`STARVED`] (`Q329 …`).
    (
        "Q329 twin nested timer inside a microtask, loop in a never-called function",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nqueueMicrotask(() => { setTimeout(() => { state.count = 1; }, 20); });\nfunction spin() { while (Date.now() > 0) {} }\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q329 twin nested timer inside a timer, loop in a click listener, never clicked",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { setTimeout(() => { state.count = 1; }, 20); }, 0);\nexport const B = () => <button onClick={() => { while (Date.now() > 0) {} }}>x</button>;\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q329 twin per callback, the timer's own loop after its write",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; let k = 0; while (k < 3) k++; }, 5);\nsetTimeout(() => { document.title = \"x\"; }, 20);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
];

/// The probes the rule must report (live controls: the whitelisted registrations).
const REPORTED: &[&str] = &[
    "E exported function, literal",
    "E exported function, by name",
    "E exported arrow, interval",
    "E exported function, called in a setter",
    "E exported function, parameter read after",
    "E exported function, called in an effect callback",
    // An anonymous default export is entered as an exported function (R5-F3): the runtime
    // ignores its write as it does a named one's.
    "E twin anonymous default",
    "S5 same value by-name",
    "S5 same value literal",
    "SR literal control",
    "SR by-name control",
    "SR by-name control, delay",
    "SR exported component control",
    "SR exported component control, by name",
    "SR write, then flush",
    "SR same value control",
    "SR setInterval control",
    "CT local component given children, by name",
    "CT local component given children, literal",
    "CT self-closing twin",
    // F1-D (M7): the module's direct call `App2()` runs the registration.
    "Q3 same function",
    "274 twin timer given a function",
    "274 twin interval given a function",
    "274 twin hash href clicked",
    "274 twin title attribute clicked",
    "348 twin const literal spread, title clicked",
    "348 twin template markup's character reference, hash href clicked",
    "274 twin spelled computed read",
    "274 twin spelled destructuring",
    "274 twin Object.keys",
    "274 twin counted loop after",
    "274 twin for-in after",
    "274 twin for-of a literal after",
    "274 twin microtask, once",
    "274 twin effect reading, not writing",
    "274 twin listener, no dispatch",
    "274 twin setter in a handler",
    "274 twin observer-free append",
    "274 twin escaped array element, finite",
    "274 twin escaped self-application, finite",
    "274 twin set forEach, deleting",
    // F1-T: the first registration returns.
    "SR second registration",
    // F1-T: `App2()` at module level returns (its registration does), so the module loads
    // and the exported `App2` is an entry.
    "SR component by-name control",
    "T L1 second timer, exported component",
    "T L1 after setInterval",
    "T L1 after queueMicrotask",
    "T L1 after Promise.resolve().then",
    // #329: outside the window.
    "329 twin loop in a never-called function",
    "329 twin loop in a click listener, never clicked",
    "329 twin loop in the timer's own callback, after the write",
    "329 twin microtask chain from a click listener, never clicked",
    "329 twin setter as a click listener",
    "329 twin let-bound setter, called",
    "329 twin thenable in a never-called function",
    "329 twin mutation observer in a click listener, never clicked",
    "329 twin Proxy trap in a never-called function",
    "329 twin component timer, loop in a click listener",
    // F1-Q.
    "Q timer entry, literal",
    "Q nested timer inside a timer",
    "Q nested timer inside a microtask",
    "Q nested timer inside a promise reaction",
    "Q setInterval runs at least once",
    "Q329 twin nested timer inside a microtask, loop in a never-called function",
    "Q329 twin nested timer inside a timer, loop in a click listener, never clicked",
    "Q329 twin per callback, the timer's own loop after its write",
];

/// The #274 probes the rule must leave silent whose write never ran (the timer cancelled first),
/// in both builds: the runtime proof of each silence.
const NEVER_RAN: &[&str] = &[
    "274 timer given a string, cancelling",
    "274 interval given a string, cancelling",
    "274 javascript: href clicked",
    "274 inline handler attribute clicked",
    "348 const literal spread, inline handler clicked",
    "348 template markup's character reference, href clicked",
    "274 kept computed read reaches a canceller",
    "274 kept Reflect reaches a canceller",
    "274 kept computed destructuring reaches a canceller",
    "274 kept Object.values reaches location",
];

/// The probes whose document runs code from strings, as a browser does (`scripts` in
/// `runner/store_writes.cjs`: a timer given a string, an inline handler, a `javascript:` URL).
const SCRIPTS: &[&str] = &[
    "274 timer given a string, cancelling",
    "274 twin timer given a function",
    "274 interval given a string, cancelling",
    "274 twin interval given a function",
    "274 javascript: href clicked",
    "274 twin hash href clicked",
    "274 inline handler attribute clicked",
    "274 twin title attribute clicked",
    "348 const literal spread, inline handler clicked",
    "348 twin const literal spread, title clicked",
    "348 template markup's character reference, href clicked",
    "348 twin template markup's character reference, hash href clicked",
    "274 kept Object.values reaches location",
    "274 twin Object.keys",
];

/// #274's starvation: the module's code never lets the event loop run the timer (an endless
/// loop, a microtask chain, production's flush re-run by a write its effect or JSX makes). Each
/// runs in a process of its own ([`run_alone`]), killed past [`DEADLINE`].
const STARVED: &[(&str, &str)] = &[
    (
        "274 while (true) after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nwhile (true) {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 for (;;) after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfor (;;) {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 do while (1) after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\ndo {} while (1);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 while (Date.now() > 0) after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nwhile (Date.now() > 0) {}\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 spin() called after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction spin() { while (true) {} }\nsetTimeout(() => { state.count = 1; }, 20);\nspin();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 microtask recursion",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst f = () => queueMicrotask(f);\nf();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 promise recursion",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst f = () => Promise.resolve().then(() => f());\nf();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 thenable resolving itself",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst t = { then(resolve) { resolve(this); } };\nPromise.resolve(t);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 self-feeding effect",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\ncreateEffect(() => n(), (v) => { setN(v + 1); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 JSX queueing its own write",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <p>{(queueMicrotask(() => setN(n() + 1)), n())}</p>;\nexport const result = () => state.count;",
    ),
    (
        "274 re-dispatching listener",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst el = document.createElement(\"i\");\nel.addEventListener(\"x\", () => queueMicrotask(() => el.dispatchEvent(new Event(\"x\"))));\nel.dispatchEvent(new Event(\"x\"));\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 mutation observer feeding itself",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst el = document.createElement(\"i\");\nnew MutationObserver(() => { el.append(\"x\"); }).observe(el, { childList: true });\nel.append(\"x\");\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 escaped array element",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst fs = [() => queueMicrotask(fs[0])];\nfs[0]();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 escaped destructured element",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst [loop] = [() => queueMicrotask(loop)];\nloop();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 escaped later assignment",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nlet f;\nf = () => queueMicrotask(f);\nf();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 escaped member assignment",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst box = {};\nbox.f = () => queueMicrotask(box.f);\nbox.f();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 escaped Map entry",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst m = new Map();\nm.set(\"k\", () => queueMicrotask(m.get(\"k\")));\nm.get(\"k\")();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 escaped self-application",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst f = (g) => queueMicrotask(() => g(g));\nf(f);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 set forEach re-adding",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst s = new Set([0]);\ns.forEach((v) => { s.delete(v); s.add(v); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "274 map forEach re-setting",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst m = new Map([[0, 0]]);\nm.forEach((v, k) => { m.delete(k); m.set(k, v); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    // #329: each window's code, next to its twin outside the window in [`PROBES`].
    (
        "329 loop in a function called after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nfunction spin() { while (Date.now() > 0) {} }\nsetTimeout(() => { state.count = 1; }, 20);\nspin();\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 loop in a click listener, clicked in a microtask",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nlet el;\nqueueMicrotask(() => el.click());\nexport const App = () => <button ref={el} onClick={() => { while (Date.now() > 0) {} }}>x</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 loop in an earlier timer",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { while (Date.now() > 0) {} }, 0);\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 microtask chain from a click listener, clicked in a microtask",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst walk = () => { queueMicrotask(() => walk()); };\nlet el;\nqueueMicrotask(() => el.click());\nexport const App = () => <button ref={el} onClick={() => walk()}>x</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 setter as a click listener, an effect clicking",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nconst [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\nlet el;\ncreateEffect(() => n(), () => el.click());\nexport const App = () => <button ref={el} onClick={setN}>{n()}</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 let-bound setter feeding its effect",
        "import { createStore, createSignal, createEffect } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet [n, setN] = createSignal(0);\nsetTimeout(() => { state.count = 1; }, 20);\ncreateEffect(() => n(), (v) => { setN(v + 1); });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 thenable from a function called after",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nfunction make() { return { then(resolve) { resolve(this); } }; }\nPromise.resolve(make());\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 mutation observer in a click listener, clicked in a microtask",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nlet el;\nqueueMicrotask(() => el.click());\nexport const App = () => <button ref={el} onClick={() => { const i = document.createElement(\"i\"); new MutationObserver(() => i.append(\"x\")).observe(i, { childList: true }); i.append(\"x\"); }}>x</button>;\nexport const result = () => state.count;",
    ),
    (
        "329 Proxy trap re-reading in a microtask",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { state.count = 1; }, 20);\nconst p = new Proxy({}, { get(t, k, r) { queueMicrotask(() => r.x); return 1; } });\np.x;\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "329 component timer, loop after it",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => { setTimeout(() => { state.count = 1; }, 20); while (Date.now() > 0) {} return <p />; };\nexport const result = () => state.count;",
    ),
    // F1-Q × #329: each nested registration's window, next to its twin in [`PROBES`].
    (
        "Q329 nested timer inside a microtask that loops after it",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nqueueMicrotask(() => { setTimeout(() => { state.count = 1; }, 20); while (Date.now() > 0) {} });\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q329 nested timer inside a timer that loops after it",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { setTimeout(() => { state.count = 1; }, 20); while (Date.now() > 0) {} }, 0);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
    (
        "Q329 per callback, the earlier timer's own loop",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nsetTimeout(() => { document.title = \"x\"; while (Date.now() > 0) {} }, 5);\nsetTimeout(() => { state.count = 1; }, 20);\nexport const App = () => <p />;\nexport const result = () => state.count;",
    ),
];

/// The exports an importer calls once the module loaded (ruling E), by probe: `name`, or
/// `name@setter` inside the probe's `setState` callback, or `name@effect` inside an effect's
/// callback; every other `E` probe calls `start`.
/// Each call gets a `this` and an argument whose every trap throws.
const CALLS: &[(&str, &[&str])] = &[
    (
        "E exported function, called in an effect callback",
        &["start@effect"],
    ),
    (
        "E twin memo before, in an effect callback",
        &["start@effect"],
    ),
    (
        "E twin memo holding, in an effect callback",
        &["start@effect"],
    ),
    (
        "E twin effect before, in an effect callback",
        &["start@effect"],
    ),
    (
        "E twin render effect before, in an effect callback",
        &["start@effect"],
    ),
    (
        "E twin render effect holding, in an effect callback",
        &["start@effect"],
    ),
    ("E exported function, called in a setter", &["start@setter"]),
    ("E twin anonymous default", &["default"]),
    ("E twin never imported control", &[]),
];

/// [`CALLS`] for the probe `name`.
fn calls(name: &str) -> &'static [&'static str] {
    match CALLS.iter().find(|(probe, _)| *probe == name) {
        Some((_, calls)) => calls,
        None if name.starts_with("E ") => &["start"],
        None => &[],
    }
}

/// The rule's report texts on `source`, as unchecked JavaScript in the client build.
fn reported(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let render = RenderConfig {
        build: Ok(Build::Client),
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
    /// Whether the probe's code called `clearTimeout`.
    cancelled: bool,
    warnings: Vec<String>,
    errors: Vec<String>,
}

/// Runs every probe in one build (`runner/store_writes.cjs`).
fn run(dev: bool) -> Vec<Ran> {
    let backend = Backend::parse(if dev { "ours+dev=true" } else { "ours" }).unwrap();
    let input: Vec<serde_json::Value> = PROBES
        .iter()
        .map(|(name, source)| {
            let compiled = backend
                .compile(name, "probe.jsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            serde_json::json!({ "key": name, "probe": compiled, "dev": dev, "calls": calls(name), "scripts": SCRIPTS.contains(name) })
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
            cancelled: result["cancelled"].as_bool().unwrap(),
            warnings: strings(result, "warnings"),
            errors: strings(result, "errors"),
        })
        .collect()
}

/// What the runtime did with a probe's write, from both builds.
fn verdict(production: &Ran, development: &Ran) -> &'static str {
    let zero = |ran: &Ran| ran.value.as_deref() == Some("0");
    if production.value.is_none() || development.value.is_none() {
        "threw"
    } else if zero(production) && zero(development) {
        if development.warnings.is_empty() {
            "never ran"
        } else {
            "ignored"
        }
    } else {
        "landed"
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn timer_reports_are_writes_the_runtime_ignored() {
    let production = run(false);
    let development = run(true);
    let mut failures = Vec::new();
    for (((name, source), production), development) in
        PROBES.iter().zip(&production).zip(&development)
    {
        let reports = reported(source);
        let verdict = verdict(production, development);
        println!(
            "ROW | {name} | reports {reports:?} | {verdict} | prod {:?} dev {:?} warn {} | errs {:?} {:?}",
            production.value,
            development.value,
            development.warnings.len(),
            production.errors,
            development.errors
        );
        if !reports.is_empty()
            && (verdict != "ignored"
                || !production.errors.is_empty()
                || !development.errors.is_empty())
        {
            failures.push(format!(
                "{name}: reports {reports:?}, and the write {verdict}"
            ));
        }
        if NEVER_RAN.contains(name) && (verdict != "never ran" || !reports.is_empty()) {
            failures.push(format!(
                "{name}: reports {reports:?}, and the write {verdict} (never ran expected; \
                 canceller ran: prod {}, dev {})",
                production.cancelled, development.cancelled
            ));
        }
        // The silence's proof is the canceller: the write never ran because it ran.
        if NEVER_RAN.contains(name) && !(production.cancelled && development.cancelled) {
            failures.push(format!(
                "{name}: the canceller never ran (prod {}, dev {})",
                production.cancelled, development.cancelled
            ));
        }
        if REPORTED.contains(name) != !reports.is_empty() {
            failures.push(format!(
                "{name}: reports {reports:?}, declared {}",
                REPORTED.contains(name)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// How long a starved probe's process may run: a finished case takes well under a second
/// (bundling, 45 ms of timers); one whose code never ends is killed here.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);

/// What one [`STARVED`] probe did in one build, run alone (`STORE_WRITES_STREAM`).
#[derive(Debug, PartialEq)]
enum Alone {
    /// Killed at the deadline, the write's warning not printed (development warns at the
    /// write, so it never ran there; production prints nothing either way).
    Hung,
    /// Killed at the deadline after the write warned.
    HungAfterWrite,
    /// The case ended.
    Done { warned: bool },
    /// The runner exited unsuccessfully or failed to mark the probe done.
    Failed {
        status: std::process::ExitStatus,
        stream: String,
    },
    /// Killed before the probe's code started (bundling took the deadline): proves nothing.
    NotStarted,
}

/// Starts `source` alone in one build; [`settle`] reads what it did.
fn run_alone(name: &str, source: &str, dev: bool) -> std::process::Child {
    let backend = Backend::parse(if dev { "ours+dev=true" } else { "ours" }).unwrap();
    let compiled = backend
        .compile(name, "probe.jsx", source, Mode::Dom)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let input = serde_json::json!([{ "key": name, "probe": compiled, "dev": dev, "calls": [] }]);
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("store_writes.cjs"))
        .env("STORE_WRITES_STREAM", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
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
    child
}

/// Waits for `child` until `deadline`, kills it past it, and reads its stream.
fn settle(mut child: std::process::Child, deadline: std::time::Instant) -> Alone {
    let exit = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let mut stream = String::new();
    {
        use std::io::Read as _;
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stream)
            .unwrap();
    }
    let warned = stream.lines().any(|line| line.starts_with("WARN "));
    let done = stream.lines().any(|line| line.starts_with("DONE "));
    let started = stream.lines().any(|line| line.starts_with("STARTED "));
    if done && exit.is_none_or(|status| status.success()) {
        return Alone::Done { warned };
    }
    match exit {
        Some(status) => Alone::Failed { status, stream },
        None if warned => Alone::HungAfterWrite,
        None if started => Alone::Hung,
        None => Alone::NotStarted,
    }
}

/// #274: each starved probe's write never runs in production (its process never ends, nothing
/// warned); in development it never runs either (where Solid's development build throws
/// "Potential Infinite Loop" out of a feedback, the effect's or the JSX's, the loop may end and
/// the ignored write warn, the case then ending or feeding again: accepted there). The rule reports none of them; their finite
/// twins (`274 twin …` in [`PROBES`]) are reported and ignored.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn starved_timers_never_run() {
    let mut failures = Vec::new();
    // A few at a time, each batch with its own deadline: every process gets the machine.
    for batch in STARVED.chunks(STARVED_BATCH) {
        starve(batch, &mut failures);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// How many more attempts a build that timed out before starting can get.
const STARVED_RETRIES: usize = 2;

/// Preserve any observed result and retry only a build that timed out before starting.
fn retry_unstarted(mut outcome: Alone, mut run: impl FnMut() -> Alone) -> Alone {
    for _ in 0..STARVED_RETRIES {
        if outcome != Alone::NotStarted {
            break;
        }
        outcome = run();
    }
    outcome
}

#[test]
fn retry_preserves_observed_results() {
    let finished = Alone::Done { warned: true };
    assert_eq!(
        retry_unstarted(finished, || panic!("a finished build must not be rerun")),
        Alone::Done { warned: true },
    );
    let mut runs = [Alone::NotStarted, Alone::Hung].into_iter();
    assert_eq!(
        retry_unstarted(Alone::NotStarted, || runs.next().unwrap()),
        Alone::Hung,
    );
    let mut attempts = 0;
    assert_eq!(
        retry_unstarted(Alone::NotStarted, || {
            attempts += 1;
            Alone::NotStarted
        }),
        Alone::NotStarted,
    );
    assert_eq!(attempts, 2);
}

/// Runs the batch, then retries each unstarted build alone.
fn starve(batch: &[(&str, &str)], failures: &mut Vec<String>) {
    let started: Vec<_> = batch
        .iter()
        .map(|(name, source)| {
            (
                *name,
                *source,
                run_alone(name, source, false),
                run_alone(name, source, true),
            )
        })
        .collect();
    let deadline = std::time::Instant::now() + DEADLINE;
    let settled: Vec<_> = started
        .into_iter()
        .map(|(name, source, production, development)| {
            (
                name,
                source,
                settle(production, deadline),
                settle(development, deadline),
            )
        })
        .collect();
    for (name, source, production, development) in settled {
        let retry = |outcome, dev| {
            retry_unstarted(outcome, || {
                println!("STARVED | {name} | dev={dev} did not start, run again");
                let child = run_alone(name, source, dev);
                settle(child, std::time::Instant::now() + DEADLINE)
            })
        };
        let production = retry(production, false);
        let development = retry(development, true);
        let reports = reported(source);
        println!(
            "STARVED | {name} | reports {reports:?} | prod {production:?} | dev {development:?}"
        );
        let feedback = name.contains("effect") || name.contains("JSX");
        // A feedback's development build may end the loop and warn the ignored write, then
        // feed again (its effect re-queued): `HungAfterWrite`, the same accepted outcome.
        let development_ok = development == Alone::Hung
            || (feedback
                && matches!(
                    development,
                    Alone::Done { warned: true } | Alone::HungAfterWrite
                ));
        if !reports.is_empty() || production != Alone::Hung || !development_ok {
            failures.push(format!(
                "{name}: reports {reports:?}, production {production:?}, development {development:?}"
            ));
        }
    }
}

/// How many [`STARVED`] probes run at once (two processes each).
const STARVED_BATCH: usize = 6;
