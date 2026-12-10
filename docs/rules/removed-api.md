# `removed-api`

eslint-plugin-solid 0.20.1's rule: Solid 1.x APIs and forms that Solid 2 removed or renamed.
Error in `solid/v2` and `solid/v2-strict` (the default), off in `recommended`/`typescript`.
Rebuilt on the facts (`crates/solid_check/src/rules/removed_api/`): the rule decides nothing of
its own. It reports only code that fails under Solid 2.0.4, and only where TypeScript does not
report it first (D12). One id, three parts with disjoint spans (import specifiers and module
literals; attributes; a context's `.Provider` tag name).

## The API part (`api.rs`)

The plugin's table of 1.x names gives the message; the facts decide whether to report:

- **A 1.x name imported from `solid-js` or `@solidjs/web`** (`createResource`, `Suspense`,
  `onMount`, `batch`, `equalFn`, ...): reported only where the import is proven not to link,
  the runtime link fact `solid/imports` reads (`Ask::MissingExport`, answered by the project
  host from `Resolver::runtime_export`: every installed copy, every `exports` condition set).
  A name the module still exports is never reported: `mergeProps` from `@solidjs/web`, the
  compiler's spread helper, links and works (gate-pr32 4). No export list is kept here.
- **Only a name the module keeps a use of** (`CheckCx::import_use`, sol-pr32 1). A missing
  export fails where the import is linked. A build that leaves Solid external (Vite's server
  build, a library build) first drops every import whose binding it finds unused, and Vite's
  module runner (Vitest) reads a name only when the code runs. So a name is reported only
  where the module itself keeps a value use of it (import retention,
  `solid_semantic::retained`) that may run in the host's build (mode reachability, and the
  host's build fact `CheckCx::module_build`: both builds when the host does not know which
  one loads the module). Silent: an unused import, a JSDoc-only use, a use behind
  `import.meta.env.*` or `process.env.*`, a use in a function, class or variable nothing kept
  reads, in a bare statement with no effect, or under `/*#__PURE__*/`.
- **A 1.x subpath** (`solid-js/web`, `solid-js/store`, `/h`, `/html`, `/universal`): one report
  per declaration, at the module literal, whatever it imports and in every form (named,
  default, namespace, side effect; gate2-pr32 3). Only where no installed copy's `exports`
  names the subpath and no pattern could (`Ask::MissingModule`, from the new
  `Resolver::runtime_module`: Node's `ERR_PACKAGE_PATH_NOT_EXPORTED`, Vite's `Missing
  "./web" specifier`). Used or not: a build that drops the names keeps the module's import
  (`import "solid-js/web"`), and Vite resolves it before it drops anything.
- **Every copy the workspace holds** (sol-pr32 2). The runtime facts answer for every installed
  copy of the package in the workspace's `node_modules` directories, not only those above the
  importer: a bundler that dedupes Solid resolves it from its own root, which may be a
  sibling app with its own copy. Copies that disagree (one still has `./web`, or still exports
  the name) leave the answer unknown: silent. pnpm's links to one real copy are one copy.
- **TypeScript.** It reports each of these itself where it checks the file (TS2305, TS2724,
  TS2307): reported in a file known unchecked (the coverage fact); where coverage is unknown,
  only when the type layer answers `Ask::Checked` no; never in a checked file. The runtime
  facts answer only for JavaScript that runs as written (a TypeScript dialect erases unused
  imports: unknown), so in practice: `.js`/`.jsx` that no TypeScript program checks or emits.
  A program that holds the file without checking or emitting it (`allowJs`, `checkJs: false`,
  `noEmit`) changes nothing: reported.
- **An editor's inferred project** (sol-pr32 3). In an editor, a JavaScript file no
  `tsconfig.json` or `jsconfig.json` holds is checked by TypeScript's inferred project when the
  editor's own setting says so (VS Code's `js/ts.implicitProjectConfig.checkJs`), which no
  file of the workspace holds. The language server reports in such a file only when the
  editor said its inferred project does not check JavaScript (the VS Code extension forwards
  the setting; another client sets `typescript.inferredCheckJs`). Not told: unknown, silent.
  `solid-check` has no editor: as `tsc -p` of every config.
- **The host's resolution is the build's** (`CheckCx::solid_host`): a bundler alias the host
  forwarded that may touch a Solid specifier makes the rule silent. Vite's
  `"solid-js/web": "@solidjs/web"` makes the 1.x import build (gate2-pr32 4). The Vite plugin
  forwards the build's aliases (string, regular expression, custom resolver). `solid-check`
  and the language server read no Vite config: copy such an alias into `solid-check.json`'s
  `render.aliases` (string mappings), or the import is reported though it builds. Where the
  host's own resolver sends a Solid specifier elsewhere (`Resolver::solid_redirects`: a
  `tsconfig.json` `paths` pattern, a workspace package or a linked directory of that name, a
  `browser` field), nothing is proven either.

Without a project host (the compile's `check()`, the Vite plugin's `checks`) nothing of this
part is reported: the gates are never answered.

