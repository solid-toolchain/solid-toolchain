# Fine-grained incremental analysis: a proof of concept

> Research PoC on branch `poc/fine-grained`. Nothing here is on a default path, and nothing
> is meant to be merged. Code: `crates/solid_incr` (the engine), `crates/solid_fine` (anchors,
> per-anchor queries, fuzzer, benchmark), `crates/solid_lsp/src/fine.rs` (the LSP flag), and
> `solid_check::run_sites` (a site-filtered twin of `solid_check::run`; `run` is unchanged).

## TL;DR

- **Correctness holds.** Incremental results are byte-identical to a from-scratch run after
  every edit: about 150k realistic edits on 1,500 corpus files and on codeimage, 0 mismatches
  in diagnostics and 0 in facts. That includes runs with LRU eviction (capacity 8 and 16), runs
  with tracking off, and a live LSP check over 2,717 edits.
- **Work scales with the edit, not the file.** A median of 6 per-anchor rule results is
  recomputed per edit (p90 12, max 12) on a 3,201-anchor file and on a 16,001-anchor file alike.
  99.8% of results and 99.7% of hook sites are skipped.
- **Wall time does not improve.** Per edit, incremental takes 0.56–0.67× the time of the
  per-file path, i.e. it is slower. Rules are a small share of the per-file cost (about 0–30%).
  The parse and analysis floor dominates (68–100%). Anchors and firewalls, an O(file) pass on
  every edit, cost more than the rule work they save.
- **Facts barely improve (1.00–1.08×).** The fact tables (call graph, constants) are computed
  for the whole module and then projected per function. The memo saves only the projection.
- **Cold, tracking off: within noise of main** (−2% and −8%, ranges overlapping).
- **Recommendation: no-go** for per-function or per-element rule memoization in production
  as it stands. **Go** for keeping the identity and firewall layer, plus the fuzzer, as
  groundwork, but only once parse and analysis themselves become incremental per item. That
  is the prerequisite, and it is the expensive part.

## 1. Design

### 1.1 The engine (`crates/solid_incr`, ~700 lines)

Red-green in salsa's style, single-threaded, per document:

- **Inputs** (`InputTable`). `set` starts a new revision only when the value changed.
  `set_all` sets many keys and starts one revision for all the changes.
- **Memos with cutoff** (`MemoTable`). A memo is computed lazily on `get`. Every read inside
  the computation records a `Dep {table, slot, generation}`. When a dependency changed, the
  memo recomputes; if the new value is `Eq` to the old one, its `changed_at` stays put and
  dependents are not invalidated (early cutoff).
- **Deep verification.** `changed_after(dep, revision)` first brings a dependency memo up to
  date (recomputing it if needed), then compares revisions, the same as salsa's
  `maybe_changed_after`.
- **Batching.** `peek_valid(key)` says whether a value is valid without running it.
  `capture(f)` records what `f` reads. `insert(key, value, deps)` stores a value computed
  outside, with cutoff. These let one module walk compute many anchors' results at once.
- **Untracked reads** (`untracked(f)`). This is how a memo reads the parse without depending
  on it, the firewall pattern in §1.3.
- **Tracking off** (`Runtime::untracked_mode()`). Nothing is recorded, and every memo
  recomputes once per revision. In `solid_fine`, tracking off short-circuits to the plain
  per-file computation: no anchors are built, nothing is recorded.
- **Bounded memory.**
  - `set_capacity(n)` evicts values in least-recently-used order, down to 3/4 of `n`. It keeps
    the slot's metadata (`changed_at`, deps). An evicted value whose deps are unchanged is
    recomputed on demand and keeps its `changed_at`, so dependents do not see a spurious change.
  - `retain(keep)` drops slots for keys that are gone, such as anchors no longer in the text.
    Slot generations make any stale `Dep` on a reused slot read as changed.
- **Counters per table:** executed, cut off, reused, hits, evicted, inserted. All the "work"
  numbers below are these deterministic counts.

