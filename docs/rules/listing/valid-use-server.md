<!-- solid/valid-use-server: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/valid-use-server` | a server directive the server-function pass ignores or rejects (`docs/rules/valid-use-server.md`): a module-level directive file's export whose value is never a function (the pass's export trace, `ExportedBinding::not_a_function`, without what TypeScript erases; nothing where the pass rejects the file), a directive on a method, getter or setter (the pass's own error and message, `CaptureError::Method`, only in a check-only host: `CheckCx::host_compiles`; not in a `.tsrx` module, whose pass runs on the compiled output), the directive's exact text as a statement past a body's prologue or in a nested block (`server::misplaced_directives`; not in server-only code); only where the host's pass runs (`serverDirective`); a server-function helper imported from `@solidjs/web` that does not link (`Ask::MissingExport`), only where TypeScript does not check the file | none |

## check-readme-decisions

| `valid-use-server` | which exports a directive file registers and their values, method directives, directives the parser does not read, whether `@solidjs/web` exports a helper | — | the pass's facts (`server::facts`, `CheckCx::server_module`), its capture check (`CheckCx::server_captures`), `server::misplaced_directives` (`CheckCx::misplaced_directives`), the runtime link fact (`Ask::MissingExport`) |

## check-readme-facts

- `valid-use-server`: the server-function pass's facts on a module-level directive file (`server_module`), its capture check (`server_captures`), the misplaced directive statements (`misplaced_directives`), the runtime link fact for `@solidjs/web`'s exports, the host's directive and whether it compiles (`host_compiles`), server code.

## compiler-readme

| `solid/valid-use-server` | a module-level `"use server"` file's export whose value is never a function (`registerServerReference` throws on it at load), a directive on a method (the server-function pass's own error, reported here only by `check`: a compile leaves it to `transformDirectives`), the directive's exact text after another statement of its body or in a nested block (not a directive: the pass ignores it), a server-function helper imported from `@solidjs/web` (does not link; project host only, not where TypeScript checks the file); no fix |

## architecture

- `solid/valid-use-server`: a server directive the server-function pass ignores or rejects,
  from the pass's own facts, report only. A module-level directive file's export whose traced
  value is never a function (a literal, template, array or object literal, unary, binary or
  update expression: `ExportedBinding::not_a_function`), which Solid 2.0.4's
  `registerServerReference` throws on at load; nothing where the pass rejects the file. A
  directive on a method, getter or setter: the pass's own error and message, in a check-only
  host only (`Host::compiles`: a compile leaves it to the pass, one owner). The directive's
  exact text as a string statement past a module's or function body's prologue or in a nested
  block (`server::misplaced_directives`), not in server-only code. Only where the host's pass
  runs (`serverDirective`). And a server-function helper of `@solidjs/web/server-functions`
  imported from `@solidjs/web`, which does not link (`Ask::MissingExport`), where the module
  keeps a use and TypeScript does not check the file. No fix (moving a directive moves code between client and server), no
  near misses or templates (intent is not a fact), no client wrappers.

## lint-design-status

✅ shipped, narrowed (`docs/rules/valid-use-server.md`: a directive file's export that is never a function, the pass's method error in check-only hosts, the exact directive text after another statement or in a nested block, a helper imported from `@solidjs/web` that does not link; no fix, no near misses, no wrappers)

## lint-design-plan

—

## lint-comparison

- [`valid-use-server`](../rules/valid-use-server.md): the server-function pass's own facts, narrowed, report only
