# Real apps: two SolidBase sites

The toolchain's Vite plugin and compiler on two MIT documentation sites built with
[SolidBase](https://github.com/kobaltedev/solidbase), against the official `@solidjs/vite-plugin`
and `@solidjs/compiler` each site pins, with everything else identical. These sites exercise
paths that [smail](smail.md) and [codeimage](codeimage.md) did not: SolidBase's start-mode
integration, MDX routes, a link-crawling prerender, Nitro, and server functions. Tested
2026-12-01 at toolchain `33d8d99`.

**Result: no breakage and no unexplained difference.** On both sites, every prerendered page is
identical once asset hashes are normalized. Hydration reuses the same server-rendered nodes, and
console output, client navigation and HMR behave the same in dev and in production. Server
functions return the same results in dev and in the built servers: the primitives site's
`@solidjs/ogp` image functions (103 PNGs, byte-identical), and a `"use server"` test page on both
sites. The output differs in two ways, both explained:

1. Around a `<Show>` whose `fallback` attribute comes before its children, templates are declared
   in source order. This is the compiler's intended order, seen before in smail and codeimage.
   Here it comes from SolidBase's theme (`Header.jsx`, `Layout.jsx`), so it shows up on both
   sites.
2. On the primitives site only, component spreads of a call (`{...data()}`) compile to a thunk.
   This is upstream's 2.0.1 fix: the site's official build runs `@solidjs/compiler` **2.0.0**.
   Against a control build on 2.0.3, only (1) remains.

Builds are 4–5% faster. Dev start is on par, and dev first load is 3–6% faster. No fix was
needed.

## The apps

**solid-primitives `site/`**:
[solidjs-community/solid-primitives](https://github.com/solidjs-community/solid-primitives) at
`94c849d` (MIT, `LICENSE` checked). This is the documentation site of the primitives library: 110
MDX routes (102 of them generated from the packages' READMEs by `pnpm generate`) and four `.tsx`
files. It exercises:

- `solid(solidBase.startConfig({ serverFunctions: true }))`: SolidBase's own start-mode
  integration of the plugin, with SSR and static prerendering into `dist/client`. `dist/server`
  keeps a `{ fetch }` handler.
- `@solidjs/ogp` 0.1.0 (`enforce: "pre"`). It rewrites every `<DynamicImage>` into a **GET
  server function** that renders an Open Graph PNG with satori. Each page's `og:image` tag points
  at `/_server/data/DynamicImage…ServerFunction-…?args=…`. After `vite build`,
  `scripts/static-og.ts` imports `dist/server/server.js`, calls each of these server functions
  in-process, writes the PNGs and rewrites the tags. That is 103 calls per build.
- SolidBase's default theme from `node_modules`, compiled from its `.jsx` sources. It brings in
  `@kobalte/core` 2.0.0-alpha.4 (also compiled from JSX), `@solidjs/router` file routes, the
  `@solidjs/meta` head, and a theme select. `solid-repl` REPL blocks run in iframes on `/repl` and
  on several package pages.
- SolidBase's prerenderer: 110 pages plus a `404.html` per directory (219 HTML files in all).

**Kobalte `apps/docs`**: [kobaltedev/kobalte](https://github.com/kobaltedev/kobalte) at
`e3b5697` (MIT, `LICENSE` checked). This is the documentation of the component library: 77 MDX
routes and 67 `.tsx` files (about 9.9k lines of `.ts`/`.tsx`), mostly live component demos. It
exercises:

- `solid(solidBase.startConfig())` (SSR start mode) followed by `nitro({ preset: "netlify",
  prerender: { crawlLinks: true } })` from Nitro **3.0.261103-rc**. SolidBase prerenders 79 pages
  into `dist`. Nitro then builds its own server environment, writes
  `.netlify/v1/functions/server`, and crawls 78 routes.
- `@kobalte/core` built **from source** in the workspace (`pnpm build:libs`, tsdown with
  `unplugin-solid`, which calls `@solidjs/compiler`). The docs consume its `solid` export
  condition, so the plugin also compiles its `.jsx` output.
- A SolidBase theme override (`src/solidbase-theme/Layout.tsx`), an app-level `<Loading>` and
  `<Toast.Region>`s in a `<Portal>`, `llms: true` (one `.md` file per page), a sitemap and
  `robots.txt`.
- A custom `enforce: "pre"` plugin that adds side-effect imports for CSS modules in the
  examples.

The site has no server functions. To test them, the clones got a local-only change (see
[Server functions](#server-functions)).

| | solid-primitives `site/` | Kobalte `apps/docs` |
| --- | --- | --- |
| official plugin / compiler | `@solidjs/vite-plugin` **3.0.0** / `@solidjs/compiler` **2.0.0** | 3.0.1 / 2.0.3 |
| solid-js, `@solidjs/web`, signals | 2.0.0 | 2.0.4 |
| `@kobalte/solidbase` | 3.0.0 | 3.0.0 |
| `@solidjs/router` / `@solidjs/meta` | 2.0.0 / 2.0.0 | 2.0.1 / 2.0.0 |
| Vite / Rolldown | 8.3.8 / 1.2.19 | 8.4.0 / 1.3.4 |
| pnpm (the app's pin) | 11.9.0 | 11.20.0 |

Both sites ran on Node 26.13.0 and Chromium 159 (Playwright 1.65.1, headless), on Apple Silicon.

## Setup

- **Official:** each repository as cloned, with `pnpm install --frozen-lockfile`.
- **Ours:** a copy with only `pnpm-workspace.yaml` changed. The overrides are the same as in
  [smail](smail.md#setup) and [codeimage](codeimage.md#setup): a `pnpm pack` tarball of the
  plugin, and the compiler linked for every `@solidjs/compiler` the workspace resolves.

  ```yaml
  overrides:
    '@solidjs/vite-plugin': 'file:<pack>/yumemi-thomas-solid-toolchain-vite-plugin-0.0.0.tgz'
    '@solidjs/compiler': 'link:<toolchain>/packages/compiler'
    '@yumemi-thomas/solid-toolchain-compiler': 'link:<toolchain>/packages/compiler'
  ```

  Kobalte already overrides `@solidjs/compiler` to 2.0.3, and that line was replaced. SolidBase
  imports `@solidjs/vite-plugin` as a peer, so it resolves the fork through the same override.
  `@kobalte/core`'s own build (`unplugin-solid` → `@solidjs/compiler`) runs on this repository's
  compiler too.
- **Control (primitives only):** a third copy that overrides `@solidjs/vite-plugin` to 3.0.1
  and `@solidjs/compiler` to 2.0.3. It runs the release the fork is based on, and it was used to
  attribute the output differences.
- **Generated content:** the primitives site's 102 package pages and its `src/generated/` files
  come from `pnpm generate`, which also fetches GitHub and npm statistics (rate-limited here, so
  the stats block was omitted). They were generated once, in the official copy, and copied into
  the other copies, so all variants compile the same input.

The browser checks ran headless Chromium against:

- `vite` dev;
- the primitives site's `dist/client`, served statically, with `/_server/*` and unprerendered
  routes passed to `dist/server/server.js`'s `fetch`;
- Kobalte's `vite preview`, which runs the Nitro Netlify function.

Hydration was checked as in smail: every `body` element is tagged when the document becomes
`interactive`, and the tagged elements are counted after the page settles.

## Results

### solid-primitives `site/`

| | official | ours |
| --- | --- | --- |
| `vite build` (client + SSR + prerender of 219 HTML files) | ok | ok, same warnings (chunk size, `configLoader: 'native'`, 9 prerender links skipped as 404) |
| `dist`: 609 files | — | 275 byte-identical, 330 differ only by embedded chunk hashes, 4 differ (see below) |
| prerendered `.html`/`.xml`/`.txt` (hashes normalized) | 220 | 220 identical |
| `static-og.ts`: 103 GET server-function calls into `dist/server/server.js` | 103 PNGs, 438 tags rewritten | the same; all 103 PNGs byte-identical, the rewritten HTML identical |
| client JS + CSS, 422 files: raw / gzip / brotli | 25,715,521 / 4,920,192 / 3,786,152 B | 25,715,545 / 4,920,140 / 3,786,312 B (+24 raw) |
| — control (3.0.1 + 2.0.3) | 25,715,545 / 4,920,080 / 3,785,944 B | same raw size as the control |
| server JS, 187 files: raw / gzip | 27,058,589 / 3,801,567 B | 27,058,684 / 3,801,465 B (control: 27,058,691 / 3,801,615) |
| deterministic across rebuilds | yes, except the plugin's per-build random `__SOLID_SECRET__` and server-function build id | the same |
| dev SSR, hydrated DOM, 10 routes | — | identical (see the noise note below) |
| SSR nodes reused by hydration, dev and production | e.g. `/storage` 1,891 of 1,903, `/i18n` 2,571 of 2,580 | the same counts on every route |
| console, 10 routes, dev and production | REPL iframe noise only (`console.clear`, aborted `blob:` loads, CDN fetches), plus the expected 404s (`/api/stats` is served by the separate Worker) | the same |
| header nav, content link, sidebar, TOC hash, theme select → dark, `history.back()` ×2, logo | client navigation, no reload | the same |
| HMR: route `philosophy.mdx` | hot update, no reload, header node kept | the same |
| HMR: test page `sf-test.tsx` | hot update, no reload, the page remounts (counter 2 → 0) | the same |
| HMR: root `app.tsx` | no visible update within 20 s, no reload | the same |

Routes checked: `/`, `/primitives`, `/philosophy`, `/storage`, `/i18n`, `/repl`, `/contributors`,
`/migration`, `/sf-test` and `/does-not-exist`.

### Kobalte `apps/docs`

| | official | ours |
| --- | --- | --- |
| `pnpm build:libs` (`@kobalte/core` and the other packages) | ok | ok; `@kobalte/core/dist`, 400 files, byte-identical |
| `vite build` (client + SSR + SolidBase prerender of 79 pages + Nitro build + crawl of 78 routes) | ok | ok, same output |
| `dist`: 448 files | — | 126 byte-identical, 269 differ only by embedded chunk hashes, 52 llms `.md` files differ only by the clone's absolute path, the client entry differs (see below) |
| prerendered `.html`/`.xml`/`.txt` (hashes normalized) | 161 | 161 identical |
| client JS + CSS, 446 files: raw / gzip / brotli | 11,242,565 / 1,370,916 / 1,126,778 B | 11,242,565 / 1,370,872 / 1,127,385 B (same raw size) |
| `.netlify` function, 131 files | — | 127 byte-identical, 1 differs only by hashes, `nitro.json` (build date), `main.mjs` (a handler id), `_ssr/server.mjs` (see below) |
| server JS: raw / gzip | 28,168,894 / 3,134,924 B | 28,168,887 / 3,134,915 B (−7 B) |
| deterministic across rebuilds | yes (except `nitro.json`'s date) | yes |
| dev SSR, hydrated DOM, 11 routes | — | identical (see the noise note below) |
| SSR nodes reused by hydration, dev and production | all but one to three per page (e.g. `/select` 5,920 of 5,921, `/` 56 of 59) | the same counts on every route |
| console, production (`vite preview`) | none | none |
| console, dev | Solid diagnostics (`SILENT_HOLD` on navigation), and a Vite optimizer race on the first cold visit to `/select` | the same (see the noise note below) |
| sidebar navigation, Select (pick "Banana"), Dialog open + Escape, Switch, Toast, `history.back()` | works, no reload | the same |
| HMR: example `switch.tsx` | hot update, no reload, header node kept | the same |
| HMR: route `switch.mdx` | hot update, no reload | the same |
| HMR: theme override `solidbase-theme/Layout.tsx` | full reload | the same |

Routes checked: `/`, `/docs/core`, the introduction, `button`, `select`, `dialog`, `switch`, `toast`,
`calendar`, `/docs/changelog/0-13-x`, and `/does-not-exist` (served by the `[...404].mdx` route).

### Server functions

| | official | ours |
| --- | --- | --- |
| primitives, dev: `og:image` GET functions for `/`, `/philosophy`, `/storage` | 200 `image/png` 1200×630; two distinct images | byte-identical PNGs (same SHA-1) |
| primitives, production: the same three, through `dist/server/server.js` | 200, the same PNGs as dev | the same |
| primitives, build: `static-og.ts`, 103 calls | 103 PNGs | 103 byte-identical PNGs |
| test page, dev, both sites: SSR-time call in `<Loading>`, two POST calls, a throwing function | `ssr:10,20,30`; `{"msg":"hello toolchain","n":2,…}` then `n: 4`; a `Date` round-trips; error `boom from server` | the same |
| test page, production (primitives: `server.js`; Kobalte: Nitro `vite preview`) | the same results; the thrown error is sanitized to `Internal Server Error` (HTTP 500) | the same |
| Kobalte: client navigation into the test page (the SSR-time function runs over the wire) | `ssr:10,20,30`, no reload | the same |
| function ids | `greet-a5185a4c`, `fail-a5185a4c`, `renderData-a5185a4c` | the same |

The test page (`src/routes/sf-test.tsx`, added to every clone of a site, the same file
everywhere) has three `"use server"` functions:

- `greet`, which returns an object with a `Date`;
- `fail`, which throws;
- `renderData`, which is read through `createMemo` inside `<Loading>`, so it runs during SSR and
  its value is serialized for hydration.

On Kobalte, `startConfig()` was also changed to `startConfig({ serverFunctions: true })` in every
clone. After the server-function pass, the page and the config change were removed again, and the
other results and the timings are from the unmodified sites. With server functions on, Kobalte's
outputs differ in the same way as without them, plus the random build id in
`_solid_server-functions-client`. The test page's chunks are identical.

## Differences

**1. Template declaration order around `<Show fallback>` (intended).** Both sites compile
SolidBase's default theme from `node_modules`. In it, `components/Header.jsx` has
`<Show when={config().logo} fallback={<span>…</span>}><img …/></Show>` and
`<Show when={hasSidebar()} fallback={<div />}><button …>Menu</button></Show>`. `Layout.jsx` has the
sidebar's `<Show when={mobileLayout()} fallback={<aside …>…</aside>}>` and another logo `<Show>`.
This compiler declares the fallback's templates first, in source order (`DESIGN.md` "Order",
batch 5). `@solidjs/compiler` declares the children's first. On the client, after minification,
pairs of templates swap their declarations and call sites. On the server, the `_tmpl$`/`_v$`
numbering moves the same way. This is the same difference as in
[smail](smail.md#differences) (`TextField.tsx`) and [codeimage](codeimage.md#differences).
Kobalte's client entry keeps the same raw size. The rendered pages are identical, and hydration
reuses the same nodes.

**2. Component spread of a call → thunk (primitives only; upstream 2.0.1 fix).** The primitives
site's official build runs `@solidjs/vite-plugin` 3.0.0 on `@solidjs/compiler` 2.0.0. There, a
spread like `<SocialLinkView {...data()}/>` (SolidBase's `Footer.jsx`) or `{...dataset()}`
(`@kobalte/core` 2.0.0-alpha.4, used by the theme) compiles to `mergeProps(data)`. 2.0.1+ and
this compiler emit `mergeProps(() => data())` (solidjs/solid#4964, as in
[codeimage](codeimage.md#differences)). That is 4 client sites (+24 B, 4 × 6 B) and 4 server
sites. Against the control build (3.0.1 on 2.0.3), the client JS has the same raw size and only
difference 1 remains. Kobalte already runs 2.0.3, so it does not show this difference.

**3. Not toolchain differences.**

- `__SOLID_SECRET__` and the server-function build id are random per build, in both plugins
  (`randomBytes` in `server-functions/index.ts`). Two official builds differ in the same way.
- The clone's absolute path appears in the primitives site's dev SSR (font `@fs` URLs), in
  Kobalte's llms `.md` files (`file="…/src/examples/…"`), and in Nitro's lazy-handler id in
  `main.mjs`. In the primitives site's `server.js`, a pnpm store path comment changed because the
  unfrozen install resolved SolidBase with a different peer set.

**Noise.** These differences varied between runs of the same variant:

- **Order of SolidBase's serialized entries in dev SSR.** On some pages, the order of
  `_$HY.r["…_assets"]` and `_$HY.r["…_fr"]` in the dev SSR's hydration script changes, and on
  Kobalte so does whether a nested `_fr` entry is emitted. Repeated requests to one dev server
  flip the order (the first, cold request differs from warm ones) in both variants. Production
  prerenders are identical.
- **The REPL blocks on the primitives site.** They fetch type definitions and modules from
  jsdelivr and esm.sh, and those requests time out or are aborted at different points.
- **Vite's dependency optimizer on Kobalte.** It discovers `@solid-primitives/*` and
  `@internationalized/*` dependencies on the first cold visit to `/select`. It answers in-flight
  imports with 504 "Outdated Optimize Dep", the route's preload fails, and the page reloads.
  Three paired probes showed this in both variants every time, with the number of failed
  requests varying (15–25).
- **`process.env.PWD`.** SolidBase's `editLink` is computed from `process.env.PWD`, so builds and
  dev servers started from another directory get `editLink: ""`. All compared builds were run
  from the site directory. In the dev checks and the Kobalte timing builds, both variants were
  equally affected.

## Timings

The machine was shared with another agent's Rust builds (load average 5–30 during the rounds
below; an earlier attempt at load 55 was discarded). The rounds were interleaved, alternating
which variant runs first. Each dev round starts from a fresh dependency cache
(`node_modules/.vite` removed). Values are best / median, in ms.

| | official | ours | change (best) |
| --- | ---: | ---: | ---: |
| **primitives** `vite build` total (5 rounds) | 13,593 / 13,820 | 12,960 / 13,178 | −5% |
| — client environment | 6,160 / 6,200 | 5,910 / 5,980 | −4% |
| — SSR environment | 5,250 / 5,270 | 4,940 / 4,960 | −6% |
| dev cold start to "ready" (7 rounds) | 370 / 391 | 369 / 374 | same |
| dev first load of `/philosophy` (`load`) | 989 / 1,005 | 958 / 973 | −3% |
| dev first load (`networkidle`) | 1,668 / 1,683 | 1,636 / 1,655 | −2% |
| **Kobalte** `vite build` total, incl. Nitro and both prerenders (5 rounds) | 15,996 / 16,180 | 15,435 / 15,523 | −4% |
| — client environment | 5,310 / 5,380 | 5,040 / 5,080 | −5% |
| — SSR environment | 4,560 / 4,580 | 4,210 / 4,240 | −8% |
| dev cold start to "ready" (7 rounds) | 396 / 401 | 399 / 403 | same |
| dev first load of `/docs/core/components/button` (`load`) | 1,287 / 1,301 | 1,209 / 1,222 | −6% |
| dev first load (`networkidle`) | 1,820 / 1,835 | 1,743 / 1,755 | −4% |

The primitives build's `static-og.ts` step (103 satori renders) took about 19 s in each variant.
It is not part of the table, because the Solid output only feeds it the arguments.

Most of both builds is MDX and CSS work. Vite's plugin timings put `vite:css` transforms at about
5 s and `vite-plugin-mdx` at about 3 s of the primitives build's environments. Then come the
prerenders, Nitro's two extra builds and its crawl. The Solid compile is a small share, so the
gains are small (−4% to −8% per environment, against −27% in the plugin's benchmark). In dev, the
ready time is Vite's, and the first load gains a little from the faster client transforms.

## Fixes

None needed.
