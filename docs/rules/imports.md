# `imports`

eslint-plugin-solid's rule of the same name (`warn` in every preset), rebuilt on the facts
(`crates/solid_check/src/rules/imports.rs`). The plugin reports `import { X }` from `solid-js` or
`@solidjs/web` wherever its `v2` table places `X` in the other module. Here the table only names
the module a name belongs in, and the rule reports only what TypeScript accepts and is wrong under
Solid 2.0.4:

- **An import that does not link.** No file the module written can load for the importer
  exports the name (`Ask::MissingExport`, a gate the project host answers from its resolver's
  runtime link fact): `import { render } from "solid-js"`, the plugin's whole `v2` suite. A
  module loader throws (`SyntaxError: … does not provide an export named 'render'`), a bundler
  fails the build.
- **In JavaScript that TypeScript does not check** (the coverage fact, `CheckCx::type_scope`,
  known unchecked): elsewhere TypeScript reports the missing export itself (TS2305, TS2724), or
  may (a JavaScript file a checking program can reach through an import, gate-pr34 B).

A name the module written exports is never reported. In Solid 2.0.4 `@solidjs/web` re-exports
`For`, `Show`, `Switch`, `Match`, `Loading`, `Errored`, `Reveal`, `Repeat`, `untrack`, `getOwner`,
`Hydration`, `NoHydration` and `dynamicComponent` from `solid-js`: importing them from
`@solidjs/web` is the same binding, a working import, and the plugin's report of it is style
only (gate-pr34 A).

The message is the plugin's (`Prefer importing render from "@solidjs/web".`).

## The runtime link fact

"Does not link" is a claim about the module that runs, so it is answered for the files a loader
loads, not for the graph the checker resolves for analysis (one condition set with `solid` first,
TypeScript's `paths` and `.js` → `.ts` mapping, workspace packages read as their sources:
sol-pr34 1). `Resolver::runtime_export` (`solid_resolve`'s `src/runtime.rs`) reads the installed
packages themselves and answers **exported**, **missing** or **unknown with a reason**, and the
rule reports only on *missing* (and fixes only into *exported*):

- **Every installed copy.** `solid-js` is looked up in the `node_modules` of every ancestor of
  the importer (and of each package module that imports it): Node loads the nearest, a build
  that dedupes loads the root's. All of them must agree.
- **Every condition set.** A package's `exports` entry is expanded to every file some set of
  conditions selects (`browser`, `node`, `worker`, `deno`, `development`, a custom one: for
  `solid-js` 2.0.4, six builds). `types` and `require` select nothing an `import` loads. All
  of them must agree, so the answer does not depend on `--platform` or `--conditions`.
- **Each module and name once.** Modules are summarized once (D8), each (module, name) is
  answered once, on an explicit stack: a shared `export *` graph costs its modules, not its
  paths (sol-pr34 3).

Unknown, so silent (`RuntimeUnknown`):

| Reason | What |
| --- | --- |
| `transformed` | the importer is a TypeScript dialect (`.ts`, `.tsx`, `.tsrx`, even under `// @ts-nocheck`): its compiler erases the imports it finds unused or used as types only, so the import may not exist at run time (sol-pr34 4) |
| `typescript-emit` | some config of the workspace may make TypeScript hold JavaScript files and emit them (`checkJs`; `allowJs` that is not beside `noEmit: true`, on a command line too; a config that turns `noEmit` off), as CommonJS for one, where a missing name is `undefined`, not an error; or the workspace's configs are not all known |
| `path-mapping` | a `paths` pattern or a `baseUrl` of a `tsconfig.json`/`jsconfig.json` above the importer (or of a config one references) may redirect the specifier in a build that applies them |
| `workspace-package` | the package's real files lie outside `node_modules`: sources a build compiles |
| `manifest` | the package has no `exports` (`main`, `module` and `browser` differ by tool), or its entry is a pattern, an array, `null`, or matches nothing for some condition set |
| `browser-field` | a `browser` field object (the package's or the importer's) may replace the module in a browser build |
| `format` | a module on the way is not provably an ES module (`.cjs`, `.js` outside `"type": "module"`): its names come by CommonJS interop (sol-pr34 2) |
| `file` | a re-export names a file that is not one as written (no loader searches extensions for an ES module) |
| `specifier` | `#imports`, a builtin's name, a URL, a package importing its own name |
| `conditions` | the copies or the builds disagree |
| `ambiguous-star`, `cycle` | two `export *` provide the name; the re-exports lead back |
| `not-installed`, `unreadable`, `not-attested` | no copy to read; a module that does not parse or is over 1 MB; a resolver that reads no packages (`--no-packages`) |

Silent too: a bundler alias the host forwarded that may redirect a Solid specifier
(`CheckCx::solid_host`), type-only specifiers, default and namespace imports, `export … from`,
and the compile's own checks (`check()`, the Vite plugin's `checks`: no project host answers the
gate).

Not seen (the checker has no fact for them; a report there can be wrong): an alias the host did
not forward, an import map, a loader hook, a transpiler other than TypeScript that rewrites
JavaScript modules to CommonJS (Babel, a bundler that only warns on a missing export), and
`node --preserve-symlinks` with diverging copies of a package.

