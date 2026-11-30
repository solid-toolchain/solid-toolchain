# Real app: codeimage

The toolchain's Vite plugin and compiler on a second real MIT app, against the official
`@solidjs/vite-plugin` 3.0.1 as the app pins it, with everything else identical. Tested
2026-12-01 at toolchain `622b4bd`.

**Result: no breakage and no unexplained difference.** The app's test suites give the same 577
results, and the renderer and CLI suites (which run the `render` build) give the same 405. In the
browser, every screenshot (15 in production, 17 in dev) and the exported PNG are byte-identical.
Interactions, console output and HMR behave the same. The output differs in two ways, both
explained:

1. In the 8 modules with a lowered `<Show>` whose `fallback` attribute comes before its
   children, templates are declared in source order. This is the compiler's intended order.
2. A component spread of a zero-argument call compiles to a thunk (4 client sites, 1 server
   site, all in `@kobalte/core`). This is an upstream fix from `@solidjs/compiler` 2.0.1. The
   official build lacks it only because the official plugin resolves `@solidjs/compiler`
   **2.0.0** in this lockfile.

Against a control build (the official plugin forced onto `@solidjs/compiler` 2.0.2), only (1)
remains. Builds are 6% faster (the client environment 10%), and tests and dev start are on par.
No fix was needed.

## The app

[riccardoperra/codeimage](https://github.com/riccardoperra/codeimage) at `bba0b86` (MIT, `LICENSE`
checked), app `apps/codeimage`. It is a code-screenshot editor: a pnpm monorepo with catalogs and
nine workspace packages. The app has 229 `.tsx` files and about 75k lines of `.ts`/`.tsx` under
`src/`, plus 37 `.tsx` files in the workspace packages. It exercises:

- `solidPlugin()` for the SPA, and `solidPlugin({ ssr: true, solid: { hydratable: false } })` in
  the `render` mode. `packages/render`'s build runs that mode on `src/render/entry-server.tsx`
  (`ssr.noExternal: true`, 64 chunks) to render saved projects in Node. That build is part of
  the repository's normal `libs:build`.
- vanilla-extract (`@vanilla-extract/vite-plugin` 5.2.1) **before** the Solid plugin:
  `unstable_mode: 'transform'` in the SPA, and `emitCss` with a plugin filter that names
  `solid` in `render` mode.
- `packages/ui`, compiled by its own rollup build, which calls `transformAsync` from
  `@solidjs/compiler` directly (catalog pin 2.0.2), followed by Babel.
- `@solidjs/router` 2.0.1 `createRouter` with lazy pages (Dashboard, UnifiedEditor, NotFound),
  `intentPreload`, and redirects through `onSettled` + `navigate`.
- Heavy stores (`statebuilder` 0.9.0-alpha.1), CodeMirror 6 (`solid-codemirror` 3.0.0), Kobalte
  2.0.0-alpha.5 and `@codeui/solid` 0.2.0, which are compiled from their JSX sources. It also uses
  i18n with four locales, MSW mocks, a mock Auth0 client, Web Workers, and PNG/video export.
- 78 vitest files in the app (`solid({ ssr: true })`, node environment).

