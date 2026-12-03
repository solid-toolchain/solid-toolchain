# solid_fuzz

## Purpose

Property fuzzing (`solid-fuzz`): generates JSX modules or mutates known inputs, and checks every
outcome under every task for properties that need no second compiler: no panic, the same outcome
twice and on another thread, output that parses and prints back the same, declared names, and
span independence.

It also holds the **fix check** (`fixes`, FACTS.md X): every fix a lint rule offers keeps the
output its rule declares, in every mode.

## Layer

Harness (dev-only). Above `solid_diff` and `solid_equiv`; nothing depends on it.

## Depends on / Used by

- **Depends on** (all behind the default `harness` feature): `solid_diff`, `solid_equiv` (the
  fix check's runtime half), `solidjs-compiler` (the binding's `check`), `solid_compile`,
  `solid_kernel`, `solid_syntax`. Without `harness` only the generator builds.
- **Used by:** none.

## Key types and entry points

- Binary `solid-fuzz` (`required-features = ["harness"]`): `src/main.rs` (`--seed`,
  `--iterations`, `--start`, `--threads`, `--mode`, `--all-tasks`, `--out`, `--print`).
- `generate::module`, `generate::mutate`: `src/generate.rs`; `properties`:
  `src/properties.rs`; `run`, `Config`, `Mode`, `gate_tasks`, `seeds`: `src/check.rs`.
- `fixes` (`src/fixes.rs`): `Contract`, `DECLARED`, `offers`, `check_offer`, `run_pairs`,
  `check`, `minimize`, the inputs (`rule_test_cases`, `golden_cases`, `fuzz_cases`,
  `corpus_cases`, `dir_cases`); `solid-fuzz --fixes`.

## Invariants

- Dev-only: never a dependency of the shipped host.
- Deterministic: a seed and an iteration index name an input exactly, so a finding replays
  with `--seed <n> --start <i> --iterations 1`.
- The gate's `KNOWN` list is exact: a new violation fails, and so does a listed one that no
  longer violates.

## The fix check

