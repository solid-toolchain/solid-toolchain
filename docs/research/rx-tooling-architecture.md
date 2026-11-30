# ReactiveScript tooling architecture: what rsvelte teaches, and what to build

> Copied into solid-toolchain as background for [`ARCHITECTURE.md`](../../ARCHITECTURE.md). Unchanged
> except that the local checkout paths in the table below are replaced by labels. Paths cited for
> the Solid compiler are relative to its old `packages/compiler` root: `crates/…` is unchanged
> here, `src/…` is now `packages/compiler/src/…`.

Research report, read-only. Trees read:

| Repo | Path | Revision |
| --- | --- | --- |
| rsvelte | local checkout | `adf2fafdd5` |
| ReactiveScript | local checkout | `c43f844f` |
| Solid compiler rebuild | `packages/compiler` of the fork (now this repository) | `4b8b92aba` (rebuild-22-legacy-deleted) |

Nothing was built or run. Everything marked **[verified]** was read in code or in docs that sit
next to the code. **[inferred]** marks my reading of behavior I did not execute. **[external]**
marks knowledge from outside these trees (TypeScript's incremental build model, salsa,
Volar/TS 7 behavior). Unless a section says otherwise, paths are relative to each repo's root.

---

## 0. TL;DR

1. **rsvelte's "database" is smaller than its reputation.** It is a per-document, per-run,
   type-indexed set of lazy `OnceCell` slots (`DocumentContext`). Each fact is computed at most once
   for one document in one run, and every task (compile, lint, format, check) reads the same slots.
   There is **no incremental engine**: no salsa, no revisions, and no reuse across edits. The only
   cache that outlives a document is `FileFacts`, which holds config and package files and is
   invalidated by path prefix. What makes rsvelte good is **discipline**: immutable trees, one span
   type, facts in side tables, a lossless token table, one `Diagnostic`, tasks that never call
   parsers, and a type check that projects an AST to TypeScript and hands it to native
   TypeScript 7.1.
2. **ReactiveScript already has a stronger shape for incrementality than rsvelte.** Modules are
   checked dependencies-first against their imports' **signatures**, which are printed as `.d.rx`
   text (MO-3, MO-9b). That signature is a ready-made firewall for early cutoff, the same thing
   TypeScript's `.d.ts` signature hash gives `tsc --build`. Today nothing uses it. `rxc serve`
   reloads, re-parses, re-checks and re-projects the whole module graph on every request, and the
   language server caches by `(file, text)` only.
3. **Type checking: keep the TSX projection, and plan its TS 7 path now.** The projection is
   already the ruled design (spec/13), and `solid_tsrx_typecheck` and rsvelte both confirm it.
   Neither embedding a checker nor writing a native one is worth it. The real risk is the host:
   Volar runs on the JS TypeScript language service, and native TypeScript 7 does not load Volar
   plugins. rsvelte's content-mapper protocol for `tsc --api` is a working precedent for TS 7.
4. **A formatter cannot be written on today's parser.** `Cursor::ws` throws comments away
   (`compiler/src/parse.rs:128`), types are kept as `String`, and nothing records
   parentheses or quotes. Copy rsvelte's **token table**: a lossless side table beside the AST,
   whose losslessness is a testable invariant (`Tokens::check_lossless`). Do not convert the
   parser to a full CST.
5. **Solid boundary:** keep it at `compile_program` plus `compile_style`. Both exist in the rebuild
   (`src/api.rs:293`, `solid_style::compile_style`). Do not share `solid_semantic` or `solid_plan`
   facts: they describe the *lowered* TSX, not `.rx`. Three small asks of Solid, in §8.
6. **Across packages:** a dependency is analyzed through its **summary**, never its body. Make the
   printed `.d.rx` signature a versioned, content-hashed artifact that packages ship beside
   compiled JS (or beside `.rx` sources). Re-analyze `.rx` bodies only for workspace packages you
   own, and only to *produce* their summaries. Key every cache on content hashes and stable
   package-relative ids (the loader already computes them for SV-5a). Invalidate through the
   signature hash, as TypeScript's project references do. rsvelte has no cross-package analysis of
   its own: it delegates all of it to TypeScript.

**Smallest valuable first step:** in the crate, a `Workspace` that keeps parsed modules and
check results in memory across `serve` requests. It is keyed by content hash, the printed
signature is the cutoff, every open buffer is an overlay, and dependents are invalidated through
the reverse import graph. That is roughly 1–2 weeks of work. It fixes stale cross-file diagnostics
in the editor (§2.7) and is the skeleton every later tool hangs off.

---

## 1. rsvelte's architecture in brief

### 1.1 Layout [verified]

`crates/README.md` and `Cargo.toml` (workspace members):

```
language_independent/kernel        documents, spans, diagnostics, generated text, the artifact database, scheduling
language_independent/plugin_interface, lint_runner, document_printer, test_harness, corpus
languages/<lang>/{syntax,semantic,compile,format,lint,check}   css, html, svelte, typescript, vue
languages/svelte/typescript_projection                         Svelte → TS AST → text + mappings
languages/typescript/{tree,api,content_mapper,check}           oxc trees; native tsc 7.1 API client; mapper protocol
bridges/{svelte_to_vue_vapor,vue_to_svelte}
hosts/{command_line,browser,node,configuration_loading}
```

The rule is "a crate's place says what it knows". `tools/structure/crates.test.ts` enforces the
dependency directions. This is the same idea as Solid's `tests/structure.rs`.

Lines of non-test Rust per crate (counted with `wc`): svelte/compile 24.3k, svelte/lint 23.7k,
svelte/semantic 15.7k, svelte/typescript_projection 9.2k, svelte/syntax 5.7k, svelte/format 5.5k,
kernel 4.3k, typescript/check 4.3k, typescript/api 0.65k, typescript/content_mapper 0.37k,
document_printer 0.9k. The kernel is small. The cost sits in the per-language work.

### 1.2 The artifact database [verified]

`crates/language_independent/kernel/src/computation/database.rs`:

- `trait Artifact { type Output; const NAME; fn compute(&DocumentContext) -> Output }` (line 32).
  An artifact is a pure function of the document and of other artifacts.
- `DocumentContext` (line 191) holds `slots: Vec<OnceCell<Box<dyn Any>>>`, one slot per
  registered artifact, keyed by `TypeId` through `ArtifactRegistry.index`. `get::<A>()` (line 230)
  computes on first use and returns `&A::Output` after that. A cycle panics.
- `trait Facet` (line 39) is a question that several plugins can answer, such as `TypeScriptView`.
  The registry stores providers with an `applies(&Document)` predicate. `facet::<F>()` (line 252)
  runs the one matching provider and caches the answer in a slot.
- The context is deliberately `!Sync` and lives for **one document on one worker thread**.
  Parallelism is across documents (rayon in `pipeline.rs`).
- `Sharing::{Shared, Isolated}` (`pipeline.rs:37`) exists to *measure* what sharing buys.
  Isolated gives each task its own context.

Keying is by **artifact type × document**. No artifact takes parameters, so variants become
separate artifact types: `Parsed`, `ParsedAsTypeScript`, `ParsedAsChecked` in
`languages/svelte/syntax/src/computation.rs`, and `Warned` vs `linting_warnings(context, runes)`
in `languages/svelte/semantic/src/computation.rs`.