**Fix.** Only `equalFn` → `isEqual` (both `a === b`), and only where `isEqual` from the same
module is proven to link (`Ask::Renamed`). The local name is kept (`isEqual as equalFn`); only
the imported name's token is rewritten, so comments stay. Everything else is reported with no
fix: `getObserver` is `null` where 2.0 does not track (an effect's apply phase too); `flush`,
`onSettled`, `merge`, `snapshot` behave differently (the message says how); a moved module's 2.x
functions are not the 1.x ones (`createStore`'s setter, `reconcile`'s signature).

## The JSX part (`jsx.rs`)

The DOM and SSR backends refuse the removed 1.x attribute forms (`classList`, `on:`,
`oncapture:`, `attr:`, `bool:`, `use:`) with `solid/removed-attribute`. The rule renames that
verdict (FACTS.md V): the compiler's own (`solid_plan::effective::Verdict::RemovedAttribute`,
read through `CheckCx::render`), with the compiler's message and no fix.

- **The mode** (`CheckCx::host_modes`): what the host says the project builds,
  `solid-check.json`'s `render.generate` (and `hydratable`), the command line's `--render` or
  the editor's `render` setting, else what the root's Vite config proves of Solid's plugin
  (`solid_project::builds::compile`), for the CLI and the language server; the compile's own
  options in `check()`. `dom` and `ssr` read that backend's verdicts (both hydration modes when
  `hydratable` is not given: reported where both refuse). A Vite config read whole, with
  Solid's plugin compiling each build for itself, is both (`OutputMode::Web`): reported where
  the DOM and the server refuse it. `universal`:
  nothing (a universal renderer's elements take the props as written: `<view classList>` sets
  classes with `@solidjs/universal` 2.0.4, gate-pr32 1). `dynamic`: the DOM's verdicts over
  plans built for that element list (`check()`), nothing over plans built otherwise (the
  project store plans for the DOM). Unknown output: nothing.
- **What the backend lays out.** Only an element the mode emits: SSR drops a `children`
  attribute's JSX beside content, so nothing is reported there (it renders `<div>ok</div>`,
  gate-pr32 3). One exception, the compile's own: the DOM renders none of a `<noscript>`'s
  children and still refuses a removed form in them (through native elements alone), so it
  is reported there too. Every refused attribute is reported, not only the compile's first.
  A tag longer than 64 bytes is cut in the message (`<x-very-long-…>`): every report of an
  element names its tag.
- **One output mode per project.** `render.generate` is one value: a DOM project with a
  subtree another plugin instance compiles for a universal renderer has that subtree's
  `<mesh on:click>` reported once `generate` is `"dom"`. Leave `generate` unset (this part
  off) or use `"dynamic"` there.
- **JSX is read in `.jsx` and `.tsx`.** JSX in a `.js` file is a `solid/parse` error in the
  checker, whatever the build's Babel accepts.
- **One owner** (`CheckCx::host_compiles`, a new host fact): a compile reports its own
  `solid/removed-attribute` error, at any level of the rule; the rule reports only in a
  check-only host (`check()`, `solid-check`, the language server).
- **TypeScript** (`report_where_accepted`, TS2322): where TypeScript checks the file it rejects
  each form on a known element (`Property 'classList' does not exist`), so the rule asks the type
  layer and reports only where TypeScript reports no TS2322 in the attribute: a hyphenated name
  (`on:unit-event`, which TypeScript admits), an element whose spread is `any`, the second
  removed form on one element (TypeScript names the first excess property only). In a file
  TypeScript does not check: reported, unasked. Nothing in server-only code.

## The context part (`provider.rs`)

Solid 2.0.4's `createContext` returns the provider itself, a function with `id` and
`defaultValue`: it has no `Provider`. `<Theme.Provider value={…}>` compiles to
`createComponent(Theme.Provider, …)`, which calls `undefined` and throws wherever the element is
created (eslint-plugin-solid's invalid #25 and #26; the 2026-12-09 twins `ctx-025`, `ctx-026`,
on the official compiler and ours, client and server). Reported at the opening tag's name, no
fix (the message says to write `<Theme value={…}>`, and that Solid 2 has no `Provider` to
render or call, not when a throw comes: an argument may throw first). Not in code no build runs
(`if (false) …`). The facts:

- **The context** (syntax, imports): a module-level `const`, not exported, whose initializer
  calls a value import of `createContext` from `solid-js` under any local name, where the host
  attests the specifier Solid's (`Host::resolves`: no alias or resolver redirect).
- **Nothing gives it a `Provider`**: every value reference to the binding is a JSX tag name or
  the argument of Solid's `useContext`; no member write, export, or call that receives it. A
  module-level `const` alias (`const Alias = Theme`, chains too) is the same object: its
  initializer counts as a reference, and the alias's own references are read the same way;
  reported only where every member of the group is fully read (review-a, `Alias.Provider`).
