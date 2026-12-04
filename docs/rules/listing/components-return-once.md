<!-- solid/components-return-once: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/components-return-once` | an early `return` in a component; a final `return` of a ternary or logical expression; not when only conditions that never change decide it (`typeof window`, `isServer`, a `const` literal, a member of closed data nothing writes: `CheckCx::reruns` is `No(Settled::Constant)`; the build's environment, `import.meta.env.NAME` or a `const` holding it; a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags, each passing a constant, a value the compiler writes as a plain data property (a keyed `<For>` item, a `<Show keyed>` parameter, a forwarded identifier), text children or nothing at the key, no spread, the props never written); a context's value at a key constant at every provider, by context constancy (`CheckCx::context_read`: a context of this module's own, not exported, every provider a tag of it passing an object literal holding the key as a constant, the default too, the value never written, called through or handed on)) | `<Show>` (`!(test)` for an empty consequent), `<Switch>`/`<Match>` for a chain, when they can be the built-ins there (imported in the same fix when the file does not import them, so TypeScript resolves them; under the file's own alias when it has one) and no branch reads what the condition narrows (TypeScript types a child outside the condition, #124); always a fragment around the condition. A guard (`if (c) return a;` directly before the final `return b;`, the only early return) becomes `<Show when={c} fallback={b}>a</Show>` or `<>{c ? a : b}</>` |

## check-readme-decisions

| `components-return-once`, `prefer-for` | `<Show>`/`<Switch>`/`<For>` is the built-in in a scope (a fix's condition), and how the fix writes and imports it | a lookup with its own copy of the compiler's shadowing flags | `solid_semantic::shadowing::shadowing_at`: the rule the compiler's `BuiltinShadowing` answers each tag with; `CheckCx::built_ins_for_fix` on the import facts (an alias of Solid's export, a type of that name at the top level, the declaration to join) |
| `components-return-once` | early, final and guard returns; what renders nothing | statements and literals | kept: control flow is the tree's (no fact orders returns) |
| `components-return-once` | a branch reads what the condition narrows (no `<Show>`/`<Match>`) | references: an identifier or `this` and its static members, by symbol | kept: TypeScript's narrowing is syntactic too (a test's references, a call's arguments, the object of a member tested, except on the props objects unless compared with a literal: `solid_semantic::snapshots::props_objects`); no type is asked |
| `components-return-once` | a condition that never changes (not reported) | — | the evaluation fact (`CheckCx::reruns`, FACTS2 E): `No(Settled::Constant)`, every leaf a literal, `typeof` of a host's own global (`window`, `document`, `process`, …), `undefined`/`NaN`/`Infinity`, Solid's imports, a `const` the constants fold or whose initializer is such an expression (`Origins::constant`), or a member of closed data nothing writes; also the build's environment (`import.meta.env.NAME`, or a `const` holding it: `Origins::environment`) a props member at a key constant at every render site (`CheckCx::prop_constancy`); a context's value at a key constant at every provider and in the default (`CheckCx::context_read`); and `!`, `&&`, `||`, `??` and comparisons over these |

## check-readme-facts

- `components-return-once`: components, server code, shadowing.

## compiler-readme

| `solid/components-return-once` | an early `return`, or a final conditional `return`, in a component (it runs once); fixes: `<Show>`, `<Switch>`/`<Match>` or a fragment |

## architecture

- `solid/components-return-once`: an early `return` in a component; a final `return` of a
  ternary or logical expression (not when only conditions that never change decide it,
  the evaluation fact's `Settled::Constant`: `typeof window`, `isServer`, a `const` literal;
  `import.meta.env.NAME`; a member of the props at a key the per-prop constancy fact,
  `CheckCx::prop_constancy`, proves constant at every render site; a context's value at a key
  the context constancy fact, `CheckCx::context_read`, proves constant at every provider and in
  the default), fixed with `<Show>` (`<Show when={!(t)}>` for an empty
  consequent), `<Switch>`/`<Match>` for a chain, when those names are the built-ins there
  (unbound and in `builtIns`, or Solid's own import: the compiler's shadowing rule; an unbound
  one is imported by the same fix, so TypeScript resolves it, and an alias of Solid's export,
  `import { Show as When }`, is written instead: `CheckCx::built_ins_for_fix`) and every
  branch they make a child is never a function (a function child is a render callback; #61) and
  no branch reads what the condition narrows (`x`, `x.y`, a member's object: TypeScript types
  a child outside the condition, so `<Show when={x}>{x.y}</Show>` loses the narrowing; #124), and always
  with a fragment around the condition. A guard, the only early return written as `if (c)
  return a;` directly before the final `return b;`, is fixed the same way (`<Show when={c}
  fallback={b}>a</Show>`, `<>{c ? a : b}</>`): nothing runs between the two. Components:
  functions holding JSX of their own, not lowercase-named (a declarator's name, or an object
  literal property's key: `{ control: () => <b /> }`, unless the key names a component or the
  object is passed directly to a call, `createFileRoute(…)({ errorComponent })`), render props, callbacks of a
  non-PascalCase call, IIFEs, methods or class fields (eslint counts the last three), nor
  functions only ever called directly at the top of a JSX child the compiler re-evaluates
  (`components::ReRendered`: their body runs again with every change it reads).

## lint-design-status

✅ shipped

## lint-design-plan

—
