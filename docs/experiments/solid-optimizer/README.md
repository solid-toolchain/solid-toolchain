# Experiment: solid-optimizer as a pre-pass, and what a native port needs

Throwaway prototype on the local branch `optimizer-exp` (never pushed). Subject:
[lxsmnsyc/solid-optimizer](https://github.com/lxsmnsyc/solid-optimizer) `1.1.0` (MIT, Solid 2),
read at repository commit `d3f1483`. Tested 2026-12-01 on toolchain `5935ee9` + this branch.

**Verdict.** Do not ship the JS pre-pass, even opt-in. Port a subset natively, as compiler passes
with preconditions checked on our facts. On four real apps the optimizer changed 4–57% of the
JSX modules. Every page rendered the same and hydrated with the same nodes reused, and every
scripted interaction behaved the same. The gains were tiny: −0.04% to −0.05% gzipped client JS,
and a server bundle that grew by 137 B on Kobalte. The JS compile was single-threaded and cost
0.1–2.7 s per build. The targeted cases found three behaviour changes that the optimizer accepts
by design (a method's `this`, effect order, cleanup order), and one hydration break that it
does not (env-divergent imported constants, repro K). Provider removal fired 0 times in four
apps. Plain `<Show>` lowering duplicated what our compiler already does in production.

## 1. The prototype (`packages/vite-plugin/src/optimizer.ts`)

- Off by default. `optimizer: true | { fold, inline, alwaysInline, contexts, memos, conditionals,
  maxPasses, importedConstants, globalConstants, dev }`. The experiment-only
  `SOLID_TOOLCHAIN_OPTIMIZER=0|1|<json>` env override keeps every app's config unchanged.
- **Module mode only.** It runs `compile()` on each JSX module the native compile lowers. It
  skips `node_modules`, TSRX, other front ends and `compiler: "babel"`. It runs in builds only,
  unless `dev` is set. Source maps are composed through the existing map chain.
- **Imported constants.** Imports are resolved with `this.resolve` and the project files are
  read from disk. A module at depth d folds its imports' constants at depth d−1 (depth 3). The
  result is deterministic and cycle-safe, and the work is bounded. Bare packages that resolved
  into `node_modules` are not resolved again.
- **Global constants.** `define` and `import.meta.env` values are folded only when every
  environment shares them. `SSR` is never folded. This is `sharedGlobals`, copied from upstream.
- **Not implemented:** upstream's cross-module component copying (`__so_local$` exports), chunk
  mode, and `optimizer.packages`. So this measures *module-local* inlining. The skip reasons
  below show what that leaves out.
- **`checks`.** When the optimizer changed a module, the lint rules run on the module as
  written, in a separate `check()`, and the compile runs without them. Positions and findings
  match the unoptimized build (`optimizer-option.test.ts`).
- When the option is off, the output is byte-identical. The unit suite passes: 42 files, 236
  tests.
- `SOLID_OPTIMIZER_STATS=1` prints counts and timings. `SOLID_OPTIMIZER_REPORT=<file>` dumps
  upstream's `report` per module. `SOLID_OPTIMIZER_DEBUG=1` logs resolves and slow modules.

Bugs that real apps hit in the prototype, all fixed on the branch:

| Bug | Where it showed up | Cause and fix |
| --- | --- | --- |
| Read of a virtual `.tsx` id | smail (`virtual:solid-ssr-error-boundary.tsx`) | Only absolute, existing files are read now. |
| Build hang | codeimage client and `render` builds | Shared pending reads deadlocked on import cycles. Upstream hit the same thing (strategy.md). Fixed by bounded depth. |
| 13 s builds | codeimage | Unshared reads re-read cycles exponentially. Fixed by bounded depth. |
| 6 s → 24 s client build | primitives site | `this.resolve` of `@kobalte/solidbase/mdx` took 0.5–4 s per MDX route. Fixed by skipping known packages. |

Upstream bug: `report: true` throws `MagicStringError: cannot use edited character … as slice
start anchor` in `Inliner.callReason`. It happens on codeimage
`apps/codeimage/src/pages/UnifiedEditor/variants/sidebar/Accordion.tsx` (`bba0b86`). The
compile without `report` is fine.

Known weakness of the prototype itself: it reads constants from disk, as written. Upstream
reads the bundler's output, and strategy.md notes that disk reads give the wrong value when a
plugin's `load` or `transform` rewrites the module. A native port should read the project
store's text through the same pipeline for both environments (see §6).

## 2. Real apps

The setups are those in `docs/real-apps/*.md`: the fork plugin as a packed tarball and the
compiler linked. Behaviour was checked in headless Chromium 159 against production builds. The
harness scripts are in `harness/`.

| App | JSX modules changed (client) | Client JS gz, off → on | Server JS gz, off → on | Behaviour |
| --- | --- | --- | --- | --- |
| smail (SSR + 400 prerendered pages, StyleX) | 19 / 59 | 709,392 → 709,053 (−339 B) | 745,085 → 744,577 (−508) | 12 routes: every SSR node reused, the same final DOM, no console output. Generate address (worker API), nav, blog post, back, language select and contact form all behave the same. |
| codeimage SPA | 125 / 218 | 2,438,655 → 2,437,768 (−887 B) | `render` SSR build 596,523 → 595,881 (−642) | 577 app tests, 200 `render` tests and 205 CLI tests pass. The vitest runs had the optimizer on in dev SSR transforms (`{dev:true}`), and the render/CLI suites ran on the optimized `render` build. Editor, typing, themes, language → Rust, palette, settings, format and export behave the same. The **exported PNG is byte-identical** and the console is identical. |
| Kobalte docs (SolidBase + Nitro, `@kobalte/core` from workspace source) | 91 / 283 (app 37/81, core 54/125, MDX 0/77) | 1,324,700 → 1,324,202 (−498 B) | 3,135,551 → 3,135,688 (**+137**) | 161 prerendered files are byte-identical. 15 routes hydrate with the same nodes and DOM. Select, dialog, switch, toast, tabs, combobox, accordion, checkbox, text field, nav and back behave the same. No console output. |
| solid-primitives site (110 MDX routes, OG server functions) | 5 / 142 | raw −182 B (gz within the ±200 B noise) | 3,801,471 → 3,800,619 (−852) | 219 of 220 prerendered files are identical. The other is the index, where a folded imported constant is static text, without a `<!--$-->` marker. 9 routes hydrate with the same nodes, and the 103 OG PNGs are byte-identical. |

The SSR HTML differences were as expected: hydration keys and the `createUniqueId` ids derived
from them, a folded constant turned into static text without markers, and on smail one fewer
`modulepreload` (`contract.js`, whose only use was a folded constant). One apparent codeimage
difference, a "Star on GitHub" toast, turned out to be a 30 s timer firing at about 30.0 s into
the script in both builds. It was not an optimizer effect.

Per pass, as client gz delta against off (one build each; "imported" = all passes minus all
passes without `importedConstants`):

| | fold | inline (local) | contexts | memos | conditionals | imported constants |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| smail | −271 | −19 | 0 | −40 | −9 | ≈ −152 |
| codeimage | −137 | −317 | 0 | −321 | −101 | ≈ +22 |
| Kobalte | −310 | +59 | 0 | −332 | **0 (raw identical)** | — |

Rough build cost, one on/off pair per app on a loaded machine (load 6–30). Client environment
first, then SSR:

| App | Client env | SSR env | solid-optimizer `compile()` |
| --- | --- | --- | --- |
| smail | 0.53 → 0.66 s | 0.35 → 0.45 s | ≈ 0.12 s |
| codeimage | 0.85 → 1.8 s | — | ≈ 0.5 s, plus ≈ 0.4 s of constant resolves |
| Kobalte | 5.6 → 7.5–9.5 s | 4.8 → 7.1–8.3 s | 2.7 s |
| primitives | 6.8 → 7.9 s | 5.5 → 6.1 s | 1.4 s |

The optimizer's cost is synchronous JS on the main thread. Our native compile of the same
modules runs in parallel on the thread pool.

### What blocks the optimizer (`report` reasons, client environment)

| Reason | smail | codeimage | Kobalte app / core / MDX | primitives app / MDX |
| --- | ---: | ---: | ---: | ---: |
| `inline imported`: component from another module | 136 | 860 | 400 / 235 / 264 | 24 / 13 |
| `inline member-tag` (`Dialog.Content`, MDX `_components.a`) | — | 105 | 1,538 / 52 / **121,582** | — / **107,015** |
| `inline size` (copies estimated larger) | 1 | 124 | 19 / 1 / — | — |
| `inline no-host` (no host that runs once) | 1 | 36 | 2 / 9 / — | 1 / — |
| `inline nested` | 1 | 2 | — / 6 / 1,063 | — / 496 |
| `inline call-spread` | — | 14 | — / 2 / — | — |
| `inline component-this` | — | 3 | — | — |
| `inline lazy` | — | 6 | — | — |
| `inline view-use` | — | — | — / 15 / — | — |
| `memos memo-computation` (not provably fresh, or has statements) | 1 | 10 | — / 71 / — | 1 / — |
| `memos memo-reads` / `memo-read-place` / `children-dynamic` | — | 5 | — / 15 / — | — |
| `contexts open-component` / `open-outer` / `open-spread` / `open-call` | — | 5 | — / 63 / — | — |

What this shows:

1. **Module-local inlining sees almost nothing.** The bulk of component calls are imports.
   Upstream's cross-module copy addresses this, and that is exactly what D8 and D10 give us
   natively.
2. **Compound components (`X.Part`) and MDX's `_components.x` are the next wall.**
3. **The memo pass is limited by "is the result fresh?" (`memo-computation`).** That is a type
   question (D12), and the 71 cases in Kobalte core are mostly `.map`/`.filter`/class-list
   results.
4. **Provider removal never fired.** Providers in real apps sit around opaque subtrees, as
   strategy.md says: "App-wide providers … almost never have a closed subtree".

## 3. Targeted cases (`repro/`)

Each case was built client-only (`vite build`) and SSR + hydrate (`build-ssr.mjs`, which uses
`renderToString` and then `hydrate`), each off vs on, and driven by `run2.mjs` and `kprobe.mjs`.
The optimizer's output for each file is from `show.mjs`, its skip reasons from `report.mjs`.

| Case | What the optimizer did | Runtime difference |
| --- | --- | --- |
| A: `onCleanup` in a component inlined into its host (host under a toggled `<Show>`) | Body hoisted into the host; `<Show>` lowered to a ternary | None. The same mount and cleanup order (child, child, host), client and SSR. |
| B: `onCleanup` in a memo with statements | Kept (`memo-computation`) | None |
| B2: `onCleanup` in an expression-bodied memo read once in JSX | Inlined into the attribute expression | Client: none. **SSR: the disposal order changes** (`B2 cleanup` now runs after `B memo cleanup`). The cleanup moved from the memo's owner to the render site. |
| B3: object memo over an async memo, plus a derived arrow, under `<Loading>` | Memo kept (`memo-read-place`), arrow inlined | Equivalent by construction |
| C: memo with custom `equals`, and a literal memo with `equals:false` | Custom `equals` kept; the literal folded to `3` | None |
| D–D4: provider with Errored/Loading between it and statement-bodied readers | Kept (`open-component`/`open-call`) | None |
| D5: removable provider, Errored + Loading in between, a reader in the fallback, a throwing child | Provider removed; reads become `'dark'` | None, including the error path (`fallback:dark`) |
| E: never-written signals whose setter escapes through the tuple, an object, a rest element, a spread | All kept | None |
| H: `<Show>`/`<Match>` callback children, value object → object → `null` | Lowered to ternaries that re-read `when` | None (no stale-read error on either side) |
| I: provider whose value is a signal read (`theme()`, and `theme() \|\| 'dark'`) | Kept (`provider-undefined`) | None |
| J: setter exported and called from another module | Kept | None |
| **F: `props.greet()` where `greet={obj.greet}` uses `this`** | `(obj.greet)()` | **`this` is `obj` instead of the props object** (`this=props` → `this=obj`). Documented upstream as accepted. Unsafe for any method that uses `this`. |
| **G: effect order between siblings** (`<NotInlined/><Inlined/><span ref/><NotInlined/><Inlined/>`) | Inlined bodies hoisted to the top of the host | **Bodies, render effects and user effects run in the order i1, i2, n1, n2 instead of n1, i1, n2, i2** (client and SSR). Documented upstream as accepted. |
| **K: constant imported via a `#layout` subpath import with `browser`/`default` conditions; the same value, a literal on the server and computed on the client** | The server folds the `<Show>` away (static template); the client keeps the conditional | **Hydration breaks**: `TypeError: e is not a function`, and the button inside stops updating. The SSR `createUniqueId` also differs (`A1b` vs `A1p`). Without the optimizer it hydrates and works. Not covered by upstream's "only values every environment shares", which guards `define` only. Not re-checked against `solid-optimizer/vite` itself. |

## 4. Classification per optimization

| Optimization | Verdict | Conditions and repros |
| --- | --- | --- |
| Constant folding of local `const`/never-written `let`, built-in control flow on constants (`<Show when={false}>`, constant `<For>`, `<Switch>`, `<Dynamic component="div">`) | **Safe in practice** | The tag must resolve to Solid's built-in (not shadowed), and the value must be the same in every environment that compiles the module. Changes hydration keys, so client and server must decide alike (they do, since the module text is the same). |
| Global constants (`define`, `import.meta.env`) | **Safe under conditions** | Only values equal across all environments, and never `SSR` or `isServer`. The prototype and upstream both enforce this. |
| Imported constants | **Unsafe as implemented** (repro K) | Safe only if the import resolves to the same module, with the same constant, in every environment, and if the constant is read from the code the bundler actually uses (not disk). |
| Never-written signal folding | **Safe in practice** | No setter reference, no tuple reference, no rest element, not exported, literal initial value, no options. E and J were all refused correctly. |
| Constant memo folding (`createMemo(() => 1 + 2)`) | **Safe** | The literal never changes. Removing the owner slot shifts keys alike on both sides. |
| Memo inlining (fresh result read once in a tracked JSX position) | **Safe under conditions** | The computation must make no owner-sensitive calls (`onCleanup`, `getOwner`, `runWithOwner`, owned primitives): B2 changes the SSR disposal order. Plus upstream's conditions: read exactly once as the whole tracked expression, in JSX that runs once per host run, with the same names at the read. |
| Derived-arrow inlining | **Safe in practice** | No cache or owner to lose. Same-scope names, no `this`, `arguments`, `await` or `yield`. |
| `children()` over JSX read once | **Safe in practice** | — |
| `<Show>`/`<Switch>` lowering, plain | **Safe; redundant for us** | Our compiler already lowers a plain `<Show>` in production: the Kobalte output was byte-identical. |
| `<Show>`/`<Match>` callback lowering | **Safe under conditions** | `when` must be re-readable with the same value (only signal/memo getters, members, literals, operators), the body only JSX, and no shadowing. Accepted difference: a stale read returns the falsy value instead of throwing. H showed no difference. |
| Component inlining, within a module | **Unsafe as shipped** (F, G) | Safe only if (1) no prop the component calls as `props.x()` gets a receiver-bearing value (member expression, or a non-arrow function that may use `this`), and (2) the inlined statements run where `createComponent` would have run, not hoisted above earlier siblings. Otherwise G changes effect order. That matters for anything that registers in mount order: Kobalte-style collections, focus management, analytics. Also changes hydration keys; needs identical decisions on both sides. |
| Component inlining across modules (upstream, not in the prototype) | Not measured; same conditions plus cross-env determinism | The decision must depend only on module texts and a graph that is identical for client and server. |
| Context provider removal | **Safe in practice, near-zero value** | D5 is correct through Errored and Loading. It never fired in the four apps. Keep the "closed subtree" rule, skip `on*` handlers, require a value that is never `undefined`. |

**Can most Solid apps use this safely?** With fold, never-written signals, constant memos,
derived arrows and memo inlining (tightened as above): yes. Those passes were
behaviour-preserving on every app and case here. Component inlining as shipped: no. Its two
accepted differences (F, G) are silent behaviour changes. They appear only in production,
because the optimizer is off in dev, and an app cannot opt in per component. Imported constants
as implemented: no (K).

## 5. Weaknesses and how a native version fixes them

| Weakness | Evidence | Native fix (what makes it provable) |
| --- | --- | --- |
| Effect and statement order changes when inlined bodies are hoisted to the host top | G | We own the emit. Emit the inlined statements at the call's creation point in the template-walk sequence (where `createComponent` ran), not at the host's top. Then a precondition-free order guarantee replaces "accepted difference". Fallback: hoist only when every earlier sibling in creation order is a native element without refs, spreads or component calls (`ElementFact.kind` + `plan` say this). |
| `props.m()` receiver changes | F | At each call site, refuse when the component calls `props.m()` (facts `reads`: a call whose callee is a `member` read rooted at the props parameter) and the attribute value is a member expression or a binding of a non-arrow function. Scoping says which binding, D12 says whether its type is an arrow or has a `this` parameter. Emitting `(0, expr)()` does not restore `this === props`, so refuse rather than rewrite. |
| Ownership and cleanup moves | B2 (SSR disposal order) | The memo-inlining precondition is "the compute calls no owner-sensitive Solid API". Scoping resolves callees to imports from Solid's packages (the same resolution D8 uses for `signal`/`context` kinds), plus D8 summaries for imported helpers. A summary bit "may call `onCleanup`/`getOwner`/create owned computations" would extend this across modules. |
| Env-divergent folding breaks hydration | K | Decisions may only use env-independent inputs. (1) Constants come from D8 summaries of module text (add primitive *values* to the `value` kind). (2) D10 resolves each import under client and server conditions and marks an edge **condition-sensitive** when the targets differ. No fold or copy goes through such an edge. (3) Emit a per-module *decision digest* (hash of inlined components, removed owners, folded built-ins) in both outputs, and have the plugin compare them at build end. A mismatch is a build error, not a hydration bug. |
| Disk vs bundler text for constants | Prototype limitation; upstream notes it | Read through the project store fed with the transformed text (D10 `set_module` for other front ends exists). A file another plugin rewrites gets that text, the same in both environments. |
| Cycles, hangs and latency in reading other modules | 4 bugs above | D10 already holds the graph and summaries in memory with a cutoff. There is no `this.load` or `this.resolve` in a transform, and cycles are a graph property (SCCs), not a runtime wait. |
| Module-local inlining sees little | 400–860 `imported` skips per app | D8 needs a new export kind: **inlinable component**, with its shape (single props param, props-only reads, return-JSX-last, no `this`/`arguments`), a body hash and its free names. D10 serves the body text and the importer index ("used elsewhere" counts for the size rule). Copy only along edges that are not condition-sensitive, and never from an SCC that contains the importer. |
| Compound and member tags (`Dialog.Content`, MDX `_components.x`) | 105–121k skips | D8 already sees `Object.assign(Root, { Part })`-style exports as values. Add an "object of components" summary, and for MDX a front-end summary of `_components` defaults. Low priority. |
| Freshness of memo results unknown (`.map`, `.filter`, `Array.from`) | 71 Kobalte core cases | D12 type facts: the result type is a fresh array or object type from a known constructor or method. Without D12, keep upstream's syntactic rule. |
| Provider value might be `undefined` | I refused | D12: the value's type excludes `undefined`. Low value anyway. |
| Stale-read semantics of `<Show>` callbacks | Accepted difference upstream; not observed in H | Keep the syntactic re-readability rule (callees resolved to Solid signal/memo getters via scoping and D8 `signal` kind). Record the accepted difference in DESIGN.md. |
| Dev/prod divergence | Off in dev upstream, and F/G appear only in prod | Run the native passes in dev as well, except inlining of components that refresh registers (HMR boundaries). With passes that are provably equivalent, the remaining dev/prod gap is hydration keys and template shape only. |
| Debuggability | Inlined components vanish from stack frames and from the owner tree | Disable component inlining under `observe` and `sourceNames`, keep `sourceNames` labels on hoisted statements, and keep source maps pointing at the component body (upstream already does). |
| Hydration keys change | All SSR apps | Inherent. Safe only with identical client and server decisions, which our shared Session analysis (D1, D3 cache) makes structural if every decision input is analysis-only (never emit or `generate` options). Guard with the decision digest above. |
| Cost | 0.1–2.7 s of single-threaded JS per build, up to 10 rounds | Native passes on the same Session (no reparse), in the parallel `transformAsync`. |

## 6. Input for the native rewrite

### (a) Preconditions per pass, as checks on our facts

Legend: **have** = available today; **add** = new field, kind or query.

**P1. Constant fold and control flow** (`<Show>`/`<Switch>`/`<For>`/`<Repeat>`/`<Dynamic>` on
constants, dead branches, `untrack(const)`).

- The binding is `const`, or a `let` with zero write references. Have: scoping, and
  `IdentifierFact.constant`/`value`.
- The tag resolves to Solid's built-in: `ElementFact.kind == "built-in"` and not
  `shadowsBuiltIn`. Have.
- The value comes from a module-local literal, or from an import whose summary carries a
  primitive. Add: primitive values on D8 `value` exports. The import edge must be
  env-invariant. Add: condition-sensitive edges in D10.
- Global constants come from `define` and `env` values equal across environments, never `SSR`
  or `isServer`. Have this in the plugin; move it to compiler options.
- A discarded condition with side effects is kept as a comma expression.

**P2. Never-written signal and constant memo.**

- The callee resolves to `createSignal`/`createMemo` from Solid. Have: scoping plus D8's
  import-source list.
- The setter symbol has zero references, the tuple has no other references, there is no rest
  element, the getter is not exported, the argument is a literal, and there are no options. Have:
  scoping.
- For memos, the computation folds to a literal. Have: folded values.

**P3. Derived-arrow and `children()` inlining.**

- A const arrow with no parameters and an expression body, every reference a zero-argument call
  after the declaration, not exported, the same symbols for the body's free names at each call,
  and no `this`, `arguments`, `await` or `yield`. Have: scoping.
- The size rule needs only our own emit estimate.

**P4. Memo inlining.**

- `createMemo` from Solid. The computation is an expression-bodied arrow with no parameters.
  The result is fresh: an object, array, function or JSX literal, or `equals: false`. Add: D12
  for method results.
- Exactly one reference, which is a call that is the whole of an expression with `tracked` and
  `evaluation` in {effect, memo} (`ExpressionFact`; have), in JSX the host runs once (plan: not
  inside a loop or callback; have).
- The same symbols at the read. Have: scoping.
- **No owner-sensitive calls** in the computation (`onCleanup`, `getOwner`, `runWithOwner`,
  owned `create*`). Have locally. Add: a D8 summary bit for imported helpers.

**P5. `<Show>`/`<Match>` callback lowering.**

- `when` reads only members, literals, operators and calls resolved to signal or memo getters.
  Have: facts `reads` plus scoping, and D8 `signal` kind for imports.
- The callback has one parameter, its body is JSX only, the parameter is never written, never
  used as a tag and never named in a type, and nothing is shadowed. Have: scoping.
- Plain `<Show>` lowering: already ours (`plan.layout == "lowered"`). Do not duplicate it.

**P6. Component inlining (local, then cross-module).**

- Upstream's shape rules: one identifier parameter read only as `props.x`, spread or
  `merge`/`omit` views, the only `return` last and returning JSX, no `this`, `arguments`,
  `super` or `new.target`, and no spread or namespaced attribute at the call. Have: facts
  `reads` rooted at the parameter, and scoping.
- The call sits in JSX that runs once per host run, untracked (`evaluation == "once"` for the
  component element's position).
- **F check:** for each `props.x()` call in the body, the attribute value is not a member
  expression and not a binding to a non-arrow function. Add: D12 to accept more.
- **G fix:** emit the statements at the call's creation point, in the emitter. Add.
- Cross-module: the D8 `inlinable component` kind and the D10 body text and importer index.
  Add both. No copy through condition-sensitive edges or from the importer's SCC. Add.
- Refused under `observe`/`sourceNames` and for components that refresh registers in dev.

**P7. Provider removal.** Last, if ever.

- The tag resolves to a module-level `createContext` from Solid with zero writes. Have: scoping.
- The subtree is closed: native, built-in or inlinable elements only, no unknown calls, no
  `getOwner`, `runWithOwner` or `lazy`, and readers outside `evaluation == "handler"`. Add: a D8
  "may read context" bit for imported functions.
- The value is never `undefined`. Add: D12.

### (b) Pass order and placement

One Session, one parse. These are *pre-JSX passes* on the Session's tree, like `lazy`, `refresh`
and `sourceNames` today. Each round uses the Session's scoping and facts and ends a generation;
the existing `run_passes` contract re-runs analysis only when a pass marked a change.

1. **Fold:** P1, with the constants and globals inputs from the project host.
2. **Signals and memos:** P2, P3, P4. Folding exposes literals; memo reads need tracked positions
   from the current facts.
3. **Component inlining:** P6. After the fold, so constant props fold inside copies and the size
   rule sees folded branches. It brings new reads into the host, so repeat 1–2.
4. **Callback lowering:** P5, last of the rewrites. Strategy.md notes that memo inlining reads
   `when` as a tracked place and a ternary's condition is not one.
5. (Later) **Provider removal:** P7, as part of 3 (closed-subtree inlining).
6. Fixpoint: at most N rounds, stop on no change.
7. Then the existing `sourceNames`, `lazy` and `refresh` passes (refresh must see the
   post-inline components, or inlining stays off in dev), then the JSX analysis and emit. P6's
   "emit at the creation point" is an emitter feature consuming a marker on the inlined
   statements, not a tree rewrite.
8. `checks` keep running on the generation-0 facts (as written). The prototype does this with a
   second `check()`. Natively it is the first generation's facts in the same Session.

Every decision input must be analysis-only (never `generate`, `hydratable` or `dev` emit
options), so the client and SSR compiles share decisions by construction. The decision digest
(§5) verifies it.

### (c) Tests to port, and regression cases

From solid-optimizer `packages/solid-optimizer/test` (MIT):

- `fold.test.ts` (47)
- `memo.test.ts` (27)
- `conditional.test.ts` (25)
- `show-fallback.test.ts` (3)
- `inline.test.ts` (36)
- `views.test.ts` (17)
- `compound.test.ts` (10)
- `nesting.test.ts` (15)
- `scope.test.ts` (3)
- `statement-end.test.ts` (9)
- `constants.test.ts` (16)
- `globals.test.ts` (2)
- `namespace.test.ts` (3)
- `context.test.ts` (18), when P7 is ported
- `behavior.test.ts` (32 runtime-equivalence cases: context, props spread, refs, constant lists,
  children helper, compound components, dynamic, callback hosts, statement order,
  `props.children`, never-written signals, derived arrows, `createMemo`, `merge`/`omit`,
  headless components). These become our equivalence-harness inputs.
- `compile.prop.test.ts` and `value.prop.test.ts` (fast-check generators of constant, signal,
  arrow, memo, `<Show>`, `<For>` and props shapes, with the server-rendered unoptimized module
  as the oracle). Port the generator shapes into `solid_fuzz`'s generator.

Skip `tidy`, `size`, `text-merge`, `report`, `inject`, `usage`, `vite` and `runtime` (plugin and
emit-cosmetic specifics).

Regression cases from this experiment, in `repro/src`:

- F (`this` receiver): must refuse.
- G (sibling order): must keep n1, i1, n2, i2.
- B2 (`onCleanup` in an inlined memo): must refuse, or keep the SSR disposal order.
- **K (env-divergent constant): must not fold, or must fail the build via the digest.**
- D5 (provider removal through Errored/Loading): must stay equivalent.
- E/J (setter escapes): must refuse.
- H (Show/Match callbacks through `null`): must stay equivalent.
- C (custom `equals`): must refuse.

The four apps' flows (`harness/*-flow.mjs`, `probe.mjs`, `htmlnorm.py`) are the real-app gate.

### (d) The runtime-equivalence harness

For each input, build plain and optimized variants, client-only and SSR + hydrate. Check:

1. **Render.** Client DOM after mount is equal. SSR HTML is equal after normalizing hydration
   keys, ids derived from them (`createUniqueId`), and `<!--$-->…<!--/-->` markers around text
   that became static.
2. **Updates.** After each scripted signal or store write (and click), the DOM is equal, and the
   writes actually changed something (upstream's guard).
3. **Order.** An instrumented log of component bodies, `createRenderEffect`/`createEffect`
   compute and effect phases, `onCleanup` (on unmount, on re-run, on SSR disposal), and `ref`
   callbacks is equal as a sequence. G and B2 fail here. Upstream's harness only compares
   snapshots, so it cannot see them.
4. **Hydration.** Each variant's client hydrates its own server's HTML: zero hydration warnings
   or errors, every SSR element reused (tag elements at `readyState === "interactive"`, count
   after settle), then 2–3 again. Also build client and server with *different resolution
   conditions* for project subpath imports, to catch K.
5. **Decision digest** equal between the client and SSR compiles of every module.

Inputs:

- upstream's `behavior.test.ts` cases;
- our `conformance/solid` runtime tests and examples, rendered;
- the `packages/compiler/corpus` modules that render standalone (as compile-and-diff only:
  `solid_diff` checks the optimized compile parses, and that facts of non-inlined parts are
  unchanged);
- `solid_fuzz` with the generator extended by upstream's fast-check shapes (constants, signals,
  arrows, memos, Show, For, props), server-rendered plain module as the oracle;
- the `repro/` cases;
- the four real apps as a slow gate.

### (e) What not to port

- **Hoist-to-host component inlining with its accepted differences** (F, G). Port only the
  creation-point emit with the receiver check.
- **Plain `<Show>`/`<Switch>` → ternary.** We already lower plain `<Show>` in production;
  only callback lowering adds anything.
- **Chunk mode and `renderChunk` re-optimization, `alwaysInline`, the gzip A/B of each chunk,
  `__so_local$` extra exports, `optimizer.packages` copying from `node_modules`.** These are
  bundler-coupled, change public module shape, and are non-hydrating only. D10 cross-module
  copying replaces the useful part.
- **Imported constants via bundler `load`/`resolve` in a transform, and from disk.** Use D8 and
  D10 with condition-sensitive edges.
- **Provider removal, for now.** It fired 0 times in four apps. Revisit after cross-module
  inlining.
- **`tidy`** (cosmetic JSX; our emit decides the shape) and **`/* @__PURE__ */` marking** of
  `createSignal`/`createContext`/`lazy` (cheap, but separate from these passes; can be a tiny
  emit rule later).

## Recommendation

- **(a) Ship as an opt-in option: no.** The gains are ≤0.05% of client JS here. It costs
  single-threaded build time. Its component inlining has silent behaviour changes (F, G), and
  its imported constants can break hydration (K).
- **(b) Don't ship the JS pre-pass: yes.**
- **(c) Go native: yes, selectively, in this order:**
  1. P1 fold (with D8 constant values and condition-sensitive D10 edges);
  2. P2/P3 signals and derived arrows;
  3. P4 memo inlining with the owner-sensitivity check;
  4. P5 callback lowering;
  5. P6 component inlining, local first, with creation-point emit and the receiver check, then
     cross-module on D8/D10 — this is where the real size win is, since `imported` is the
     dominant skip.

  Build the equivalence harness (d) before P6. Treat P7 as optional.

## Reproduce

- Branch: `optimizer-exp` in `/Users/thomas/dev/solid-toolchain-optexp` (local only).
- Apps: `docs/real-apps/*.md`. Pack the plugin, then
  `SOLID_TOOLCHAIN_OPTIMIZER=0|1 pnpm exec vite build`. Compare dists with `harness/size.mjs`
  and `harness/htmlnorm.py`, and drive the browser with `harness/probe.mjs` and
  `harness/*-flow.mjs`. The harness scripts carry this machine's scratch paths.
- Targeted cases: `repro/`. Install as the apps do (the overrides in `pnpm-workspace.yaml`),
  then:
  - `SOLID_TOOLCHAIN_OPTIMIZER=0|1 node build-ssr.mjs ssr-<v>`;
  - serve `ssr-<v>/client`;
  - run `node run2.mjs <url>` and `node kprobe.mjs <url>`.

## 7. Follow-up: the cross-module ceiling (upstream `solid-optimizer/vite`)

Question: on real apps, how much does **cross-module** inlining save? A native rewrite is only
worth it if it does. §2 measured module-local inlining (−0.04–0.05%), so this run measures
upstream's own Vite plugin, which copies components across modules. Tested 2026-12-01 with
`solid-optimizer` 1.1.0 wrapping the official `@solidjs/vite-plugin` 3.0.1 (the compiler each
lockfile resolves), with the same four apps and commits as §2. Client builds only. Sizes are the
sum of per-file `gzip -9` of every client `.js` file. "Initial" is the JS the main page's HTML
loads (`<script>` + `modulepreload`). "Templates" is an approximate count of template string
literals (`"<tag …"`) in the client JS. Each number is from one build.

**Verdict: no.** The best total on any app is **−0.36%** (codeimage, chunk mode). The best
initial-route number is **−3.5%** (smail with `alwaysInline`), which also grows the total.
Cross-module copying adds **0 to −0.03%** over module-local inlining. That is nowhere near the
5–10% that would justify a native implementation for size. Upstream's −26–36% doesn't carry
over to real apps. There, most shipped JS is not JSX output, and the copy rules turn down most
real components.

### Variants

| Key | What | Meaning |
| --- | --- | --- |
| off | `optimizer: false` | (a) baseline: the official plugin as is |
| local | module mode with the copy step disabled (scratch patch) | module-local reference, like §2 |
| module | `mode: 'module'` | (b) cross-module copying of the app's own components |
| pkgs | module + `optimizer.packages` | (c) plus copies from component libraries (smail: `@solidjs/router`; codeimage: `@kobalte/core`, `@codeui/solid`, `@solidjs/router`; Kobalte docs and primitives: `@kobalte/solidbase`, `@kobalte/core`, `@solidjs/router`). In the Kobalte docs, `@kobalte/core` is workspace source and is copyable in plain module mode already. |
| always | pkgs + `alwaysInline: true` | upper bound of module mode: the size estimate is off, so everything copyable is inlined |
| chunk | `mode: 'auto'` (codeimage: a client-only SPA, so this is upstream's default) or **forced** with a scratch patch (the hydrating apps: a size-only upper bound) | (d) JSX kept through bundling, each chunk optimized as a whole |

### Client JS, gzip (Δ vs off)

| App | off | local | **module (b)** | **pkgs (c)** | always | **chunk (d)** |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| smail, total | 709,392 | −339 (−0.05%) | −225 (−0.03%) | −225 (−0.03%) | +1,050 (+0.15%) | build fails (forced) |
| smail, initial (15–16 files) | 71,940 | −245 (−0.34%) | −239 (−0.33%) | −239 (−0.33%) | **−2,533 (−3.52%)** | — |
| codeimage, total | 2,438,644 | −1,175 (−0.05%) | −2,016 (−0.08%) | −1,903 (−0.08%) | +24,710 (+1.01%) | **−8,683 (−0.36%)** |
| codeimage, initial (21 files) | 237,441 | −188 (−0.08%) | −427 (−0.18%) | −493 (−0.21%) | +74 (+0.03%) | −699 (−0.29%) |
| Kobalte docs, total | 1,324,693 | +5,662 (+0.43%) | +7,468 (+0.56%) | +7,451 (+0.56%) | +15,253 (+1.15%) | +14,209 (+1.07%), forced, hydration broken |
| Kobalte docs, initial (3 files) | 266,685 | −538 (−0.20%) | −525 (−0.20%) | −513 (−0.19%) | −2,609 (−0.98%) | −633 (−0.24%) |
| primitives, total | 4,884,791 | −267 (−0.01%) | +2,338 (+0.05%) | +2,210 (+0.05%) | +2,557 (+0.05%) | build fails (forced) |
| primitives, initial (3 files) | 599,079 | −290 (−0.05%) | −235 (−0.04%) | −213 (−0.04%) | −68 (−0.01%) | — |

Templates (approximate): smail 114 → 112 (module) / 104 (always). codeimage 744 → 733 (module) /
792 (always) / **588 (chunk, −21%)**. Kobalte 653 → 651 / 683 / 616. Primitives 1,060 → 1,060.
Chunk mode cuts codeimage's templates by a fifth, but that is −0.36% of its bytes.

### Where the bytes come from

- **codeimage, chunk:** −7.1 KB of the −8.7 KB is the `UnifiedEditor` chunk, 307 KB gz, the
  app's main JSX-heavy chunk. That is −2.3% *of that chunk*, so even the chunk with the most
  JSX shrinks by only a few percent. The rest is spread out: `ProjectList.css` −0.6 KB, `editor`
  −0.3 KB, `index` −0.2 KB, plus the `Dashboard`, `ManagedFrame`, `TabIcon` and `Button`
  chunks. In module mode, the copying adds −0.8 KB over local, spread across many chunks.
- **smail, always:** the initial-route gain comes from copying the app's own small UI
  components. The calls no longer imported are `Icon` ×18, `Skeleton` ×7, `Page` ×7,
  `JsonLd` ×7, `TextLink` ×4, `PageIntro` ×4, `LinkList` ×3, `EmptyState` ×3, `Card`,
  `TextField`, `StatusMessage`, `ConfirmDialog` and `Markdown`. Their shared chunks disappear
  (`head` −1.1 KB, `LinkList`, `Icon`, `TextLink`, `json-ld`, `Card`, `contract`). The copies
  then land in every lazy route chunk (`md` +0.9 KB, `blog-post` +0.7 KB, `recover`, `blog`,
  `markdown` +0.5–0.6 KB each), so the total grows. Without `alwaysInline`, the size estimate
  refuses all 59 of these copies (`copy-size`), and module mode is identical to local.
- **Kobalte docs:** the shared entry shrinks by about 0.5 KB in every variant. The per-example
  route chunks (`image`, `card`, `popover`, `steps`, …) grow by 0.2–0.7 KB each, so the
  total grows 0.4–0.6%. That already happens in local, so it is the inlining itself, not the
  copying. Module and pkgs only add the copies' share.
- **Libraries (`optimizer.packages`):** these made no difference that matters anywhere. smail's
  output is byte-identical to module. In codeimage, `Button` (`@codeui/solid`) is the most
  imported component (77 calls), but its copies are refused by `copy-shape` (42), and
  `TextField`, `IconButton` and `Tooltip` are refused the same way. In the docs sites the theme
  and Kobalte components are refused by `copy-size`, `copy-shape` and `copy-no-host`.

### Skip reasons, client (`inline` pass unless noted)

`imported` counts calls of components that stay imported after the copy step. `copy-*` are
copies tried and refused.

| Reason | smail local → module → always | codeimage local → module → pkgs → always → chunk | Kobalte local → module → always → chunk | primitives local → module → always |
| --- | --- | --- | --- | --- |
| `imported` | 136 → **136** → 63 | 870 → 925 → 925 → 989 → 514 | 899 → **899** → 963 → 1,015 | 39 → **39** → 39 |
| `copy-size` (estimate says bigger) | — → 59 → 0 | — → 132 → 132 → 0 → 135 | — → 171 → 0 → 171 | — → 2 → 0 |
| `copy-not-jsx` (target is compiled JS or a context, e.g. `@codeimage/ui` dist, `DictionaryContext`) | — → 20 → 21 | — → 214 → 217 → 298 → 214 | — → 36 → 57 → 36 | — |
| `copy-shape` (props not used as a plain object, e.g. `@codeui/solid` `Button`) | — | — → 49 → 138 → 194 → 50 | — → 80 → 123 → 80 | — → 12 → 12 |
| `copy-no-host` (no host that runs once) | — → 13 → 9 | — → 137 → 137 → 176 → 137 | — → 80 → 90 → 80 | — → 2 → 4 |
| other `copy-*` (`props-use`, `call-ref`, `call-spread`, `view-use`, `view-conflict`, `wrapper`, `cycle`, `component-this`/`-write`/`-body`/`-return`, `ref-use`) | — → 14 → 15 | — → 93 → 94 → 79 → 91 | — → 99 → 105 → 99 | — → 1 → 1 |
| `member-tag` (`X.Part`, MDX `_components.x`) | — | 109 → 118 → 118 → 149 → 113 | 123,172 → 123,172 → 124,101 → 122,049 | 107,015 (all variants) |
| `nested` | 1 | 2 | 1,069 → 1,069 → 1,069 → 1,090 | 496 |

So the copy step removes **no** `imported` skips on smail, Kobalte or primitives: every copy it
tried was refused. In codeimage, `imported` *rises* (870 → 925), because a copy's own imports
become new imported calls in the importer. With `alwaysInline`, only `copy-size` disappears.
`copy-not-jsx`, `copy-shape` and `copy-no-host` grow, because more copies are attempted. Those
are correctness or shape refusals, not estimates. Chunk mode sees fewer `imported` calls in
codeimage (514), because components in the same chunk count as local there. It mostly hits
`size`, `no-host`, `props-use` and `view-use` instead. The MDX `member-tag` wall from §2 is
untouched by every mode.

### Breakage and upstream bugs hit (none reported upstream)

- **Build error from a copy (codeimage, module mode):** `TransitionPopover.tsx` writes a
  module-level `let closed`. Copied into `Timeline.tsx`, it became an assignment to an
  imported `__so_local$` binding: Rolldown `ASSIGN_TO_IMPORT`. The workaround for this run was
  a `const` holder object in the scratch copy, applied to every variant. A native copy pass
  must refuse components that write module bindings (or §6's P6 "free names" check must
  include writes).
- `report: true` crashes in `Inliner.callReason` (`MagicStringError … slice start anchor`) on
  codeimage `FontPicker.tsx` and `Accordion.tsx`, as in §1. Patched in scratch to fall back to
  the tag name.
- **Chunk mode, codeimage:** the `alwaysInline` twin compile of the `UnifiedEditor` chunk
  throws `MagicStringError: cannot split a chunk that has already been edited` (in
  `Inliner.writeHosts`), and the build fails. With a scratch patch that drops a crashing
  compile and keeps the other one, it builds, and the numbers above use that. Chunk mode +
  `packages` fails with a `SyntaxError` from the optimizer on `@codeui/solid`'s
  `Combobox.jsx`. No numbers for that variant.
- **Forced chunk mode on the hydrating apps:**
  - smail and primitives fail with Rolldown "Unexpected JSX" on `document.tsx`,
    `virtual:solid-ssr-error-boundary.tsx` and a few StyleX/`ProjectStats` modules.
    Upstream does not support this mode, so this is not a bug report.
  - Kobalte builds after the patch above, which also caught a `SyntaxError` in the `steps`
    chunk's twin compile. Hydration fails on both routes checked (`lazy() module … was not
    preloaded before hydration`), as expected when the client tree differs from the server's.
- **Browser sanity:** every other optimized build (local, module, pkgs, always) loads its main
  page in headless Chromium 159 with the same console output as off: smail `/`, `/contact`,
  `/blog`; codeimage `/`; Kobalte `/` and `/docs/core/components/select`; primitives `/`,
  `/primitives`. The hydrating apps reuse the same SSR nodes. The only 404s are the missing
  `/api` worker (smail) and unrendered OG images (primitives), in off too.

### Build time (wall, `vite build` including SSR and prerender; one run, load 2–13)

| App | off | local | module | pkgs | always | chunk |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| smail | 5.3–6.8 s | 5.3 | 6.9 | 7.7 | 5.3 | — |
| codeimage (client only) | 1.5 s | 2.6 | 3.9 | 4.3 | 4.3 | 11.7 |
| Kobalte docs | 18.2 s | 20.7 | 28.3 | 34.8 | 32.8 | 41.8 |
| primitives | 15.9 s | 15.7 | 17.0 | 17.2 | 17.1 | — |

The copy step adds 1–2.5 s on codeimage and 7–14 s on Kobalte (resolving and reading importers'
sources). Chunk mode costs codeimage 8× the build time, for −0.36%.

### Conclusion

- **The cross-module ceiling on real apps is below 1% of total client JS.** The only negative
  totals are −0.03–0.08% (module/pkgs) and −0.36% (codeimage chunk mode). Even with every size
  guard off, `alwaysInline` *grows* every bundle by 0.05–1.15%: copies land in many lazy
  chunks. It can shrink an initial route (smail −3.5%, Kobalte −1%), at the cost of the total.
- **Which feature delivers most?** For bytes, chunk mode on a client-only SPA (−0.36%, −21%
  templates). It needs JSX kept through bundling, so it is not usable for hydrating apps, and
  §6(e) already ruled it out. For initial-route size, unconditional cross-module copying of
  small leaf components (`alwaysInline`), which trades total size for first-load size.
- **Why so little:**
  1. Most shipped JS in these apps is not JSX output: CodeMirror, Prettier, Kobalte and router
     runtimes, MDX content, Shiki. Even codeimage's most JSX-heavy chunk shrinks only 2.3%.
  2. The copy rules refuse almost every real component. The main refusals are props used as
     more than a plain object, compiled-JS sources, components without a run-once host, and
     the size estimate. Lifting them is a correctness question, not a speed one.
  3. The MDX and compound-component `member-tag` wall dwarfs everything else in the docs sites.
- **Recommendation:** a native implementation is **not** justified by size. Keep §6's native
  plan to the cheap, safe passes (P1–P5) where they fall out of the compiler for free. Don't
  build P6 cross-module copying (D8 "inlinable component" kind, D10 body serving, decision
  digest) for bundle size. Revisit only if there is a non-size reason (fewer owners and
  hydration keys at runtime, i.e. runtime speed) and it is measured first. The `ASSIGN_TO_IMPORT`
  case above adds one more precondition (no writes to module bindings) if it is ever built.

Reproduce: harness scripts `harness/xmod-run.sh` (one build per app and variant, the `XMOD*` env
switches in a patched `solid-optimizer` 1.1.0 and a wrapped `vite.config.ts`),
`harness/xmod-measure.mjs` (sizes, initial route, templates, per-chunk deltas with `TOP=<variant>`),
`harness/xmod-reasons.py` and `harness/xmod-check.sh` (with `serve.mjs`/`probe.mjs`). The scripts carry
this machine's scratch paths. The scratch patches to `solid-optimizer` were:
- `XMOD_NOCOPY` skips `inlineImports`.
- `XMOD_FORCE_CHUNK` makes `chunkMode()` true, and kept-JSX modules get `moduleType: "jsx"`.
- A crashing chunk compile is dropped and the other one kept, or the chunk is lowered unoptimized.
- `callReason` falls back to the tag name.