- **TypeScript** (TS2339, `report_where_accepted`): with Solid's types the member is
  TypeScript's error where it checks the file; reported in a file it does not check, elsewhere
  only where the type layer says TypeScript reports nothing at the member (a context typed
  `any`).

Silent: an exported context, one handed to a call or written to, an alias that touches
`solid-js`, a `createContext` from another module.

## Runtime agreement

`crates/solid_equiv/tests/removed_api.rs` (Node and Vite over the installed 2.0.4 packages):

- every reported import fails to link or to resolve under Node's browser and node conditions
  and in Vite's browser (production, development) and server builds; each fix links to
  `solid-js`'s own `isEqual`, which agrees with `(a, b) => a === b` on numbers, `0`/`-0`, `NaN`,
  shared and distinct objects, strings, `null`/`undefined`; every silent probe links;
- with Solid external (Vite's server build as it is by default), a reported name is one the
  build's output still imports, which Node then fails to link, and a silent one (15 shapes:
  unused, behind `import.meta.env.SSR`, JSDoc only, in dropped code) is gone from the output,
  which runs; a 1.x subpath fails in every form;
- a workspace whose app has its own copy of `solid-js` with `./web`, built from the app with
  `resolve.dedupe`: the shared package's `solid-js/web` import builds and runs, and is not
  reported; with the hoisted 2.0.4 alone the build fails, and it is;
- every reported attribute is the configured compile's refusal at the reported span; the SSR
  probe renders `<div>ok</div>`; the universal probe renders `<view class="active"><circle
  class="round"></circle><text>caption</text></view>` and its listener runs.

`crates/solid_diff/tests/checks.rs` (`removed_api_is_the_removed_attribute_error`): on every
input and the corpus, in DOM, SSR (each hydratable or not), universal and dynamic output,
`check()` reports nothing where the compile succeeds and reports the compile's refusal where it
refuses (in-repo: 86 refusals; with the corpus: 158). `crates/solid_compile/tests/removed_api.rs`
holds the gates' shapes.

## TypeScript

`tools/types/solid_types_tsrs/tests/removed_api.rs`: the rule through the project store with
the type layer, on Solid 2.0.4's types. `tsc` 7.0.2 reports TS2322 on each of the six forms on
a known element, in TSX and in checked JSX (silent there), and nothing on `on:unit-event` or
beside an `any` spread (reported).

## Cost

Linear. One pass over the import declarations; the runtime facts answer each (module, name)
and each (directory, module) once. The render facts only for an element whose attribute names
a removed form, the verdicts read once per element and mode. Import retention is one walk of
the module and one propagation over its references, asked only for a candidate. Catalog shapes
`siblings/removed-{names,declarations,modules,attributes,elements}@nocheck`; the reported shapes
(which every web compile refuses) in `solid_check`'s `removed_api_scales`, and
`siblings/removed-native-attributes@nocheck`, a native element whose tag grows with its
removed forms: the render facts keep one copy of the tag per element (each verdict once held
its own, sol-pr32 4), whose bytes are charged to the work counter so the gate's
`verdict-tag-copy` mutant shows a copy per verdict. `solid_check`'s `render_facts_bytes` test
measures the allocated bytes themselves, with the rule off and on.

## Known misses

- Re-exports (`export { createResource } from "solid-js"`), namespace members
  (`S.createResource`), `require`, `import()`.
- 1.x names outside the plugin's list (`requestCallback`, `$RAW`, ...).
- `<Ctx.Provider>` where the context is exported, handed to a call, or written to (another
  module may give it a `Provider`), or comes from a module other than `solid-js`.
- Anything in a TypeScript dialect, in JavaScript a TypeScript program may check or emit, under
  a path mapping or an alias that touches Solid, or without installed packages (`--no-packages`).
- A 1.x name the module keeps no proven use of, though a build that links every import fails
  on it all the same (Node, a bundle that includes Solid): an unused import, a use behind a
  condition a build may fold, a use reached only through a top-level call of a local function
  or `new` of a local class, JSX in a statement of its own.
- A workspace that holds another copy of the package which still has the name or the subpath.
- In the language server: a JavaScript file no config holds, when the editor did not say what
  its inferred project checks; any JavaScript file when the client registers no file watcher
  (the coverage is then unknown).
- JSX nested deeper than the facts' depth gate (about 250 levels): the render facts answer
  nothing there.
- Dynamic output in the CLI and the language server (the store plans for the DOM).
- JSX the backend lowers but does not emit, in a module it refuses anyway once the form is
  gone (`solid/internal`: a `children` attribute's JSX beside content on the DOM, a void
  element's children, a spread element's `children` on the server).
- Imports and JSX in server-only code (the compile refuses a removed form in a `"use server"`
  function's JSX too).

## Corpus

`solid-check` with the type layer (`tools/types`), `render.generate: "dom"`, only this rule:
0 reports. The corpus has no JavaScript file with a removed form; its 36 removed attributes in
TSX were asked of TypeScript (17 answered "TS2322 there", 19 unknown: no program could be built
without the projects' `node_modules`) and its 1.x imports have no installed packages to answer
from.
