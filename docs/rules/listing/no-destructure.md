<!-- solid/no-destructure: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-destructure` | a component's props destructured in its parameter, or in its body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/`omit`/`splitProps` of it), unless its locals are read only where Solid binds a value once by design (a native element's handler or `ref`, a component's tag, `/*@static*/`) or not at all, or (the parameter, each key bound directly) every use of the function is a direct call with primitive arguments, or every key it takes is a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags, each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread, the props never written); a prop's value destructured in its body (`const { a } = props.inbox`) when a local is read in a tracked JSX position | parameter form: `props`, each use `props.key` (`{ a }` shorthand kept), when every property is plain, every use a read and `props` is free (but for a local named `props`); a prop's value: each use reads the member (`props.inbox.a`) and the declaration goes, when the pattern is plain, every use a read and the root the same binding there; an array pattern (`const [a, , c] = props.tags`: `props.tags[0]`, `props.tags[2]`) only where the type layer proves the value an array (`Ask::ArrayOrTuple` at the member's name, `Ask::Unnarrowed` at each link before it; no rest, no type assertion or annotation; #154): unknown (no type layer) keeps it reported without the fix |

## check-readme-decisions

| `no-destructure` | the props objects (`merge`, `omit`, `splitProps` of the parameter) | a source-text search for the helpers' names, then imports by symbol | the import table alone (`Imports::imports_solid`) |
| `no-destructure`, `reactivity` | a tracked JSX position | containers, `/*@static*/` from the JSX facts; `on*`/`ref` by name | the JSX facts for the marker; `on*`/`ref` kept (eslint's handler convention: on a component the compiler passes `onX` as a prop) |
| `no-destructure`, `reactivity` | a fix reads the same binding at each use | scoping (`find_binding`, references, writes) | unchanged: scoping is the fact |

## check-readme-facts

- `no-destructure`: components, imports, scoping, the JSX facts (tracked uses, marker).

## compiler-readme

| `solid/no-destructure` | a component's props destructured in its parameter or its body; fix: `props.name` at each use |

## architecture

- `solid/no-destructure`: props destructured in a component's parameter (fixed to `props` and
  `props.key` at each use, a shorthand kept, when every property is plain, every use a read, and
  `props` is neither bound nor read in the function but by a local the fix removes) or in its
  body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/
  `omit`/`splitProps` of it), unless no local is read anywhere but where Solid binds a value
  once by design (a native element's handler or `ref` given the local, a component's tag,
  `/*@static*/`), or the parameter binds each key directly and every use of the function is a
  direct call whose arguments are primitive literals or object literals of them
  (`Calls::function_use`), or every key it takes (a plain local, a default the evaluation
  fact proves constant; a rest only when every prop is) is constant at every render site of a
  component only this module's tags render (`CheckCx::prop_constancy`): there it holds what
  `props.key` would; and a prop's value destructured in the body (`const { a } =
  props.inbox`) when one of its locals is read in a tracked JSX position (a read through it
  included: `a()`), fixed by reading each member at its uses and removing the declaration; an
  array pattern (`const [a, , c] = props.tags`, which iterates) only where the type layer
  proves the value an array holding those indices (`Ask::ArrayOrTuple`, `Ask::Unnarrowed`,
  #154; `props.tags[0]` of a `Set` is `undefined`, of a string half a surrogate pair). No
  fix for a default (`merge` keeps an explicit `undefined`, a default does not) or a rest
  (`omit` is Solid 2's). A called local stays an unbound call (`(0, props.show)()`: `this` stays
  `undefined`, and `{show()}` still inserts the callee itself); no fix where a local is called in
  a function of the component's own (a handler: with the prop absent, the error names the
  callee as written) or used as a tag (`<props.Icon>` is a method call on the server) (#61). It owns destructuring props; `solid/reactivity` the reads bound whole
  and the signal and store reads.

## lint-design-status

✅ shipped (also covers destructured prop members)

## lint-design-plan

—
