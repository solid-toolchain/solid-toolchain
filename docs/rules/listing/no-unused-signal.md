<!-- solid/no-unused-signal: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-unused-signal` | a `const` destructuring Solid's `createSignal` (`const [count, setCount] = createSignal(0)`, not exported; `solid_semantic::signal_tuples` on `solid_semantic::calls`) with no argument or a primitive literal one (string, number, bigint, boolean, `null`, a template with no expression) and **no options**, that is **never written** (no setter, or one nothing references, while the getter is read) or **never read** (its setter referenced, every reference of it a call whose result is dropped and whose arguments cannot let the value out: a value that is never a function, or an updater computing a primitive from its parameter; the getter absent or with no value use, every use of it a read; an updater's parameter inert only while every value written is a non-bigint primitive); never a store or an optimistic value, nor in a module importing Solid's `DEV` or `getOwner`, binding a Solid module as a whole or reading an owner's `sourceMap` (the dev tools may read and write any signal of an owner); a binding TypeScript reports unused (TS6133) is left to it wherever it checks the file (the coverage fact, `TypeScope::may_be_checked`: a host that cannot tell counts as checking) | none (report only) |

## check-readme-decisions

| `no-unused-signal` | the tuples, every use of each half, contained writes, whether every value written is a primitive | — (new) | facts: `solid_semantic::calls` (the proven `createSignal` call and its standard tuple, every value use of each half by kind, opacity, `solid_semantic::signal_tuples` on it (`Origins::holds` for an initial value or a written value named by a binding); kept in `signal_tuples`: where a call's result is dropped, contained setter arguments, the dev tools (every getter use is a read: no code is provably untracked) |
| `no-unused-signal` | whether TypeScript reports the binding unused | — (new) | the file's dialect and pragmas (`solid_semantic::pragmas`), then, in JavaScript with no pragma, the host's `checkJs` (`AnalysisOptions::checks_js`) |

## check-readme-facts

- `no-unused-signal`: the call graph (`calls`), imports, origins (holds), scoping, all through `signal_tuples`; the file's pragmas and the host's `checkJs` (`AnalysisOptions::checks_js`).

## compiler-readme

| `solid/no-unused-signal` | a signal over a primitive literal (or nothing), with no options, never written (a plain value would do) or never read (its writes have no effect); stores, optimistic values and modules importing `DEV` or `getOwner` are not checked; a binding TypeScript reports unused (TS6133) is left to it wherever it checks the file; no fix |

## architecture

- `solid/no-unused-signal`: a `createSignal` tuple, destructured in a `const`, over a primitive
  literal (or nothing) and with no options, from the facts layer's
  `solid_semantic::signal_tuples` on the call-graph facts (`solid_semantic::calls`: the proven
  primitive, the tuple's standard shape, every value use of each half, opacity), built only where a light pre-check leaves a report possible. **Never written**: no
  setter, or one with no value use, while the getter is read. **Never read**: the setter used,
  every use of it a call whose result is dropped and whose arguments cannot let the value out,
  and the getter absent or with no value use (every use is a read: no code, the module body
  included, is provably untracked); an updater's parameter inert only while every value written
  is a non-bigint primitive. Report only, no fix. Not stores or optimistic values, nor an exported
  declaration, nor a module importing Solid's `DEV` or `getOwner`, binding a Solid module as a
  whole (namespace, default, dynamic `import()`, `require`) or reading an owner's
  `sourceMap`. A binding TypeScript reports unused (TS6133) is left to it wherever it
  checks the file (D12: `solid_semantic::pragmas::type_checked` with the host's
  `AnalysisOptions::checks_js`; no `tsconfig.json` option is read).

## lint-design-status

✅ shipped, narrowed (facts: `solid_semantic::signal_tuples` on `solid_semantic::calls`; `createSignal` over a primitive literal or nothing, no options; not stores or optimistic values; nothing where `DEV`/`getOwner` is imported; "never read" only with a referenced setter; report only; a binding TypeScript reports unused, TS6133, left to it wherever it checks the file)

## lint-design-plan

wider initial values, stores and options only with an exact answer to what they share or call back ([`docs/rules/no-unused-signal.md`](rules/no-unused-signal.md))

## lint-comparison

- [`no-unused-signal`](../rules/no-unused-signal.md): narrowed to signals over primitive literals, report only