**Invalidation.** Within a run there is none: the document is immutable and the context is
dropped when its tasks finish (buffers go back to a pool, `Drop for DocumentContext`). Across runs
nothing is kept. The one exception is `computation/file_facts.rs`. `FileFacts` caches
`FileFact::read(path)` answers (package.json, svelte.config, postcss config) behind an
`RwLock<HashMap<TypeId, HashMap<PathBuf, Arc<OnceLock>>>>`. `invalidate(changed)` (line 83) drops
every answer whose path is a prefix of `changed` or lies under it. The doc comment says "a
long-running host invalidates a path here", and nothing in the hosts calls it.

There is no salsa. `Cargo.lock` has no `salsa` entry, and no doc mentions incremental computation.

### 1.3 Tasks [verified]

`computation/task.rs`:

- `Task::run(&DocumentContext, &mut TaskOutput)` is per-document work. `TaskOutput` holds
  `files`, `diagnostics` and `findings` (a diagnostic plus a fix as `Replacement`s).
- `FinishTask` handles results that depend on other documents (type checking). `prepare` runs in
  the per-document pass on the same context and returns an owned `Part`. `finish(parts, outs)`
  runs once over all parts.

`pipeline.rs::run_document` (line 86) runs every selected task back to back on one shared
context "while its data is hot in cache", then the finish tasks' `prepare`.

### 1.4 How tools consume the shared layer [verified]

The chain is Svelte syntax `Parsed` → semantic `Lowered` / `Resolved` / `Analyzed` / `Warned` →
compile `Planned` / `Identified` / `Validated` / `ScopedStylesheet`. The consumers:

- **Compile** reads `Analyzed` and `Planned` (`languages/svelte/compile/src/computation.rs`).
- **Lint** reads `Parsed` and the compiler's `Warned` / `CompiledForLint`, so compiler warnings
  come out as lint findings without a second analysis. It also has its own artifacts that
  reproduce `svelte-eslint-parser`'s views (`ParsedAsSvelteEslintParser`, `LoweredAs…`,
  `ResolvedAs…`, in `languages/svelte/lint/src/computation.rs`). These exist only for parity with
  the JS tools.
- **Format** reads `Parsed` (or `ParsedAsTypeScript` when `Parsed` fails) and `Resolved` for the
  first JS syntax error (`languages/svelte/format/src/task.rs`).
- **Type check** reads `ProjectionTree` / `EmittedProjection` (typescript_projection) through the
  `TypeScriptView` facet (`languages/typescript/check/src/check.rs:53`). One `Check` finish task
  serves `.ts`, `.svelte` and `.vue` (`languages/svelte/check/src/registration.rs`).

### 1.5 Trees, spans, losslessness [verified]

- P1–P7 in `AGENTS.md`: only the lexer and parser read bytes, shared trees are immutable, there is
  one `Span` (u32 UTF-8 bytes), facts live in side tables, and nothing is printed and re-parsed.
- `syntax_tree.rs`: template nodes sit in flat `Vec`s addressed by `u32`. **All** JS (scripts
  *and* template expressions) lives in one oxc arena `Tree`, parsed in place with spans in the
  component's text (`languages/typescript/tree/src/lib.rs` header). This depends on an **oxc
  fork** (`Cargo.toml`, TODO for `parse_expression_at`, `with_start`, `HostFormatters`, …).
- **Lossless token table**, `kernel/src/source/tokens.rs`: "Whether a language's surface tree is
  an AST or a CST is the language's choice. What the kernel asks of every surface layer is that
  nothing written is lost: its tokens, trivia included, laid end to end, are the source."
  `Tokens::check_lossless` (line 180) tests that. `Component.tokens: Tokens<TokenType>`
  (`syntax_tree.rs:405`) covers markup, oxc's tokens and comments, and whitespace. Formatting
  questions (parenthesized? which quote? which comment comes before?) are answered from the
  token table, not by scanning bytes.

### 1.6 Diagnostics [verified]

`kernel/src/diagnostics.rs` has one `Diagnostic { severity, code, message, span, has_end }`,
`Finding { diagnostic, fix: Vec<Replacement> }`, ESLint-compatible `merge`/`apply_fixes`, and
`Unsupported`: "tasks report it instead of approximating the output". Line and column are
computed once at render time (`DocumentContext::lines(LineBreaks)` keeps three line-index
conventions, one of them `LanguageServer`).

### 1.7 Formatter [verified]

- `language_independent/document_printer` is a Prettier-style document arena that lowers to
  `oxc_formatter_core` elements and is printed by oxc's printer.
- `languages/svelte/format/src/printer/javascript.rs` embeds `oxc_formatter`. It formats a parsed
  script directly from the shared program (`program_to_ir`, `format_script` at line 150), and
  formats text fragments with `format_to_ir` (line 130). The result is spliced into one document.
  `Embedder.dropped` records comments the plugin would drop, and the formatter **refuses** instead
  ("deleting a comment loses the user's code").
- It is AST plus token table, not a CST. It relies on fork-only oxc API (`HostFormatters`).

### 1.8 Type checking [verified]

- `languages/svelte/typescript_projection` lowers a component to an **immutable projection AST**
  (flat vectors, `u32` ids) and emits it once (`emit`) to TS text plus byte-range mappings
  (`kernel/src/output/emitter.rs:26`: `Mapping` for verbatim copies, `Atom` for
  "maps-as-a-whole", plus `ignored` and `unmapped` ranges). It never prints and re-parses. It
  reads `rsvelte_svelte_semantic::Resolved` only where needed.
- `languages/typescript/content_mapper` implements **native TypeScript 7.1's external content
  mapper protocol**. tsc runs the mapper per `.svelte` file it meets and gets back
  `[virtualStart, virtualLength, originalStart, originalLength, kind]` tuples. It can serve
  **precomputed** projections from a store, so nothing parses Svelte twice in a run.
- `languages/typescript/api` is a client for `tsc --api` over stdin/stdout (MessagePack). One
  snapshot serves type check and typed lint, and diagnostics come back in original coordinates.
- `languages/typescript/check` defines `TypeScriptView` (a facet: `Unchecked | Rejected |
  Checked(CheckedDocument{projection, map_back, env, imports, hidden, …})`) and one `Check`
  finish task for every language. TS 7.1 is pinned (`7.1.0-dev.20261102.1`).

### 1.9 Language server [verified]

`hosts/command_line/src/release/language_server.rs` serves **oxlint's language server** with
rsvelte's Svelte lint plugin, plus `oxfmt`'s `DocumentFormatter`, behind a JSON-RPC router
(`language_server/router.rs`). There is no type checking in the LSP, and the artifact database is
not reused across edits: each lint request runs a fresh pipeline on the buffer [inferred from the
structure, since the oxlint server owns the loop].

### 1.10 Costs and complexity [verified, with judgment]

- The kernel is about 4.3k lines and easy to copy. The expensive parts are parity layers that
  reproduce the quirks of JS tools (svelte2tsx text, ESLint parser views, Prettier plugin
  behavior), whole crates for "as tool X does it", and the oxc fork.
- The `TypeId`-keyed registry with `dyn Any` slots is flexible but untyped at the edges. A missing
  registration is a runtime panic (`slot::<A>()`).
- Per-document `!Sync` contexts make parallel batch runs trivial and make an editor's incremental
  reuse impossible without a second design.

---

