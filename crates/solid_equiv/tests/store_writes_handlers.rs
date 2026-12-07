//! `solid/no-store-mutation-outside-setter`'s native-listener path (ruling HI + OD) against
//! Solid 2.0.4: the ruling's probes P-H1 to P-H11 and the guards' runtime twins, compiled for
//! the DOM and run in jsdom against Solid's browser entries, in development and production
//! (`runner/store_writes.cjs`, as `store_writes_timers.rs`).
//!
//! Each probe's store starts at `count: 0` and `result()` reads it at the end of the run. The
//! runner renders `App`, calls `go` where the module exports one (ruling E's importer), then
//! gives every element marked `data-probe` its event from the runner's own stack, outside any
//! setter (`data-probe` alone: a click; `"focus"`: `focus()`; any other value: that event,
//! bubbling). The invariant: a probe the rule reports is a write the runtime ignored — `0` in
//! both builds, no error, and development's `STORE_WRITE_OUTSIDE_SETTER` warning (one per
//! property written). A row in [`LANDED`] is a write a setter's open draft let through (OD's
//! twins): it must land, and the rule must stay silent. The table is printed (`--nocapture`),
//! one `ROW` line per probe.
//!
//! What the probes found. P-H5: a listener's write through a proxy nested into another store
//! lands inside the outer store's setter (and so does a write through the outer proxy): OD c.
//! P-H6: a listener clicked inside a projection's function, synchronous or after an `await`,
//! writing another store is ignored; writing the projection's own proxy while its function
//! runs lands (P-H6c), after an `await` is ignored (P-H6d); and a getter a projection's draft
//! read runs is under its `writeOverride`, so a listener it clicks writes another store and
//! lands (P-H6e): OD d (no projection in the module). The `T another module's value …` rows:
//! a value of other code in the store, read or converted inside a setter's callback, runs its
//! getter or `valueOf` with the draft open. The `X` rows (the ruling's review): a child proxy
//! (`state.sub`) nested into another store, by a write, a returned value, or a draft value a
//! callback assigned outward or threw, lands inside that store's setter (its draft serving the
//! child opens the proxy's own store); `createStore` or `createProjection` under another name or
//! a namespace's or named by a string, with a value of other code in the seed, lands too. The
//! `Y` rows (the second review): another module's component (`Sink`, given a child proxy it nests
//! into its own store; `Lens`, given nothing, whose projection's draft read runs a getter: Solid's
//! `writeOverride` is global) moves focus to its own input, clicks its own node inside the
//! listener's element, or calls back code of the module that clicks: the listener's write lands
//! with no code touching its element. `result` reads `+state.count`:
//! a member returned as is hands on a child proxy. A module that throws after rendering never loads
//! in the runner; its guard (a delegated listener needs the module loaded) is
//! `solid_check`'s.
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

const HEAD: &str = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\n";

