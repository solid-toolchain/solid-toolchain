# `no-module-scope-reactive-primitive`

An SSR-correctness rule (`crates/solid_check/src/rules/no_module_scope_reactive_primitive.rs`),
eslint-plugin-solid's id, `error` in `solid/v2-strict`. Built on facts only: the host's build,
the call graph (primitive identity, setter uses, when a function runs, a component's tags), the
mode facts (M) and the constants; in a project host, the build fact's per-request render
(`solid_project::builds`, `Ask::Rendered`).

On the server a module is evaluated once and serves every render the process runs (each
request, or each page a build prerenders): a signal created at its top level is one value for
all of them. What one render writes there, the next (or a concurrent one) reads.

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
  language server), an export the build fact proves a server build renders per request
  (`solid_project::builds`'s per-request render, the `Ask::Rendered` gate at the export holding
  the tag, #147). Loading the module is not enough: a server entry that only reads a constant
  from it renders nothing of it. The roots are the SSR entries a Vite app's config names as
  written (`build.ssr`, or `environments.ssr.build`'s input) whose one exported function that
  calls `@solidjs/web`'s `renderToString` or `renderToStream` is exported as `render` or as
  the default export (what a server or an adapter calls); only render calls a run of it
  reaches count (not after a `return`, not under a constant-false test or an environment
  guard such as `typeof window`; a branch some requests take does). From the tree its callback
  returns, a component renders when a run evaluates its tag: the root, a native element's
  children (not a void element's: the server output drops them), a `{<X />}` container; then
  that component's export, and the tags its own returned tree evaluates, over the imports
  every bundler keeps. Unknown is silent:
  - an entry that also renders at its top level (a script or a prerender: once per process),
    or with more than one exported function that renders, or whose rendering export has
    another name;
  - a branch (`{a && <X />}`), a component's children (`<Layout><X /></Layout>`, `<Show>`), an
    attribute value, a local or namespace component (`<ns.X />`), `<Dynamic>`, `lazy`, a
    re-export (`export { X } from`), a binding something reassigns;
  - an SSR entry given only on the command line (`vite build --ssr`) or loaded by a custom
    server (`ssrLoadModule`).
- **What**: a proven `createSignal(value)` (not a derived signal, which is a memo on the
  server), in the standard tuple shape, in the module's own body, where M proves the server
  build runs it. Not `createStore`: Solid 2.0.4's server setter takes only a draft function (a
  value throws), and functions written in place are not followed.
- **Written**: its setter's only use is a call by name, with one argument that is a parameter
  or a member read (props), in the body of a component this module renders by a tag (and
  nothing else runs), at a point M proves the server build runs, with everything the body
  evaluates before it proven to complete normally (research F1's shared list: a throwing IIFE
  or helper, `null.x`, a read in its temporal dead zone, a loop, or a call, member read or
  operator the list does not prove before the write: silent, #267); one of those tags M proves
  runs in the server build, directly in an export. Premise (an SSR compile, which has no
  graph): the export is rendered by the server for each request; and props can differ
  between renders.
- **The export runs to the tag** (#276): everything the export's own code evaluates before it
  calls the writer, the tag's props and spreads included, is proven to complete normally in the
  server build (the same list): a throwing IIFE or helper, `null.x` or a temporal dead zone
  before the tag, `<Child v={null.x} />`, `<Child {...null.x} />`, an earlier sibling the list
  does not prove returns (`<Boom />`; an imported one): silent. Past the list, an earlier
  component tag counts as completing when its component is a function of the module the list
  proves returns wherever it is called (`<Pass />`, `Pass` returning `<i />`), and, in the
  writer's tag, a static member read of the export's own props parameter (`v={props.v}`) or a
  spread of it (`{...props}`) is the premise's request data (that parameter a plain name,
  without a default, never written). The module's own code must be proven to complete
  normally, after the signal too (an importer renders the export only then): a top-level step
  the list does not prove (`createContext(…)`, an imported call, a member read) is silent.
- **Host**: the Vite plugin forwards another plugin's `resolveId` hook as an opaque alias (it
  may redirect `solid-js`), and a compile of a test runner's file (by its path) knows no
  server render: silent in both.

No fix: moving state into a component or a context provider is a design change.

## Evidence

- `crates/solid_check/tests/no_module_scope_reactive_primitive.rs`: every condition above, both
  ways, and linear-work tests (n signals and writers, in one export or one export each; n
  components proven to return before a writer; n writes and n tags of one component).
- `crates/solid_equiv/tests/no_module_scope_reactive_primitive.rs`: 72 probes compiled in SSR
  mode and run as two requests on one module evaluation (production and development), each
  request rendering a `Reader` of the signal before the export: every report leaks; guarded
  writes do not; the listed misses leak and are silent; checklist section S's dead forms
  (`if (false)`, after a `return`, a dead `else if`, a throwing helper or IIFE, `null.x`, a
  temporal dead zone, a function never called, a generator, `forEach` on `[]`,
  `<Show when={false}>`, a wrapper that drops its children) never write and are silent, each
  live twin leaks and is reported; so are #276's steps in the export before the writer's tag
  (a throwing IIFE or helper, `null.x`, a temporal dead zone, a sibling that throws, a prop
  getter or a spread that throws), each beside a twin that leaks and is reported.
- `crates/solid_equiv/tests/no_module_scope_reactive_primitive.rs`'s
  `a_vite_ssr_app_s_server_build_reports_as_an_ssr_compile`: the same probes as the module a
  Vite SSR app's server entry renders (`build.ssr`, `renderToString` from `@solidjs/web`),
  checked by the project host with no configuration: reported exactly where the SSR compile
  reports (each a leak above), and nothing when the entry renders with no Solid 2 renderer.
- `crates/solid_project/tests/builds.rs`: the per-request render fact (#147): a module the
  server only loads for a constant, a top-level render, a void element's children, dead code
  and environment guards in the handler, other rendering or dead exports, export aliases (a
  linear test), and an edit on the render path.
- `crates/solid_compile/tests/check_analysis.rs`: reported by an SSR compile's checks, not a DOM
  compile's.
- Corpus (5,385 files) through an SSR compile's checks: 0 reports. The real top-level signals
  there are written only in handlers, by updaters, behind `isServer`, or at the top level.

## Misses (by design)

An updater (`set(c => c + 1)`), a constant value, any value but a parameter or a member read
(a call, an object), a setter written more than once or exported, a writer two tags below the
export (sol-pr11: the component between is not proven to run), a store, a write in a nested function, an
effect or a flow's children, a writer exported or rendered from another module, state created
through a helper or an IIFE, code after a `switch` on data (M), a write after a step the
completion list does not prove completes (a call such as `merge(…)`, a member read or write,
an operator, a loop, a destructured parameter: research F1, #267), a writer's tag after a
step of the export the list does not prove completes (a sibling component reading a signal,
since the list has no entry for an accessor's call; an imported sibling; a sibling given a
prop; a native element's dynamic child or attribute; a prop or spread other than the export's
own props; a call before the tree, `createEffect(() => …)` included, whose callback the server
runs: #276), and every project-host module
whose holder the build fact does not prove a server build renders per request (above).
