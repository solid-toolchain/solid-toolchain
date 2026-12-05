<!-- solid/no-invalid-server-capture: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-invalid-server-capture` | a function-level server function (the pass's eligibility: a declaration, expression or arrow whose directive prologue holds the directive; not a method; not nested in another) reading a binding declared between the module and itself, or, an arrow, `this`/`arguments` from around it: the server-function pass's capture check (`server::invalid_captures`), every capture at its reference, in server-only code too; not in a module-level file, not in a `.tsrx` module (the pass runs on its compiled output there), not a type-only reference, not a named function expression's own name | none |

## check-readme-decisions

| `no-invalid-server-capture` | which functions are extracted, what they capture | — | the server-function pass's own capture check and gate (`server::invalid_captures`), scoping, its dead-code proof (`CheckCx::pass_modes`: the mode facts without the project's constants); silent on `.tsrx` |

## check-readme-facts

- `no-invalid-server-capture`: the pass's capture check (scoping, the configured directive).

## compiler-readme

| `solid/no-invalid-server-capture` | a `"use server"` function capturing a variable, `this` or `arguments` from an enclosing non-module scope: the server-function pass's error (`transformDirectives` reports the first, without a location), every capture at its reference; no fix |

## architecture

- `solid/no-invalid-server-capture`: the server-function pass's capture check exposed
  (`solid_semantic::server::invalid_captures`, the pass's validator going on past its first
  error): a function-level server function reading a binding declared between the module and
  itself, or a marked arrow's `this`/`arguments`, each at its reference, in server-only code
  too, and `new.target`, `super` and an enclosing class's private names. The pass's
  eligibility, gate and literal directive, the directive the host's pass extracts
  (`serverDirective`: Vite's `serverFunctions.directive` where its filter admits the module,
  `false` elsewhere; `solid-check.json`'s for the CLI and the LSP, unknown where it names
  none), nothing where no pass runs or none is known, nothing on a `.tsrx` module (Vite's pass
  runs on its compiled output there). The method error stays `solid/valid-use-server`'s. The JSX
  transform never runs that pass and `transformDirectives` runs no rules; in Vite the pass
  rejects a capturing module before the JSX compile's rules see it: one report per channel. No
  fix.

## lint-design-status

✅ shipped (the server-function pass's capture check, every capture at its reference, `this`/`arguments` of a marked arrow too; the method error is `valid-use-server`'s; the directive the host's pass extracts (`serverDirective`), nothing where none runs; an untyped `this` (TS2683) and a module-level `arguments` (TS2304) TypeScript rejects left to it; field/static-block `arguments` and misplaced `super` are parse errors)

## lint-design-plan

—

## lint-comparison

- [`no-invalid-server-capture`](../rules/no-invalid-server-capture.md): agreement with the server-function pass
