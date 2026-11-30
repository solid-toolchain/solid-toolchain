# Simplification, batch 7: static values by one rule in every mode

Branch `collect-at`, from `origin/main` (3c5dfe5, D1 and D5 done). The batch is simplification
step 23 (`simplification.md`), the global rule batch 4 left open. Its purpose is ARCHITECTURE.md
D3: `AnalysisOptions::collect_at` was the last field in which the client and SSR analysis keys of
a module differed, so a host cache could share their parse but not their facts or plans. It is
gone. The DOM and SSR compiles of a module now derive equal keys (`TransformOptions::analysis`)
and get equal facts and plans.

| Commit | What | Outcomes moved (in-repo / corpus) | Ledger |
| --- | --- | --- | --- |
| change | one visibility rule for static values; `CollectAt`, the module-constant fallback, the statement replay and the deferred nested-root lookup removed; probe `dom-static-values-scoping.tsx` | 78 on 3 probes, 73 new (the probe) / 0 | 0 |
| snapshot | `crates/solid_diff/snapshot.tsv` re-recorded in place, `facts.golden` | | |
| allowlist | `official-allowlist.tsv`: the new intended differences | | |
| docs | this document, ARCHITECTURE.md D2/D3, DESIGN.md, READMEs, `simplification.md`, `upstream-sync.md` | | |

## The rule

`collect_at` existed only to reproduce legacy's two walks: SSR learned a statement's bindings
before the statement, the DOM after it. A name with no learned binding read the module's top-level
`const` of that name, wherever it was declared and even when another binding shadowed it.
Neither timing is what JavaScript does, and the two disagree with each other
(`let p = 1, b = <b>{p}</b>` folded on the server and not on the client).

The rule now, the same in every mode (`crates/solid_semantic/src/bindings.rs`):

> A reference sees the declaration it resolves to through scoping, wherever a read of it there
> can succeed with the declaration's value.

- **Imports and function declarations** are initialized before any code of their scope runs
  (module instantiation, function hoisting): seen everywhere in their scope. A function name that
  a `var` or a parameter also declares is not hoisted (the `var` assigns it later).
- **A never-reassigned `const` or `let`** is initialized when its declarator completes. A read
  of it either throws (temporal dead zone) or yields the initializer, so a value known there is
  the value every successful read gets. It is seen everywhere in its scope except in the function
  that declares it, before the declarator in source order, in code that runs where it is
  written: a top-level JSX root or an initializer. Every run of such code is in the temporal dead
  zone, so a read there can never succeed. A later declarator of the same declaration sees an
  earlier one; a declarator's own initializer does not see itself.
- **A nested function** runs when it is called. **A JSX root nested in another root's
  expression** is rendered when Solid evaluates that expression (a condition, a getter, an
  effect), possibly after the declarator. A read in either can succeed, so it sees the
  declaration wherever it is declared.
- **A `var`** is hoisted as `undefined`, and a declarator that does not run leaves it so: a read
  can succeed with the wrong value. It is seen only where it is provably assigned: in the
  function that declares it, after every declaration of it, when each of those runs whenever the
  function body does (only plain blocks between it and the body, no branch, loop, `switch`, `try`
  or label). Then it holds the last declarator's value.
- **Parameters, `catch` parameters, classes, enums, namespaces and globals**: nothing is known.

Values and flags are known only for names never reassigned anywhere in the module, as before.

An initializer in a nested function can read a declaration the walk reaches later
(`function C() { const c = P + "-x"; … } const P = "a";`, which is what the refresh transform
makes of a component declared after `P`). The walk takes the previous walk's answer there and is
repeated until those answers hold: once more per such chain, never for a module without one.

**Why not "declared before the reference in source order", strictly.** Step 23's first draft
and the plain TDZ reading for later module constants both say that. Two things the outputs
depend on break under it:

