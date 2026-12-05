<!-- solid/prefer-for: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/prefer-for` | `{items.map(item => <li />)}` as a JSX child the compiler re-evaluates, holding JSX, over a receiver proven an array (the facts, or the type layer), not over a plain list (evaluating it subscribes to nothing, and its mutation re-runs nothing: a literal of constants or a `const` holding one; a fresh array the built-ins make from values that read nothing: `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`) | `<For each={items}>{item => ...}</For>` when `For` is the built-in there (imported in the same fix when the file does not import it, so TypeScript resolves it; under the file's own alias when it has one), for a callback with no parameter, the item, or the item and an index (each read of the index becomes `i()`, `<For>`'s accessor) |

## check-readme-decisions

| `prefer-for` | re-evaluated, holds JSX | the JSX facts | unchanged |
| `prefer-for` | an array whose items never change | literals by AST kind | `Origins::constant_array`, a literal whose elements the compiler's static folding (`solid_semantic::static_value`: literals, templates and operators of them) evaluates, or `true`/`false`/`null`, or a `const` never written holding one (through `as const`, `satisfies`); an array (`Origins::is_array`) whose value the evaluation fact proves never changes (`Reruns::never_changes`); a fresh array the realm's built-ins make in place (`Origins::built_array`: an array literal, `Array(…)`, `new Array(…)`, `Array.of`, `Array.from` without a map function, `Object.keys/values/entries`) from values the evaluation fact proves read nothing (`Reruns::No`), lists of the same kind, object literals of data properties, or, for `Object.keys`, a `const` holding an object or array literal (`Origins::literal_object`) |
| `prefer-for` | the receiver is an array | always the type layer (`Ask::ArrayMap`; unknown: reported, with the fix) | `Origins::is_array` first (a literal, `Array.from`/`of`, `Object.keys`/`values`/`entries`, array methods of an array, a `const` holding one, an array-typed assertion or `as const`): reported unasked; the type layer only for the rest, reported only on its yes (unknown: silent, since `<For>` over a custom collection renders nothing); on the type layer's proof, the report and the fix only where that proof is TypeScript's check of what runs (#171): the receiver's value produced by the module's own code (`CheckCx::produced_here`: not an import's but Solid's, a global's but the standard library's, a callback parameter's, nor a local initialized from one) and `Ask::Checked` yes, asked with it (no `@ts-nocheck`, no pragma TypeScript versions read apart, no `noCheck`, `checkJs` for JavaScript); a parent in unchecked JavaScript passing a non-array to a checked component's props is the residual |
| `prefer-for` | a `function` callback reads `arguments` (no fix) | the text contains `arguments` | the scopes: an unresolved `arguments` whose nearest non-arrow function is the callback (`origins::reads_arguments`) |

## check-readme-facts

- `prefer-for`: the JSX facts (dynamic, JSX, marker), static folding, origins (arrays), scoping (`arguments`, the index's references), shadowing; types for a receiver the origins do not prove an array (reported only when it is one).

## compiler-readme

| `solid/prefer-for` | `{items.map(item => <li />)}` that the compiler re-evaluates: every change re-creates every element; fix: `<For>` |

## architecture

- `solid/prefer-for`: `{items.map(item => <li />)}` as a JSX child that the compiler
  re-evaluates (the JSX facts: it reads something reactive, no static marker) and that holds
  JSX, over a receiver proven an array (`Origins::is_array`, or the type layer's
  `Ask::ArrayMap`; unknown: silent), but not a plain list (evaluating
  it subscribes to nothing, and its mutation re-runs nothing; a literal of constants, or a
  `const` holding one: `Origins::constant_array`; a fresh array the built-ins make from values
  that read nothing, `Array.from({ length: 5 })`, `[...Array(3)]`, `Object.keys(CONFIG)`:
  `Origins::built_array`, the evaluation fact; Solid 2.0.4 runs each row of such a `.map`
  once, as `<For>` does); fixed to `<For each>` when `For` is the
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