## 2. ReactiveScript today (what the tools would build on)

### 2.1 Pipeline [verified]

`compiler/src/lib.rs` and the spec/11 CP-7 table:

```
parse.rs (3951 lines, hand-rolled) → ast.rs (Program/Decl/Expr/Stmt/Markup, Span)
modules.rs (load graph, MO-5 cycles, MO-8/MO-9 declarations, package resolution MO-10c)
check.rs (8841 lines) → diagnostics, advice, ModSig (signature.rs), CP-6 model (model.rs), PeekFacts
project.rs (TSX projection + mappings + ranges, spec/13)
emit.rs/awaits.rs → js.rs → oxc.rs (oxc Program) → solidjs_compiler::compile_program (CP-1c), compile_style (CP-1d)
serve.rs (rxc serve / wasm.rs: analyze, prelude, boundary, declaration, rows, lookup)
```

### 2.2 Parser and AST [verified]

- `ast.rs`: `Expr { k: ExprKind, span }`, `Stmt { k, span, line }`. Names are `String`, types are
  `String` ("types are TS's, kept as text", header), and nodes are `Box`ed and `Clone`. The
  expression grammar is ReactiveScript's own (`Pre`, `Peek`, `Await{init,stream}`, `Catch`,
  `Draft`, `Use`, `Omit`, `StyleMap`, `ServerFn`, …), not oxc.
- `parse.rs`: regex-assisted recursive descent. `Cursor::ws` (line 128) **skips** `//` and `/* */`
  comments, and they are not recorded anywhere. Recovery exists (`parse_program_recovering`, line
  361; CP-8e: skip to the next column-0 declaration).
- Span promises are checked in `spans.rs` (CP-8b). Diagnostics are **line-precise** (CN-1a; CP-8d,
  decision 9).

### 2.3 Modules and checking [verified]

- `modules.rs::ModuleSet` (line 11): `programs`, `order` (dependencies first), `declarations`
  (`.d.rx` by path), `declaration_uses` (declaration, importer, spec), `declaration_ids`
  (**stable package-relative ids**, SV-5a, `package_relative` line 214), `signatures` (MO-9:
  `.d.rx` read in place of a missing `.rx`), `sources`, `parse_errors`.
- `.rx` imports resolve **relative only**: `join_path(path, from)` in `Loader::visit`. A bare
  `"pkg/x.rx"` would be joined as a relative path. A package can therefore reach an app only as
  **JS plus a declaration**, found beside the file its `exports` resolve to (MO-10c,
  `package_declaration` line 94), in project `rx-types/`, in `@rx-types/*`, or as a generated
  draft (MO-8k, `declaration_for` line 174).
- `check.rs::check_modules_hosts` (line 1817) loops `set.order`. Each module is checked by
  `check_with_signature(&programs[path], Opts{ sigs, declarations, spa, whole })` (line 1790)
  against the **signatures accumulated so far**. Each module returns `(diags, advice, sig, model,
  peeks)`. Then a **whole-program reduce** runs: `resolve_peeks(all PeekFacts, set, hosts)` (line
  1575, E-5a).
- The checker keys its internal tables by **pointer identity** (`HashSet<*const Expr>`, e.g.
  `value_ids`, line 1658) and by names as strings. Model ids are "indices within one module's
  model" (CP-6e). None of this can be cached across parses.

### 2.4 Signatures: the firewall that is already there [verified]

MO-3 and MO-9b define a module's signature for importers: rows, failure summaries per prop,
`uses`, `shape`, `retains`, `renders`, `takes`. They also state that "**the text is the
signature, all of it**", and `signature.rs` prints it as `.d.rx` and parses it back.
`ref/run.ts` checks that an importer gets the same verdicts against the printed text as against
the body (S-module-3). Hashing this text gives a correct early-cutoff key for every importer's
check, minus the E-5a whole-program pass (§3.1).

### 2.5 Type projection [verified]

`project.rs::project_modules_with(&ModuleSet, prelude)` (line 178) projects **every** module of
the set to TSX text. It needs only the loaded set, not the checker's results. It records
`Mapping{gen,src,len}` (exact equal text) and `Range` (coarse, for placing errors), and a `PRELUDE`
(`prelude.ts`). TY-1d already implements a content-hash staleness model for the build-time type
check (`rx-tsc --rx-inputs`).

### 2.6 Editor path [verified]

- `serve.rs::analyze` (line 71) runs on each call: `load_modules_recovering` (the entire graph from
  disk or overlays) → `project_modules_with` (all modules) → `.find(file)` → `check_modules_hosts`
  (every module) → filter to the file. It is **stateless**.
- `wasm.rs` exposes the same requests as a C ABI over linear memory. The host provides `rx_read`.
- `tooling/rx-language-server/src/index.js:31` keeps `const cache = new Map()`, keyed by file, and
  a hit requires `hit.text === text`. `rxc.js:74` sends `overlays: { [file]: text }`, which is
  **only the file being analyzed**.
- `tooling/tree-sitter-rx` exists for highlighting.

### 2.7 Consequences [inferred from §2.6, not run]

- Edit `a.rx` (unsaved) while `b.rx` imports it, and `b.rx` is analyzed against `a.rx` **on
  disk**, because other open buffers are not overlays.
- Change `a.rx`'s exported signature (saved or not), and `b.rx`'s cached diagnostics and
  projection do not change until `b.rx`'s own text changes, because the cache key is
  `(file, text)`. I found no `cache.delete` or `cache.clear`.
- Every keystroke costs the whole reachable graph: parse, check and project. "About a millisecond
  a file" (CP-8e decision 10) holds for examples. It grows linearly with program size per
  keystroke.

These are exactly the problems a persistent, signature-cut database solves.

---

## 3. What each future ReactiveScript tool needs, and rsvelte's equivalent

| Tool | Needs from a shared layer | rsvelte's equivalent | Notes for `.rx` |
| --- | --- | --- | --- |
| **Checker** (02–06, 08: rows, failures, regions, signatures, contexts) | `parse(file)`; `imports(file)` resolved; `signature(dep)` for each import (from `.rx` or `.d.rx`); `declarations(dep)`; per-module `CheckResult`; whole-program `resolve_peeks` over all `PeekFacts`; options (`spa`, `whole`, hosts) | `Analyzed` / `Warned` artifacts, per document only. No cross-document semantic facts: cross-file is delegated to TypeScript | ReactiveScript is **modular by spec** (CN-4b), so it can do strictly better than rsvelte: per-module queries with signature cutoff. E-5a is the one global reduce. |
| **Linter** (advice rows, style rules, future rules) | Same `Parsed` / `Checked` / `Model` facts. A rule runner over CP-6's model (reads, writes, calls per computation). Fixes as replacements | `lint_runner`, `Finding{fix}`, rules reading `Parsed` plus compiler `Warned` | Lint should read the **CP-6 model** and the checker's advice, never re-derive. It needs the token table for comment-directive suppression. |
| **Type checker** | `projection(file)` = f(the loaded `ModuleSet`, prelude): it does not need the checker's results (`project_modules_with(&set, prelude)`), though it may read imported modules' signatures and declarations from the set [inferred]; the mappings; the TS program over the projections | `TypeScriptView` facet → `EmittedProjection` → content mapper → `tsc --api` | Already built (Volar). The question is the host (§4). |
| **Formatter** | A lossless view: tokens and trivia (comments, blank lines), original type text, quotes and parentheses; the AST; an embedded TS-expression formatter for type text | `Tokens<TokenType>` + `Parsed` + `oxc_formatter` embedding + `document_printer` | Needs parser changes (§5). Must read the **recovering parse** or refuse on errors. |
| **Language server** | All of the above, **incremental across edits**, with overlays for every open buffer, cancellation, positions in UTF-16 | Not provided: oxlint's server plus oxfmt; no type check | ReactiveScript already has the requests. It needs the persistent database (§6). |
| **Build (Vite) and rx-tsc** | The same queries, batch, plus content-hash staleness (TY-1d already) | `pipeline::run`, `FinishTask` | Reuse the database's input hashes as TY-1d's "inputs". |