A lint fix is checked as an editor or `--fix` applies it. The rules run through the binding's
`check` under each mode's options (`fix_tasks`: DOM, SSR, both hydratable, dev, `lowerShow` off,
universal, dynamic; the compile's own render configuration), each suggestion is applied alone,
and so are all of a run's first suggestions at once (`--fix`). Under every task of the family it
was offered in (a web build's DOM and SSR, universal, dynamic):

1. the fixed source compiles wherever the original did;
2. the rule reports fewer cases after it;
3. the output is what the rule declares (`Contract`): by default **the same code** (dev builds'
   source locations masked; `self-closing-comp` also lets a comment move: both outputs are
   reprinted without comments, so whitespace between tokens is the printer's and every string,
   template and text keeps its own). A fix that changes code on purpose declares a runtime
   contract in `DECLARED`, with the rule's own words: the same behaviour, or the same first
   render (what happens on updates is the fix's purpose), or named `solid-equiv` categories that
   may change, or a rename (`Renames`: the props its edits rename, by their names in the
   original, read on both sides as the rule says they mean). The two sources then run under
   Solid 2.0.4 (`solid_equiv::FixRun`: client, SSR, SSR with hydration, the client hydrating its
   own server's HTML; every bound event dispatched, calls compared as a multiset; the client
   once more with no props), which must find no other difference.

The declared contracts: `self-closing-comp` the same code, a comment may move;
`components-return-once`, `reactivity`, `no-destructure` the same first render;
`prefer-for` the same first render, `order` may change, no absent-props run (an absent list:
`.map` throws, `<For>` renders nothing); `no-react-specific-props` the same behaviour with
`className`/`htmlFor` read as `class`/`for` and `key` left out; `event-handlers` the same
behaviour with the renamed attribute read as the listener for the rule's event (`onclick`:
`click`, `ondoubleclick`/`onDoubleClick`: `dblclick`), or a spread's constant listener as the
attribute.

A rule not in `DECLARED` gets the strictest contract, so a new rule is gated by default. Inputs
that are no valid program (most are the fuzzer's: a mutation that does not parse, an import
beside a declaration of the same name) are left out; an original that throws on its first render,
never finishes, or is a runtime spec is not comparable at run time (its static half still runs).

**What the runtime half does not see** (a fix whose code differs is accepted there unless the
web build's run shows a difference):

- A universal or dynamic renderer's code difference under a runtime contract: there is no
  runtime to run it on (a logging `@solidjs/universal` renderer would be).
- Option variants (`lowerShow` off, no wrapped conditionals, dev, source names, props hoisting
  off): the pairs run with the default options only.
- Server functions are never called: a fix's change to what one throws or returns is seen only
  through the default contract (the same code).
- Props are either all stubs (there, truthy) or all absent: a condition over two props with one
  present and one absent (`props.x && props.y`) is not reached.
- `calls` has no order (a reordered pair of calls passes), and a driver that calls an exported
  setter after the first render is not run.

**The rule fuzzer template.** A rule PR's fuzzer is this check on its rule:

```sh
solid-fuzz --fixes --rule solid/<id> --iterations 50000            # tests, in-repo inputs, fuzz
solid-fuzz --fixes --rule solid/<id> --set <dir-of-repros> --minimize --out <dir>
solid-fuzz --fixes --rule solid/<id> --set corpus                  # after `corpus.mjs fetch`
```

`SOLID_FIX_SHOW=1` prints each failing fix's source and fixed text, `SOLID_FIX_TRACE=1` every
undeclared runtime difference and why a pair was not comparable. The gate
(`tests/fixes.rs`) runs every rule on its tests' sources (every string literal of
`crates/solid_check/tests`), the in-repo inputs and 10,000 fuzzed modules: a new rule's tests are
in it by default. Its `KNOWN` list holds the merged rules' fixes that fail today, exactly: by
rule, input, fix and the failure's signature (every undeclared difference), so another failure on
a listed input fails the gate.

### Known failures (merged rules)

The gate's `KNOWN` list, at the fix check's introduction (FACTS.md X). Each reproduction is in
`fixes/`; the rule is not changed here.

- **F1, `solid/no-destructure`** ("Use `props` and read each prop where it is used", "Read each
  member where it is used"): a destructured function called bare becomes a call through the
  object it came from, so the callee's `this` changes from `undefined` to that object.
  `function Spinner({ show }) { return <i>{show()}</i>; }` → `props.show()` (client and SSR);
  `const { address } = props.inbox; … {address()}` → `props.inbox.address()`; and
  `function Frame({ Icon, label }) { return <div><Icon size={2}>{label}</Icon></div>; }` →
  `<props.Icon>`, which SSR calls as `props.Icon({...})` (`this` is `props`; the DOM's
  `createComponent` passes none). Also on the corpus (`tanstack-solid`: `Auth.tsx`'s
  `afterSubmit()`, `Spinner.tsx`'s `show()`), and in a handler, which the dispatched events reach
  (`onClick={() => onPick()}` → `props.onPick()`, a rule test's literal). Observable only by a
  function that reads `this`. With no props at all, `Spinner`'s original renders `<i></i>` (the
  compiler inserts `show` itself for `{show()}`, and inserts `undefined` as nothing), and the fix's
  `props.show()` throws.

## Tests

The gate: `cargo test -p solid_fuzz --release --test short` (seed `0x5eed`, 2,000 iterations,
generated and mutated).
`tests/fixed.rs`: the properties of fixed findings' probes (in `solid_diff/probes`), which the
gate's iterations need not reach.
The fix check: `cargo test -p solid_fuzz --release --test fixes -- --include-ignored` (Node and
`pnpm install` for the runtime half; CI's `solid-equiv` job, about 7 s here on 8 threads); without
`--include-ignored` only its static probes run.