Versions: solid-js 2.0.3, `@solidjs/web` 2.0.3, Vite 8.3.8, Rolldown 1.3.2, vitest 4.1.12, pnpm
12.18.0 (the app's pin), Node 26.13.0, Chromium 159 (Playwright 1.65.1 headless). Apple Silicon.

## Setup

- **Official:** the app as cloned, with `pnpm install --frozen-lockfile`. Note that the official
  plugin's own `@solidjs/compiler` dependency resolves to **2.0.0** in the app's lockfile. The
  `solid2` catalog's 2.0.2 pin reaches only `packages/ui`, which depends on it directly.
- **Ours:** a copy of the app with only `pnpm-workspace.yaml` changed. The catalog's
  `@solidjs/compiler` entry points at this repository's compiler, so `packages/ui` compiles with
  it too:

  ```yaml
  catalogs:
    solid2:
      '@solidjs/compiler': 'link:<toolchain>/packages/compiler'
  overrides:
    '@solidjs/vite-plugin': 'file:<pack>/yumemi-thomas-solid-toolchain-vite-plugin-0.0.0.tgz'
    '@solidjs/compiler': 'link:<toolchain>/packages/compiler'
    '@yumemi-thomas/solid-toolchain-compiler': 'link:<toolchain>/packages/compiler'
  ```

  The plugin is a `pnpm pack` tarball, for the reason given in [smail](smail.md#setup): a link
  would resolve the workspace's Vite 8.3.5 instead of the app's 8.3.8. Because the install is
  unfrozen, a few TanStack packages of `apps/website` (Solid 1.x, not tested here) moved a patch
  version. Nothing the tested app loads changed.
- **Control:** a third copy that overrides only `'@solidjs/compiler': 2.0.2`, so that the
  official plugin runs on the catalog's version. It was used to attribute the output
  differences.
- **Both:** two changes that have nothing to do with Solid.
  - `scripts/vercel-output-build.ts` uses `rmdirSync(dir, { recursive: true })`, which Node 26
    removed, and that stops the dev server from starting. It is patched to `rmSync(…, { force:
    true })` in every copy.
  - A `.env.development.local` holds the app's own `make-env` defaults (`VITE_ENABLE_MSW`,
    `VITE_MOCK_AUTH`), so dev runs offline against MSW. Production builds use no env file, as
    in CI.

Each variant ran, in order:

1. `pnpm libs:build`. This builds the workspace packages, including `packages/ui` through the
   compiler and the `render` SSR build through the plugin.
2. The app's vitest suite, plus `@codeimage/render` and `@codeimage-app/cli`, which test the
   `render` output.
3. `vite build`.
4. Headless Chromium against `vite` dev and against `vite preview`.

## Results

| | official | ours |
| --- | --- | --- |
| app vitest (78 files) | 577 passed | 577 passed, same names and statuses |
| `@codeimage/render` vitest (9 files, renders through the `render` build) | 200 passed | 200 passed, same names and statuses |
| `@codeimage-app/cli` vitest (14 files) | 205 passed | 205 passed |
| `libs:build` (incl. `packages/ui` and the `render` SSR build) | ok | ok |
| `vite build` (2,709 modules) | ok | ok, same warnings (chunk size, 1 × `INEFFECTIVE_DYNAMIC_IMPORT`, 2 externalized Node builtins) |
| app `dist`: 182 files | — | 169 byte-identical, 11 differ only by embedded chunk hashes, 2 differ (see below) |
| app JS, 136 files: raw / gzip | 9,081,928 / 2,425,763 B | 9,081,952 / 2,425,773 B (+24 / +10 B) |
| app CSS, 9 files | 199,766 B | 199,766 B, identical |
| `render` build, 83 files | — | 82 identical, `entry-server.js` differs (see below) |
| `render` JS, 80 files: raw / gzip | 1,667,995 / 574,303 B | 1,668,001 / 574,305 B (+6 / +2 B) |
| `packages/ui` dist, 270 files | — | 269 identical, `SvgIcon.js` differs (see below), −1 B |
| dev: editor, typing in CodeMirror, theme (Dracula, Light filter, GitHub Light), frame radius, language → Rust, command palette, Export → PNG download, Animate, settings → Italian | works | the same; 17 screenshots and the exported PNG (680,604 B) byte-identical |
| dev: logged in (mock auth): dashboard, New → `/<id>` editor, edit, autosave (MSW `PUT`), back | works | the same |
| dev: `/404`, `/does/not/exist` → `/404` | works | the same |
| production (`vite preview`): the guest steps above, `/404`, the redirect | works | the same; 15 screenshots and the PNG byte-identical; identical console |
| dev console (cold loads, every screen, HMR pages) | 4,547 `STRICT_READ_UNTRACKED` (app code), plus `EFFECT_RELAY_TEAR` and other app diagnostics, no page errors | the same messages and counts; one location differs (see below) |
| HMR: leaf `shell/Header.tsx` | hot update, no reload, editor node and text kept | the same |
| HMR: `UnifiedEditor/harness.tsx` (owns the page state) | hot update, no reload, the editor remounts, text kept (it lives in the store) | the same |
| HMR: route `NotFound/NotFoundPage.tsx` | hot update, no reload | the same |

The screenshots were compared byte for byte and with `pixelmatch`. Console output was compared
after normalizing `?t=`/`?v=` query strings, UUIDs and MSW timestamps. HMR was checked by
writing a marker into the file, waiting for it in the DOM, checking a `window` marker (no full
reload) and a marker on the `.cm-editor` node (no remount), then reverting the file.

## Differences

**1. Template declaration order around a lowered `<Show>` (intended).** In production
compiles, a `<Show>` with only `when` and `fallback` is lowered to a ternary. When its `fallback`
attribute comes before its children in the source, this compiler declares the fallback's
templates first. It lays roots out in source order, and a lowered `<Show>`'s consequent comes
after the roots in its attributes (`DESIGN.md` "Order", batch 5). `@solidjs/compiler` declared
the consequent first. Bare compiles of all 259 non-test `.tsx` files of the app and `packages/ui` with
2.0.2 and with this compiler differ in 8 modules, only in production `dom`/`ssr`. Dev output is
identical. The 8 modules are:

- `components/Frame/FrameSignature.tsx` (client and the `render` build)
- `components/WhatsNew/Nudge.tsx`
- `controls/SavedSignatures.tsx`
- `shell/SettingsDialog.tsx`
- `shell/export-styles/choice-fields.tsx`
- `theme-styles/ModeIcon.tsx`
- `variants/sidebar/Rail.tsx`
- `packages/ui`'s `Icon/SvgIcon.tsx`

For example, `ModeIcon.tsx` is
`<Show when={props.dark} fallback={<><circle …/><path …/></>}><path d="M21 12.8…"/></Show>`, so
the sun's templates now come before the moon's.

After minification, five of these modules change the bundle. Three swap a pair of templates
(`FrameSignature`, which also changes the `render` build, `SettingsDialog` and `Nudge`).
`ModeIcon` rotates its three SVG templates, and `SavedSignatures` permutes seven of its eight.
Each change also renames the call sites, and nothing else changes. The other three only renumber `_el$` locals, which the minifier renames
anyway. `packages/ui` is not minified, so `SvgIcon.js` shows `_el$` ↔ `_el$2` with the same
shared template (−1 B). `UnifiedEditor` and `entry-server.js` keep the same raw size against
the control.

**2. `<C {...fn()} />` compiles to a thunk (upstream fix in 2.0.1).** The difference is in
`@kobalte/core`'s toast region,
`<Polymorphic as="div" role="region" … {...topLayerAttr()} {...others} />`, and in three
similar call spreads in the editor chunk. `@solidjs/compiler` 2.0.0 emits
`mergeProps({…}, topLayerAttr, others)`. 2.0.2 and this compiler both emit
`mergeProps({…}, () => topLayerAttr(), others)`. This is upstream's 2.0.1 fix `90109a7`
(solidjs/solid#4964): `mergeProps` memoizes a function source, and a memo calls its compute
with the previous value, so 2.0.0 called `fn` with the props it returned last time. The +24 B
on the client (4 × 6 B, in `index` and `UnifiedEditor`) and the +6 B in `entry-server.js` are
this change. Against the 2.0.2 control, `index` is identical and the app's JS has the same raw
size. In this app, `topLayerAttr` ignores its argument, so behavior does not change.

**3. One dev diagnostic location (the plugin's documented difference).** On the `/404` redirect,
`ASYNC_OUTSIDE_LOADING_BOUNDARY`'s owner frame `div.children` in `Scaffold.tsx` is reported at
`21:7` (ours) instead of `15:7` (official). Line 21 is `{props.children}`, and line 15 is the
`{...createPlatformProps()}` spread before it. The fork takes `sourceNames.locations` from the
source. The official chain approximated them through the composed map of its passes (vite-plugin
README, "Locations are in the source"). The other 4,547 located warnings report the same
positions.

**Noise, not differences.** One `ASYNC_WATERFALL` warning (a runtime heuristic over measured
async durations, "217ms serialized") appeared in one of ours's first cold loads, at load
average ≈ 33. It did not appear in 10 further interleaved cold loads (5 per variant, load 6–9),
nor in any other run of either variant. MSW timestamps and the interleaving of two warnings
during the `harness.tsx` HMR update vary between runs. The dev server log differs only in these
and in the "ready in" time.

## Timings

The machine was shared with Rust builds (load average 8–18 during the timed rounds). The numbers
come from interleaved rounds that alternate which variant runs first. Each dev round starts from a
fresh dependency cache (`node_modules/.vite` removed), and "editor" waits for CodeMirror's
`.cm-content`. Values are best / median, in ms.

| | official | ours | change (best) |
| --- | ---: | ---: | ---: |
| `vite build` total (3 rounds) | 1,420 / 1,509 | 1,329 / 1,385 | −6% |
| — client environment (Vite's "built in") | 866 / 949 | 782 / 832 | −10% |
| `vite build --mode render` total (3 rounds) | 1,139 / 1,225 | 1,107 / 1,176 | −3% |
| app vitest, wall (3 rounds) | 1,516 / 1,862 | 1,535 / 1,948 | same |
| — vitest "Duration" | 1,270 / 1,600 | 1,290 / 1,660 | same |
| dev cold start to "ready" (7 rounds) | 191 / 222 | 190 / 218 | same |
| dev first load of `/` (`load` event) | 1,343 / 1,482 | 1,365 / 1,502 | same |
| dev first load of `/` to the editor visible | 3,153 / 3,400 | 2,752 / 3,301 | −13% (median −3%) |

Most of the 1.4 s build is config loading (vanilla-extract, `vite-tsconfig-paths`) and Rolldown
work on 2,709 modules, the bulk of them CodeMirror, Prettier plugins and Kobalte. The JSX share
is smaller than in the plugin's benchmark, so the gain is smaller (−10% on the client
environment against −27% there). Vitest runs 78 files of mostly plain `.ts` stores, which the
fork's hook filters send to `solid:scripts` or skip. Its time is dominated by module import, so
it does not move. In dev, ready time is Vite's and does not move. The editor-visible time has a
noisy median (it waits for the dependency optimizer and a reload), so only the best is clearly
lower.

## Fixes

None needed.