### 3.1 The query graph ReactiveScript would have [design, grounded in §2]

```
input  text(file)                       – disk or overlay; hashed
input  options                          – spa, whole, hosts, target, prelude
q      parse(file)            -> Arc<Program> + Tokens + parse errors      (per file)
q      imports(file)          -> [(spec, resolved: Rx(path) | Decl(path) | Js(spec) | Missing)]
q      resolve(importer,spec) -> package resolution (MO-10c/MO-8k); depends on FileFacts (package.json, node_modules listings)
q      declaration(path)      -> Vec<JsDecl>                               (.d.rx for JS, MO-8)
q      signature(path)        -> Arc<ModSig> + printed text hash           (from check(path) for .rx; from parse_signature for a lone .d.rx)
q      check(path)            -> CheckResult{diags, advice, model, peeks}  depends on parse(path), signature(each rx import), declaration(each js import)
q      program(entry)         -> order, cycles (MO-5)                      depends on imports(*)
q      whole(entry, hosts)    -> E-5a diagnostics = resolve_peeks(peeks(*)) (global reduce, only when whole=true)
q      projection(path)       -> TSX + mappings + ranges                   depends on parse(path) and signature/declaration of imports
q      lowered(path, target)  -> oxc Program → compile_program → JS + map   (build only)
q      format(path)           -> text                                     depends on parse(path) only
```

The cutoff: `check(b)` depends on `signature(a)`'s **value**. When `a.rx` changes but its
printed signature hash stays the same, `check(b)` is reused. This is the property that MO-3 /
MO-9b already guarantee is semantics-preserving. It is also exactly how TypeScript's
`--incremental` builder decides which files to re-check: each file has a "signature", the hash of
its emitted `.d.ts`, and dependents are re-checked only when it moves [external].

E-5a is the exception. Under `whole: true`, a kept `peek` is decided by every application in the
program, so `whole()` re-runs whenever any module's `PeekFacts` change. That is still cheap,
because it is a reduce over small per-module summaries, and each module's `PeekFacts` is itself a
cached per-module output.

---

## 4. Type checking options for `.rx`

### 4.1 Options

| Option | What it is | Precedent | Pros | Cons |
| --- | --- | --- | --- | --- |
| **A. TypeScript projection** (today) | `.rx` → TSX + mappings; tsc checks it; diagnostics and IDE features map back | spec/13; `solid_tsrx_typecheck`; rsvelte's projection; svelte2tsx, vue-tsc | TS semantics exactly, including library `.d.ts`, JSX types, generics. Already built and tested (`RX_CRATE=1 npm run types`). The editor gets hover, rename and completion for free | Mapping fidelity; what TS cannot see (rows) stays in the checker; dependence on the TS host API |
| **B. Embed a TS checker** | Link a checker in process (tsgo via its API, or a Rust TS checker such as the `tsrs` rsvelte mentions) | rsvelte talks to tsgo/tsrs **out of process** (`typescript/api`) | One process | No embeddable, complete TS checker exists in Rust. tsgo is Go, reachable through its API process. Same projection needed anyway |
| **C. Native checker** | ReactiveScript's own type system | none | Could fuse rows and types | Contradicts the ruling (spec/13 decision 1: "no type system of our own"). Must re-implement TS to read library `.d.ts`. Years of work |

**Recommendation: A, with the host made pluggable.** rsvelte does A as well (§1.8).

### 4.2 The real decision: Volar on TS 5/6 vs content mappers on TS 7

- Today: Volar plus the JS TypeScript language service (`tooling/rx-language-server`). `rx-tsc` is
  Volar's tsc runner [verified, README].
- TypeScript 7 (native, Go) does not run JS language-service plugins, so Volar's TS integration
  does not carry over as is [external: the TS 7 / Volar situation. Verify before relying on it].
  rsvelte's `content_mapper` README documents that native TS 7.1 has an **external content mapper
  protocol** (`contentMappers` in tsconfig, `--runExternalCode`) and an API mode (`tsc --api`)
  that returns diagnostics in original coordinates [verified as rsvelte's docs and code. I did not
  run it, and the protocol is pinned to a dev build].
- Projection is **ReactiveScript-owned and host-agnostic** already: `serve.rs` returns text plus
  mappings, and Volar or a content mapper are only transports. So the move is cheap if the
  projection keeps its two products (exact mappings, coarse ranges) and adds a mapper binary
  (`rxc content-map`, about 400 lines, as in rsvelte's `typescript/content_mapper`).

**Mapping model.** Note the shape differences:

- ReactiveScript has `Mapping{gen,src,len}` (equal text) and `Range` (coarse).
- rsvelte's `Emitter` has `Mapping`, `Atom` (a generated range mapped whole to an original
  range), `ignored` and `unmapped`.
- TS 7's tuple carries both lengths, so ReactiveScript's `Range` maps onto an atom-like segment.

Keep CP-8 decision 8 (map only copied text). Add atoms for ranges.

**Projection construction.** ReactiveScript projects to text directly (`project.rs`, text for
text with `ref/types/project.ts`). `solid_tsrx_typecheck::typecheck_tsx` parses the projected
text again to rename helpers (its doc header). rsvelte builds an immutable projection AST and
prints once. ReactiveScript does not need to switch to a projection AST: its projection is
already single-pass text with mappings. Only consider it if the projection starts needing
rewrites after the fact.

### 4.3 What stays outside TypeScript [verified, spec/13 TY-6/TY-7]

Rows, `pure`, `uses`, `pending` and `fails` are the checker's. `.d.rx` against `.d.ts`
consistency is `DECLARATION_MISMATCH` via the `boundary` request, and rx-verify records come
under TY-7. All of these are database queries too: `boundary(decl, module)` depends on the
declaration text and the resolved module's `.d.ts`.

---

## 5. Formatter

### 5.1 What a formatter needs that the parser does not keep [verified gaps]

- **Comments**: dropped in `Cursor::ws` (`parse.rs:128`). There is a small `// comment` special
  case for declaration rows at lines 1793 and 1996, but nothing general.
- **Blank lines** between declarations and statements: not recorded.
- **Parentheses, quote style, numeric spelling**: `Lit::Num(f64)` and `Lit::Str(String)` lose the
  spelling. `Bin{op: String}` loses grouping parentheses.
- **Types**: kept as raw `String`. A formatter would have to parse the type text itself (oxc
  `parse_ts_type` on a wrapped string) or print it verbatim.
- **Markup text and whitespace**: whatever `Markup` keeps. JSX-like whitespace semantics must be
  preserved exactly.

### 5.2 Does rsvelte keep a lossless tree? [verified]

