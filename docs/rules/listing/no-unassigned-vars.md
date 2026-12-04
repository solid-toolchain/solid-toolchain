<!-- solid/no-unassigned-vars: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-unassigned-vars` | a `let`/`var` with no initializer and one declaration, read and never written (the scopes), so always `undefined`; a `ref={el}` the compiler assigns counts as a write (`solid_plan::assigned_ref`: through `!`/`as` on an element, `satisfies` too on a component), and a read whose value only becomes a ref or is tested to fall back (`ref={c ? el : f}`, `ref={[el]}`, `ref={el ?? f}`, `ref={el ? el : f}`, `{...{ ref: el }}`) as none; not in a `for`-`in`/`of` head, an ambient declaration, a module with a direct `eval`/`with`, or at the top level of a file with no import or export (a classic script's globals, `solid_semantic::script`; not a file the compiler transforms, JSX, `.jsx`/`.tsx` or `.tsrx`, which is an ES module, nor CommonJS, where a top-level `var require`/`module`/`exports`/`__filename`/`__dirname` keeps the module function's value), nor, in sloppy code (CommonJS included), a `var` an Annex B block function assigns or `var arguments`, nor a namespace's exported `let`/`var` (`N.x`, which `N.x = 5` writes). Only where TypeScript checks nothing: silent in a TypeScript dialect (`.tsrx` included) and under `// @ts-check`, where TypeScript reports these (TS2454, TS2722, TS18048, TS7005, TS7034; what it accepts is a documented false negative); every case under `// @ts-nocheck`; in JavaScript with no pragma, the coverage fact (`TypeScope`): none where a checking program holds the file or the host cannot tell (`solid_project`'s store, the compiler's `checkJs` option the Vite plugin fills from `checksJs`), and where the host knows no checking program holds it all but what `checkJs` would report (a JSDoc `@type` before the statement, its `export` or its binding; an exported `let`/`var`; a script global read in a function, a class property, a method's computed key or a namespace). Pragmas by `solid_semantic::pragmas` | none |

## compiler-readme

| `solid/no-unassigned-vars` | a `let`/`var` read but never assigned (always `undefined`); `ref={el}`, which the compiler assigns, counts as an assignment; only where TypeScript checks nothing (`// @ts-nocheck`, JavaScript with no `// @ts-check` and no `checkJs`): in a checked file TypeScript's control-flow typing reports these (TS2454, TS2722, TS18048, TS7005, TS7034) |

## architecture

- `solid/no-unassigned-vars`: a `let`/`var` with no initializer and one declaration that the
  scopes show read and never written, unless a `ref` the compiler assigns names it
  (`solid_plan::assigned_ref`, the plans' own rule per element kind) or its only reads become a
  ref or a ref's fallback (`ref={c ? el : f}`, `ref={el ?? f}`, `ref={el ? el : f}`:
  `undefined` there is no ref); not with a direct `eval` or `with`, nor at the top level of a
  possible classic script (`solid_semantic::script`: no import or export, its globals are other
  scripts' to assign; never a file the compiler transforms, JSX, `.jsx`/`.tsx` or `.tsrx`,
  which is an ES module, nor CommonJS, where a top-level `var` of a module function
  parameter's name keeps the parameter's value), nor a namespace's exported `let`/`var` (a
  property of the namespace object, `N.x`, which `N.x = 5` writes). Only where TypeScript checks nothing (D12):
  in a checked file (a TypeScript dialect, `.tsrx` included, or `// @ts-check`) its
  control-flow typing reports these variables where a read can go wrong (TS2454, TS2722,
  TS18048, TS7005, TS7034), so the rule is silent there and what TypeScript accepts is a
  documented false negative; under `// @ts-nocheck`, every case; in JavaScript with no pragma
  the coverage fact decides (`TypeScope`, D12 *Host facts*): none where a checking program
  holds the file or the host cannot tell; where the host knows no checking program holds it,
  every case but what `checkJs` would report (a JSDoc `@type`, an exported `let`/`var`, a
  script global read in a flow container), kept so the move to the fact added no report. In sloppy code (a possible classic script or CommonJS), a `var` an Annex B
  block function assigns and `var arguments` are skipped. A pruned walk: only the statements
  and expressions holding a candidate's declaration or JSX (`Extents`); whether a read is in a
  function is found once per scope; a ref's conditionals are decided in one walk.

## lint-design-status

✅ shipped (`ref={el}` by the compiler's own ref rule; only where TypeScript checks nothing, `// @ts-nocheck` or JavaScript with no `// @ts-check` that the host knows no checking program holds (unknown coverage is silent): in a checked file its control-flow typing reports these, TS2454/TS2722/TS18048/TS7005/TS7034, and what it accepts is a documented false negative)

## lint-design-plan

future: a ref read before it is assigned (`new MutationObserver(cb).observe(el)` with `ref={el}`, read at setup), exact from facts once they record ref-only bindings and body evaluation order; it reports only what TypeScript does not (`let el!: T`, `observe(el!)`, unchecked `.jsx`, no `strictNullChecks`) ([`docs/rules/prefer-onSettled-for-side-effects.md`](rules/prefer-onSettled-for-side-effects.md))

## lint-comparison

- [`no-unassigned-vars`](../rules/no-unassigned-vars.md)