**Why not salsa.** Three reasons, the first decisive:
1. **Values borrow the oxc arena.** The tree, `Scoping`, `Facts` and plans live in a
   bump allocator owned by the parse. Salsa values must be `'static` and `Update`, and must
   live in the database. Making the AST salsa-owned would be a rewrite of every pass.
   `solid_fine::parsed::Parsed` owns its arena (a private self-referential holder) and is read
   untracked.
2. **Identity is the hard part, and salsa does not solve it for us.** Salsa's tracked structs
   are keyed by creation order within a query plus hashed id fields. That is the same problem
   the anchors below solve, but they need tree-aware keys (parent chain, name, ordinal) and
   firewall hashes. Those are domain code under either engine.
3. **Weight and model.** Salsa brings proc-macros, a `Sync` database, and per-function
   LRU and durability. The PoC needed about 700 lines with an explicit batching API, which
   salsa does not offer directly.

If parse and analysis ever become salsa-shaped (per-item, owned), salsa becomes the right
choice; see §6.

### 1.2 Identity: anchors (`solid_fine::anchors`)

NodeIds and SymbolIds are renumbered on every parse, so neither can key a memo across edits.
An **anchor** is a tree position that keeps the same key across edits:

| Kind | What | Name |
| --- | --- | --- |
| Item | each top-level statement | the declared name, import source, export form, or callee of an expression statement |
| Function | every `function` and arrow | its own id; else its context: declarator, property or method key, callee (`createMemo(() => …)`), attribute (`onClick={() => …}`), `export default` |
| Element | every JSX element and fragment | the tag text |

`key = mix(parent key, kind, name, ordinal among siblings with the same (kind, name))`.
Anchors are stored in pre-order with a `last` subtree index, so ancestry and subtree sums are
intervals.

**Trade-offs: what keeps a key, and what moves it.**

| Edit | Keys |
| --- | --- |
| typing inside a body or element | all kept |
| inserting or deleting a sibling of another name or kind | all others kept |
| inserting a sibling of the same (kind, name) before others | later same-name siblings shift ordinal, so new keys |
| moving a top-level declaration | kept (keys do not hold positions) |
| renaming a function or variable | that anchor and its subtree get new keys: a rename is a new identity |
| changing a tag (`<div>` → `<span>`) | that element's subtree gets new keys |
| wrapping in a new function or element | the wrapped subtree gets new keys (new parent chain) |

A new key costs only a recomputation; it is never wrong. Positions are not part of identity.
Results are stored relative to the anchor's start (§1.4), so text inserted above an anchor
leaves its results reusable.

**Cost: linear.** Building the anchors is one walk plus passes over flat arrays:
- difference arrays and subtree sums for reference summaries;
- polynomial hashes with child "holes" for context;
- an iterative Tarjan SCC for item signatures.

Text hashes are built bottom-up from gaps and children, so each byte is hashed once. The
first version hashed each anchor's full text, which costs size × depth. The unit test
`anchor_cost_is_linear_in_the_text_at_any_depth` counts hashed bytes deterministically on
nested arrows and elements at depth 100 and 400 (ratio below 4.6; size × depth would give
about 16). No pass in this layer recurses on input nesting, but the walk rides oxc's visitor.
The parser and analysis that precede it are recursive: depth 400 overflows a debug test
thread's default stack in parse or analysis, before any anchor code runs.

### 1.3 The firewall: what a per-anchor result may depend on

Each anchor gets a 64-bit **firewall** hash. Its per-anchor results (rules, call graph,
constants) depend only on that input and read the parse untracked. The claim is: same
firewall ⇒ same results. The fuzzer checks the claim (§2). The hash combines:

- **text**: the anchor's own text (children included).
- **ctx**: the ancestors' skeletons with a hole at this anchor. A skeleton is the anchor's
  text with each child replaced by a summary (kind, header, outward references). ctx is chained
  with the parent's own references to module-level bindings: `setX(callback)`, where the
  callback's facts read how `setX` resolves.
- **module_refs**: a multiset sum over references to module-level and global bindings. Each
  term carries the declaring item's transitive signature (Tarjan over the item graph) and
  whether the declaration comes before, at, or after the reference.