1. **Dev hydration (#4791).** The refresh transform hoists function-declaration components
   above the module's constants (`const Counter = _$$component(…)` at the top). Under the strict
   rule a dev client stops folding every module constant those components read, while the server
   (no refresh pass) still folds them. The client's template then has a hole and markers where
   the server wrote text. `packages/compiler/__tests__/refresh-module-constant-fold.test.js` is
   that bug's regression test. The first measurement of the strict rule moved 12
   `vite/client-dev` outcomes this way, 5 of them corpus files (kobalte, solid-devtools ×2,
   solid-start, tanstack ×2).
2. **Nested roots before a declarator** (`dom-nested-late-binding.tsx`:
   `const el = <div>{props.n && <span>{late}</span>}</div>; const late = "x";`). Under the strict
   rule the `<span>` reads `late` at runtime. Solid's render effect evaluates the condition while
   `A()` runs, so the component throws `Cannot access 'late' before initialization` where it
   rendered `<span>x</span>` (runtime proof below). Babel's `evaluate` folds it too.

The refined rule keeps both and is still one rule. It asks where a read can succeed, and the only
`const` reads it refuses to fold are those that always throw.

**What it does not prove.** It does not prove that a deferred read happens after
initialization. Take a component called before the module's constants are initialized, such as
`render(App)` placed before `const TITLE = …`. The source throws at the read; the compiled
output has the value in the template. That is the one behavior difference the rule allows, and
it only affects code that throws.

**`var` and Babel parity.** A first cut never folded a `var`. That broke
`parity-probes.test.js` ("var hoisted out of block keeps classification": Babel folds a `var`
read after its declaration). Batch 3's precedent is to keep these probes at parity. The
"provably assigned" rule keeps that case, and still refuses the case Babel gets wrong
(`if (c) { var a = "x"; } <p>{a}</p>`).

## How it was measured

Before: `solid-diff --record` (and `--canonical`) at 3c5dfe5. It was built from a `git archive`
of `origin/main` in scratch, with its own target directory, and recorded the in-repo and corpus
inputs in one file (361,737 outcomes). After: the same on the branch. Every moved outcome was read
with `solid-diff --dump` on both builds.

| | raw | canonical |
| --- | ---: | ---: |
| outcomes compared | 361,737 | 361,737 |
| moved, in-repo | 78 | 78 |
| moved, corpus | 0 | 0 |
| new (the probe) | 73 | 73 |

By probe and task family:

| Probe | Moved | DOM | dynamic | universal | SSR | `vite/client-dev` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `ssr-holes-statements.tsx` | 44 | 26 | 7 | 10 | 0 | 1 |
| `dom-nested-bindings.tsx` | 33 | 26 | 6 | 0 | 0 | 1 |
| `ssr-nested-ref-dropped.tsx` | 1 | 0 | 0 | 0 | 0 | 1 |

No SSR outcome moves. Every move is a client output that now agrees with SSR's reading (1), or
JavaScript's hoisting (2, 3).

The corpus ledger (`corpus.test.js`) does not move: no corpus outcome moved, so there is no ledger
commit. The corpus snapshot in `corpus/.cache` re-records byte for byte. `solid-diff --passes`
gives the same verdicts before and after.

## What moved, by category

### 1. A `let` declarator seen by a later declarator: the client reads it as SSR did

`ssr-holes-statements.tsx`:
`let p = 1, third = <p>{a}</p>, fourth = <i id={b} />, fifth = <b>{p}</b>;`. SSR already folded
`p`, because it learned the statement first. The DOM, universal and dynamic modes did not. They
fold it now, and the declaration is no longer split around the root:

```diff
 // jsx/dom
-var _tmpl$4 = /* @__PURE__ */ _$template(`<b>`);
+var _tmpl$4 = /* @__PURE__ */ _$template(`<b>1`);
 …
-let fourth = _el$5;
-var _el$6 = _tmpl$4();
-_$insert(_el$6, p);
-let fifth = _el$6;
+let fourth = _el$5, fifth = _tmpl$4();
```

### 2. A function declaration is hoisted

`dom-nested-bindings.tsx` has `<b onClick={handle}>` in a root above `function handle() {}`. A
function declaration is initialized when its scope is entered, so `handle` is a function at the
root, and the handler is delegated directly:

```diff
-import { addEvent as _$addEvent } from "@solidjs/web";
 …
-		_$addEvent(_el$6, "click", handle, true);
+		_el$6._$$click = handle;
```

Both read `handle` at the same moment, and a click calls it either way.

### 3. Dev output agrees with production after refresh hoisting

`ssr-nested-ref-dropped.tsx`, `vite/client-dev`: refresh hoists `F` above `declare const r`.
Legacy's walk had not learned `r` at F's root. So the dev client checked at run time whether `r`
is a function and otherwise assigned to it, while the production client (no hoisting) applied it
as a callable ref. F's body is a nested function, so it sees `r` wherever it is declared, and dev
now matches production:

```diff
-		var _ref$ = r;
-		typeof _ref$ === "function" || Array.isArray(_ref$) ? _$ref(() => {
-			return _ref$;
-		}, _el$8) : r = _el$8;
+		_$ref(() => {
+			return r;
+		}, _el$8);
```

`crates/solid_diff/tests/passes.rs` (`the_jsx_pass_sees_the_declarations_refresh_moved`) asserted
the old dev-only answer. It now asserts that the chain and the one call agree and apply `r`.

### 4. Miscompiles on `main` that no input reached (new probe)

`dom-static-values-scoping.tsx` records three cases where `main` folds a value the program never
reads, and the hoisting of category 2:

- `for (const item of ["a", "b"]) out.push(<b>{item}</b>)` with a module `const item = "module"`
  folded `module` (legacy's module-constant fallback ignored the shadowing loop head).
- `catch (item) { return <p>{item}</p>; }`: the same.
- `if (c) { var a = "x"; } return <p>[{a}]</p>;` folded `x` when `c` is false.

```diff
 // jsx/dom, against main
-var _tmpl$ = /* @__PURE__ */ _$template(`<b>module`);
+var _tmpl$ = /* @__PURE__ */ _$template(`<b>`);
-var _tmpl$4 = /* @__PURE__ */ _$template(`<p>[x]`);
+var _tmpl$3 = /* @__PURE__ */ _$template(`<p>[<!>]`);
```

### What did not move

- A nested function reading a later module constant
  (`const later = () => <p>{afterwards}</p>; const afterwards = "…"`), and a nested root reading a
  later `const` of its function (`dom-nested-late-binding.tsx`), fold as before.
- `dom-static-values.tsx`'s `var` in a plain block and its redeclared `var` fold as before. They
  are provably assigned.

## Runtime proofs

These use Node 26.13 and jsdom with the published runtime the vitest suites bundle
(`packages/compiler/__tests__/runtime/published.js`). Each case was compiled by an addon built
from 3c5dfe5 ("before") and one built from the branch ("after"). Each was rendered on the client,
rendered on the server (`renderToString`, hydratable), and then hydrated from the server's HTML
by the hydratable client build. No case logged a hydration error.

| Case | Before (client / SSR / hydrated) | After |
| --- | --- | --- |
| nested root before its `const` (`dom-nested-late-binding.tsx`), plain and with a signal | `<div><span>x</span></div>` everywhere | the same |
| `let p = 1, B = () => <b>{p}</b>` | `<div>1<b>1</b></div>` | the same |
| `let p = "one", el = <p>{p}<i /></p>` | `<p>one<i></i></p>` | the same |
| `var` in a plain block, redeclared `var` | `block var`, `second` | the same |
| hoisted `function handle`, then a click | client `1`, SSR `0`, hydrated then clicked `1` | the same |
| closure before a module constant | `<p title="late">late<i></i></p>` | the same |
| `var` in an untaken branch | `<p>[x]<i></i></p>` (**wrong**) | `<p>[]<i></i></p>` (client `[<!---->]`, SSR `[<!--$--><!--/-->]`, hydrates) |
| loop head shadowing a module constant | `<b>module</b><b>module</b>` (**wrong**) | `<b>a</b><b>b</b>` |
| `catch` parameter shadowing a module constant | `<p>module…` (**wrong**) | `<p>c…` |

The strict rule's output for the nested-root case threw `Cannot access 'late' before
initialization` on the client and the server. That is why the rule was refined (above).

## Official comparison

`solid-diff --official <dir> --compare` against `@solidjs/compiler` 2.0.3 (npm `latest`): 361,810
outcomes, 40,631 different, **0 new divergence** after two allowlist entries. Against `main`
before the batch (40,506 different), every change is on the four probes: 125 more differences,
and 8 that differed only in `map` now differ in `code`.

- `*`, `code`, `/dom-static-values-scoping.tsx,/dom-nested-bindings.tsx,/ssr-holes-statements.tsx`:
  126 outcomes. Babel's `evaluate` folds the shadowed name and the untaken `var`, does not fold
  the earlier `let` declarator, and does not hoist `handle`.
- `vite/client-dev`, `code`, `/ssr-nested-ref-dropped.tsx`: 1 outcome (category 3; upstream keeps
  the dev-only runtime check).

The 2 `map` differences of the new probe fall under the existing oxc 0.160 entry.
`docs/upstream-sync.md`'s recorded result is updated.

## Tests

- `crates/solid_semantic/tests/bindings.rs` is rewritten for the rule: declarators, the temporal
  dead zone, nested functions and roots, the repeated walk for an initializer chain in a nested
  function, scoping, `var`, hoisting.
- `crates/solid_compile/tests/analysis.rs` asserts that the DOM and SSR keys are equal (also with
  printing options varied). A new test compiles every probe and Babel fixture as DOM and SSR,
  each under its own mode's key, and asserts equal facts and plans.
- `crates/solid_diff/tests/facts.rs`: the SSR mode is gone, because it is the DOM's.
  `facts.golden` is re-recorded.
- `crates/solid_diff/tests/passes.rs`: see category 3.

## Performance

`packages/compiler/benches/compile.rs` (divan), with the main and branch binaries alternating,
best of 5 medians:

| Benchmark | main | branch | |
| --- | ---: | ---: | ---: |
| corpus `jsx_dom_hydratable_dev` | 25.10 ms | 24.75 ms | −1.4% |
| corpus `vite_client_dev` | 42.43 ms | 41.89 ms | −1.3% |
| corpus `vite_ssr` | 23.53 ms | 23.19 ms | −1.4% |
| corpus `refresh` | 12.89 ms | 12.77 ms | −0.9% |
| corpus `server_fn`, `source_names`, `lazy` | 8.67, 7.26, 3.64 ms | 8.67, 7.25, 3.61 ms | 0 to −1.0% |
| fixtures `dom` | 1.585 ms | 1.555 ms | −1.9% |
| fixtures `dom_hydratable` | 1.663 ms | 1.626 ms | −2.2% |
| fixtures `ssr_hydratable` | 2.116 ms | 2.086 ms | −1.4% |
| fixtures `tsrx_dom` | 1.668 ms | 1.646 ms | −1.3% |
| fixtures `universal` | 0.440 ms | 0.430 ms | −2.3% |

The walk no longer replays each symbol's declarations through frame exits at every reference.

## Risk

Low. Every moved output was read, and the representative ones were run. The corpus does not
move. The change allows one behavior difference: a `const`/`let` read that would throw in the
temporal dead zone may fold, in a nested function or nested root. It removes three miscompiles
(a shadowed name, an unassigned `var`).

## Full suites

On the branch head, with `CARGO_BUILD_JOBS=6`:

| Suite | Result |
| --- | --- |
| `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 177 passed, 0 failed |
| `--exclude solid_diff --no-default-features` | 150 passed, 0 failed |
| `--exclude solid_diff --no-default-features --features solidjs-compiler/tsrx` | 179 passed, 0 failed |
| `solid-diff` against the new snapshot | 0 of 98,075 in-repo and 0 of 263,735 corpus outcomes moved |
| `solid-diff --passes` | the same verdicts as `main` |
| fuzz gate (`cargo test -p solid_fuzz --release --test short`) | passes |
| `solid-fuzz --seed 0xc011ec7 --iterations 100000 --all-tasks` | 4 findings, all reproduced at the same indices on `main` (with the probe copied in): an `export` inside a function body panics with a byte-range error. Not this batch's |
| compiler vitest (native release build, corpus ledger included) | 7,767 passed, 3 skipped |
| vite-plugin vitest | 215 passed |
| tsrx-mapper e2e | 13 passed |