## The fix

Offered when the file has a value import of the preferred module and `import { X }` from it
links there (`Ask::ExportedBy`, the same fact). It moves the specifier as written (`render as
r`, `"useHead" as h`):

- alone in its declaration: the declaration's module is rewritten (quotes, comments and
  attributes kept);
- otherwise it leaves its braces (`fix::remove_specifier`, with its own comma) and joins the
  preferred module's first named import, or a new declaration before this one when that module
  is imported without braces.

Never around a comment (sol-pr34 5): a move is not offered when a comment stands inside the
declaration the specifier leaves, inside the one it joins, or before a new declaration. A
comment there may be about the specifier or about its neighbour, and the comma that leaves with
the specifier may stand on either side of it.

The original never linked, so there is no behaviour to keep but the import's intent. Two names
moved out of one declaration have overlapping fixes; fix-all takes them in two passes.

## Evidence

- `crates/solid_equiv/tests/imports.rs`, against Node and the installed 2.0.4 packages:
  - 20 probes: each reported import fails to link before its fix; each fix links, and every
    moved binding `===` the preferred module's export; each silent re-export links to
    `solid-js`'s same export; comments withhold the move;
  - 30 projects (sol-pr34's reproducers and the shapes that share their causes: `paths`, a
    referenced config, `baseUrl`, a `.ts` sibling, a workspace package, CommonJS behind a star,
    by name and as a dependency, ambiguous and cyclic stars, every export form, conditions, no
    `exports`, `browser` fields, an `imports` map, two installed copies, `allowJs` and emitting
    configs, an untyped package), each run under plain Node, `--conditions=browser` and
    `--conditions=development`: a report never links under any, a fix links under all, and
    each silent project's actual links are asserted;
  - a ladder of shared stars (2^levels paths) answered in steps linear in its modules.
- `crates/solid_resolve/tests/runtime.rs`: the fact's answers, each unknown's reason,
  invalidation, and exact step counts at n, 2n and 4n (chains, a wide module, the ladder, two
  builds, many names; a chain of 20,000).
- `crates/solid_check_cli/tests/cli.rs`: the same reports by default, with `--no-types`, with
  `--eager-packages` and with each file alone (opus-pr34 2, 3); JavaScript a TypeScript program
  may hold; another copy of `solid-js` under `@solidjs/web` (opus-pr34 1).
- `crates/solid_project/tests/checks.rs`: the host's answers come from the fact alone, each
  (module, name) asked once; linear in reported specifiers. `tests/summaries.rs`: the graph
  query against the path walk it replaced, on random graphs.
- `crates/solid_check/tests/imports.rs`, `tests/fix.rs`: every question per dialect and pragma,
  every fix's text and every comment layout that withholds it, eslint-plugin-solid's `v2` suite.

| Input | candidates (plugin's table, value specifiers) | solid-check |
| --- | ---: | ---: |
| codeimage `bba0b86` | 0 | 0 |
| smail `bcd543d` | 0 | 0 |
| corpus (5,384 files), Solid 2.0.4 installed | 20 | 0 |

The corpus's 20 are `For`, `Show`, `Loading`, `Errored`, `Repeat`, `NoHydration` and
`dynamicComponent` imported from `@solidjs/web` in `.ts`/`.tsx` files: working re-exports, in
files TypeScript checks. (An earlier injection run moved names in the corpus's TypeScript files
under `// @ts-nocheck`; the rule no longer answers for a TypeScript dialect, so that run says
nothing of this version.)

## Cost

One pass over the import declarations (`CheckCx::import_declarations`, built once per document);
each candidate O(1). The host asks the resolver's fact once per (module, name) of a file; the
resolver reads each package module once per process (for Solid 2.0.4, the six builds of
`solid-js`, the six of `@solidjs/web` and the four of `@solidjs/signals`, on the first
candidate in an unchecked JavaScript file; none otherwise). `solid-check --no-types`, release
build, wall clock, stub packages:

| | 8,000 | 16,000 | 32,000 |
| --- | ---: | ---: | ---: |
| one declaration | 0.07 s | 0.13 s | 0.26 s |
| one per declaration | 0.06 s | 0.12 s | 0.23 s |
| two per declaration, a line comment between | 0.05 s | 0.08 s | 0.16 s |

A name missing behind shared stars (two modules per level, each with a star to both of the
next; sol-pr34 3 measured more than 12 s at 45 modules):

| modules | 25 | 45 | 129 | 1,025 |
| --- | ---: | ---: | ---: | ---: |
| rule on | 0.014 s | 0.011 s | 0.014 s | 0.047 s |
| rule off | 0.006 s | 0.006 s | 0.006 s | 0.006 s |

Scaling catalog: `siblings/solid-specifiers@nocheck`, `solid-declarations`, `solid-pairs`,
`solid-reexports`; and, for the graph's own export query (`solid_project::query`, which every
cross-module rule reads), `siblings/modules-star-chain@graph`, `modules-named-chain`,
`modules-star-wide` and `modules-star-ladder`. The resolver's fact reads the disk, so its cost
is held by exact step counts instead (`crates/solid_resolve/tests/runtime.rs`).
