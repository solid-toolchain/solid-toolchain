<!-- solid/no-unassigned-vars: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-unassigned-vars` | a `let`/`var` with no initializer and one declaration, read and never written (the scopes), so always `undefined`; a `ref={el}` the compiler assigns counts as a write (`solid_plan::assigned_ref`: through `!`/`as` on an element, `satisfies` too on a component), and a read whose value only becomes a ref or is tested to fall back (`ref={c ? el : f}`, `ref={[el]}`, `ref={el ?? f}`, `ref={el ? el : f}`, `{...{ ref: el }}`) as none; not in a `for`-`in`/`of` head, an ambient declaration, a module with a direct `eval`/`with`, or at the top level of a file with no import or export (a classic script's globals, `solid_semantic::script`; not a file the compiler transforms, JSX, `.jsx`/`.tsx` or `.tsrx`, which is an ES module, nor CommonJS, where a top-level `var require`/`module`/`exports`/`__filename`/`__dirname` keeps the module function's value), nor, in sloppy code (CommonJS included), a `var` an Annex B block function assigns or `var arguments`, nor a namespace's exported `let`/`var` (`N.x`, which `N.x = 5` writes). In a file TypeScript checks (a TypeScript dialect, `.tsrx` included, `// @ts-check`), only what it does not report (TS2454, TS7005, TS7034): a type that takes `undefined` as written (`T \| undefined`, `any`, `unknown`), `let x!: T`, no type read where declared and not exported (`report_unless_rejected` over the declarator and its references), any other type only on the type layer's no (`report_where_accepted`); every case under `// @ts-nocheck`; in JavaScript with no pragma, the coverage fact (`TypeScope`): the checked reading where a checking program may hold the file or the host cannot tell (`solid_project`'s store, the compiler's `checkJs` option the Vite plugin fills from `checksJs`), and where the host knows no checking program holds it all but what `checkJs` would report (a JSDoc `@type` before the statement, its `export` or its binding; an exported `let`/`var`; a script global read in a function, a class property, a method's computed key or a namespace). Pragmas by `solid_semantic::pragmas` | none |

## compiler-readme

| `solid/no-unassigned-vars` | a `let`/`var` read but never assigned (always `undefined`); `ref={el}`, which the compiler assigns, counts as an assignment; in a file TypeScript checks, only what it does not report (no TS2454, TS7005, TS7034): a type that takes `undefined` (`T \| undefined`, `any`, `unknown`), `let x!: T`, or no type read where it is declared; any other type only where the type layer says TypeScript is silent; every case under `// @ts-nocheck` and in JavaScript no checking program holds |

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
  property of the namespace object, `N.x`, which `N.x = 5` writes). Where TypeScript checks the file, only what
  it does not report (D12): in a checked file (a TypeScript dialect, `.tsrx` included,
  `// @ts-check`, or JavaScript a checking program may hold) TypeScript reports a never-assigned
  variable (TS2454) unless its type takes `undefined`, and one with no type that is exported
  (TS7005) or read from another flow container (TS7034); the rule reports a type that takes
  `undefined` as written (`T | undefined`, `any`, `unknown`), `let x!: T` and no type read
  where it is declared (guarded by the type layer, `report_unless_rejected`), and any other
  type only where the type layer says TypeScript reports none of those codes over the
  declarator and its references (`report_where_accepted`); under `// @ts-nocheck`, every case;
  in JavaScript with no pragma the coverage fact decides (`TypeScope`, D12 *Host facts*): the
  checked reading where a checking program may hold the file; where the host knows no checking program holds it,
  every case but what `checkJs` would report (a JSDoc `@type`, an exported `let`/`var`, a
  script global read in a flow container), kept so the move to the fact added no report. In sloppy code (a possible classic script or CommonJS), a `var` an Annex B
  block function assigns and `var arguments` are skipped. A pruned walk: only the statements
  and expressions holding a candidate's declaration or JSX (`Extents`); whether a read is in a
  function is found once per scope; a ref's conditionals are decided in one walk.

## lint-design-status

✅ shipped (`ref={el}` by the compiler's own ref rule; in a checked file only what TypeScript does not report: no TS2454/TS7005/TS7034, a type that takes `undefined`, `!`, no type read where declared, any other type through the type layer's gate; every case under `// @ts-nocheck` and in JavaScript no checking program holds)

## lint-design-plan

future: a ref read before it is assigned (`new MutationObserver(cb).observe(el)` with `ref={el}`, read at setup), exact from facts once they record ref-only bindings and body evaluation order; it reports only what TypeScript does not (`let el!: T`, `observe(el!)`, unchecked `.jsx`, no `strictNullChecks`) ([`docs/rules/prefer-onSettled-for-side-effects.md`](rules/prefer-onSettled-for-side-effects.md))

## lint-comparison

- [`no-unassigned-vars`](../rules/no-unassigned-vars.md)
