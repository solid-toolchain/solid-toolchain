//! Dead code (research D0–D4, ruling M: `CheckCx::dead`) against Solid 2.0.4.
//!
//! Each shape the fact proves never runs, beside a twin one token apart that runs. Wherever the
//! fact says dead in a build, the marker must run in none of that build's runs; a twin the fact
//! does not claim must run in every run of both builds (so each probe can tell). A marker `S(key)`
//! is `(__s_<key> = 1)`, an assignment to a `let` the module declares first.
//!
//! The probe is compiled by this compiler; after it, outside the source the facts read, the
//! harness renders the `App` it exports and logs each marker that ran once one more task has run.
//! `runner/modes.cjs` runs it, under the `production` and the `development` condition, as:
//!
//! - `client`: DOM, `render` into the body;
//! - `hydrate`: DOM hydratable, a fresh `render` (client navigation);
//! - `rehydrate`: DOM hydratable, `hydrate` over the markup `ssr` rendered;
//! - `server`: SSR, `renderToString`;
//! - `ssr`: SSR hydratable, `renderToString`.
//!
//! The facts judge the client build by the first three, the server build by the last two.
//!
//! A probe named `throws:` throws by design (a component tag, or the module at load): its run's
//! error is expected, and its twins need not run in `rehydrate`, which hydrates the markup its
//! server build never rendered. A probe named `unclaimed:` is a shape the fact does not claim
//! although this harness's unminified bundle never runs it (a TDZ read, which Vite's default
//! build deletes; a site's spread, which may hold any key; a hole, `reduce` with no initial
//! value; a slot read under a condition): only the fact's answer is checked.
//!
//! A probe named `static:` is compiled with `staticMarker: "static"`. One whose name holds
//! `vite:` is judged under a host that attests Vite (`RenderConfig::vite_env`): a module that
//! throws at load has its exports dead only there (D2: Vite's loaders rethrow a module that
//! threw, which webpack under its defaults does not).
//!
//! `dead_cycle_runs_an_export` runs D2's module-load premise against Node's own ES modules: a
//! module whose body throws, with and without an import cycle (no JSX, loaded as written).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, Known, OutputMode, RenderConfig};

const HEADER: &str = "import { createSignal, Show, For, Switch, Match } from \"solid-js\";\nimport * as solid from \"solid-js\";\n";

