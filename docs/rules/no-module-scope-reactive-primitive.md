# `no-module-scope-reactive-primitive`

An SSR-correctness rule (`crates/solid_check/src/rules/no_module_scope_reactive_primitive.rs`),
eslint-plugin-solid's id, `error` in `solid/v2-strict`. Built on facts only: the host's build,
the call graph (primitive identity, setter uses, when a function runs, a component's tags), the
mode facts (M) and the constants. No fact added.

On the server a module is evaluated once and serves every request: a signal created at its top
level is one value for all of them. What one request's render writes there, the next request
(or a concurrent one) reads.

```jsx
// view.jsx, compiled for the server build (an SSR compile)
import { createSignal } from "solid-js";
const [user, setUser] = createSignal(null);       // reported
function Profile(props) {
  setUser(props.user);                             // a server render writes request data
  return <p>{props.user.name}</p>;
}
export default function App(props) {
  return <main><Header /><Profile user={props.user} /></main>; // Header reads user()
}
```

The plugin reports every reactive primitive called outside a function. This rule reports only
what the facts prove, and is silent elsewhere:

- **Where**: an SSR compile (the host's `module_build` is the server's and `server_render` is
  true; the Vite plugin's server environment), or, in a project host (`solid-check`, the
  language server), a module the build fact (`solid_project::builds`, `Ask::Loaded`) proves a
  server build that renders loads: from the SSR entries a Vite app's config names as written
  (`build.ssr`, or `environments.ssr.build`'s input) that call `@solidjs/web`'s `renderToString`
  or `renderToStream`, over the imports every bundler keeps. Unknown is silent: an SSR entry
  given only on the command line (`vite build --ssr`) or loaded by a custom server
  (`ssrLoadModule`) is not read.
- **What**: a proven `createSignal(value)` (not a derived signal, which is a memo on the
  server), in the standard tuple shape, in the module's own body, where M proves the server
  build runs it. Not `createStore`: Solid 2.0.4's server setter takes only a draft function (a
  value throws), and functions written in place are not followed.
- **Written**: its setter's only use is a call by name, with one argument that is a parameter
  or a member read (props), in the body of a component this module renders by a tag (and
  nothing else runs), at a point M proves the server build runs; one of those tags M proves
  runs in the server build, directly in an export. Premise: the export is rendered by the
  server for each request, and props can differ between requests.
- **Host**: the Vite plugin forwards another plugin's `resolveId` hook as an opaque alias (it
  may redirect `solid-js`), and a compile of a test runner's file (by its path) knows no
  server render: silent in both.

No fix: moving state into a component or a context provider is a design change.

## Evidence

- `crates/solid_check/tests/no_module_scope_reactive_primitive.rs`: every condition above, both
  ways, and two linear-work tests (n signals and writers; n writes and n tags of one component).
- `crates/solid_equiv/tests/no_module_scope_reactive_primitive.rs`: 24 probes compiled in SSR
  mode and run as two requests on one module evaluation (production and development): every
  report leaks; guarded writes do not; the listed misses leak and are silent.
- `crates/solid_equiv/tests/no_module_scope_reactive_primitive.rs`'s
  `a_vite_ssr_app_s_server_build_reports_as_an_ssr_compile`: the same probes as the module a
  Vite SSR app's server entry renders (`build.ssr`, `renderToString` from `@solidjs/web`),
  checked by the project host with no configuration: reported exactly where the SSR compile
  reports (each a leak above), and nothing when the entry renders with no Solid 2 renderer.
- `crates/solid_compile/tests/check_analysis.rs`: reported by an SSR compile's checks, not a DOM
  compile's.
- Corpus (5,385 files) through an SSR compile's checks: 0 reports. The real top-level signals
  there are written only in handlers, by updaters, behind `isServer`, or at the top level.

## Misses (by design)

An updater (`set(c => c + 1)`), a constant value, any value but a parameter or a member read
(a call, an object), a setter written more than once or exported, a writer two tags below the
export (sol-pr11: the component between is not proven to run), a store, a write in a nested function, an
effect or a flow's children, a writer exported or rendered from another module, state created
through a helper or an IIFE, code after a `switch` on data (M), and every project-host module
the build fact does not prove a rendering server build loads.