- **inbound**: references to a function's own binding, with their roles, whether they come
  before the declaration (temporal dead zone), and the symbol's shape (flags, redeclarations).
- **module flags**: import text, directives, hashbang, `@`/`#__` comments, `eval`/`with`, and
  whether the file is an ES module (has any import or export).
- **exact projections** of the two module-wide facts the syntax does not decide: the anchor's
  intersection with server-only code (relative spans) and whether it is a re-rendered
  component.

A reference's **role** is its reference flags, its three nearest non-paren/TS ancestor node
types, and the JSX attribute name. Most of the firewall's precision comes from roles: a body
edit that adds a read of `count` does not invalidate other readers of `count`.

Firewalls are computed in one pass per parse and pushed as inputs with `set_all`, so
unchanged ones start no revision. This replaced one memo per anchor, which cost 10× more to
verify (978 → 98 µs per edit on a 114 KB file).

### 1.4 Granularity: what is memoized per anchor

| Query | Key | Depends on | Notes |
| --- | --- | --- | --- |
| `results(anchor)` | anchor key | firewall | rule hooks at the anchor's sites, batched (§1.5) |
| `calls_of(fn)` | function key | firewall | call-graph projection: FnInfo, call sites and primitive calls, lines canonically sorted, spans relative, ids replaced by anchor keys |
| `values_of(fn)` | function key | firewall | constants projection: declarator inits and JSX expression containers owned by the function |
| `render_of(element)` | element key | **parse (exact)** | render facts per element (effective, emitted, in-root, verdicts for 4 hosts); premises such as "a `<script>` anywhere" are module-wide, so it recomputes on pull and cuts off by value |

The slice of rules is `solid/no-destructure` (component hook), `solid/prefer-for` (child
hook) and `solid/self-closing-comp` (element hook): one per hook kind.

**Site → anchor.** `solid_check::run_sites` walks the module the same way `run` does. It asks
`want(site)` before running a site's hooks, and hands back each site's reported and pending
diagnostics. A site belongs to the innermost anchor that contains its span. Spans inside the
anchor are stored relative to it. A span outside it pins the result to the anchor's current
start ("positional"), which is rare.

**Assembly** rebuilds `run`'s exact order: walk-order events, unknown-resolved pending cases
sorted by span and appended, then a stable sort by span.

**What an edit invalidates.** The anchors on the path from the item to the innermost edited
anchor, since their sites span the edited text. Also, through module_refs, ctx and inbound,
the anchors whose view of a module-level name changed. Example: in a five-anchor component,
an edit inside `<li>` re-runs `<li>`, its arrow, `<ul>`, `List` and its item, and reuses the
rest (unit test `an_edit_recomputes_the_path_to_its_anchor_only`).

### 1.5 Batching

Dirty anchors are collected first with `peek_valid`. One module walk then runs hooks only at
their sites, and each result is `insert`ed with the deps captured from its firewall. Fact
projections batch the same way. A lone `get` outside a batch runs the same batch for one anchor.

### 1.6 Memory and eviction

- Per-anchor tables can be bounded (`Doc::set_capacity`). Eviction keeps metadata, so an
  evicted result whose firewall is unchanged is recomputed without invalidating anything.
- `Doc::sweep` (also run by the LSP after each update) drops slots of anchors that are gone.
- Retained per document: the current parse and analysis (which the LSP retains anyway) and
  the memo tables. The overhead is in §3.4.

### 1.7 Live host: the LSP behind a flag

`SOLID_LSP_FINE` is unset by default, and nothing in `crate::fine` runs then. It has two modes:
- `check`: each open document gets a `solid_fine::Doc` that is brought up to date on every
  publish. Its slice-rule diagnostics are compared with the project's, any difference is
  logged on stderr (and to `SOLID_LSP_FINE_LOG`), and the project's diagnostics are published.
  This is the live equivalence gate.
- `serve`: the slice rules' diagnostics of open documents come from the incremental document.
  The project still computes its own results for them; the PoC does not remove that work.