/// (name, body after [`HEAD`]). Every body exports `App` and `result`.
const PROBES: &[(&str, &str)] = &[
    // P-H1: an exported component's button, clicked from outside any setter.
    (
        "P-H1 onClick",
        "export const App = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    // P-H2: other events (`on:` and `oncapture:` are compile errors in Solid 2.0).
    (
        "P-H2 onInput",
        "export const App = () => <input data-probe=\"input\" onInput={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "P-H2 onScroll",
        "export const App = () => <div data-probe=\"scroll\" onScroll={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "P-H2 onFocus",
        "export const App = () => <button data-probe=\"focus\" onFocus={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    // P-H3: the module's setter callback clicks the button: the handler's write lands.
    (
        "P-H3 click inside a setter",
        "let btn;\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const go = () => setState(() => { btn.click(); });\nexport const result = () => +state.count;",
    ),
    // P-H4: through a helper, focus().
    (
        "P-H4 focus through a helper inside a setter",
        "let btn;\nconst helper = () => btn.focus();\nexport const App = () => <button ref={btn} onFocus={() => { state.count = 1; }} />;\nexport const go = () => setState(() => { helper(); });\nexport const result = () => +state.count;",
    ),
    // P-H5: the proxy nested into another store, whose setter clicks.
    (
        "P-H5 nested into another store",
        "const [outer, setOuter] = createStore({ inner: state });\nlet btn;\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const go = () => setOuter((d) => { d.inner.count; btn.click(); });\nexport const result = () => +state.count;",
    ),
    (
        "P-H5b nested, the handler writes through the outer store's proxy",
        "const [outer, setOuter] = createStore({ inner: state });\nlet btn;\nexport const App = () => <button ref={btn} onClick={() => { outer.inner.count = 1; }} />;\nexport const go = () => setOuter((d) => { btn.click(); });\nexport const result = () => +state.count;",
    ),
    // P-H6: a projection's function clicks; the handler writes another store.
    (
        "P-H6 projection clicks",
        "import { createProjection } from \"solid-js\";\nlet btn;\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const go = () => { const p = createProjection((d) => { btn.click(); d.v = 1; }, { v: 0 }); return p.v; };\nexport const result = () => +state.count;",
    ),
    (
        "P-H6b async projection clicks after await",
        "import { createProjection } from \"solid-js\";\nlet btn;\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const go = () => { const p = createProjection(async (d) => { await Promise.resolve(); btn.click(); d.v = 1; }, { v: 0 }); try { return p.v; } catch {} };\nexport const result = () => +state.count;",
    ),
    (
        "P-H6c projection clicks, the handler writes the projection",
        "import { createProjection, createSignal, flush } from \"solid-js\";\nlet btn;\nconst [armed, arm] = createSignal(false);\nconst p = createProjection((d) => { if (armed()) btn.click(); }, { count: 0 });\nexport const App = () => <button ref={btn} onClick={() => { p.count = 1; }} />;\nexport const go = () => { p.count; arm(true); flush(); return p.count; };\nexport const result = () => p.count;",
    ),
    (
        "P-H6d async projection clicks after await, the handler writes the projection",
        "import { createProjection } from \"solid-js\";\nlet btn;\nlet p;\nexport const App = () => <button ref={btn} onClick={() => { p.count = 1; }} />;\nexport const go = () => { p = createProjection(async (d) => { await Promise.resolve(); btn.click(); }, { count: 0 }); try { return p.count; } catch {} };\nexport const result = () => { try { return p.count; } catch { return \"pending\"; } };",
    ),
    (
        "P-H6e projection reads a getter that clicks",
        "import { createProjection } from \"solid-js\";\nlet btn;\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const go = () => { const p = createProjection((d) => { d.o = { get g() { btn.click(); return 1; } }; d.o.g; }, { o: null }); return p.o; };\nexport const result = () => +state.count;",
    ),
    // P-H7: the event's target data.
    (
        "P-H7 onInput currentTarget.value",
        "export const App = () => <input data-probe=\"input\" value=\"5\" onInput={(e) => { state.count = e.currentTarget.value; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "P-H7 preventDefault first",
        "export const App = () => <button data-probe onClick={(e) => { e.preventDefault(); e.stopPropagation(); state.count = e.target.tagName.length; }} />;\nexport const result = () => +state.count;",
    ),
    // P-H8: JSX nothing mounts.
    (
        "P-H8 unused element",
        "export const App = () => { const b = <button data-probe onClick={() => { state.count = 1; }} />; return <p />; };\nexport const result = () => +state.count;",
    ),
    // P-H9: under `Show` (strict: silent).
    (
        "P-H9 Show false",
        "import { Show } from \"solid-js\";\nexport const App = () => <Show when={false}><button data-probe onClick={() => { state.count = 1; }} /></Show>;\nexport const result = () => +state.count;",
    ),
    (
        "P-H9 Show signal",
        "import { Show, createSignal } from \"solid-js\";\nconst [open] = createSignal(true);\nexport const App = () => <Show when={open()}><button data-probe onClick={() => { state.count = 1; }} /></Show>;\nexport const result = () => +state.count;",
    ),
    // P-H10: the handler is called directly too (OD a).
    (
        "P-H10 direct call",
        "const h = () => { state.count = 1; };\nh();\nexport const App = () => <button data-probe onClick={h} />;\nexport const result = () => +state.count;",
    ),
    (
        "P-H10b direct call inside a setter",
        "const h = () => { state.count = 1; };\nexport const go = () => setState(() => { h(); });\nexport const App = () => <button onClick={h} />;\nexport const result = () => +state.count;",
    ),
    // P-H11: a closed setter callback by name.
    (
        "P-H11 setter given a closed const",
        "const update = (s) => { s.other = 1; };\nexport const go = () => setState(update);\nexport const App = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    // Guards: each a reason the rule stays silent, with its runtime outcome.
    (
        "G closed setter in place",
        "export const go = () => setState((s) => { s.other = 1; s.list = [1, 2].map((x) => x * 2); });\nexport const App = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "G setter given a foreign call",
        "import { helper } from \"./helper.js\";\nexport const go = () => setState((s) => { helper(); });\nexport const App = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "G setter exported",
        "export { setState };\nexport const App = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "G store passed to a component",
        "import { Child } from \"./helper.js\";\nexport const App = () => <><Child store={state} /><button data-probe onClick={() => { state.count = 1; }} /></>;\nexport const result = () => +state.count;",
    ),
    (
        "G key condition",
        "export const App = () => <button data-probe onClick={(e) => { if (e.detail >= 0) state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "G handler by const",
        "const h = () => { state.count = 1; };\nexport const App = () => <button data-probe onClick={h} />;\nexport const result = () => +state.count;",
    ),
    (
        "G handler by function declaration",
        "function h() { state.count = 1; }\nexport const App = () => <button data-probe onClick={h} />;\nexport const result = () => +state.count;",
    ),
    (
        "G array form",
        "export const App = () => <button data-probe onClick={[(n) => { state.count = n; }, 1]} />;\nexport const result = () => +state.count;",
    ),
    (
        "G component prop",
        "const Btn = (props) => <button data-probe onClick={() => props.onClick()} />;\nexport const App = () => <Btn onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "G write after a throwing read",
        "export const App = () => <button data-probe onClick={(e) => { e.target.nope.x; state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "G local component",
        "const Inner = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const App = () => <Inner />;\nexport const result = () => +state.count;",
    ),
    (
        "G module-level element inserted",
        "const b = <button data-probe onClick={() => { state.count = 1; }} />;\nexport const App = () => <div>{b}</div>;\nexport const result = () => +state.count;",
    ),
    // Guard twins: each silent row's write lands (or never runs) where the guard is missing.
    (
        "T accessor read in a setter clicks",
        "let btn;\nconst o = { get g() { if (btn) btn.click(); return 1; } };\nexport const go = () => { setState((s) => { s.o = o; }); setState((s) => { s.o.g; }); };\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T stored props read in a setter clicks",
        "let btn;\nlet keep;\nconst Child = (props) => { keep = () => setState((s) => { s.p = props; }); return null; };\nexport const go = () => { keep(); setState((s) => { s.p.x; }); };\nexport const App = () => <><Child x={btn ? (btn.click(), 1) : 0} /><button ref={btn} onClick={() => { state.count = 1; }} /></>;\nexport const result = () => +state.count;",
    ),
    (
        "T props member read in a setter clicks",
        "let btn;\nlet run;\nconst Child = (props) => { run = () => setState((s) => { s.v = props.x; }); return null; };\nexport const go = () => run();\nexport const App = () => <><Child x={btn ? (btn.click(), 1) : 0} /><button ref={btn} onClick={() => { state.count = 1; }} /></>;\nexport const result = () => +state.count;",
    ),
    (
        "T stored object's push clicks",
        "let btn;\nconst o = { push() { btn.click(); } };\nexport const go = () => { setState((s) => { s.list = o; }); setState((s) => { s.list.push(1); }); };\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T setter called through an alias",
        "let btn;\nconst set = setState;\nexport const go = () => set(() => { btn.click(); });\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T setter given a let",
        "let btn;\nlet update = (s) => { s.other = 1; };\nupdate = () => { btn.click(); };\nexport const go = () => setState(update);\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T scroll on JSX nothing mounts",
        "export const App = () => { const d = <div data-probe=\"scroll\" onScroll={() => { state.count = 1; }} />; return <p />; };\nexport const result = () => +state.count;",
    ),
    (
        "T preventDefault replaced",
        "MouseEvent.prototype.preventDefault = () => { throw new Error(\"no\"); };\nexport const App = () => <button data-probe onClick={(e) => { e.preventDefault(); state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T event parameter written",
        "export const App = () => <button data-probe onClick={(e) => { e = 0; e.preventDefault(); state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T another module's value read in a setter clicks",
        "import { user } from \"./helper.js\";\nexport const go = () => { setState((s) => { s.user = user; }); setState((s) => { s.user.name; }); };\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "T another module's value in the seed, read in a setter",
        "import { user } from \"./helper.js\";\nconst [other, setOther] = createStore({ count: 0, user });\nexport const go = () => setOther((s) => { s.user.name; });\nexport const App = () => <button onClick={() => { other.count = 1; }} />;\nexport const result = () => other.count;",
    ),
    (
        "T another module's value converted in a setter",
        "import { user } from \"./helper.js\";\nexport const go = () => setState((s) => { s.other = user + 1; });\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    // The delta gate's gained rows (`rule-tests/`, the store rule's former `handlers_are_silent`
    // literal and `BUTTON`, over the tests' store seed, its key `items`), whole modules:
    // `data-probe` and `result` added.
    (
        "D rule-tests 133ef666",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, items: [1], user: { name: \"a\" }, flag: true });\nexport const App = () => <button data-probe onClick={() => { state.count++; delete state.flag; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "D rule-tests d1463089",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, items: [1], user: { name: \"a\" }, flag: true });\nexport const App = () => <button data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X child proxy nested into another store",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nconst [outer, setOuter] = createStore({ x: null });\nlet btn;\nexport const go = () => { setOuter((d) => { d.x = state.sub; }); setOuter((d) => { d.x.v; btn.click(); }); };\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X child proxy returned into another store",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nconst [outer, setOuter] = createStore({ x: null });\nlet btn;\nexport const go = () => { setOuter(() => ({ x: state.sub })); setOuter((d) => { d.x.v; btn.click(); }); };\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X aliased createStore, foreign seed",
        "import { createStore as cs } from \"solid-js\";\nimport { user } from \"./helper.js\";\nconst [state, setState] = cs({ count: 0, user });\nexport const go = () => setState((s) => { s.user.name; });\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X namespace createStore, foreign seed",
        "import * as S from \"solid-js\";\nimport { user } from \"./helper.js\";\nconst [state, setState] = S.createStore({ count: 0, user });\nexport const go = () => setState((s) => { s.user.name; });\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X aliased projection reads a foreign getter",
        "import { createStore, createProjection as cp } from \"solid-js\";\nimport { user } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const go = () => { const p = cp((d) => { d.o.name; }, { o: user }); return p.o; };\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X reassigned function declaration called in a setter",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0 });\nlet btn;\nfunction helper() {}\nhelper = () => { btn.click(); };\nexport const go = () => setState((s) => { helper(); });\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X listener via alias called inside nested store setter",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nconst [outer, setOuter] = createStore({ x: null });\nconst h = () => { state.count = 1; };\nconst g = [h];\nexport const go = () => { setOuter((d) => { d.x = state.sub; }); setOuter((d) => { d.x.v; g[0](); }); };\nexport const App = () => <button onClick={h} />;\nexport const result = () => +state.count;",
    ),
    (
        "X draft leaked by a callback's assignment, nested into another store",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nconst [outer, setOuter] = createStore({ x: null });\nlet btn;\nlet leak;\nexport const go = () => { setState((s) => { leak = s.sub; }); setOuter((d) => { d.x = leak; }); setOuter((d) => { d.x.v; btn.click(); }); };\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X draft leaked by a callback's throw, nested into another store",
        "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nconst [outer, setOuter] = createStore({ x: null });\nlet btn;\nexport const go = () => { let leak; try { setState((s) => { throw s.sub; }); } catch (error) { leak = error; } setOuter((d) => { d.x = leak; }); setOuter((d) => { d.x.v; btn.click(); }); };\nexport const App = () => <button ref={btn} onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "Y blur as another module's setter moves focus",
        "import { createStore } from \"solid-js\";\nimport { Sink } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nexport const App = () => <><input data-probe=\"focus\" onBlur={() => { state.count = 1; }} /><Sink s={state.sub} /></>;\nexport const result = () => +state.count;",
    ),
    (
        "Y click bubbling from a component child's setter",
        "import { createStore } from \"solid-js\";\nimport { Sink } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0, sub: { v: 0 } });\nexport const App = () => <div onClick={() => { state.count = 1; }}><Sink s={state.sub} /></div>;\nexport const result = () => +state.count;",
    ),
    (
        "Y blur as another module's projection getter moves focus",
        "import { createStore } from \"solid-js\";\nimport { Lens } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => <><input data-probe=\"focus\" onBlur={() => { state.count = 1; }} /><Lens /></>;\nexport const result = () => +state.count;",
    ),
    (
        "Y click bubbling from a component child's projection getter",
        "import { createStore } from \"solid-js\";\nimport { Lens } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => <div onClick={() => { state.count = 1; }}><Lens /></div>;\nexport const result = () => +state.count;",
    ),
    (
        "Y our code reaching the element, called back in another module's projection getter",
        "import { createStore } from \"solid-js\";\nimport { Lens } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const App = () => <><button onClick={() => { state.count = 1; }} /><Lens poke={() => document.querySelector(\"button\").click()} /></>;\nexport const result = () => +state.count;",
    ),
    (
        "X computed-member projection reads a foreign getter",
        "import { createStore } from \"solid-js\";\nimport * as S from \"solid-js\";\nimport { user } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nexport const go = () => { const p = S[\"createProjection\"]((d) => { d.o.name; }, { o: user }); return p.o; };\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "X destructured projection reads a foreign getter",
        "import { createStore } from \"solid-js\";\nimport * as S from \"solid-js\";\nimport { user } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nconst { createProjection: cp } = S;\nexport const go = () => { const p = cp((d) => { d.o.name; }, { o: user }); return p.o; };\nexport const App = () => <button onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
    (
        "Y one listener for focus and blur, another module's projection moves focus",
        "import { createStore } from \"solid-js\";\nimport { Lens } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nconst h = () => { state.count = 1; };\nexport const App = () => <><input data-probe=\"focus\" onFocus={h} onBlur={h} /><Lens /></>;\nexport const result = () => +state.count;",
    ),
    (
        "Y one listener on a sealed and an unsealed element",
        "import { createStore } from \"solid-js\";\nimport { Lens } from \"./helper.js\";\nconst [state, setState] = createStore({ count: 0 });\nconst h = () => { state.count = 1; };\nexport const App = () => <><button onClick={h} /><div onClick={h}><Lens /></div></>;\nexport const result = () => +state.count;",
    ),
    (
        "T listener in a dashed element",
        "export const App = () => <my-el data-probe onClick={() => { state.count = 1; }} />;\nexport const result = () => +state.count;",
    ),
];

/// The probes whose write a setter's open draft lets through (OD's twins): the write must land
/// and the rule stay silent.
const LANDED: &[&str] = &[
    "P-H3 click inside a setter",
    "P-H4 focus through a helper inside a setter",
    "P-H5 nested into another store",
    "P-H5b nested, the handler writes through the outer store's proxy",
    "P-H6c projection clicks, the handler writes the projection",
    "P-H6e projection reads a getter that clicks",
    "P-H10b direct call inside a setter",
    "T accessor read in a setter clicks",
    "T stored props read in a setter clicks",
    "T props member read in a setter clicks",
    "T stored object's push clicks",
    "T setter called through an alias",
    "T setter given a let",
    "T another module's value read in a setter clicks",
    "T another module's value in the seed, read in a setter",
    "T another module's value converted in a setter",
    "X child proxy nested into another store",
    "X child proxy returned into another store",
    "X aliased createStore, foreign seed",
    "X namespace createStore, foreign seed",
    "X aliased projection reads a foreign getter",
    "X reassigned function declaration called in a setter",
    "X listener via alias called inside nested store setter",
    "X draft leaked by a callback's assignment, nested into another store",
    "X draft leaked by a callback's throw, nested into another store",
    "Y blur as another module's setter moves focus",
    "Y click bubbling from a component child's setter",
    "Y blur as another module's projection getter moves focus",
    "Y click bubbling from a component child's projection getter",
    "Y our code reaching the element, called back in another module's projection getter",
    "X computed-member projection reads a foreign getter",
    "X destructured projection reads a foreign getter",
    "Y one listener for focus and blur, another module's projection moves focus",
    "Y one listener on a sealed and an unsealed element",
];

/// The probes the rule reports.
const REPORTED: &[&str] = &[
    "P-H1 onClick",
    "P-H2 onInput",
    "P-H2 onScroll",
    "P-H2 onFocus",
    "P-H7 onInput currentTarget.value",
    "P-H11 setter given a closed const",
    "G handler by const",
    "G handler by function declaration",
    "G local component",
    "G module-level element inserted",
    "D rule-tests 133ef666",
    "D rule-tests d1463089",
];

/// The exports an importer calls once the module loaded (ruling E): `go` where the module
/// exports one.
fn calls(body: &str) -> Vec<&'static str> {
    if body.contains("export const go") {
        vec!["go"]
    } else {
        Vec::new()
    }
}

/// A probe's whole module: [`HEAD`] first, unless the body creates its own store.
fn source(body: &str) -> String {
    if body.starts_with("import { createStore }") || body.contains("const [state, setState] =") {
        body.to_owned()
    } else {
        format!("{HEAD}{body}")
    }
}

/// The rule's report texts on `source`, as unchecked JavaScript in `build`.
fn reported_in(source: &str, build: Build) -> Vec<String> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let render = RenderConfig {
        build: Ok(build),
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

fn reported(source: &str) -> Vec<String> {
    reported_in(source, Build::Client)
}

#[derive(Debug)]
struct Ran {
    value: Option<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
}

/// Runs every probe in one build (`runner/store_writes.cjs`). A probe importing
/// `./helper.js` gets a stub module: `helper` and `Child` that do nothing, `user` an object whose
/// getter and `valueOf` click the page's first button.
fn run(dev: bool) -> Vec<Ran> {
    let backend = Backend::parse(if dev { "ours+dev=true" } else { "ours" }).unwrap();
    let input: Vec<serde_json::Value> = PROBES
        .iter()
        .map(|(name, body)| {
            let stubbed = body.replace(
                "import { helper } from \"./helper.js\";",
                "const helper = () => {};",
            );
            let stubbed = stubbed.replace(
                "import { Child } from \"./helper.js\";",
                "const Child = () => null;",
            );
            // Another module's component that nests the child proxy it is given into its own
            // store, then, inside that store's setter, focuses and clicks its own elements:
            // our element's `blur`, and a click bubbling up to our element.
            let stubbed = stubbed.replace(
                "import { Sink } from \"./helper.js\";",
                "import { createStore as sinkStore } from \"solid-js\";\nconst Sink = (props) => { const [, setO] = sinkStore({ x: null }); let other; let inner; return <><b data-probe onClick={() => { setO((d) => { d.x = props.s; }); setO((d) => { d.x.v; other.focus(); inner.click(); }); }} /><input ref={other} /><i ref={inner} /></>; };",
            );
            // Another module's component, given no proxy, whose projection's draft read runs a
            // getter (under Solid's global `writeOverride`) that calls its `poke` prop, then
            // focuses and clicks its own elements.
            let stubbed = stubbed.replace(
                "import { Lens } from \"./helper.js\";",
                "import { createProjection as lensProjection } from \"solid-js\";\nconst Lens = (props) => { let other; let inner; return <><b data-probe onClick={() => { const p = lensProjection((d) => { d.o = { get g() { if (props.poke) props.poke(); other.focus(); inner.click(); return 1; } }; d.o.g; }, { o: null }); p.o; }} /><input ref={other} /><i ref={inner} /></>; };",
            );
            // Another module's object, whose getter and conversion click the first button.
            let stubbed = stubbed.replace(
                "import { user } from \"./helper.js\";",
                "const user = { get name() { document.querySelector(\"button\").click(); return \"a\"; }, valueOf() { document.querySelector(\"button\").click(); return 1; } };",
            );
            let compiled = backend
                .compile(name, "probe.jsx", &source(&stubbed), Mode::Dom)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            serde_json::json!({ "key": name, "probe": compiled, "dev": dev, "calls": calls(body) })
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
    } else if !zero(production) && !zero(development) {
        "landed"
    } else {
        "split"
    }
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn handler_reports_are_writes_the_runtime_ignored() {
    let production = run(false);
    let development = run(true);
    let mut failures = Vec::new();
    for (((name, body), production), development) in
        PROBES.iter().zip(&production).zip(&development)
    {
        let reports = reported(&source(body));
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
                || development.warnings.is_empty()
                || !production.errors.is_empty()
                || !development.errors.is_empty())
        {
            failures.push(format!(
                "{name}: reports {reports:?}, and the write {verdict}"
            ));
        }
        if LANDED.contains(name) && (verdict != "landed" || !reports.is_empty()) {
            failures.push(format!(
                "{name}: reports {reports:?}, and the write {verdict} (landed expected)"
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

/// P-H12: the server build reports nothing (the store is a plain object there).
#[test]
fn server_build_reports_nothing() {
    for (name, body) in PROBES {
        let reports = reported_in(&source(body), Build::Server);
        assert!(reports.is_empty(), "{name}: {reports:?}");
    }
}
