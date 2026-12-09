# `solid/valid-use-server`

eslint-plugin-solid 0.20.1's rule (`v2-strict`: error), narrowed to what the server-function
pass's own facts decide. Report only, never a fix.

## What it reports

| Report | Decided by | Why it is wrong under Solid 2.0.4 |
| --- | --- | --- |
| An export of a module-level directive file whose value is never a function (a literal, template, array or object literal, unary, binary or update expression, TS wrappers looked through) | the pass's export trace (`ExportedBinding::not_a_function`), which leaves out what TypeScript erases (`export declare const x = 1`, an exported interface or type alias, a type-only specifier `export { type n }`); nothing where the pass rejects the file | `registerServerReference` throws when the server build loads the module |
| A directive on a method, getter or setter | the pass's capture check (`CaptureError::Method`), its message | the pass rejects the file (`solid/server-function`); reported by the rule only in a check-only host (`solid-check`, the LSP): a compile leaves it to the pass; never on a `.tsrx` module (below) |
| The directive's exact text as a statement past a module's or function body's prologue, or as a statement of a nested block (`if`, a bare block, a loop body, `switch` case, a class's static block), or as the whole body of an `if`, a loop, a label or a `with` (`if (x) "use server";`, review-a) | `server::misplaced_directives` (the parser's prologue, the literal text, not parenthesized); not in server-only code | not a directive: the pass ignores it, the function or module stays where it is |
| A server-function helper (`GET`, `createServerReference`, … : the 31 names of `@solidjs/web/server-functions`) imported from `@solidjs/web`, or re-exported from it (`export { GET } from "@solidjs/web"`, used or not: a value re-export is never elided; review-a) | the runtime link fact (`Ask::MissingExport`: no installed copy exports the name), a use the module keeps (`CheckCx::import_use`), no alias that touches `@solidjs/web`; only where TypeScript does not check the file (TS2305 there); with or without a server pass | the import does not link: both compilers' builds stop ("No matching export"), Node throws a `SyntaxError` (eslint-plugin-solid's invalid #10) |

Except the import, nothing where the host runs no server-function pass on the module
(`serverDirective: false`, or unknown). The configured directive is read throughout.

**Silent on `.tsrx` for method directives** (#169). Authored TSRX does not parse as JavaScript,
so Vite's server-function step runs on a `.tsrx` module after Solid's compile, on each build's
DOM or SSR output, while the rules read the lowered module before that compile. The output
depends on the compile's options (an attribute whose value folds to `false` is dropped, an SSR
build drops event handlers, `lowerShow` turns a `<Show>` into a conditional), so a method
directive under `data-a={false && { async m() { "use server"; return 1; } }}` is in neither
build and the pass accepts the module. The method check reads the pass's capture check
(`CheckCx::server_captures`), which is empty on a `.tsrx` module, as
[`solid/no-invalid-server-capture`](no-invalid-server-capture.md) is silent there. The export
and misplaced-directive checks are unchanged.

## What it leaves alone (#89)

Near misses, templates, parenthesized strings (intent is not a fact; a way to keep the text
inert); client wrappers (`query`, `action`: Solid Core's `action`
returns its function on the server, sol-pr13); export values that may be functions (calls,
`new`, conditionals, imports).

## Evidence

- `crates/solid_check/tests/valid_use_server.rs`: the plugin's suite, sol-pr13's reproducers,
  host ownership, the configured directive, linear by the work counter (injected quadratic
  fails).
- `crates/solid_equiv/tests/valid_use_server.rs`: every export case compiled by
  `transformDirectives` and loaded by Solid 2.0.4's server build in production and development:
  reported exactly when the load throws; every reported misplaced directive's function runs in
  place.
- Corpus (5,384 files, 56 with the directive's text): 0 reports. The plugin's one report there
  (solid-start's `apps/tests/src/functions/solid-router-query.ts`, a `query(...)` export) is a
  wrapper, out of scope.
- Scaling: `siblings/use-server-misplaced@*`, `siblings/use-server-methods@*` (77 cases,
  linear by counters and allocations).