`solid/status` reports the mode, the number of comparisons, and the number of differences.

## 2. Correctness: the equivalence fuzzer

`examples/fuzz.rs` applies realistic edits to real files. After every edit it compares
`Doc::diagnostics()` byte for byte with `scratch()`, which runs today's per-file path: load,
`analyze_for_checks`, `solid_check::run`. With `--facts` it also compares every projection
with a fresh document's.

The 14 edit kinds are:
- typing in a body, inserting a statement;
- JSX text, a child element, a `.map` child, an empty element, an attribute;
- a whole-word rename;
- inserting, deleting or moving a top-level declaration;
- changing an import;
- destructuring `(props)` into `({ a, b })`;
- undo.

It sweeps every 7 steps, saves failing cases, and resynchronizes after a mismatch.

### 2.1 Results (final code)

| Run | Files | Edits | Diagnostic mismatches | Fact mismatches |
| --- | --- | --- | --- | --- |
| codeimage, seed 7, `--facts` | 296 | 4,352 | 0 | 0 |
| corpus, seed 3, `--facts` | 1,500 | 21,309 | 0 | 0 |
| corpus, seed 11, `--facts` | 1,500 | 21,315 | 0 | 0 |
| corpus, seed 5, `--capacity 16 --facts` (eviction) | 800 | 11,499 | 0 | 0 |
| corpus, seed 9, `--untracked` | 800 | 11,573 | 0 | n/a |
| LSP `check` mode on codeimage (type layer on) | 229 | 2,717 (1,211 comparisons) | 0 | n/a |

Earlier runs, before the last optimizations and all with 0 mismatches, add about 80k more
edits: codeimage seeds 7 and 13 (`--capacity 8`), and corpus seeds 3, 5, 9 and 11.

### 2.2 Holes the fuzzer found (all fixed)

The diagnostics never mismatched. Every hole was in the fact projections, which read more
of the module than the rule hooks do:

1. **Unstable projection order.** Call tables iterate in hash order. Fixed: lines sorted
   canonically.
2. **Module-level bindings declared by another item were treated as globals**, because the
   declaring item is not a lexical ancestor. Fixed: module-level means `symbol_scope_id ==
   root`, with a separate declaring item.
3. **A file without import or export is a classic script**, and every fact turns opaque.
   Fixed: an ES-module bit in the module flags.
4. **A callback's facts read how names resolve in its parent's own text** (`setX(fn)` after
   `setX` was deleted). Fixed: the parent's own module references chained into ctx.
5. **A duplicate `const` redeclaration changes resolution.** Fixed: symbol shape (flags,
   redeclaration count) in reference shapes and inbound.
6. **A use before the declaration (temporal dead zone) changes escape.** Fixed: an order bit
   in inbound.

One live-host difference was not a hole. After an edit that broke the syntax, the document
returned its parse error, which the project reports under its own code. The LSP now takes only
slice-rule codes from the document.

**Precision fix, validated by the fuzzer.** Item signatures summed the roles of every
reference to an item's bindings. So one more `createSignal(…)` anywhere changed the import's
signature, and that invalidated every reader of `createSignal`: up to 2,403 of 3,201 anchors
for a single statement insert. A read of an import cannot change what other readers see, so
reads of imports now stay out of the signature. Afterwards the maximum is 12 anchors per edit
and the fuzzer stays at 0 (the table above was run after this change).

## 3. Measurements

Release build. Wall times are medians over interleaved rounds: each round runs the per-file
path, then the incremental document, on the same edit sequence. Edits are typing-like:
- typing in a body, inserting a statement;
- JSX text, element, attribute, `.map` child;
- each followed by its undo.

Work numbers are deterministic counters.

### 3.1 Per edit: rules