Not a CST. It keeps an **AST plus a lossless token table** (§1.5). The kernel requires only that
the tokens, laid end to end, reproduce the source. The formatter uses the AST for structure and
the tokens for comments, parentheses, quotes and blank lines. Comments it cannot place are a
refusal, never a loss.

### 5.3 What ReactiveScript's parser would need [recommendation]

1. **A token table**, `Tokens<RxToken>`. Every token the cursor consumes is pushed with its span,
   including whitespace and comment trivia from `ws()`. Add a `check_lossless` test over every
   scenario and example (cheap, same idea as `spans.rs`). Strings, numbers and type text become
   token-backed: the formatter reads their spelling from the token span.
2. **A comment attachment pass** that runs as a formatter-only query, not in the parser. It
   assigns leading, trailing and dangling comments to nodes using node spans plus token order.
   This is Prettier's and Biome's model.
3. **Spans on every node a formatter prints.** CP-8a already covers expressions, statements,
   declarations, markup and attributes. Add spans for the type-text pieces and for `Field` /
   `TplPart`.
4. **Printer**: reuse an existing Wadler-style doc printer. Either depend on `oxc_formatter_core`
   (rsvelte embeds it through a fork) or keep a small `document_printer` of your own, which is
   about 900 lines in rsvelte. For JS/TS *types*, format the type text by wrapping it as
   `type _ = …;` and running `oxc_formatter`, then splice. For expressions there is no oxc tree to
   reuse, because the expression grammar is ReactiveScript's own, so the printer handles
   `ExprKind` directly.
5. **Policy**: format only a parse with no errors (the strict parse), as rsvelte's format task
   does: it reports the parse error and emits nothing. Refuse rather than drop a comment it cannot
   place.

Do **not** make the formatter work from tree-sitter-rx. A second grammar would drift from
`parse.rs`, and spec/11 CP-8b already insists on one grammar.

---

## 6. How Solid's rebuilt compiler fits

### 6.1 What exists in the rebuild [verified]

- `src/api.rs:293` `compile_program(allocator, program, source, &CompileOptions)` checks
  `program.source_text == source`, wraps the program into `solid_compile::Module::from_program`,
  and runs the pipeline. `solid_compile::transform_module` (`crates/solid_compile/src/lib.rs:474`)
  is the crate-level form.
- `solid_style::compile_style(StyleInput) -> StyleOutput` (`crates/solid_style/src/lib.rs:130`),
  re-exported by the host as `solidjs_compiler::style` (DESIGN.md "Crates").
- `solid_semantic::analyze(&Module, Needs, &Options) -> Facts` (`lib.rs:185`). Its facts are
  keyed by oxc `NodeId` / `SymbolId` **of the program it was given**, which for ReactiveScript is
  the *lowered* module.
- `solid_plan`: a mode-neutral `RenderPlan` per JSX root of that same program.
- `solid_tsrx_typecheck`: TSRX → TSX projection and maps, specific to TSRX (engine, helper
  renames).
- `solid_kernel::Diagnostic { code, severity, span, message, notes }`, with stable codes
  (`DIAGNOSTICS.md`).
