<!-- solid/no-destructure: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-destructure` | a component's props destructured in its parameter, or in its body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/`omit`/`splitProps` of it), unless its locals are read only where Solid binds a value once by design (a native element's handler or `ref`, a component's tag, `/*@static*/`) or not at all, or (the parameter, each key bound directly) every use of the function is a direct call with primitive arguments, or every key it takes is a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags (the tags of a lookup `const C = o[k]` of a private `const` object holding it included, #385), each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread (but of a `<For>` item or a forwarded props object, as for `solid/reactivity`, #385 R3), the props never written); a prop's value destructured in its body (`const { a } = props.inbox`) when a local is read in a tracked JSX position. Reported unless the facts prove the destructuring never runs in either build (`CheckCx::dead`) | parameter form: never (#400: the pattern runs each prop's getter once, before the body, `props.key` at each use, so a getter that runs code (a component child, a call at the site, a memo read) runs at another time and another number of times; a key whose read runs no code is plain or constant, and a pattern of such keys is not reported); a prop's value, when every render site passes the member's prop plain (an object literal of data properties evaluated once at the tag, never a getter the compiler writes): each use reads the member (`props.inbox.a`) and the declaration goes, when the pattern is plain, every use a read and the root the same binding there, and no value at a path strictly above a local's (the member's object, the props themselves) handed to a call, a method's receiver, a member tag, a component's prop or child, a `ref` or event handler, an iterator, `await` or conversion, or bound, returned or stored elsewhere, nor a direct `eval` (#181) |

## check-readme-decisions

| `no-destructure` | the props objects (`merge`, `omit`, `splitProps` of the parameter) | a source-text search for the helpers' names, then imports by symbol | the import table alone (`Imports::imports_solid`) |
| `no-destructure`, `reactivity` | a tracked JSX position | containers, `/*@static*/` from the JSX facts; `on*`/`ref` by name | the JSX facts for the marker; `on*`/`ref` kept (eslint's handler convention: on a component the compiler passes `onX` as a prop) |
| `no-destructure`, `reactivity` | a fix reads the same binding at each use | scoping (`find_binding`, references, writes) | unchanged: scoping is the fact |

## check-readme-facts

- `no-destructure`: components, imports, scoping, the JSX facts (tracked uses, marker), the dead-code fact (`CheckCx::dead`, ruling M).

## compiler-readme

| `solid/no-destructure` | a component's props destructured in its parameter or its body, unless the facts prove it never runs; fix (a prop's value destructured, its path passed plain at every render site): `props.inbox.name` at each use |

## architecture

- `solid/no-destructure`: props destructured in a component's parameter (never fixed: #400) or in its
  body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/
  `omit`/`splitProps` of it), unless no local is read anywhere but where Solid binds a value
  once by design (a native element's handler or `ref` given the local, a component's tag,
  `/*@static*/`), or the parameter binds each key directly and every use of the function is a
  direct call whose arguments are primitive literals or object literals of them
  (`Calls::function_use`), or every key it takes (a plain local, a default the evaluation
  fact proves constant; a rest only when every prop is) is constant at every render site of a
  component only this module's tags render (its binding's, member tags, or the tags of a
  lookup `const C = o[k]` of a private `const` object holding it; a key a `<For>` item spread
  or a forwarded props object gives, #385 R3: `CheckCx::prop_constancy`): there it holds what
  `props.key` would; and a prop's value destructured in the body (`const { a } =
  props.inbox`) when one of its locals is read in a tracked JSX position (a read through it
  included: `a()`), fixed by reading each member at its uses and removing the declaration,
  where every render site passes the member's prop plain, an object literal of data properties
  along the path (a getter the compiler writes runs its literal's code at each moved read,
  #400). A called local stays an unbound call (`(0, props.show)()`: `this` stays
  `undefined`, and `{show()}` still inserts the callee itself); no fix where a local is called in
  a function of the component's own (a handler: with the prop absent, the error names the
  callee as written) or used as a tag (`<props.Icon>` is a method call on the server) (#61).
  No fix, in any file, where the component writes what a moved read could see: any member
  written (an assignment of any kind, `++`/`--`, a destructuring assignment's or a
  `for…in`/`for…of` head's target), a `delete`, a props object's binding or a replaced local
  written; nor where TypeScript's narrowing of a local would be lost, or whether TypeScript
  checks the file is unknowable (a pragma its versions read apart) (#170). No member fix where the component may hand on a value at a path strictly above a local's (`props.inbox` above `inbox.value`; the props themselves, a method of them called, above every path) to code that can mutate it: a call's or `new`'s argument, a method call's receiver, a tagged template, a member tag's object (`<props.inbox.View />`), a component's prop, spread or child, a `ref`, `use:` or `prop:` attribute or event handler, an iterator, `await`, `using` or conversion, or a value bound, returned or stored anywhere but the body's own top-level declarations; nor where it calls `eval`. The moved read could see what that code wrote (#181). Handing on the local's own value, or one below or beside it, keeps the fix. It owns destructuring props; `solid/reactivity` the reads bound whole
  and the signal and store reads. Reported unless the dead-code fact proves the destructuring
  never runs in either build.

## lint-design-status

✅ shipped (also covers destructured prop members; nothing the facts prove never runs)

## lint-design-plan

—