| Input | Anchors per file | Per-file path | Incremental | Ratio | Results recomputed per edit, p50 / p90 / max | Reused | Hook sites skipped |
| --- | --- | --- | --- | --- | --- | --- | --- |
| codeimage (229 files, 876 KB, 9,080 edits) | 37 | 61.4 µs (p50 27.8) | 104.2 µs (p50 52.2) | 0.59× | 6 / 18 / 176 | 74.4% | 58.9% |
| generated, 200 components (114 KB) | 3,201 | 3,038 µs | 4,543 µs | 0.67× | 6 / 12 / 12 | 99.8% | 99.7% |
| generated, 1,000 components (576 KB) | 16,001 | 18,377 µs | 32,864 µs | 0.56× | 6 / 12 / 12 | 100.0% | 99.9% |

### 3.2 Where the incremental time goes (per edit)

| Stage | codeimage | gen 200 | gen 1000 |
| --- | --- | --- | --- |
| parse and analysis (the floor, also paid by the per-file path) | 62.4 µs | 2,086 µs | 16,094 µs |
| anchors | 22.8 µs | 876 µs | 6,044 µs |
| firewalls | 6.9 µs | 352 µs | 3,155 µs |
| verifying per-anchor memos | 1.4 µs | 93 µs | 1,246 µs |
| batched walk and hooks | 14.8 µs | 641 µs | 3,875 µs |
| assembly | 2.1 µs | 322 µs | 2,643 µs |

How to read this:
- **The rules are cheap.** On codeimage, parse and analysis alone (62.4 µs) are about the
  whole per-file cost (61.4 µs). On generated files the rules are about 0.9 ms of 3.0 ms.
- **The walk, not the hooks, is the cost.** Even with 99.7% of sites skipped, the batched
  walk costs about as much as the full run's hooks. `run_sites` still traverses the whole module.
- **The incremental layer re-derives identity on every edit.** Anchors, firewalls and
  assembly are O(file) on every edit, so they cannot be cheaper than O(file) rule hooks, which
  are a small fraction of the floor.

### 3.3 Per edit: facts (call graph, constants, render)

| Input | Fresh | Incremental | Ratio | calls_of / values_of recomputed per edit (reused) | render_of executed (cut off) |
| --- | --- | --- | --- | --- | --- |
| codeimage | 384 µs | 384 µs | 1.00× | 3.25 (7.85) | 13.3 (11.6) |
| gen 200 | 25.7 ms | 23.9 ms | 1.08× | 2.08 (998) | 1,600 (1,422) |
| gen 1000 | 195 ms | 187 ms | 1.04× | 2.08 (4,998) | 8,000 (7,162) |

Projections are reused at 99.8%. The underlying `Calls` and `Values` tables are still built
for the whole module by the dirty batch. Render facts are exact, so they recompute on every
pull. Per-function facts only pay off once the fact computation itself is decomposed (§6).

### 3.4 Cold one-shot and memory

Nine interleaved rounds; medians, with min–max:

| Input | main (per-file path) | engine, tracking off | engine, tracking on (cold) |
| --- | --- | --- | --- |
| codeimage, 229 files | 27.95 ms (21.3–38.2) | 27.40 ms (23.0–36.3), −2.0% | 45.67 ms (40.6–66.7), +63% |
| gen 1000, one file | 25.97 ms (23.7–41.6) | 24.00 ms (22.1–30.9), −7.6% | 54.15 ms (51.9–66.4), +109% |

- **Tracking off is within noise of main.** It runs the same computation behind one input
  and one memo; the ranges overlap.
- **Tracking on, cold,** pays for anchors, firewalls and the first batch.
- **Memory:** retained documents, as counted by a counting allocator:

| Input | Retained | Parse and analysis | Memo tables and anchors | Overhead over the parse |
| --- | --- | --- | --- | --- |
| codeimage | 27.0 MB | 20.9 MB | 6.1 MB | +29% |
| gen 1000 | 24.0 MB | 13.5 MB | 10.5 MB | +78% |

### 3.5 Optimizations made during the PoC (gen 200, per edit)

