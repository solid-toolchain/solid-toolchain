# `prefer-onSettled-for-side-effects`: not shipped

Decided 2026-12-02: eslint-plugin-solid 0.20.1's rule, as it is written, cannot be decided from
the facts, so solid-check does not ship it (`--list-rules`: "not shipped: not exact from the
facts"; a configuration that sets it is accepted and ignored, as for every rule not shipped). One
shape it matches is exact, and belongs to another check (below).

**The plugin's rule.** A call of `setInterval`/`setTimeout`, `window`/`document.addEventListener`
or `new *Observer` (`Mutation`, `Resize`, `Intersection`, `Performance`) whose nearest enclosing
function looks like a component (a PascalCase name, or JSX returned), reported as "runs during
setup, including on the server during SSR. Move it into `onSettled`". Its claim has two halves:

- **"On the server."** Whether a component is rendered on a server is build configuration (an
  SPA never renders there; the Vite plugin's SSR start mode, `start: true, ssr: true`, renders every
  route). Under `renderToString` in Node, a
  setup-time `window.addEventListener` or `document.addEventListener` throws `ReferenceError`, and
  so does `new MutationObserver`/`ResizeObserver`/`IntersectionObserver`: browser globals do not
  exist there. A setup-time `setInterval` without `onCleanup` keeps the server process running
  after the render; with `onCleanup(() => clearInterval(id))` it does not, because
  `renderToString` disposes the root and runs the cleanup before it returns (0 ticks). `onSettled`
  does not run on the server. All of this happens only when the component is server-rendered,
  which no fact of the module, the project graph or the compiler knows.
- **"Before the DOM has settled."** On the client, the call made at setup and the same call made
  in `onSettled` give the same DOM unless what it does depends on the moment: a ref read before
  it is assigned, or an observer that sees the component's own mount.

**Measured on the client** (each unit compiled with this compiler and run with Solid 2.0.4 in
jsdom; A = the call in the component body, R = the same call in `onSettled`; final DOM after the
timers ran and after a `ping` event was dispatched on `window` and `document`):

| Call (plugin-matched) | A vs R |
| --- | --- |
| `setTimeout(…, 0)`, `setInterval` + `onCleanup` | same |
| `window`/`document.addEventListener` | same |
| `new MutationObserver(cb).observe(document.body, …)` | **differs**: A sees the component's mount, R does not |
| `new MutationObserver(cb).observe(el, …)`, `el` a `ref={el}` | **A throws** `TypeError`, R works |

An earlier 72-unit study (DOM, SSR and SSR + hydration, with `!isServer`, `typeof window` and
`<Loading>` variants) found the timer and listener shapes the same in every mode; its harness kept
jsdom's globals on the server, so it could not show the server crashes above.

**The exact part: an observer on a ref read before it is assigned.**

```jsx
const App = () => {
  const [v, set] = createSignal("init");
  let el;
  new MutationObserver(() => set("m")).observe(el, { attributes: true }); // the plugin reports it
  return <p ref={el}>{v()}</p>;
};
```

`el` is assigned when the returned JSX is evaluated, so at the `observe` call it is `undefined`:
`TypeError: Failed to execute 'observe' on 'MutationObserver': parameter 1 is not of type 'Node'`,
which, uncaught, fails the render. In `onSettled` the same call works (the observer then sees
later attribute writes). TypeScript 7 reports the read whenever its type there admits
`undefined` under `strictNullChecks`: a bare `let el: HTMLParagraphElement` (TS2454, which also
reports `ref={el}`), an unannotated `let el;` and `let el: HTMLParagraphElement | undefined`
passed without `!` (TS2345), and `.jsx` under `checkJs` (TS2345). It is silent for the idiomatic
`let el!: HTMLParagraphElement`, for `observe(el!)`, for `.jsx` without `checkJs`, and without
`strictNullChecks`; a future check reports only those. This is exact once the facts record which bindings only a `ref`
assigns and the component body's evaluation order, but it is not about servers or settling: it is
"a ref read before it is assigned", a future check recorded under `no-unassigned-vars` in
`docs/lint-design.md`, not this plugin id.

**Considered and rejected** as an exact subset: (a) calls not under an `isServer`/`typeof window`
guard, "reported because they run on the server": exact only for server-rendered components;
(b) observers on `document` or another node that exists at setup, "reported because they see the
mount": whether seeing the mount is wanted is the author's intent; (c) an effect whose compute
reads nothing (`createEffect(() => {}, () => { ... })`), "a one-shot mount side effect, prefer
`onSettled`": the two run in the same flush, after the same async work, in every `<Loading>`,
transition and no-boundary shape tried, but every `onSettled` callback runs after every effect
callback of that flush, and on disposal the `onSettled` cleanup runs before the effect cleanup, so
the rewrite reorders side effects and is not exact either; the plugin does not report it.

**Real code.** The plugin reports 1 in codeimage (a `setTimeout` inside an `<Errored>` fallback
render prop, which runs when the fallback renders, not at setup), 0 in smail and 9 in the corpus,
all in solid-primitives' dev and story pages, which are client-only: plain timers and `document`
listeners, none an observer on a ref, so moving them changes nothing.
