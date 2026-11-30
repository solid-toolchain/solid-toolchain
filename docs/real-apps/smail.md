# Real app: smail

The toolchain's Vite plugin and compiler on a real MIT app, against the official
`@solidjs/vite-plugin` 3.0.1 on `@solidjs/compiler` 2.0.3, with everything else identical.
Tested 2026-12-01 at toolchain `0d81005`.

**Result: no breakage and no unexpected difference.** All 402 prerendered files are identical
once asset hashes are normalized. Bundle sizes are identical (raw bytes). Console output,
hydration (every SSR node reused), client navigation and HMR state behave the same. The only
output difference is in one module (`app/ui/TextField.tsx`): the compiler's intended
source-order template declaration. Builds and dev first load are on par or slightly faster. No
fix was needed.

## The app

[akazwz/smail](https://github.com/akazwz/smail) at `bcd543d` (MIT, `LICENSE` checked): a
temporary-email site. It has 57 `.tsx` files and about 10.7k lines of `.ts`/`.tsx` under `app/`,
including 16 locale dictionaries. It exercises:

- `solid({ ssr: true, diagnostics: true, start: { app, document, middleware } })`, with the
  default streaming render mode. The `<head>` comes from `app/document.tsx`, and the app does
  not use `@solidjs/meta`.
- StyleX (`@stylexjs/unplugin` 0.19.2) **before** the Solid plugin. Every JSX module therefore
  reaches Solid already rewritten by StyleX's Babel pass, with `{...stylex.attrs(...)}` folded to
  static `class` attributes.
- `@solidjs/router` 2.0.1 `createRouter`, with 7 `lazy()` routes, route `preload`s, `intentPreload`
  and locale `matchFilters`.
- A custom Vite plugin that turns Markdown into `?tree` modules, one chunk per page.
- `prerender-crawler` 0.3.0 (`mode: "static"`), which crawls 400 pages from the middleware's
  announced page list. It also emits a sitemap and a standalone `404.html`.
- Hydration, `createUniqueId`, `<Show>` with JSX `fallback`s, `<For keyed>`, forms and a WebSocket
  inbox (`/api/inbox/live`).
- The API from the separate `worker/` dev server: Cloudflare Vite plugin 2.0.0-rc.6 with local
  D1, R2 and a Durable Object, on port 8791, proxied at `/api`.

Versions: solid-js / `@solidjs/web` / `@solidjs/signals` 2.0.4, Vite 8.4.0, Rolldown 1.3.4,
pnpm 12.10.1 (the app's pin), Node 26.13.0, Chromium 159 (Playwright 1.65.1 headless). Apple
Silicon.

## Setup

- **Official:** the app as cloned, with `pnpm install --frozen-lockfile`.
- **Ours:** a copy of the app with only `pnpm-workspace.yaml` changed:

  ```yaml
  overrides:
    "@solidjs/vite-plugin": "file:<pack>/yumemi-thomas-solid-toolchain-vite-plugin-0.0.0.tgz"
    "@yumemi-thomas/solid-toolchain-compiler": "link:<toolchain>/packages/compiler"
  ```

  The plugin comes from `pnpm pack` (`pnpm --filter ./packages/compiler run build`, then
  `pnpm run build` in `packages/vite-plugin`). A `link:` to the plugin directory would not work
  here: the plugin imports `vite` at runtime, and a link resolves the workspace's Vite 8.3.5
  instead of the app's 8.4.0. The tarball resolves the app's Vite and peers. The compiler is
  linked so that it loads the fresh `compiler.node`. `vite.config.ts` is unchanged.

Browser checks used headless Chromium against `vite` dev and against `dist/client`. For
`dist/client`, a small static server maps `/x` to `x.html` (like the assets binding) and proxies
`/api` to the worker.

## Results

| | official | ours |
| --- | --- | --- |
| `vite build` (client + SSR + prerender of 400 pages) | ok | ok |
| prerendered files (`.html`/`.xml`/`.txt`, hashes normalized) | 402 | 402 identical |
| other `dist` files (assets, public files) | 679 | 3 differ (see below), 676 identical |
| client JS, 350 files: raw / gzip / brotli | 2,289,325 / 709,392 / 628,588 B | 2,289,325 / 709,392 / 628,604 B |
| client CSS | 21,550 B | 21,550 B |
| server JS, 316 files: raw / gzip | 2,869,112 / 745,155 B | 2,869,112 / 745,157 B |
| build warnings | 19 × `INEFFECTIVE_DYNAMIC_IMPORT` (app's own) | the same 19 |
| deterministic across rebuilds | yes | yes |
| dev SSR response, 12 routes (paths normalized) | — | identical |
| hydrated DOM, 12 routes, dev and prerendered | — | identical |
| console on 12 routes (dev and prerendered) | none besides the expected 404 | the same |
| SSR nodes reused by hydration | all (on `/recover`, one node is replaced after hydration by the page's `onSettled` status update) | the same |
| generate address (worker API), header nav, blog post (lazy route + preload), language `<select>`, back | works, no reload | the same |
| contact form submit | "received" | the same |
| HMR: leaf `ui/StatusMessage.tsx` | hot update, no reload, form state and nodes kept | the same |
| HMR: `components/message-form.tsx` (owns the signals) | hot update, no reload, the form remounts (state reset) | the same |
| HMR: route `routes/contact.tsx` | hot update, no reload, the subtree remounts | the same |

Routes checked: `/`, `/about`, `/faq`, `/blog`, `/blog/is-temporary-email-safe`, `/contact`,
`/recover`, `/zh`, `/zh/blog`, `/ar/about` (RTL), `/ja/contact` and `/does-not-exist`. Hydration
was checked by tagging every `body` element when the document becomes `interactive` (before the
module scripts run) and counting the tagged elements after `networkidle`. This catches a silent
client re-render, which a mismatch warning alone would not.

## Differences

**1. `app/ui/TextField.tsx`: template declaration order (intended).** In the client and server
`contact` chunks, the `<textarea>` and `<input>` templates are declared in swapped order. The SSR
temporaries are numbered differently (`_v$10` → `_v$18`, `_g$` ↔ `_g$2`), and the minifier picks
different short names. The client entry differs only because it embeds the `contact` chunk's
hash. The source is:

```tsx
<Show when={props.multiline} fallback={<input … />}>
  <textarea … />
</Show>
```

The `fallback` attribute comes before the children in the source. This compiler lays roots out
and declares templates in source order (`DESIGN.md` "Order", batch 5, ledger commit `03ae62e`),
so `<input>` comes first. `@solidjs/compiler` used its deferred-lowering walk and declared the
child `<textarea>` first. The difference is in the compiler, not the plugin. On this file, a bare
`transform()` from each compiler already differs, and ours gives the same output with and
without `passes: { lazy: true }`. The output is a reordering and renaming only:

- the chunks have the same raw size, and the SSR chunk is 0.01 kB smaller;
- every rendered page is byte-identical;
- hydration reuses every node.

The plugin's documented differences (refresh locations and signatures, kept comments,
`/*@static*/`) do not show up in this app's production output: none of its `lazy()` modules
lost a comment in the chain. In dev, they are not visible in the SSR HTML or the DOM.

**2. Absolute paths.** `server.js` and the dev SSR responses embed the app's absolute path. It
differs only because the two copies lived in different directories.

## Timings

The machine was shared with Rust builds (load average 4–13), so single runs swung by ±40%. The
numbers below come from interleaved rounds, alternating which variant runs first. Each dev round
starts from a fresh dependency cache (`node_modules/.vite` removed). Values are best / median,
in ms.

| | official | ours | change (best) |
| --- | ---: | ---: | ---: |
| `vite build` total (5 rounds) | 4,535 / 4,568 | 4,478 / 4,519 | −1% |
| — client environment (Vite's "built in") | 452 / 459 | 440 / 465 | −3% |
| — SSR environment | 333 / 337 | 322 / 326 | −3% |
| dev cold start to "ready" (7 rounds) | 181 / 193 | 187 / 197 | same |
| dev first load of `/` (`load` event) | 798 / 808 | 770 / 779 | −4% |
| dev first load of `/` (`networkidle`) | 1,378 / 1,387 | 1,301 / 1,311 | −6% |

The build gains are much smaller than in the plugin's benchmark (−27%/−31%). About 3.7 s of the
4.5 s build is prerendering 400 pages and loading the config. Within the 0.45 s client
environment, StyleX's Babel pass runs on every module before Solid sees it, so the Solid
compile is a small share of the transform time. Dev first load gains more, because there the
client transforms of the 466 modules sit on the critical path.

## Fixes

None needed.
