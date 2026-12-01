# solid_check

## Purpose

Checks: the read-only sibling of `solid_passes::Pass` (ARCHITECTURE.md D6). A check reads the
tree, the facts the JSX transform computed on it and, when the caller has them, the render
plans, and reports `solid_kernel::Diagnostic`s, with fix suggestions where an edit is known to
be safe. It never changes the tree and never emits code. Lint rules are checks; each one's
diagnostic code is its rule id (`solid/no-destructure`).

## Layer

Analysis: beside `solid_plan`, below the emitters, the passes and the pipeline. It depends on
nothing that can change a tree or print one, and only ever holds `&Module`: the layering is
what guarantees a check is read-only.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_semantic`, `solid_plan` (the `Plans`
  type), oxc's AST, visitor and scoping.
- **Used by:** `solid_compile` (`check`, `transform_with_checks`, `Session::run_checks`), and
  through it the host (`solidjs_compiler::check`, the napi `check` and `transform`'s `checks`);
  `solid_project` (`primitive`, `is_solid_module`: `solid/no-accessor-as-prop`'s signals declared in
  the file).

## Key types and entry points

- `trait Check { rule, description, needs, run, visits, component, jsx_element, jsx_child }`:
  a rule. `run` is a whole-module check with a walk of its own; the hooks are called by the
  runner's **one shared walk** (`Visits` says which): each component found
  (`ComponentFn`), each JSX opening element, each JSX child with its scope. Every rule
  shipped uses the hooks, so all of them together cost one walk of the tree.
- `CheckCx`: what a check reads (`module`, `facts`, `plans`, `options`, `imports()`,
  `server_code()`, `text()`) and `report(span, message, suggestions)`. Nothing is reported in
  server-only code (`ServerCode`).
- `run(module, facts, plans, options, rules) -> Vec<Diagnostic>`: runs a selection
  (`RuleSetting`: a rule and its severity) on one analyzed module, diagnostics in source order.
  A lowered TSRX module is checked like any other (its spans are the `.tsrx` file's); the tools
  filter what lands on generated code, write a fix in TSRX's spelling where the mapping is
  exact (a shorthand attribute, a dynamic tag's closing tag) and drop the fixes that still do
  not reload as TSRX (`solid_frontend`'s `admit`, ARCHITECTURE.md D11; the rules write TSX
  and stay unaware of the language), and the compile's own entries (`solid_compile::check`,
  `transform` with checks) do not run the rules on TSRX.
- `Primitives` (a module's bindings from Solid's primitives: accessors and stores, `CheckCx::primitives`),
  `primitive(name)` and `is_solid_module` (what `solid_project`'s `no-accessor-as-prop` reads too).
- `types` (ARCHITECTURE.md D12): `Ask` (`Accessor`: one of Solid's accessor types, by the
  alias declaration's module; `ArrayMap`: the standard library's `Array`/`ReadonlyArray`
  `map`), `Question` (an ask at an identifier's span), `Answer` (`Yes`, `No`, `Unknown`) and
  `Pending` (the diagnostic for each outcome; `unknown` is the rule's fast-facts result). A
  rule declaring `Needs::TYPES` reports such a case with `CheckCx::ask`; `run` resolves every
  case as unknown (the compile's checks: no type layer), `run_typed` keeps them (`Checked {
  diagnostics, pending }`) for a host that answers them (`solid_project`, `solid_types`).
  `asks_types(rules)`.
- `RULES`, `rule(id)`, `recommended()` (every rule as a warning), `NEEDS` (what checks read:
  within the JSX transform's own facts, so a host checks on the transform's analysis for free).
- `ComponentFn`: the functions the rules treat as components (eslint-plugin-solid's rule,
  narrowed: they hold JSX of their own; not lowercase-named, render props, callbacks of a
  non-PascalCase call, IIFEs, methods or class fields).
- `ServerCode`: functions with the server directive (`"use server"`), a module that has it,
  and, to a fixed point, the module's unexported functions referenced only from server code.
- `built_in_in_scope`: whether `<Show>` written in a scope renders the runtime's built-in (the
  compiler imports it there, or it is Solid's own import): the condition of every fix that
  writes a built-in.

## The rules

Named after eslint-plugin-solid's (MIT), whose semantics they follow, narrowed to what the
compiler's facts decide.

| Rule | Reports | Fix |
| --- | --- | --- |
| `solid/components-return-once` | an early `return` in a component; a final `return` of a ternary or logical expression | `<Show>` (`!(test)` for an empty consequent), `<Switch>`/`<Match>` for a chain, when they are the built-ins there; always a fragment around the condition. A guard (`if (c) return a;` directly before the final `return b;`, the only early return) becomes `<Show when={c} fallback={b}>a</Show>` or `<>{c ? a : b}</>` |
| `solid/no-destructure` | a component's props destructured in its parameter, or in its body (`const { a } = props`, the props being the parameter or Solid's `merge`/`mergeProps`/`omit`/`splitProps` of it); a prop's value destructured in its body (`const { a } = props.inbox`) when a local is read in a tracked JSX position | parameter form: `props`, each use `props.key` (`{ a }` shorthand kept), when every property is plain, every use a read and `props` is free (but for a local named `props`); a prop's value: each use reads the member (`props.inbox.a`) and the declaration goes, when the pattern is plain, every use a read and the root the same binding there |
| `solid/no-react-specific-props` | `className`, `htmlFor`, `key` on a native element the DOM or SSR output lays out | rename (unless `class`/`for` is there too); remove `key` |
| `solid/prefer-for` | `{items.map(item => <li />)}` as a JSX child the compiler re-evaluates, holding JSX, not over a literal of constants | `<For each={items}>{item => ...}</For>` when `For` is the built-in there, for a callback with no parameter, the item, or the item and an index (each read of the index becomes `i()`, `<For>`'s accessor) |
| `solid/reactivity` | a top-level `const` of a component holding a read made once, used as a whole value in a tracked JSX position: a prop read (`props.a.b`, on the props or Solid's `merge`/`omit`/`splitProps` of them), a store read (`state.a`, from Solid's store primitives, or destructured from one), a signal or memo read (`count()`, `user().name`, or destructured: `const { name } = user()`), or a value computed from reads with operators only (`props.size ?? "md"`, `count() * 2`) | read the source there (`{props.a.b}`, `{(count() * 2)}`), when every name it reads means the same binding at the use |

What each rule leaves alone, and why, is in its module's documentation (`src/rules/*.rs`).

**With a type layer** (D12; the table above is the fast-facts behavior, what the compile's own
checks report): `solid/prefer-for` asks whether the `.map` is an array's and is not reported
when proven otherwise; `solid/reactivity` also reports a read made once of a callee (a `const`,
an import, a member of one) proven one of Solid's accessors (a custom primitive's, a
library's, a memo passed as a prop). `solid/no-accessor-as-prop`'s questions are the project
host's (`solid_project::rules`).

**Never duplicating TypeScript** (D12). A rule reports only what TypeScript accepts but is
wrong for Solid. `solid/no-accessor-as-prop` (the project host's, named and meant as
eslint-plugin-solid's) is scoped that way: in a file TypeScript checks (`.ts`, `.tsx`,
`.tsrx`; `.js`/`.jsx` under the tsconfig's `checkJs` or `// @ts-check`; not with
`// @ts-nocheck`) it looks only at attributes whose value TypeScript does not check, decided
from the attribute's name first:

| Attribute in a checked file | TypeScript | The rule |
| --- | --- | --- |
| `class`, `title`, `style`, `value`, any plain name; `aria-*` | typed: rejects `count` (TS2322), or rejects the name | silent, nothing asked |
| `data-*` | a hyphenated name: not checked (Solid's `data-${string}` index signature is not applied in JSX) | reported |
| `attr:title`, `bool:hidden` | Solid's types declare no namespaced name; its value is never checked | reported |
| another hyphenated name (`stroke-width`, `my-attr`) | typed or not, depending on the element and the types | asks `Ask::AcceptsFunction` (the contextual type at the attribute): reported only when it is absent, `any`, `unknown` or holds a call signature; nothing without a type layer |

```tsx
const [count] = createSignal(0);
<div class={count} />          // TypeScript's error (TS2322): not reported
<div data-count={count} />     // reported, fix `count()`
<div attr:title={count} />     // reported
<svg stroke-width={count} />   // asked: typed `string | number`, so TypeScript's: not reported
<svg my-attr={count} />        // asked: undeclared, TypeScript accepts it: reported
```

In a file TypeScript does not check (`.jsx` without `checkJs`), every value attribute is
looked at, as the facts decide (`<div class={count}>` reported). Not covered by design: a
plain-named attribute typed `any` (`inlist` in `@solidjs/web` 2.0.4's types), and a project
with no JSX types at all; covering them would mean asking about typed attributes.

## Invariants

- A check never mutates and never emits: it holds `&Module` and cannot name an emitter or a
  pass.
- A check reads only `NEEDS` (`solid_compile` asserts the JSX transform's needs hold them), so
  checks inside `transform` cost no extra analysis, and the output is the same with or without
  them (`solid-diff --checks`, `crates/solid_diff/tests/checks.rs`).
- Precision over coverage: a rule reports only what it can decide, and a fix only where the
  edit is known to compile and to remove the diagnostic.

## Tests

Per rule, `tests/<rule>.rs` (reported, not reported, each fix applied and checked again),
`tests/types.rs` (the type questions with canned answers: where each rule asks, at which
token, and that every answer unknown is the fast-facts result),
`tests/server_code.rs`, and `tests/eslint_plugin_solid.rs` (eslint-plugin-solid's own suites for
the five shared rules, every valid case silent, every invalid one reported or listed as an
intentional non-report with its reason; the cases in `tests/support/eslint_cases.rs`):
`cargo test -p solid_check`. Over every in-repo input and the corpus,
`crates/solid_diff/tests/checks.rs` (every diagnostic on the in-repo inputs reviewed in
`crates/solid_diff/checks.golden`; every fix compiles and removes one diagnostic; `transform`
prints the same with checks on), and `solid-diff --checks` (0 moved). The JavaScript surface:
`packages/compiler/__tests__/checks.test.js`.
