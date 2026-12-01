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
  through it the host (`solidjs_compiler::check`, the napi `check` and `transform`'s `checks`).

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
  TSRX modules are not checked (their tree is lowered; a fix in TSX would not be TSRX).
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
| `solid/components-return-once` | an early `return` in a component; a final `return` of a ternary or logical expression | `<Show>` (`!(test)` for an empty consequent), `<Switch>`/`<Match>` for a chain, when they are the built-ins there; always a fragment around the condition |
| `solid/no-destructure` | a component's props destructured in its parameter, or `const { a } = props` in its body | parameter form: `props`, each use `props.key` (`{ a }` shorthand kept), when every property is plain and every use a read and `props` is free |
| `solid/no-react-specific-props` | `className`, `htmlFor`, `key` on a native element the DOM or SSR output lays out | rename (unless `class`/`for` is there too); remove `key` |
| `solid/prefer-for` | `{items.map(item => <li />)}` as a JSX child the compiler re-evaluates, holding JSX, not over a literal of constants | `<For each={items}>{item => ...}</For>` for a one-parameter callback when `For` is the built-in there |
| `solid/reactivity` | a top-level `const` of a component holding a prop read (`props.a.b`) or a signal or memo read (`count()`, from Solid's `createSignal`/`createMemo`), used as a whole value in a tracked JSX position | read the source there (`{props.a.b}`), when its root means the same binding at the use |

What each rule leaves alone, and why, is in its module's documentation (`src/rules/*.rs`).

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
`tests/server_code.rs`: `cargo test -p solid_check`. Over every in-repo input and the corpus,
`crates/solid_diff/tests/checks.rs` (every diagnostic on the in-repo inputs reviewed in
`crates/solid_diff/checks.golden`; every fix compiles and removes one diagnostic; `transform`
prints the same with checks on), and `solid-diff --checks` (0 moved). The JavaScript surface:
`packages/compiler/__tests__/checks.test.js`.
