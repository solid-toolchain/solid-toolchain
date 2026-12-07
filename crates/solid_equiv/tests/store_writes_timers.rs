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
];

/// The probes the rule must report (live controls: the whitelisted registrations).
const REPORTED: &[&str] = &[
    "E exported function, literal",
    "E exported function, by name",
    "E exported arrow, interval",
    "E exported function, called in a setter",
    "E exported function, parameter read after",
    "E exported function, called in an effect callback",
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
    // F1-T: the first registration returns.
    "SR second registration",
    // F1-T: `App2()` at module level returns (its registration does), so the module loads
    // and the exported `App2` is an entry.
    "SR component by-name control",
    "T L1 second timer, exported component",
    "T L1 after setInterval",
    "T L1 after queueMicrotask",
    "T L1 after Promise.resolve().then",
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
            serde_json::json!({ "key": name, "probe": compiled, "dev": dev, "calls": calls(name) })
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
        if REPORTED.contains(name) != !reports.is_empty() {
            failures.push(format!(
                "{name}: reports {reports:?}, declared {}",
                REPORTED.contains(name)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
