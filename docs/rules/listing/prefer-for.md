<!-- solid/prefer-for: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/prefer-for` | decided from facts (`docs/rules/prefer-for.md`): `{items.map(item => <li />)}` as a JSX child the compiler re-evaluates, holding JSX, over a receiver proven an array (the facts, or the type layer), not over a plain list (evaluating it subscribes to nothing, and its mutation re-runs nothing: a literal of constants or a `const` holding one; a fresh array the built-ins make from values that read nothing: `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`) | `<For each={items}>{item => ...}</For>` when `For` is the built-in there (imported in the same fix when the file does not import it, so TypeScript resolves it; under the file's own alias when it has one), for a callback with no parameter, the item, or the item and an index (each read of the index becomes `i()`, `<For>`'s accessor); only where the rows show after an update what `.map`'s show but for their DOM identity, which `<For>` keeps (the fix's purpose), and, under hydration, where the module reads its environment only in native elements' handlers written in place and neither the row nor the list reads a value the server's build and the client's may hold apart (a prop, an import, a signal written outside such a handler) |

## check-readme-decisions

| `prefer-for` | re-evaluated, holds JSX | the JSX facts | unchanged |
| `prefer-for` | an array whose items never change | literals by AST kind | `Origins::constant_array`, a literal whose elements the compiler's static folding (`solid_semantic::static_value`: literals, templates and operators of them) evaluates, or `true`/`false`/`null`, or a `const` never written holding one (through `as const`, `satisfies`); an array (`Origins::is_array`) whose value the evaluation fact proves never changes (`Reruns::never_changes`); a fresh array the realm's built-ins make in place (`Origins::built_array`: an array literal, `Array(…)`, `new Array(…)`, `Array.of`, `Array.from` without a map function, `Object.keys/values/entries`) from values the evaluation fact proves read nothing (`Reruns::No`), lists of the same kind, object literals of data properties, or, for `Object.keys`, a `const` holding an object or array literal (`Origins::literal_object`); a `const` array literal of this module every reference of which is a `.map` receiver given a function of at most two parameters (`CheckCx::literal_list`, `as const` included); a member of a row of such a list of primitive records, read only as `row.key` (`CheckCx::literal_row`: `Array.from({ length: item.lines })`); a `const` snapshot of a plain signal's accessor (`CheckCx::call_snapshot`, `Calls::plain_signal`: silence, recall-map §3) |
| `prefer-for` | the receiver is an array | always the type layer (`Ask::ArrayMap`; unknown: reported, with the fix) | the fix only over a receiver the facts prove a dense array made where it is written (`Origins::dense_array`: an array literal without a hole, `Array.from`, `Object.keys`/`values`/`entries`, `Array`/`Array.of` of not one argument, an array method of one; no type trusted, no binding followed: `.map` skips a hole, `<For>` renders it); any other receiver reported without a fix, and only where TypeScript checks the module (no `@ts-nocheck`, no pragma TypeScript versions read apart, `Ask::Checked` yes: no `noCheck`, `checkJs` for JavaScript), on `Origins::is_array` (a `const` holding an array, an array-typed assertion, ...) or the type layer's `Ask::ArrayMap` yes with `Ask::Declared` yes at each name the receiver is read through (declared in a checked file or TypeScript's own library: not a declaration file, a `declare`, or JavaScript TypeScript does not check) (unknown: silent, since `<For>` over a custom collection renders nothing) (#171) |
| `prefer-for` | a `function` callback reads `arguments` (no fix) | the text contains `arguments` | the scopes: an unresolved `arguments` whose nearest non-arrow function is the callback (`origins::reads_arguments`) |

## check-readme-facts

- `prefer-for`: the JSX facts (dynamic, JSX, marker), static folding, origins (arrays), scoping (`arguments`, the index's references), shadowing; the literal lists, their rows and the call snapshots (`cx/rows.rs`: one walk of the module), the call graph's plain signals; types for a receiver the origins do not prove an array (reported only when it is one).

## compiler-readme

| `solid/prefer-for` | `{items.map(item => <li />)}` that the compiler re-evaluates: every change re-creates every element; fix: `<For>` |

## architecture

- `solid/prefer-for`: `{items.map(item => <li />)}` as a JSX child that the compiler
  re-evaluates (the JSX facts: it reads something reactive, no static marker) and that holds
  JSX, over a receiver proven an array (`Origins::is_array`, or the type layer's
  `Ask::ArrayMap`, with `Ask::Declared` at each name the receiver is read through; unknown:
  silent; either only where TypeScript checks the module, #171,
  unless the receiver is a dense array the facts prove, `Origins::dense_array`), but not a plain list (evaluating
  it subscribes to nothing, and its mutation re-runs nothing; a literal of constants, or a
  `const` holding one: `Origins::constant_array`; a fresh array the built-ins make from values
  that read nothing, `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`:
  `Origins::built_array`, the evaluation fact; a `const` array literal only `.map` callbacks
  reach, `as const` too: `CheckCx::literal_list`; a list made from a member of such a list's
  row when its records hold primitive literals, `Array.from({ length: item.lines })`:
  `CheckCx::literal_row`; a `const` snapshot of a plain signal, `const inv = list()`:
  `CheckCx::call_snapshot` and `Calls::plain_signal`, silence, since no fact proves the value
  then held is not reactive, recall-map §3; Solid 2.0.4 runs each row of such a `.map`
  once, as `<For>` does); fixed to `<For each>` only over a dense array made where it is
  written (an array literal without a hole, `Array.from`, `Object.keys`/`values`/`entries`, an
  array method of one: no type trusted, no binding followed), when `For` is the
  built-in there (imported by the same fix when unbound, so TypeScript resolves it:
  `CheckCx::built_ins_for_fix`), for a callback with no parameter, the item, or the item and an index (each
  read of the index becomes `i()`: `<For>` passes an accessor). No fix inside JSX a user
  component is handed (its children or an attribute's value, at any depth): the component may
  read the rows without inserting them, and in hydration `.map` and `<For>` create them at
  different times, which shifts the later elements' hydration keys (#61).

## lint-design-status

✅ shipped

## lint-design-plan

—
