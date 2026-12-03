# `imports`

eslint-plugin-solid's rule of the same name (`warn` in every preset), rebuilt on the facts
(`crates/solid_check/src/rules/imports.rs`). The plugin reports `import { X }` from `solid-js` or
`@solidjs/web` wherever its `v2` table places `X` in the other module. Here the table only names
the module a name belongs in, and the rule reports only what TypeScript accepts and is wrong under
Solid 2.0.4:

- **A broken import.** The module written, as the importer resolves it, provably does not export
  the name (`Ask::MissingExport`, a gate the project host answers from the module summaries, D8):
  `import { render } from "solid-js"`, the plugin's whole `v2` suite. An ES module importing it
  fails to link (`SyntaxError: … does not provide an export named 'render'`).
- **Where TypeScript does not check the file** (the coverage fact, `CheckCx::type_scope`):
  elsewhere TypeScript reports it itself (TS2305, TS2724). `// @ts-nocheck`, or JavaScript the
  coverage fact proves no program checks; a JavaScript file a checking program may reach
  through an import (TypeScript 7 checks those, root or not: gate-pr34 B) is unknown, and is
  reported only when the type layer answers `Ask::Checked` no.

A name the module written exports is never reported. In Solid 2.0.4 `@solidjs/web` re-exports
`For`, `Show`, `Switch`, `Match`, `Loading`, `Errored`, `Reveal`, `Repeat`, `untrack`, `getOwner`,
`Hydration`, `NoHydration` and `dynamicComponent` from `solid-js`: importing them from
`@solidjs/web` is the same binding, a working import, and the plugin's report of it is style
only (gate-pr34 A). The earlier version of this rule reported those; it no longer does.

Silent too: a module that has no ES export at all (it may be CommonJS, whose names an importer
gets by interop), an `export *` from a module the host could not load, packages not loaded
(`--no-packages`), a bundler alias the host forwarded that may redirect a Solid specifier
(`CheckCx::solid_host`), type-only specifiers, default and namespace imports, `export … from`,
and the compile's own checks (`check()`, the Vite plugin's `checks`: no project host answers the
gate).

The message is the plugin's (`Prefer importing render from "@solidjs/web".`).

## The fix

Offered when the file is known unchecked and has a value import of the preferred module whose
export of the name the host proves (`Ask::PreferredExport`): the moved import then links to that
declaration. It moves the specifier as written (`render as r`, `"useHead" as h`):

- alone in its declaration: the declaration's module is rewritten (quotes, comments and
  attributes kept);
- otherwise it leaves its braces (`fix::remove_specifier`: its own comma, never the line break
  of a `//` comment before it, gate-pr34 C; a meaningful comment inside refuses) and joins the
  preferred module's first named import, or a new declaration before this one when that module
  is imported without braces (none when a comment precedes this declaration: it may apply to the
  next statement).

The original never linked, so there is no behaviour to keep but the import's intent. Two names
moved out of one declaration have overlapping fixes; fix-all takes them in two passes.

## Evidence

- `crates/solid_equiv/tests/imports.rs`: 14 probes checked by the project host over the
  installed 2.0.4 packages (browser and node platforms) and run by Node: each reported import
  fails to link before its fix; each fix links, and every moved binding `===` the preferred
  module's export; each silent re-export links to `solid-js`'s same export.
- `crates/solid_check_cli/tests/cli.rs`: the same reports by default, with `--no-types`, with
  `--eager-packages` and with each file alone (opus-pr34 2, 3); a JavaScript file a checked
  program imports (gate-pr34 B); another copy of `solid-js` under `@solidjs/web` (opus-pr34 1).
- `crates/solid_project/tests/checks.rs`: the summaries' answers, a dependency's edit, a
  CommonJS-like module, an `export *` loaded late, no type question; linear in reported
  specifiers.
- `crates/solid_check/tests/imports.rs`, `tests/fix.rs`: every question per dialect and pragma,
  every fix's text, eslint-plugin-solid's `v2` suite.

| Input | candidates (plugin's table, value specifiers) | solid-check |
| --- | ---: | ---: |
| codeimage `bba0b86` | 0 | 0 |
| smail `bcd543d` | 0 | 0 |
| corpus (5,384 files), Solid 2.0.4 installed | 20 | 0 |

The corpus's 20 are `For`, `Show`, `Loading`, `Errored`, `Repeat`, `NoHydration` and
`dynamicComponent` imported from `@solidjs/web` in `.ts`/`.tsx` files: working re-exports.

Injected: in each of the corpus's 1,743 files that imports a table name, one such name moved to
its own declaration of the other module, the file under `// @ts-nocheck`, checked against the
installed packages and compared with the packages' real exports (Node, browser conditions):
1,407 reported, all broken imports, with a fix wherever the file keeps a value import of the
module (1,055); 315 names the other module also exports silent; 0 false positives. The 21 other
injections landed in comments, template strings or a hidden directory the walk skips. With the
1,055 fixes applied the files reload and report nothing more (the 352 unfixed stay), and the
only other change is two `no-unused-signal` reports the original file has too.

## Cost

One pass over the import declarations (`CheckCx::import_declarations`, built once per document);
each candidate O(1). The host answers each (question, module, name) once per settlement, from an
index of the file's imports built once. `solid-check --no-types`, debug build, user CPU:

| | 8,000 | 16,000 | 32,000 |
| --- | ---: | ---: | ---: |
| one declaration | 0.50 s | 1.01 s | 2.01 s |
| one per declaration | 0.63 s | 1.32 s | 2.68 s |
| two per declaration, a line comment between | 0.81 s | 1.65 s | 3.19 s |

(gate-pr34 D measured 19.4 s at 24,000 separate declarations before.) Scaling catalog:
`siblings/solid-specifiers@nocheck`, `solid-declarations`, `solid-pairs`, `solid-reexports`.