| Change | Effect |
| --- | --- |
| deps stored as `Rc<[Dep]>`, not cloned on each verify; firewalls pushed as inputs with `set_all` instead of one memo per anchor | verify: 978 → 98 µs |
| text hash bottom-up (each byte once) | linear at any depth (was size × depth) |
| reads of imports out of item signatures | recomputed per edit: mean 247 → 6.8, max 2,403 → 12 |
| tracking off short-circuits to the per-file computation, with anchors built lazily | cold tracking off: +30% → within noise |

## 4. What worked, what didn't

**Worked**
- **Identity across edits** with stable keys from parent chain, name and ordinal. It is cheap
  to build and survives typing, insertion and moves.
- **The firewall hash as the dependency of per-anchor results.** It is sound on about 150k
  fuzzed edits, and precise: a median of 6 results recomputed per edit, independent of file size.
- **Batching over a salsa-like engine** (peek, capture, insert) keeps "one walk per revision".
- **The fuzzer as the arbiter.** It found 6 real holes in the fact projections and validated
  the precision change. Without it, the firewall would be a guess.

**Didn't**
- **Wall time.** The per-file path's cost is parse and analysis, and this PoC still pays it in
  full. The incremental layer then adds O(file) work (anchors, firewalls, walk, assembly) to
  save rule hooks worth less than that.
- **Facts.** Projecting whole-module tables per function saves almost nothing. The tables
  must be computed per function to gain.
- **Exact render facts** are module-wide in their premises (a `<script>` anywhere, a spread
  on any native element), so they cannot sit behind the syntactic firewall without being
  split first.

## 5. Risks

1. **Soundness of the firewall is empirical.** The fuzzer covers 14 edit kinds over real
   files. A rule or fact that reads further, such as cross-module summaries or the type layer
   (D12), needs its premise added to the firewall or kept exact. Each new rule or fact needs a
   fuzzer run. Note that the LSP check-mode run matched with the type layer on, but only
   because the slice rules do not read types.
2. **Hash collisions.** 64-bit mixes give a collision probability around 2⁻⁶⁴ per comparison,
   but a collision silently reuses a wrong result. Production should use 128-bit hashes for
   the firewall.
3. **Assembly must mirror `run`'s order.** Today that is walk order, then pending unknowns
   sorted and appended, then a stable sort by span. Any change to `run` must change assembly
   too. Two code paths are a maintenance risk unless `run` is defined as the assembly.
4. **`run_sites` duplicates the runner's site loop.** It should become the only runner (with
   `want = all`) if this ever moves forward.
5. **Ordinal keys.** Inserting a same-name sibling before others renumbers them. That is
   correct but less reuse: anonymous `.map` arrows and repeated `<div>`s are the common case.
6. **Recursion.** The anchor passes are iterative, but parse and analysis are not: deep
   nesting overflows the default stack before the anchors run.

## 6. Recommended path to production

The PoC shows that **identity and invalidation are solvable and cheap enough**, and that
**the floor must move first**. In order:

1. **Per-item parse and analysis (the prerequisite; largest cost).** Re-parse only the
   top-level items whose text changed, and reuse the others' trees, scopes and per-item facts.
   oxc has no incremental parser, so this means per-item arenas and a module-level merge of
   scopes and symbol tables.
   - Item anchors and their signatures (§1.3) already say which items' analysis can be reused.
   - The per-file path is 70–100% parse and analysis, so this is the only lever on wall time.
   - Estimate: several weeks, because of scope merging and the semantic passes that assume one
     arena.
2. **Make anchors a by-product of semantic analysis.** The semantic pass already walks
   every node and resolves every reference. Computing keys, roles and summaries there removes
   the second walk, which is about 30% of the floor today.
3. **Decompose facts before rules.** `Calls` and `Values` become per-function local summaries,
   keyed by firewall, plus a cheap module-level combine. Render facts are split into a
   per-element part and the module-wide premises, with the premises as their own inputs. Facts
   move first because they are 10–100× more expensive than the slice rules (§3.3 vs §3.1).
4. **Then rules, with `run_sites` as the only runner**, and the walk pruned to dirty
   subtrees: an anchor's interval lets the walker skip whole clean subtrees, which today it
   cannot.