/// After a client build: render `App` into the body (`@RENDER@`: `render`, or `hydrate` into
/// `#root`), flush, log the markers (`@MARKS@`) once one more task has run.
const CLIENT_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { render as __render, hydrate as __hydrate } from \"@solidjs/web\";\ntry { @RENDER@; __fl(); } catch (__e) { m(\"error:\" + (__e && __e.message)); } finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// After a server build: render `App` to a string (`html:` and the markup, which `rehydrate`
/// hydrates), log the markers once one more task has run.
const SERVER_FOOTER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { m(\"html:\" + __rts(() => __cc(App, {}))); } catch (__e) { m(\"error:\" + (__e && __e.message)); } finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// (name, body after [`HEADER`] with `S(key)` markers, each key's `key client server`: `D` the
/// fact proves it dead in that build, `-` it does not).
type Probe = (&'static str, &'static str, &'static [&'static str]);

const PROBES: &[Probe] = &[
    // `<Show>` with a literal falsy `when`: its children never render.
    (
        "show false",
        "export function App() { return <div><Show when={false}><i>{S(a)}</i></Show></div>; }",
        &["a D D"],
    ),
    (
        "show null",
        "export function App() { return <div><Show when={null}><i>{S(a)}</i></Show></div>; }",
        &["a D D"],
    ),
    (
        "show 0",
        "export function App() { return <div><Show when={0}><i>{S(a)}</i></Show></div>; }",
        &["a D D"],
    ),
    (
        "show empty string",
        "export function App() { return <div><Show when=\"\"><i>{S(a)}</i></Show></div>; }",
        &["a D D"],
    ),
    (
        "show undefined",
        "export function App() { return <div><Show when={undefined}><i>{S(a)}</i></Show></div>; }",
        &["a D D"],
    ),
    (
        "show void 0",
        "export function App() { return <div><Show when={void 0}><i>{S(a)}</i></Show></div>; }",
        &["a D D"],
    ),
    (
        "twin show true",
        "export function App() { return <div><Show when={true}><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show 1",
        "export function App() { return <div><Show when={1}><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show \"0\"",
        "export function App() { return <div><Show when=\"0\"><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show undefined declared",
        "export function App() { const undefined = 1; return <div><Show when={undefined}><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show data",
        "export function App() { const [on] = createSignal(true); return <div><Show when={on()}><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show spread",
        "export function App() { return <div><Show when={false} {...{ when: true }}><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    // As the component's own value (not inside a native element) and nested in a component.
    (
        "show false returned",
        "export function App() { return <Show when={false}><i>{S(a)}</i></Show>; }",
        &["a D D"],
    ),
    (
        "twin show true returned",
        "export function App() { return <Show when={true}><i>{S(a)}</i></Show>; }",
        &["a - -"],
    ),
    // Function children, keyed and not.
    (
        "show false callback",
        "export function App() { return <div><Show when={false}>{(v) => <i>{S(a)}</i>}</Show></div>; }",
        &["a D D"],
    ),
    (
        "show 0 keyed callback",
        "export function App() { return <div><Show when={0} keyed>{(v) => <i>{S(a)}</i>}</Show></div>; }",
        &["a D D"],
    ),
    (
        "twin show 1 keyed callback",
        "export function App() { return <div><Show when={1} keyed>{(v) => <i>{S(a)}</i>}</Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show \"\" keyed callback, a string",
        "export function App() { return <div><Show when=\" \" keyed>{(v) => <i>{S(a)}</i>}</Show></div>; }",
        &["a - -"],
    ),
    // The fallback renders when `when` is falsy, never when it is truthy.
    (
        "show false fallback",
        "export function App() { return <div><Show when={false} fallback={<b>{S(f)}</b>}><i>{S(a)}</i></Show></div>; }",
        &["f - -", "a D D"],
    ),
    (
        "show true fallback",
        "export function App() { return <div><Show when={true} fallback={<b>{S(f)}</b>}><i>{S(a)}</i></Show></div>; }",
        &["f D D", "a - -"],
    ),
    (
        "show bare when fallback",
        "export function App() { return <div><Show when fallback={<b>{S(f)}</b>}><i>{S(a)}</i></Show></div>; }",
        &["f D D", "a - -"],
    ),
    // A `children` attribute; a namespace member; a local `Show`.
    (
        "show false children attribute",
        "export function App() { return <div><Show when={false} children={<i>{S(a)}</i>} /></div>; }",
        &["a D D"],
    ),
    (
        "twin show true children attribute",
        "export function App() { return <div><Show when={true} children={<i>{S(a)}</i>} /></div>; }",
        &["a - -"],
    ),
    (
        "show namespace",
        "export function App() { return <div><solid.Show when={false}><i>{S(a)}</i></solid.Show></div>; }",
        &["a D D"],
    ),
    (
        "twin show local",
        "export function App() { const Show = (p) => p.children; return <div><Show when={false}><i>{S(a)}</i></Show></div>; }",
        &["a - -"],
    ),
    // What only the dead children run.
    (
        "show false: a helper and a component only it runs",
        "function helper() { S(h); return 1; }\nconst Row = () => { S(r); return <i />; };\nexport function App() { return <div><Show when={false}><b>{helper()}</b><Row /></Show></div>; }",
        &["h D D", "r D D"],
    ),
    (
        "twin show true: the helper and the component",
        "function helper() { S(h); return 1; }\nconst Row = () => { S(r); return <i />; };\nexport function App() { return <div><Show when={true}><b>{helper()}</b><Row /></Show></div>; }",
        &["h - -", "r - -"],
    ),
    // Only what the transform puts behind a getter (review B1): a value passed as it is runs
    // where the element is created, whatever `when` holds; a function literal so passed is
    // created and never called.
    (
        "twin show false, an assignment child",
        "export function App() { return <div><Show when={false}>{S(a)}</Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show false, an assignment children attribute",
        "export function App() { return <div><Show when={false} children={S(a)} /></div>; }",
        &["a - -"],
    ),
    (
        "twin show true, an assignment fallback",
        "export function App() { return <div><Show when fallback={S(f)}><i /></Show></div>; }",
        &["f - -"],
    ),
    (
        "twin match false, an assignment child",
        "export function App() { return <div><Switch><Match when={false}>{S(m)}</Match></Switch></div>; }",
        &["m - -"],
    ),
    (
        "twin show 0 keyed, a parenthesized assignment child",
        "let n;\nexport function App() { return <div><Show when={0} keyed>{(n = S(k))}</Show></div>; }",
        &["k - -"],
    ),
    (
        "twin show false, new",
        "class F { constructor() { S(a); } }\nexport function App() { return <div><Show when={false}>{new F()}</Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show false, a sequence holding a callback",
        "export function App() { return <div><Show when={false}>{(S(h), (v) => <i />)}</Show></div>; }",
        &["h - -"],
    ),
    (
        "show false, a call child (dynamic)",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{f(S(a))}</Show></div>; }",
        &["a D D"],
    ),
    (
        "show false, an assignment beside an element (an array getter)",
        "export function App() { return <div><Show when={false}>{S(a)}<i /></Show></div>; }",
        &["a D D"],
    ),
    (
        "show false, a callback's parameters and body",
        "export function App() { return <div><Show when={false}>{(v = S(p)) => <i>{S(a)}</i>}</Show></div>; }",
        &["p D D", "a D D"],
    ),
    (
        "show true, a callback fallback",
        "export function App() { return <div><Show when fallback={(v = S(p)) => <i />}><i /></Show></div>; }",
        &["p D D"],
    ),
    (
        "show true, a dynamic fallback",
        "const f = (v) => v;\nexport function App() { return <div><Show when fallback={f(S(f))}><i /></Show></div>; }",
        &["f D D"],
    ),
    (
        "twin show false, a static-marked call",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/*@static*/ f(S(a))}</Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show false, a spaced static marker",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/* @static */ f(S(a))}</Show></div>; }",
        &["a - -"],
    ),
    (
        "twin show false, a static marker then a note",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/*@static*/ /* note */ f(S(a))}</Show></div>; }",
        &["a - -"],
    ),
    // The marker attested (M13): only it passes a value as it is. A compiler on
    // `staticMarker: "static"` passes the call as it is, which then runs; under the default
    // marker a note is no marker, and the call stays behind its getter.
    (
        "static: twin show false, a comment the compiler reads as its marker",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/* static */ f(S(a))}</Show></div>; }",
        &["a - -"],
    ),
    (
        "static: show false, the default marker under another",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/*@static*/ f(S(a))}</Show></div>; }",
        &["a D D"],
    ),
    (
        "show false, a note under the attested default marker",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/* note */ f(S(a))}</Show></div>; }",
        &["a D D"],
    ),
    (
        "show false, a line comment under the attested default marker",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{// static\n f(S(a))}</Show></div>; }",
        &["a D D"],
    ),
    (
        "show false, @once under the attested default marker",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/*@once*/ f(S(a))}</Show></div>; }",
        &["a D D"],
    ),
    // Unattested, any comment may be the compiler's marker, a free string.
    (
        "unattested: unclaimed: show false, a note under an unattested marker",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{/* note */ f(S(a))}</Show></div>; }",
        &["a - -"],
    ),
    (
        "show false, a comment inside the call",
        "const f = (v) => v;\nexport function App() { return <div><Show when={false}>{f(/* static */ S(a))}</Show></div>; }",
        &["a D D"],
    ),
    // `<Match>` written directly among a `<Switch>`'s children.
    (
        "match false",
        "export function App() { return <div><Switch><Match when={false}><i>{S(a)}</i></Match><Match when={true}><b>{S(b)}</b></Match></Switch></div>; }",
        &["a D D", "b - -"],
    ),
    (
        "match null keyed callback",
        "export function App() { return <div><Switch fallback={<p>{S(f)}</p>}><Match when={null} keyed>{(v) => <i>{S(a)}</i>}</Match></Switch></div>; }",
        &["f - -", "a D D"],
    ),
    (
        "twin match true",
        "export function App() { return <div><Switch><Match when={true}><i>{S(a)}</i></Match></Switch></div>; }",
        &["a - -"],
    ),
    (
        "twin match outside switch",
        "const held = <Match when={false}><i>{S(a)}</i></Match>;\nexport function App() { return <div>{held.children}</div>; }",
        &["a - -"],
    ),
    // `<For each={[]}>`: its function child is never called.
    (
        "for empty",
        "export function App() { return <ul><For each={[]}>{(row) => <li>{S(a)}</li>}</For></ul>; }",
        &["a D D"],
    ),
    (
        "for empty unkeyed",
        "export function App() { return <ul><For each={[]} keyed={false}>{(row, i) => <li>{S(a)}</li>}</For></ul>; }",
        &["a D D"],
    ),
    (
        "twin for one item unkeyed",
        "export function App() { return <ul><For each={[1]} keyed={false}>{(row, i) => <li>{S(a)}</li>}</For></ul>; }",
        &["a - -"],
    ),
    (
        "for empty function expression",
        "export function App() { return <ul><For each={[]}>{function (row) { return <li>{S(a)}</li>; }}</For></ul>; }",
        &["a D D"],
    ),
    (
        "for empty children attribute",
        "export function App() { return <ul><For each={[]} children={(row) => <li>{S(a)}</li>} /></ul>; }",
        &["a D D"],
    ),
    (
        "for empty parameter default",
        "export function App() { return <ul><For each={[]}>{(row = S(p)) => <li />}</For></ul>; }",
        &["p D D"],
    ),
    (
        "twin for one item",
        "export function App() { return <ul><For each={[1]}>{(row) => <li>{S(a)}</li>}</For></ul>; }",
        &["a - -"],
    ),
    (
        "twin for a hole",
        "export function App() { return <ul><For each={[,]}>{(row) => <li>{S(a)}</li>}</For></ul>; }",
        &["a - -"],
    ),
    (
        "twin for element child (created)",
        "export function App() { return <ul><For each={[]}><li>{S(a)}</li></For></ul>; }",
        &["a - -"],
    ),
    (
        "twin for spread",
        "export function App() { return <ul><For each={[]} {...{ each: [1] }}>{(row) => <li>{S(a)}</li>}</For></ul>; }",
        &["a - -"],
    ),
    (
        "for empty fallback, and a helper only its callback calls",
        "const helper = () => { S(h); return 1; };\nexport function App() { return <ul><For each={[]} fallback={<b>{S(f)}</b>}>{(row) => <li>{helper()}</li>}</For></ul>; }",
        &["h D D", "f - -"],
    ),
    (
        "twin for one item: the helper",
        "const helper = () => { S(h); return 1; };\nexport function App() { return <ul><For each={[1]}>{(row) => <li>{helper()}</li>}</For></ul>; }",
        &["h - -"],
    ),
    // D0: `Called` in a module with no other `Never`.
    (
        "uncalled arrow",
        "const never = () => { S(a); };\nexport function App() { return <p />; }",
        &["a D D"],
    ),
    (
        "twin called arrow",
        "const never = () => { S(a); };\nexport function App() { never(); return <p />; }",
        &["a - -"],
    ),
    (
        "never-rendered local component",
        "const Row = () => { S(a); return <i />; };\nexport function App() { return <p />; }",
        &["a D D"],
    ),
    (
        "twin rendered local component",
        "const Row = () => { S(a); return <i />; };\nexport function App() { return <p><Row /></p>; }",
        &["a - -"],
    ),
    // D2: a certain throw ends the path (the helper runs under a `try`, so the render goes on).
    (
        "null.x before",
        "function f() { null.x; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "twin null?.x before",
        "function f() { null?.x; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "undefined.x before",
        "function f() { undefined.x; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "void null.x before",
        "function f() { void null.x; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "typeof null.x before",
        "function f() { typeof null.x; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "delete null.x before",
        "function f() { delete null.x; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "twin a namespace's export read first",
        "namespace N { x; S(a); export const x = 1; }\nexport function App() { return <p />; }",
        &["a - -"],
    ),
    (
        "twin typeof undeclared before",
        "function f() { typeof undeclared; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "null.x in an argument before a callback",
        "function f() { [null.x].forEach(() => S(a)); S(b); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D", "b D D"],
    ),
    (
        "twin a throw in a callback",
        "function f() { const g = () => { throw new Error(\"cb\"); }; S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "twin null.x in a for-in target",
        "function f() { for (null.x.y in {}) {} S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "twin null.x in a class field",
        "function f() { class K { x = null.x; } S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "twin null.x in a destructuring target",
        "function f() { [null.x.y] = [S(a)]; }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    // Not a step (Vite's default build deletes a TDZ read): the fact claims nothing.
    (
        "unclaimed: TDZ read",
        "function f() { x; S(a); let x = 1; }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "unclaimed: TDZ typeof in a block",
        "function f() { { typeof x; S(a); const x = 1; } }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "twin TDZ in a function called later",
        "function f() { const g = () => x; let x = 1; g(); S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "throwing local helper",
        "const boom = () => { throw new Error(\"boom\"); };\nfunction f() { boom(); S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "throwing helper declared after",
        "function f() { boom(); S(a); }\nexport function App() { try { f(); } catch {} return <p />; }\nfunction boom() { null.x; }",
        &["a D D"],
    ),
    (
        "twin helper that returns first",
        "const boom = () => { return; throw new Error(\"boom\"); };\nfunction f() { boom(); S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "twin async helper",
        "const boom = async () => { throw new Error(\"boom\"); };\nfunction f() { boom().catch(() => {}); S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    (
        "a site after the throw",
        "const g = () => { S(a); };\nfunction f() { null.x; g(); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D"],
    ),
    (
        "throwing IIFE in try",
        "function f() { try { (() => { throw new Error(\"boom\"); })(); S(a); } catch {} S(b); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a D D", "b - -"],
    ),
    (
        "twin throwing IIFE caught",
        "function f() { try { (() => { throw new Error(\"boom\"); })(); } catch {} S(a); }\nexport function App() { try { f(); } catch {} return <p />; }",
        &["a - -"],
    ),
    // A component tag that certainly throws: the render throws (`throws:`), and no later sibling
    // is built. Defined in `App`: solid-refresh may register a top-level one.
    (
        "throws: tag before a sibling",
        "export function App() { const Boom = () => { throw new Error(\"boom\"); };\n  const C = () => { S(a); return <i />; };\n  return <div><Boom /><C /></div>; }",
        &["a D D"],
    ),
    (
        "throws: twin tag after a sibling",
        "export function App() { const Boom = () => { throw new Error(\"boom\"); };\n  const C = () => { S(a); return <i />; };\n  return <div><C /><Boom /></div>; }",
        &["a - -"],
    ),
    (
        "throws: tag in a component's children",
        "export function App() { const Boom = () => { throw new Error(\"boom\"); };\n  const C = () => { S(a); return <i />; };\n  return <Show when={true}><Boom />x<C /></Show>; }",
        &["a D D"],
    ),
    (
        "throws: twin tag in a component's children, after",
        "export function App() { const Boom = () => { throw new Error(\"boom\"); };\n  const C = () => { S(a); return <i />; };\n  return <Show when={true}><C />x<Boom /></Show>; }",
        &["a - -"],
    ),
    (
        "throws: tag in a fragment",
        "export function App() { const Boom = () => { throw new Error(\"boom\"); };\n  const C = () => { S(a); return <i />; };\n  return <><Boom /><C /></>; }",
        &["a D D"],
    ),
    (
        "throws: tag as a statement",
        "export function App() { const Boom = () => { throw new Error(\"boom\"); };\n  const b = <Boom />; S(a); return b; }",
        &["a D D"],
    ),
    // The module throws at load, in no import cycle (it imports only Solid's packages):
    // nothing imports it, its exports never run (cycles: `dead_cycle_runs_an_export`).
    (
        "throws: vite: module throws at load",
        "export function App() { S(a); return <p />; }\nnull.x;",
        &["a D D"],
    ),
    (
        "twin module that loads",
        "export function App() { S(a); return <p />; }\nnull?.x;",
        &["a - -"],
    ),
    (
        "throws: vite: module throws at load on the server",
        "import { isServer } from \"@solidjs/web\";\nexport function App() { S(a); return <p />; }\nif (isServer) throw new Error(\"client only\");",
        &["a - D"],
    ),
    // D3: a local component that never reads a prop: what the render site puts behind its
    // getter never runs; what it passes as it is runs where the element is built.
    (
        "wrapper drops children",
        "const W = (props) => <div />;\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a D D"],
    ),
    (
        "twin wrapper reads children",
        "const W = (props) => <div>{props.children}</div>;\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "unread prop",
        "const W = (props) => <div>{props.x}</div>;\nexport function App() { return <div><W k={<i>{S(a)}</i>} x={1} /></div>; }",
        &["a D D"],
    ),
    (
        "twin read prop",
        "const W = (props) => <div>{props.k}</div>;\nexport function App() { return <div><W k={<i>{S(a)}</i>} x={1} /></div>; }",
        &["a - -"],
    ),
    (
        "twin a static child, passed as it is",
        "const W = (props) => <div />;\nexport function App() { return <div><W>{S(a)}</W></div>; }",
        &["a - -"],
    ),
    (
        "twin a static prop, passed as it is",
        "const W = (props) => <div />;\nexport function App() { return <div><W k={S(a)} /></div>; }",
        &["a - -"],
    ),
    (
        "two children, one static: one getter",
        "const W = (props) => <div />;\nexport function App() { return <div><W>{S(a)}<i /></W></div>; }",
        &["a D D"],
    ),
    (
        "twin two children, read",
        "const W = (props) => <div>{props.children}</div>;\nexport function App() { return <div><W>{S(a)}<i /></W></div>; }",
        &["a - -"],
    ),
    (
        "a function child never called",
        "const W = (props) => <div />;\nexport function App() { return <div><W>{() => S(a)}</W></div>; }",
        &["a D D"],
    ),
    (
        "twin a function child called",
        "const W = (props) => <div>{props.children()}</div>;\nexport function App() { return <div><W>{() => S(a)}</W></div>; }",
        &["a - -"],
    ),
    (
        "a dynamic call child",
        "const g = (x) => x;\nconst W = (props) => <div />;\nexport function App() { return <div><W>{g(S(a))}</W></div>; }",
        &["a D D"],
    ),
    (
        "twin a call child marked static",
        "const g = (x) => x;\nconst W = (props) => <div />;\nexport function App() { return <div><W>{/*@static*/ g(S(a))}</W></div>; }",
        &["a - -"],
    ),
    (
        "a children attribute",
        "const W = (props) => <div />;\nexport function App() { return <div><W children={<i>{S(a)}</i>} /></div>; }",
        &["a D D"],
    ),
    (
        "no parameter",
        "function W() { return <div />; }\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a D D"],
    ),
    (
        "twin no parameter, reading arguments",
        "function W() { return <div>{arguments[0].children}</div>; }\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "a pattern",
        "const W = ({ x }) => <div>{x}</div>;\nexport function App() { return <div><W x={1}><i>{S(a)}</i></W></div>; }",
        &["a D D"],
    ),
    (
        "twin a pattern naming children",
        "const W = ({ children }) => <div>{children}</div>;\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "twin a pattern with a rest",
        "const W = ({ x, ...rest }) => <div>{rest.children}</div>;\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "twin read in an effect",
        "const W = (props) => { solid.createRenderEffect(() => props.children, () => {}); return <div />; };\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "twin children() helper",
        "const W = (props) => { const c = solid.children(() => props.children); return <div>{c()}</div>; };\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "twin props spread",
        "const W = (props) => <div {...props} />;\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "twin props merged",
        "const W = (props) => { const p = solid.merge({ x: 1 }, props); return <div>{p.children}</div>; };\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "twin a method called on props",
        "const W = (props) => <div>{props.render()}</div>;\nexport function App() { return <div><W render={function () { return this.children; }}><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "unclaimed: a spread at the site (not read: it may hold any key)",
        "const W = (props) => <div>{props.x}</div>;\nexport function App() { return <div><W {...{ x: 1 }}><i>{S(a)}</i></W></div>; }",
        &["a - -"],
    ),
    (
        "rendered at two sites, none reads",
        "const W = (props) => <div />;\nexport function App() { return <div><W><i>{S(a)}</i></W><W><b>{S(b)}</b></W></div>; }",
        &["a D D", "b D D"],
    ),
    (
        "twin rendered at two sites, it reads",
        "const W = (props) => <div>{props.children}</div>;\nexport function App() { return <div><W><i>{S(a)}</i></W><W><b>{S(b)}</b></W></div>; }",
        &["a - -", "b - -"],
    ),
    (
        "unclaimed: two sites, one reads where it renders",
        "const W = (props) => <div>{props.on ? props.children : null}</div>;\nexport function App() { return <div><W on={true}><i>{S(a)}</i></W><W on={false}><b>{S(b)}</b></W></div>; }",
        &["a - -", "b - -"],
    ),
    (
        "escaping: each site has its own props",
        "export const W = (props) => <div />;\nexport function App() { return <div><W><i>{S(a)}</i></W></div>; }",
        &["a D D"],
    ),
    (
        "defined in a component",
        "export function App() { const W = (props) => <div />; return <div><W><i>{S(a)}</i></W></div>; }",
        &["a D D"],
    ),
    (
        "a helper only the dead getter runs",
        "function g() { S(h); return 1; }\nconst W = (props) => <div />;\nexport function App() { return <div><W><b>{g()}</b></W></div>; }",
        &["h D D"],
    ),
    // D4: an empty array literal's method never calls its function argument.
    (
        "[].forEach",
        "function f() { [].forEach(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].map",
        "function f() { [].map(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].filter",
        "function f() { [].filter(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].some",
        "function f() { [].some(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].every",
        "function f() { [].every(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].find",
        "function f() { [].find(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].findIndex",
        "function f() { [].findIndex(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].findLast",
        "function f() { [].findLast(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].findLastIndex",
        "function f() { [].findLastIndex(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].flatMap",
        "function f() { [].flatMap(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].sort",
        "function f() { [].sort(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].toSorted",
        "function f() { [].toSorted(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].reduce",
        "function f() { [].reduce(() => S(a), 0); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "[].reduceRight",
        "function f() { [].reduceRight(() => S(a), 0); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "unclaimed: [].reduce without an initial value throws",
        "function f() { try { [].reduce(() => S(a)); } catch {} }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin a non-empty array",
        "function f() { [1].forEach(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin [undefined].map",
        "function f() { [undefined].map(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "unclaimed: a holey array",
        "function f() { [,].forEach(() => S(a)); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin Array.prototype written",
        "function f() { const saved = Array.prototype.findLast;\n  Array.prototype.findLast = function (g) { g(); };\n  try { [].findLast(() => S(a)); } finally { Array.prototype.findLast = saved; } }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "the callback's own argument runs",
        "function f() { [].forEach(() => S(a), S(b)); }\nexport function App() { f(); return <p />; }",
        &["a D D", "b - -"],
    ),
    (
        "a helper only the callback calls",
        "function g() { S(a); }\nfunction f() { [].forEach(() => g()); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "M10 S8: let overwritten before the call",
        "function f() { let g = () => { S(a); }; g = () => {}; g(); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "twin let not overwritten",
        "function f() { let g = () => { S(a); }; g(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin let called before the overwrite",
        "function f() { let g = () => { S(a); }; g(); g = () => {}; }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin let read by a hoisted declaration",
        "function f() { let g = () => { S(a); }; g = h(); function h() { return g; } g(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin let read by the overwrite",
        "function f() { let g = () => { S(a); }; g = [g][0]; g(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "let overwritten in a loop's body",
        "function f() { for (const x of [1, 2]) { let g = () => { S(a); }; g = () => {}; g(); } }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "unclaimed: a named function expression saving itself",
        "let save;\nfunction f() { let g = function h() { save = h; S(a); }; g = () => {}; g(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin a named function expression saving itself, called",
        "let save;\nfunction f() { let g = function h() { save = h; S(a); }; g(); g = () => {}; save(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "M10 S9: own forEach replaced",
        "function f() { const xs = [0]; xs.forEach = () => {}; xs.forEach(() => { S(a); }); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "twin own forEach not replaced",
        "function f() { const xs = [0]; xs.forEach(() => { S(a); }); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin the replaced forEach deleted",
        "function f() { const xs = [0]; xs.forEach = () => {}; delete xs.forEach; xs.forEach(() => { S(a); }); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin the replacement calls its parameter",
        "function f() { const xs = [0]; xs.forEach = (cb) => cb(); xs.forEach(() => { S(a); }); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "own call replaced",
        "function f() { const g = () => { S(a); }; g.call = () => {}; g.call(null); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "twin own call not replaced",
        "function f() { const g = () => { S(a); }; g.call(null); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "an object's own method replaced",
        "function f() { const o = { m(cb) { S(a); cb(); } }; o.m = () => {}; o.m(() => { S(b); }); }\nexport function App() { f(); return <p />; }",
        &["a D D", "b D D"],
    ),
    (
        "twin an object's method not replaced",
        "function f() { const o = { m(cb) { S(a); cb(); } }; o.n = () => {}; o.m(() => { S(b); }); }\nexport function App() { f(); return <p />; }",
        &["a - -", "b - -"],
    ),
    (
        "M10 S3: generator, its result dropped",
        "function f() { function* g() { S(a); } g(); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "async generator, its result dropped",
        "function f() { async function* g() { S(a); } g(); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "twin generator spread",
        "function f() { function* g() { S(a); } [...g()]; }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin generator iterated",
        "function f() { function* g() { S(a); } for (const x of g()) {} }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin generator assigned and resumed",
        "function f() { function* g() { S(a); } const it = g(); it.next(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin generator passed",
        "function f() { function* g() { S(a); } Array.from(g()); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin generator delegated",
        "function f() { function* g() { S(a); } function* h() { yield* g(); } [...h()]; }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin async generator resumed",
        "function f() { async function* g() { S(a); } g().next(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "unclaimed: generator with a default, its result dropped",
        "function f() { function* g(x = 0) { S(a); } g(); }\nexport function App() { f(); return <p />; }",
        &["a - -"],
    ),
    (
        "twin a generator's default runs at the call",
        "function f() { function* g(x = S(b)) {} g(); }\nexport function App() { f(); return <p />; }",
        &["b - -"],
    ),
    (
        "async function called only on a dead path",
        "function f() { async function g() { S(a); } if (false) g(); }\nexport function App() { f(); return <p />; }",
        &["a D D"],
    ),
    (
        "twin async function called, its result dropped",
        "function f() { async function g() { S(a); await 0; S(b); } g(); }\nexport function App() { f(); return <p />; }",
        &["a - -", "b - -"],
    ),
];