- `solid_fuzz` checks "span independence" (the same outcome with spans cleared,
  `crates/solid_fuzz/src/properties.rs:26`). However, SSR `hoistProps` still orders by span:
  `declared_before(symbol, site: Span)` compares `Declared::At(span)` with the site span
  (`crates/solid_emit_ssr/src/hoist.rs:697`). That is the cause of ReactiveScript's spec/11
  decision 5 (the program carries the lowered layout's spans, not `.rx` spans).
- Version skew: ReactiveScript pins `solidjs-compiler` at git rev `7f86b2de` with **oxc 0.144**
  (`compiler/Cargo.toml`). The rebuild is on **oxc 0.160** (`packages/compiler/Cargo.toml`). The
  `Program` crosses the seam, so both sides must use one oxc version (as `compiler/Cargo.toml`'s
  comment says).

### 6.2 What could be shared, and what should not

| Piece | Share? | Why |
| --- | --- | --- |
| `compile_program` | **Yes** (the CP-1c seam) | Already the ruled seam. |
| `compile_style` | **Yes** (the CP-1d seam) | Identical CSS output to `.tsrx`. |
| `solid_kernel::Diagnostic` shape | **Align, don't depend** | Same fields as rsvelte's. Make ReactiveScript's diagnostic carry `code`, `span`, `notes`, and `rule` (ReactiveScript-only) so Solid's compile errors map 1:1. |
| `solid_html` (markup validation, void and namespaced elements) | **Maybe** | ReactiveScript's `content.rs` (SV-7d HTML nesting, 146 lines) and Solid's `validate` (`isInvalidMarkup`) answer related questions. A shared leaf crate avoids two content models drifting. Check overlap before doing this. |
| `solid_semantic` facts | **No** | They describe the lowered TSX (`__rt` calls, generated JSX). ReactiveScript's semantic layer *is* its checker plus the CP-6 model (spec/11 CP-2: "ReactiveScript is the semantic layer"). |
| `solid_plan` | **No, for checking.** Possibly as a debug view | Plans are per lowered JSX root and per mode. The checker and LSP never need them. A "what will Solid do with this view" hover could read them, but that is a novelty, not a need. |
| `solid_tsrx_typecheck` | **No (code). Yes (pattern)** | TSRX-specific. ReactiveScript's `project.rs` is its own and already exact. Share the *transport* (mapper protocol, UTF-16 conversion) at most. |

### 6.3 What Solid would need to expose (small, additive asks)

1. **Stable `compile_program` and `style` in the published `solidjs-compiler` crate**, on the
   rebuild. Both exist. The ask is to keep them public across the rebuild's cutover and to
   document the oxc version as part of the API (a re-export `solidjs_compiler::oxc` would let
   ReactiveScript build the `Program` with Solid's own oxc and remove the skew).
2. **`declared_before` without spans** (done since: ARCHITECTURE.md D9): decide SSR props hoisting from statement order or the
   pre-order `NodeId` ranges the rebuild already has (`solid_semantic::Extents`), not from
   `Span`. That would retire decision 5, so ReactiveScript's program could keep `.rx` spans and
   its source maps would become column-precise without the line map.
3. **A check-only entry** (optional): `analyze_program(program, options) -> Vec<Diagnostic>` that
   runs parse-free analysis and planning and returns compile errors such as
   `solid/removed-attribute` or `validate` errors without emitting. The ReactiveScript LSP could
   then show Solid's refusals on `.rx` lines at edit time. Lowering costs an emit today. This
   should be measured before asking.

### 6.4 Where the boundary sits

```
reactivescript crates (all .rx knowledge)                 | solidjs-compiler (no .rx knowledge)
 rx_syntax → rx_db (queries) → rx_check → rx_model ───────┤
                              └→ rx_project (TSX+maps)    |
                              └→ rx_format                |
                              └→ rx_lower ── oxc Program ─┼→ compile_program → JS + map + diagnostics
                                         └─ Elements ─────┼→ style::compile_style → CSS + hash
```

ReactiveScript owns everything up to an `oxc_ast::Program` and a list of `style::Element`s. Solid
owns everything after. Solid's diagnostics come back with lowered-layout spans and are mapped to
`.rx` by ReactiveScript's layout map (today) or directly (after ask 2).

---

## 7. Across a whole project and across packages

### 7.1 The problem

An app imports (a) its own `.rx` modules, (b) workspace packages written in ReactiveScript,
(c) npm packages written in ReactiveScript, (d) JS packages with or without `.d.rx`. The checker
needs, for each import, the **signature** (MO-3 rows and component summaries). The type checker
needs **types**. Cost and correctness both depend on where those come from.

### 7.2 What ReactiveScript has today [verified]

- **`.rx` bodies across files**: relative imports only (`join_path`). Whole bodies are loaded
  into one `ModuleSet` and checked dependencies first.
- **Summaries**:
  - MO-9: a `.d.rx` *in place of* a missing `.rx` is read as its signature. MO-9c: such a module
    imports its compiled JS beside it (`x.rx` → `x.mjs`), and its types come from the `.d.ts` TS
    emits from the projection (TY-4c).
  - MO-8 / MO-10c: a JS package's declaration beside the file its `exports` resolve to (the
    package's own), in project `rx-types/`, in a shared `@rx-types/*`, or as a generated draft
    `node_modules/.rx-types/` (MO-8k order).
- **Versioning**:
  - MO-8f: `//@ for <pkg> <range>` pins a hand-written declaration to a package version range
    (`DECLARATION_VERSION`), resolved per importer and per installed copy (TY-6e).
  - MO-8l: a generated draft has a header `//@ generated <pkg>@<version> (MO-8l, draft <n>,
    types <hash>)` covering the resolved `.d.ts` closure and package.json, and is redrafted when
    either moves.
  - **Printed `.rx` signatures carry no format version** [verified: none in MO-9b's list].
- **Identity**: `declaration_ids` / `package_relative` give a declaration an id that is "the same
  in every checkout and on every machine" (SV-5a).
- **Whole program**: E-5a reads every application. For a library, CP-4d's
  `rxc check --whole-program --host m.rx` and MO-11s's "cautious placement" handle components
  whose hosts are unknown.
- **Packages authored in ReactiveScript as `.rx` sources** have no resolution path. A library
  must ship compiled JS plus `.d.rx` (MO-9c), as `examples/start`'s `?rx-lib` host does.

### 7.3 How rsvelte and TypeScript do it

- **rsvelte [verified]** has **no cross-package semantic analysis of its own**. Svelte's compiler
  semantics are per-component: nothing about component A's check depends on component B's body.
  So it needs only:
  - **Type checking**, delegated wholly to TypeScript. The tsconfig program decides the files.
    TS resolves `node_modules`. When TS reaches a `.svelte` file inside a package, the content
    mapper projects it **on demand** ("the mapper projects, when the checker asks, a component
    the run was not given, such as one a package ships", `languages/svelte/check/README.md`).
    Packages written in Svelte ship `.svelte` **sources** (the `svelte` export condition), and
    those sources are projected like the app's own. Untyped JS components found by a search of
    `node_modules` get a probe pass (`typescript/check/src/check/run/untyped.rs`).
  - **Config facts** (package.json, svelte.config, postcss) through `FileFacts`, shared by every
    document of a run.
  - No project references, no shipped summaries, and no cross-run cache. I found no `references`
    or `composite` handling in `typescript/check/src/check/run/project.rs`. Monorepos are handled
    as "one checker project per tsconfig" (svelte/check README: "Each source repository runs as
    its own checker project").
- **TypeScript [external]** is the relevant model for ReactiveScript, because ReactiveScript is
  modular like TS:
  - Packages ship **`.d.ts` summaries** (the `types` / `exports.types` field). Consumers never
    re-check a dependency's sources (`skipLibCheck` even skips checking the `.d.ts`).
  - **Project references** (`composite`, `references`, `tsc --build`): each workspace package is
    a project whose output `.d.ts` is what dependents read. `.tsbuildinfo` records each file's
    version hash and **signature** (the hash of its `.d.ts` output). A file change whose signature
    is unchanged does not re-check dependents. A package whose outputs are up to date is skipped.
  - Summary compatibility is by **format stability**: `.d.ts` syntax is append-only across TS
    versions, plus `typesVersions` for packages that need per-TS-version declarations.

### 7.4 Options for a dependency's facts

| Option | What the app reads | When it fits | Cost | Risk |
| --- | --- | --- | --- | --- |
| **A. Re-analyze the dependency's `.rx` sources** | Its bodies, checked in the app's run | Workspace packages being edited; no published artifacts | Check time grows with all transitive `.rx`; LSP must load them | Package checked under the app's options (`spa`, whole), which may differ from its own |
| **B. Ship the printed signature `.d.rx`** (MO-9) | Text summary, parsed and cached | Published packages | Near zero per import | Summary format must be versioned; a stale summary is wrong silently unless hashed |
| **C. Ship a serialized facts format** (binary or JSON of `ModSig`, plus `PeekFacts`, plus model) | Machine format | Only if `.d.rx` cannot express something | Medium: a second format | Two formats to keep equal (MO-9b says the text *is* the signature) |

**Recommendation: B for published packages and for workspace packages that are not open. A only
to produce B, and inside the editor for open workspace sources.** Do **not** add C. MO-9b's
"the text is the signature, all of it" is the strongest invariant ReactiveScript has, and
`ref/run.ts` tests it. A second format would weaken it. If E-5a needs to cross a package
boundary, extend the printed signature with the per-export peek facts it needs (the `exports` /
`escapes` parts of `PeekFacts` are already per-export), rather than shipping `PeekFacts` raw. A
published library's own kept peeks are decided under MO-11s's cautious reading when the package
is built, because a library cannot know every application.

### 7.5 What a ReactiveScript package should ship [recommendation]

```
my-lib/
  package.json   exports: { ".": { "solid": "./src/index.rx"?, "import": "./dist/index.mjs", "types": "./dist/index.d.ts" } }
  dist/index.mjs       compiled module factory (MO-1b), per target? see below
  dist/index.d.rx      printed signature (MO-9), with a header
  dist/index.d.ts      TS emitted from the projection (TY-4c)
  src/*.rx             optional: sources, for apps that compile dependencies themselves
```

- **Header on every printed signature**:
  `//@ rx-signature <format-version> <module-id> <content-hash>`. The format version moves on any
  change to MO-9b's grammar or meaning. The checker refuses a newer major (`SIGNATURE_FORMAT`) and
  reads older ones through a small upgrader. The content hash is the printed text's own hash, so a
  cache can trust it without re-hashing. `module-id` is SV-5a's package-relative id. This mirrors
  MO-8l's generated-draft header, which already exists.
- **Compiled JS vs sources.** Lowered output depends on the app's `generate` target (dom, ssr,
  universal), hydration settings and Solid version (CP-1b). Solid libraries ship *uncompiled* JSX
  behind the `solid` export condition for this reason [external, common Solid practice], and
  Svelte libraries ship `.svelte` sources. ReactiveScript libraries should do the same:
  - ship `.rx` sources plus the printed `.d.rx` plus `.d.ts`;
  - the app's build compiles the sources, and the app's **checker** reads the `.d.rx` (fast,
    stable) unless asked to re-check (`--check-dependencies`).
  - This needs bare-specifier `.rx` resolution (`pkg/x.rx` or an export condition resolving to
    `.rx`), which `modules.rs` lacks today (§7.2). Precompiled per-target `dist/` (MO-9c's
    `x.mjs`) remains a fallback for non-Solid consumers via `?rx-lib` (CP-4d).
- **Consistency gate at publish.** `rxc pack-check` re-derives the signature from `src/*.rx` and
  fails if `dist/*.d.rx` differs. This is the analogue of TY-6's boundary check for hand-written
  declarations. It means a shipped summary cannot drift from the code it describes.

### 7.6 Caching across the project and `node_modules`

- **Key everything by content, not by mtime.** TY-1d already learned this the hard way: mtimes
  and folder walks missed restored files, swaps and concurrent saves. The database's inputs are
  `(path, content-hash)`. A derived artifact's key is its inputs' hashes plus the tool version.
- **Read-only dependency layer.** Parse and signature results for files under `node_modules` are
  immutable for a given `(package-id@version, file hash)`. Keep them in a **persistent on-disk
  cache** (`node_modules/.cache/rx/<rxc-version>/<hash>.sig`) shared by the LSP, rx-tsc and Vite.
  Never write next to package files, which MO-8l already avoids.
- **Workspace layer.** Workspace packages are sources: they live in the in-memory database (LSP)
  and in an optional `.rxbuildinfo` (batch), recording per module `{content hash, signature
  hash, diagnostics}` as `.tsbuildinfo` does. A batch run then skips modules whose content and
  dependency signatures are unchanged.
- **One cache, three hosts.** rx-tsc, the Vite plugin and the LSP currently each compute their
  own (TY-1d `--rx-inputs`, LSP `cache`, Vite per-entry). The query keys above unify them.

### 7.7 Invalidation when a dependency changes

- **Editor**: watch `node_modules/**/package.json` and lockfiles (LSP `didChangeWatchedFiles`).
  A lockfile or package.json change invalidates `resolve(*)` (a `FileFacts`-style prefix
  invalidation, as rsvelte's `FileFacts::invalidate`). Re-resolution then yields either the same
  `(package@version, file-hash)`, so cached signatures hit, or a new one, which invalidates only
  importers whose resolved **signature hash** changed.
- **Linked workspace packages** (symlinked, same version, changing content): resolution goes
  through the real path (`Document.file` vs `path` in rsvelte's kernel makes the same
  distinction), and the content hash catches changes "at the same version". MO-8l already handles
  this case for drafts.
- **Declarations**: a `.d.rx` appearing where a lookup previously found nothing (MO-8a/k) must
  invalidate. Record **negative lookups** as inputs, which TY-1d already does ("each path it
  looked for and did not find").

### 7.8 Monorepos and workspaces

- **Per-package project, cross-package summaries.** Treat each workspace package with a
  package.json `name` as a unit (SV-5a's identity). Inside a unit, check bodies. Across units,
  read the other unit's signature: in-memory if the editor has it open or the database has it
  computed, from its `dist/*.d.rx` otherwise. This is TypeScript's project-references model, and
  it gives the editor a hard bound on work per keystroke.
- **Options per unit.** `spa`, `whole` and hosts can differ per package. A library is checked
  under its own options, and the app consumes its summary. Today one `ModuleSet` applies one set
  of options to every loaded module.
- **Multiple installed copies.** Already designed for declarations (TY-6e, MO-8l: per installed
  copy). The same rule applies to `.rx` packages: the module key is the resolved real path, the
  identity is `package-id@version + path`, and two copies are two modules.
- **Whole program (E-5a) across units.** For an app, whole-program means app modules plus
  workspace `.rx` packages it compiles from source. Published packages are already-decided
  summaries (§7.4).

---

## 8. Recommended architecture

### 8.1 Shape

```
crates/
  rx_kernel     Span (u32), LineIndex (3 conventions incl. UTF-16), Diagnostic{code, rule, severity, span, notes, fix},
                FileId / ModuleId (interned, stable package-relative id), content hashing, Tokens<K> + check_lossless
  rx_syntax     parse (strict + recovering) → Arc<Program> + Tokens; signature parse (.d.rx); no file IO
  rx_db         the query database (below): inputs, queries, cutoff, overlays, persistence of dependency summaries
  rx_resolve    module and package resolution (MO-8a/k, MO-10c, bare .rx), as queries over FileFacts
  rx_check      check(module) / signature(module) / peeks(module) / whole(entry): today's check.rs, unchanged inside
  rx_model      CP-6 model (as now)
  rx_project    TSX projection + mappings (+ atoms); content-mapper and Volar transports at the edge
  rx_format     comment attachment + printer over AST + Tokens
  rx_lint       rule runner over model + advice (later)
  rx_lower      emit.rs/awaits.rs/js.rs/oxc.rs → solidjs_compiler::{compile_program, style}
hosts: rxc (CLI), rxc-wasm (LSP in process), node (Vite), content-mapper binary
```

This is the rsvelte layering (`language_independent` vs `languages/*`) on one language. It is
also the Solid rebuild's layering (kernel → syntax → semantic → plan → emit), with ReactiveScript's
checker in the "semantic" slot.

### 8.2 The database: build a small one on ReactiveScript's own seams; consider salsa only if it pays

- **Inputs**: `FileText(path) → (text, hash)` with overlays, `Options`, `FileFact(path)`
  (package.json, directory listings, negative lookups).
- **Granularity**: per module, not per expression. ReactiveScript's check is a function of
  `(parse(m), signatures(imports(m)), declarations(js_imports(m)), options)`, and nothing
  finer-grained is needed. The work per module is small (about a millisecond).
- **Cutoff**: `signature(m)` returns `(Arc<ModSig>, printed_hash)`. Dependents compare hashes.
  `peeks(m)` likewise feeds `whole()`.
- **Storage**: in memory, `HashMap<ModuleId, Slot{input_hash, dep_hashes, value}>` with a
  verify-then-reuse step (salsa's "red-green", by hand). That is about 500–800 lines. Persist only
  dependency signatures (§7.6).
- **Concurrency**: none needed at first. WASM is single-threaded, and the native CLI can run
  `check` per module level-parallel (modules at equal depth of `order`) later.
- **Salsa?** It would give all of this generically, plus cancellation and durability. But it
  makes every query input and output `Eq`/`Hash` and versioned, it is a heavy dependency for
  wasm32, and the checker's `*const Expr` maps and `String` names would need rework before facts
  could cross query boundaries. Start hand-rolled at module granularity. Revisit only if per-item
  incrementality (inside a module) proves necessary, which nothing suggests for files of this size.

### 8.3 What changes inside the checker

Almost nothing to start. `check_with_signature` is already the right query body. Two later
refinements:

- Drop pointer-identity keys from any **output** (they are fine internally per run).
- Give the CP-6 model ids that are stable across a re-parse of unchanged text: span-based ids,
  which `spans.rs` makes well-defined.

---

## 9. Roadmap (smallest valuable first)

Effort is rough calendar time for one engineer familiar with the crate, assisted. Each step ends
with ReactiveScript's existing gates green: `ref/crate.ts` parity, `--project`, `--lower`, and
LSP tests on wasm and native.

| # | Step | Value | Effort | Risk |
| --- | --- | --- | --- | --- |
| **1** | **Persistent `Workspace` in the crate** (`serve`): keep `parse`/`check`/`signature`/`projection` per module across requests, keyed by content hash; signature-hash cutoff; reverse-import invalidation; LSP sends **all open buffers** as overlays and re-requests diagnostics for dependents of a changed module. Project only the requested module. | Fixes stale cross-file diagnostics (§2.7); per-keystroke cost becomes one module plus affected dependents | 1–2 wk | Low: the queries are existing functions |
| 2 | **Signature format header** (`//@ rx-signature v1 <id> <hash>`) in `signature.rs` print and parse; `SIGNATURE_FORMAT` diagnostic; parity in `ref/signature.ts` | Makes shipped summaries safe to cache and evolve | 2–4 d | Low |
| 3 | **Token table + `check_lossless`** in `parse.rs` (comments, whitespace, literal spellings, type text) over all scenarios and examples | Prerequisite for the formatter, comment-directive lint and precise ranges | 1–2 wk | Medium: the parser must stay byte-identical to `ref/` on the AST |
| 4 | **Bare-specifier `.rx` resolution** (export condition or path `pkg/x.rx`) plus "prefer the package's `.d.rx` over its `.rx` body unless the package is a workspace member" | ReactiveScript-authored packages become possible | 1 wk + spec (09 MO-new) | Spec work; interaction with MO-1b keys (`module(key, …)` by package id) |
| 5 | **`rxc pack`**: emit `dist/*.d.rx` (step 2 format), `dist/*.d.ts` (TY-4c), and check that the signatures equal the ones re-derived from `src/` | Publishing story; the published-summary consistency gate | 1 wk | Low |
| 6 | **Persistent dependency cache** (`node_modules/.cache/rx/…`) shared by LSP, rx-tsc and Vite; `.rxbuildinfo` for batch | Fast cold starts in big apps and monorepos; one staleness model (replaces TY-1d's bespoke one over time) | 1–2 wk | Cache bugs: mitigate with content keys only and a version in the path |
| 7 | **Formatter v1** (`rxc fmt`, LSP `textDocument/formatting`): comment attachment, doc printer, type text via oxc; refuse on parse errors or unplaceable comments; idempotence test on all corpora | A formatter | 3–5 wk | Style decisions; markup whitespace |
| 8 | **TS 7 transport**: `rxc content-map` binary (rsvelte `typescript/content_mapper` as model), projection ranges as atoms; keep Volar for TS 5/6 | Survives TS 7 | 1–2 wk | Protocol is TS-dev-build pinned; verify against current TS 7 releases |
| 9 | **Linter on the database**: rule runner over the CP-6 model and advice; fixes as replacements; `// rx-ignore` via tokens | Rules without new analyses | 2 wk to the framework | Low |
| 10 | **Native LSP features beyond TS**: hover showing rows and signature summaries (from `signature()`), go-to across `.d.rx` | ReactiveScript-specific editor value | ongoing | Low |
| 11 | **Solid asks** (§6.3: span-free `declared_before`, oxc re-export, optional check-only entry), then migrate the pin to the rebuild | Column-precise maps; no oxc skew | 1 wk on ReactiveScript's side + upstream time | Needs Solid's agreement (fork-only rule for the compiler rebuild applies) |

Steps 1–2 are independent of everything else and could ship together. Steps 3 and 7 are the
formatter track. Steps 4–6 are the packages track. Step 8 is TS 7 insurance and should start
when TS 7's API stabilizes.

---

## 10. What NOT to copy from rsvelte

1. **Parity layers with JS tools.** These are artifacts like `ParsedAsSvelteEslintParser` and
   "as svelte2tsx writes it" divergences (svelte/check README's long divergence notes).
   ReactiveScript's reference is `ref/`, which it owns. Never build a second parse just to
   reproduce another tool's quirks.
2. **The oxc fork.** rsvelte pins `baseballyama/oxc` for `parse_expression_at`, `with_start` and
   `HostFormatters`. ReactiveScript does not parse its expressions with oxc and should not start,
   and it must stay on Solid's oxc version (§6.1).
3. **Per-run, per-document contexts as the whole story.** They suit batch runs, but an editor
   needs persistence and cross-module cutoff, which rsvelte does not have.
4. **`TypeId` / `dyn Any` slot registries.** At ReactiveScript's size (one language, about ten
   queries), plain typed struct fields or a typed query enum are clearer, and a missing query
   becomes a compile error instead of a panic.
5. **An LSP built from other tools' servers** (oxlint + oxfmt + router). ReactiveScript already
   has a coherent request API (`serve.rs`). Keep one server.
6. **Facets for multiple languages.** ReactiveScript has one language. The `TypeScriptView` idea
   only matters if `.d.rx` and `.rx` need one checker entry, and a plain enum covers that.

What to copy:

- the P1–P7 principles;
- the lossless token table and its test;
- one `Diagnostic` / `Finding` with fixes;
- `Unsupported` as refusal instead of approximation;
- structure tests over crate dependencies;
- `FileFacts` prefix invalidation for config and package files;
- the content-mapper transport for TS 7;
- `Sharing::Isolated` as a measurement switch (keep a "no cache" mode to prove the cache changes
  nothing: run `ref/crate.ts` with the cache on and off).

---

## 11. Risks

- **Cache correctness.** A wrong cutoff gives stale diagnostics silently. Mitigation: the
  cutoff is the printed signature, whose sufficiency MO-9b and S-module-3 already test. Run the
  whole CP-5 suite with `RX_NO_CACHE=1` and with the cache, and diff the results.
- **E-5a whole-program checks** defeat module cutoff by design. Mitigation: `whole()` is a reduce
  over cached `PeekFacts`. Measure on the largest example.
- **Signature format churn.** The spec changes often (many "proposed 2026-11-2x" rules). A
  versioned header plus "refuse newer major" keeps old packages from being misread.
- **Bare `.rx` packages** interact with MO-1b (once per app, `module(key, factory)` keyed by
  factory) and with SV-5a ids. This is spec work, not just code.
- **Parser rework for tokens** must not move `ref/crate.ts`'s AST diff. Add tokens as a side
  output only.
- **TS 7 transport** is pinned to a dev protocol (rsvelte pins `7.1.0-dev.20261102.1`). Treat it
  as experimental until TS 7 is stable.
- **oxc skew with Solid** (0.144 vs 0.160) blocks moving the Solid pin to the rebuild until both
  agree.

---

## 12. Verified vs inferred (index)

- **Verified in code**:
  - rsvelte kernel database, facets, `FileFacts`, tasks, pipeline, tokens, emitter, diagnostics;
    the Svelte artifacts list; the formatter's oxc embedding; the projection, content mapper,
    API, check facet and finish task; LSP composition; no salsa.
  - ReactiveScript: AST and spans; comment skipping; relative-only `.rx` resolution; check order
    and signature passing; `PeekFacts` and `resolve_peeks`; pointer-keyed checker tables; `serve`
    statelessness; the LSP cache key and single-file overlays; the wasm ABI; MO-3/8/9/10c text.
  - Solid rebuild: `compile_program`, `transform_module`, `compile_style`, facts keyed by `NodeId`,
    `declared_before` by span, the oxc version, the span-independence fuzz property.
- **Inferred**: the stale-dependent behavior in the editor (§2.7, from code, not run); no
  cross-edit reuse in rsvelte's LSP (from structure); effort estimates.
- **External knowledge**: TypeScript `.tsbuildinfo` signatures and project references; Volar's
  dependence on the JS language service under TS 7; the Solid library practice of shipping JSX
  under the `solid` condition; salsa's trade-offs.