5. **Engine.** Keep `solid_incr` while values borrow arenas. If step 1 produces owned
   per-item values, re-evaluate salsa; the batching API is the one feature to keep.
6. **Gate.** The equivalence fuzzer runs in CI on a corpus sample (a few hundred files × 25
   edits), plus the LSP `check` mode in the real-app measurement.

Go/no-go: **no-go** for shipping per-function or per-element rule memoization now: it is
correct but slower. **Go** for step 1 if editor latency on large files is a goal. The anchors,
firewall and fuzzer built here are the parts it reuses.

## 6b. Follow-up: would a per-export cutoff help main's per-file model?

`examples/hub.rs` loads the whole codeimage repository into main's project store: 1,222 files,
with 3,484 imports resolved by the CLI's resolver. For the 10 most imported modules it times
two edits, each a median of 21 runs:
- **(A)** a body edit: the summary is unchanged, so propagation stops at the hub.
- **(B)** an export added that no file imports: the summary changes, so every importer is
  rechecked today. A per-export cutoff would recheck none of them.

It also counts **(C)**: for a change to one existing export, how many importers read that
name. Those are the files a per-export cutoff would still recheck. Namespace imports,
re-exports and dynamic imports count as reading every name.

| hub | importers | (A) | (B) | (B)−(A), the importers' recheck cost | dirty files (B) | (C) mean (max) of importers |
| --- | --- | --- | --- | --- | --- | --- |
| `i18n/index.ts` | 114 | 75 µs | 104 µs | 29 µs | 183 | 57.5 (114) |
| `state/editor/index.ts` | 68 | 47 µs | 67 µs | 19 µs | 183 | 18.2 (41) |
| `highlight/.../core/index.ts` | 60 | 5 µs | 13 µs | 8 µs | 61 | 8.4 (31) |
| `UnifiedEditor/model.tsx` | 34 | 494 µs | 541 µs | 48 µs | 42 | 4.3 (16) |
| (6 more) | 25–39 | | | 0–9 µs | | |

Rechecking all importers of a hub costs 0–48 µs per edit, 145 µs summed over the 10 hubs. The
cross-module rules rerun on each importer's recorded uses, without a parse. A per-export
cutoff would save that time for an added export, and about 113 µs summed for a changed one.
That is not worth a dependency-tracking runtime, nor even a hand-wired per-export hash.

Not measured here:
- the language server publishing diagnostics for the dirty files;
- any type-layer questions the dirty files ask again.

Those happen outside `Project::update`.

```sh
cargo run --release -p solid_fine --example hub -- <codeimage root> --hubs 10 --rounds 21
```

## 7. Running it

Unit tests (no corpus):

```sh
cargo test -p solid_incr
cargo test -p solid_fine --lib
cargo test -p solid_lsp --test fine
```

Equivalence fuzzer (any directories of `.tsx`/`.jsx`). `--capacity` bounds the per-anchor
tables; `--untracked` turns tracking off; `--out` saves failing cases.

```sh
cargo run --release -p solid_fine --example fuzz -- --steps 25 --seed 3 --files 1500 --facts <dir>
```

Benchmarks:

```sh
cargo run --release -p solid_fine --example bench -- --edits 40 --rounds 5 --facts <codeimage>/apps/codeimage/src
cargo run --release -p solid_fine --example bench -- --generate 1000 --edits 40 --rounds 3 --facts
cargo run --release -p solid_fine --example bench -- --cold --rounds 9 <dir>
```

Debugging a hole (anchors whose firewall stayed the same while a projection changed):

```sh
cargo run --release -p solid_fine --example explain -- before.tsx after.tsx
```

Live LSP gate on a real app:

```sh
SOLID_LSP_FINE_ROOT=<codeimage>/apps/codeimage SOLID_LSP_FINE_EDITS=20 \
  cargo test --release -p solid_lsp --test fine -- --ignored --nocapture
```

In an editor, set `SOLID_LSP_FINE=check` (or `serve`) in the server's environment. The
`solid/status` request reports the comparisons.