/// The probe's source the facts read: [`HEADER`], the markers' flags, the body.
fn source(body: &str) -> (String, Vec<String>) {
    let mut body = body.to_owned();
    let mut keys: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(offset) = body[at..].find("S(") {
        let start = at + offset;
        let end = body[start..].find(')').unwrap() + start;
        let key = body[start + 2..end].to_owned();
        let marker = format!("(__s_{key} = 1)");
        body.replace_range(start..=end, &marker);
        at = start + marker.len();
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let flags: String = keys
        .iter()
        .map(|key| format!("let __s_{key} = 0;\n"))
        .collect();
    (format!("{HEADER}{flags}{body}"), keys)
}

/// The fact's answers at each marker of `source` (the assignment inside its parentheses), in
/// the order written: `key client server`.
/// `marker`: the static marker the probe compiles with, which the host attests and the
/// analysis reads (`None`: unattested, the analysis on its default).
fn answers(source: &str, vite: bool, marker: Option<&str>) -> Vec<String> {
    struct Ask;
    impl Check for Ask {
        fn rule(&self) -> &'static str {
            "test/dead-runtime"
        }
        fn description(&self) -> &'static str {
            "the dead-code fact at each marker"
        }
        // Runs where the marker is unattested too (`attested`'s gate).
        fn marker_blind(&self) -> bool {
            true
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let source = cx.source();
            let mut found = Vec::new();
            let mut at = 0;
            while let Some(offset) = source[at..].find("(__s_") {
                let start = at + offset;
                let end = source[start..].find(')').unwrap() + start + 1;
                if source[..start].ends_with("let ") {
                    at = end;
                    continue;
                }
                let key = &source[start + 5..source[start..].find(' ').unwrap() + start];
                let span = Span::new(start as u32 + 1, end as u32 - 1);
                let dead = |build| if cx.dead(span, build) { "D" } else { "-" };
                found.push(format!(
                    "{key} {} {}",
                    dead(Build::Client),
                    dead(Build::Server)
                ));
                at = end;
            }
            for message in found {
                cx.report(Span::new(0, 0), message, Vec::new());
            }
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        vite_env: if vite {
            Known::Known(true)
        } else {
            Known::Unknown
        },
        // A compile's own options: the marker and built-ins are attested (M4).
        static_marker: marker.map_or(Known::Unknown, |marker| Known::Known(marker.to_owned())),
        built_ins: Known::Known(AnalysisOptions::default().built_ins.to_vec()),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        static_marker: marker.unwrap_or(AnalysisOptions::default().static_marker),
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    static ASK: Ask = Ask;
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&ASK, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// The markers each run logged, per environment.
#[derive(Debug, Default)]
struct Ran {
    client: Vec<String>,
    hydrate: Vec<String>,
    rehydrate: Vec<String>,
    server: Vec<String>,
    ssr: Vec<String>,
    errors: Vec<String>,
}

fn run(probes: &[(String, String, Vec<String>)]) -> Vec<Ran> {
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (name, source, keys) in probes {
        let marks: String = keys
            .iter()
            .map(|key| format!("if (__s_{key}) m(\"s:{key}\"); "))
            .collect();
        let client = CLIENT_FOOTER.replace("@MARKS@", &marks);
        let fresh = client.replace("@RENDER@", "__render(() => __cc(App, {}), document.body)");
        let hydrate = client.replace(
            "@RENDER@",
            "__hydrate(() => __cc(App, {}), document.getElementById(\"root\"))",
        );
        let server = SERVER_FOOTER.replace("@MARKS@", &marks);
        for (env, side) in ENVIRONMENTS {
            // A probe named `static:` is compiled with `staticMarker: "static"`.
            let side = if name.starts_with("static:") {
                format!("{side}+staticMarker=static")
            } else {
                side.to_owned()
            };
            let backend = Backend::parse(&side).unwrap();
            let compile =
                |mode: Mode, footer: &str| match backend.compile(name, "probe.tsx", source, mode) {
                    Ok(code) => format!("{code}{footer}"),
                    Err(error) => panic!("{name}: compile: {error}"),
                };
            input.push(serde_json::json!({
                "key": name,
                "env": env,
                "client": compile(Mode::Dom, &fresh),
                "hydrate": compile(Mode::DomHydratable, &fresh),
                "server": compile(Mode::Ssr, &server),
                "ssr": compile(Mode::SsrHydratable, &server),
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
            server: strings(result, "server"),
            ssr: strings(result, "ssr"),
            errors: strings(result, "errors"),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_holds_at_runtime() {
    let prepared: Vec<(String, String, Vec<String>)> = PROBES
        .iter()
        .map(|(name, body, _)| {
            let (source, keys) = source(body);
            ((*name).to_owned(), source, keys)
        })
        .collect();
    let ran = run(&prepared);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut dead = 0;
    for (index, ((name, _, declared), (_, source, keys))) in
        PROBES.iter().zip(&prepared).enumerate()
    {
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        for run in runs {
            let marks = [
                &run.client,
                &run.hydrate,
                &run.rehydrate,
                &run.server,
                &run.ssr,
            ];
            let thrown = marks
                .iter()
                .flat_map(|marks| marks.iter())
                .find(|mark| mark.starts_with("error:"));
            // A probe named `throws:` throws by design (a component, the module at load).
            let throws = name.starts_with("throws:");
            if let Some(error) = thrown.filter(|_| !throws) {
                failures.push(format!("{name}: a run threw: {error}"));
            }
            if run.errors.iter().any(|error| {
                error.starts_with("bundle")
                    || error.contains("compile:")
                    || (error.contains("eval:") && !throws)
            }) {
                failures.push(format!("{name}: {:?}", run.errors));
            }
        }
        // A probe named `static:` compiles with `staticMarker: "static"`, attested; one named
        // `unattested:` with the default, not attested.
        let marker = if name.starts_with("static:") {
            Some("static")
        } else if name.contains("unattested:") {
            None
        } else {
            Some(AnalysisOptions::default().static_marker)
        };
        let found = answers(source, name.contains("vite:"), marker);
        if found != *declared {
            failures.push(format!(
                "{name}: the fact says {found:?}, declared {declared:?}"
            ));
        }
        let thrown_by_design = name.starts_with("throws:");
        let unclaimed = name.contains("unclaimed:");
        for (key, answer) in keys.iter().zip(&found) {
            let mark = format!("s:{key}");
            let hit = |marks: &[String]| marks.contains(&mark);
            let client_runs =
                |run: &Ran| [hit(&run.client), hit(&run.hydrate), hit(&run.rehydrate)];
            let server_runs = |run: &Ran| [hit(&run.server), hit(&run.ssr)];
            let client: Vec<bool> = runs.iter().flat_map(client_runs).collect();
            let server: Vec<bool> = runs.iter().flat_map(server_runs).collect();
            let fields: Vec<&str> = answer.split(' ').collect();
            for (build, fact, ran) in [
                ("client", fields[1], &client),
                ("server", fields[2], &server),
            ] {
                if fact == "D" {
                    dead += 1;
                    if ran.iter().any(|ran| *ran) {
                        failures.push(format!(
                            "{name} `{key}`: dead in the {build} build, which ran it: {ran:?} (production then development: client, hydrate, rehydrate / server, ssr)"
                        ));
                    }
                } else if !unclaimed
                    && !ran.iter().enumerate().all(|(index, ran)| {
                        // `rehydrate` hydrates the markup the server build rendered, which a
                        // `throws:` probe's server build never renders.
                        *ran || (thrown_by_design && build == "client" && index % 3 == 2)
                    })
                {
                    failures.push(format!(
                        "{name} `{key}`: a twin, not run in every {build} run: {ran:?}"
                    ));
                }
            }
            table.push(format!(
                "{name} `{key}` | fact client {} server {} | runtime client {:?} server {:?}",
                fields[1], fields[2], client, server,
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    assert!(dead >= 80, "{dead} dead answers");
}

/// A cycle's probe: the module the facts read (`a.mjs`), its partner (`b.mjs`), the module Node
/// loads first, and each `mark("key")` answer (`key client server`).
struct Cycle {
    name: &'static str,
    a: &'static str,
    b: &'static str,
    entry: &'static str,
    answers: &'static [&'static str],
    /// What the run logs: each `mark` called, then `a threw` once the entry's import fails.
    ran: &'static [&'static str],
    /// The answers where no bundler is attested (webpack hands a later import the exports of a
    /// module that threw): only what the throw keeps from being created is dead.
    unattested: &'static [&'static str],
}

const CYCLES: &[Cycle] = &[
    // Another module of the cycle evaluates before `a`'s body: a hoisted function is
    // initialized from the start, and runs before the throw.
    Cycle {
        name: "a hoisted export the cycle calls at load",
        a: "import { fromB } from \"./b.mjs\";\nexport function C() { mark(\"a\"); }\nexport default function () { mark(\"d\"); }\nnull.x;\nexport const seen = fromB;",
        b: "import D, { C } from \"./a.mjs\";\nC();\nD();\nexport const fromB = 1;",
        entry: "a.mjs",
        answers: &["a - -", "d - -"],
        ran: &["a", "d", "a threw"],
        unattested: &["a - -", "d - -"],
    },
    // A `const` is uninitialized there (TDZ): the call throws a `ReferenceError`.
    Cycle {
        name: "an export const arrow the cycle calls at load",
        a: "import \"./b.mjs\";\nexport const C = () => { mark(\"a\"); };\nnull.x;",
        b: "import { C } from \"./a.mjs\";\ntry { C(); } catch (error) { mark(\"b \" + error.name); }",
        entry: "a.mjs",
        answers: &["a - -"],
        ran: &["b ReferenceError", "a threw"],
        unattested: &["a - -"],
    },
    // ... but a call the cycle defers runs once the body has evaluated the declaration, though
    // the body throws after it: not dead either.
    Cycle {
        name: "an export const arrow the cycle calls later",
        a: "import \"./b.mjs\";\nexport const C = () => { mark(\"a\"); };\nnull.x;",
        b: "import { C } from \"./a.mjs\";\nsetTimeout(() => C(), 0);",
        entry: "a.mjs",
        answers: &["a - -"],
        ran: &["a threw", "a"],
        unattested: &["a - -"],
    },
    // A declaration after the throw is never evaluated: its binding stays uninitialized, the
    // deferred call throws, and the arrow is dead.
    Cycle {
        name: "an export const arrow after the throw",
        a: "import \"./b.mjs\";\nnull.x;\nexport const C = () => { mark(\"a\"); };",
        b: "import { C } from \"./a.mjs\";\nsetTimeout(() => { try { C(); } catch (error) { mark(\"b \" + error.name); } }, 0);",
        entry: "a.mjs",
        answers: &["a D D"],
        ran: &["a threw", "b ReferenceError"],
        unattested: &["a D D"],
    },
    // No cycle: `a` imports nothing of the project, so its importer waits on its body, which
    // throws: the importer never runs, and every export of `a` is dead.
    Cycle {
        name: "no cycle: the importer never runs",
        a: "export function C() { mark(\"a\"); }\nexport const K = () => { mark(\"k\"); };\nnull.x;",
        b: "import { C, K } from \"./a.mjs\";\nC();\nsetTimeout(() => K(), 0);",
        entry: "b.mjs",
        answers: &["a D D", "k D D"],
        ran: &["a threw"],
        unattested: &["a - -", "k - -"],
    },
];

/// The fact's answers at each `mark("key")` call of `source`, in the order written.
fn mark_answers(source: &str, vite: bool) -> Vec<String> {
    struct Ask;
    impl Check for Ask {
        fn rule(&self) -> &'static str {
            "test/dead-cycle"
        }
        fn description(&self) -> &'static str {
            "the dead-code fact at each mark"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let source = cx.source();
            let mut found = Vec::new();
            let mut at = 0;
            while let Some(offset) = source[at..].find("mark(\"") {
                let start = at + offset;
                let end = source[start..].find(')').unwrap() + start + 1;
                let key = &source[start + 6..end - 2];
                let span = Span::new(start as u32, end as u32);
                let dead = |build| if cx.dead(span, build) { "D" } else { "-" };
                found.push(format!(
                    "{key} {} {}",
                    dead(Build::Client),
                    dead(Build::Server)
                ));
                at = end;
            }
            for message in found {
                cx.report(Span::new(0, 0), message, Vec::new());
            }
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "a.mjs");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    // Node's loader rethrows a module that threw, as Vite's do: the host attests Vite.
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        vite_env: if vite {
            Known::Known(true)
        } else {
            Known::Unknown
        },
        // A compile's own options: the marker and built-ins are attested (M4).
        static_marker: Known::Known(AnalysisOptions::default().static_marker.to_owned()),
        built_ins: Known::Known(AnalysisOptions::default().built_ins.to_vec()),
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
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&ASK, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

/// D2's module-load premise against Node's own ES modules: a module whose body certainly
/// throws is never imported, so its exports are dead, only where it is in no import cycle. In
/// a cycle, another module evaluates first: a hoisted export runs before the throw, an `export
/// const` arrow cannot then (TDZ) but can once the body has evaluated its declaration (a call
/// the cycle defers), and only an arrow the throw keeps from being created is dead. Each probe's
/// modules are loaded as written (no bundler, no compile: they hold no JSX), `entry` first. The
/// fact is asked under a host that attests Vite, whose loaders rethrow a module that threw as
/// Node's does, and again with no bundler attested, where only the uncreated arrow is dead.
/// Every key the fact answers dead must be absent from the run's log.
#[test]
#[ignore = "needs Node"]
fn dead_cycle_runs_an_export() {
    let root = std::env::temp_dir().join(format!("solid-equiv-dead-cycle-{}", std::process::id()));
    let mut failures = Vec::new();
    for (index, cycle) in CYCLES.iter().enumerate() {
        let found = mark_answers(cycle.a, true);
        if found != cycle.answers {
            failures.push(format!(
                "{}: the fact says {found:?}, declared {:?}",
                cycle.name, cycle.answers
            ));
        }
        let unattested = mark_answers(cycle.a, false);
        if unattested != cycle.unattested {
            failures.push(format!(
                "{}: with no bundler attested the fact says {unattested:?}, declared {:?}",
                cycle.name, cycle.unattested
            ));
        }
        let dir = root.join(index.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mjs"), cycle.a).unwrap();
        std::fs::write(dir.join("b.mjs"), cycle.b).unwrap();
        // Two more tasks after the failed import: the deferred calls have run by then.
        let main = format!(
            "const log = [];\nglobalThis.mark = (key) => log.push(key);\nimport(\"./{}\").catch(() => log.push(\"a threw\")).then(() => new Promise((resolve) => setTimeout(resolve, 0))).then(() => new Promise((resolve) => setTimeout(resolve, 0))).then(() => process.stdout.write(JSON.stringify(log)));\n",
            cycle.entry
        );
        std::fs::write(dir.join("main.mjs"), main).unwrap();
        let output = std::process::Command::new("node")
            .arg(dir.join("main.mjs"))
            .output()
            .expect("node");
        let ran: Vec<String> = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
            panic!(
                "{}: {}",
                cycle.name,
                String::from_utf8_lossy(&output.stderr)
            )
        });
        if ran != cycle.ran {
            failures.push(format!(
                "{}: ran {ran:?}, declared {:?}",
                cycle.name, cycle.ran
            ));
        }
        // The fact claims dead only what never ran.
        for answer in &found {
            let key = answer.split(' ').next().unwrap();
            if answer.contains('D') && ran.iter().any(|mark| mark == key) {
                failures.push(format!("{}: `{key}` dead, but it ran", cycle.name));
            }
        }
    }
    std::fs::remove_dir_all(&root).ok();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
