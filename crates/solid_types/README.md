# solid_types

## Purpose

The type layer of `solid-check` and `solid-lsp` (ARCHITECTURE.md D12). Where the compiler's
facts and the module summaries cannot decide a case, a rule asks one narrow question at an
identifier's token (`solid_check::types`): is this one of Solid's accessors, is this `.map` an
array's. This crate answers a batch of them through TypeScript 7's API (the documented methods
of `tsrs --api`), served by the backend the binary links: tsrs in process
(`solid_types_tsrs`, in the types workspace `tools/types`). This crate never depends on tsrs.

It serves only the Solid rules. Generic type-aware TypeScript rules (typescript-eslint's
`no-floating-promises` and the rest) are `oxlint --type-aware`'s, whose backend is tsrs's own
`tsrs-lint` (tsrs ≥ 0.23): run it beside `solid-check`.

## Layer

Tools, above the project host: it implements `solid_project::TypeOracle` (the host stays
I/O-free and holds which files ask, the staleness and the disk cache). The binaries
(`solid_check_cli`, `solid_lsp`) depend on it; the compiler, the napi host and the Vite plugin
do not.

## Depends on / Used by

- **Depends on:** `solid_check` (the questions and answers), `solid_project` (the oracle trait,
  the batch), `solid_kernel`; with feature `tsrx` (on with `solid_check_cli`'s and
  `solid_lsp`'s), `solid_tsrx_mapper` (`.tsrx` positions mapped into the mapper's virtual TSX). Not on tsrs: tsrs pins exact versions of crates the compiler
  shares (`unicode-id-start = "=1.1.2"`), so it lives in the types workspace
  (`tools/types/solid_types_tsrs`, its own `Cargo.lock`, ARCHITECTURE.md D12), which links it
  into the binaries with `link`.
- **Used by:** `solid_check_cli` and `solid_lsp` (the oracle; their main-workspace binaries link
  no backend and answer from the facts), `solid_types_tsrs` (the backend).

## Key types and entry points

- `ApiClient`: one API request, a method name and its JSON parameters in, the JSON result out.
  The only boundary: `solid_types_tsrs::InProcess` calls `tsrs_api::Session::handle_request`,
  the handler `tsrs --api` serves, over tsrs's bundled libraries and the real file system. A
  sidecar (`tsrs --api` over stdio) would be another `ApiClient`.
- `Backend` (an identity, part of every cached answer's key, and a `connect` function),
  `link(backend)` (a binary's `main`, before anything asks), `linked()`.
- `TsrsOracle`: the oracle. `TsrsOracle::linked(cwd)` (`None` in a binary without a backend) creates
  its client on the first batch that asks something, keeps one snapshot updated per batch
  (`openFiles` for the asked files, `fileNotifications` for the changed ones, a `fileSystem`
  layer for an editor's unsaved texts, opened in the same update so the layer is read),
  compares the edited files' declaration emit before and after the update (the project's
  staleness cutoff), and answers each file's questions (`getTypesAtPositions` /
  `getSymbolsAtPositions` at UTF-16 offsets, then `getAliasSymbolOfType` /
  `getParentOfSymbol`). `stats`: whether the session started, its start time, questions,
  answers by outcome, skipped requests, time in the API. `SOLID_TYPES_DEBUG=1` prints each
  question and its answer.
- `environment(identity, paths, files)`: the hash of what answers depend on besides the source
  texts (the configurations, the lockfile, the `.d.ts` files, the set of source paths);
  `is_environment_file(name)`.
- (`TSRS_VERSION` is `solid_types_tsrs`'s.)

## The answers

- `Ask::Accessor`: yes when the type's alias is `Accessor`, `SourceAccessor`, `Resource` or
  `InitializedResource` declared in `solid-js` or `@solidjs/signals` (by the declaring file's
  path under `node_modules`, any package manager's layout); no for anything else (a structural
  `() => T`, another alias, no type); unknown for `any`.
- `Ask::ArrayMap`: yes when the symbol at the `map` token is declared in tsrs's bundled
  `lib.*.d.ts` and its parent is `Array` or `ReadonlyArray` (unions of arrays, `readonly`
  arrays, tuples, optional chains included); no for another `map` (a custom collection, a typed
  array); unknown when there is no symbol (`any`, an import of a package that is not installed).
- `Ask::NeverBlank` (a type grant's T3, adviser rulings 2026-12-07 §4): no when `number`,
  `string` or `bigint` is assignable to the type at the token (`isTypeAssignableTo` from the
  checker's intrinsic types: `{}`, `Object`, a structural interface, a numeric enum), when it is
  `any` or `unknown`, or when a member of it (a union's, `getTypesOfType`) is a literal `""`,
  `0`, `NaN` or `0n` (by the type's `value`), a primitive, an intersection or anything but a
  boolean, nullish, `never`, symbol, other literal or object type (not `void`: a `() => void`
  may return `0`); an instantiable member by its base constraint, once (none: no); yes
  otherwise. The intrinsic types are asked once per snapshot and project.
  `Ask::NeverBlankCalled`: the same of each call signature's return type (none: no).
  `Ask::NeverBlankMember`: the same of a property as declared, never as narrowed: the type at
  the span's start (a parameter's binding) and `getTypeOfPropertyOfType` with the identifier
  ending the span (none: no). Read in the file's default project only (another program that
  resolves the type differently is not consulted: a follow-up). `Ask::Unreported`: `Ask::Reported`
  negated, from the same diagnostics. Read only as fix gates.
- `Ask::PrimitiveItemsMember` (prefer-for's grant, #232 (b)): the property as declared, read as
  `Ask::NeverBlankMember` reads it; yes when it (or each member of its union) has exactly the
  `Object` flag, `isArrayType` says yes (`Array<T>`, `ReadonlyArray<T>`), and each member of its
  first type argument (`getTypeArguments`) has exactly one of the flags `string`, `number`,
  `bigint`, `boolean`, `null`, `undefined` or a string, number, bigint or boolean literal; no for
  anything else (`any`, `unknown`, a tuple, a nullish member, an intersection, an enum literal,
  `symbol`, a template literal, a type parameter, an object). Read only as a fix gate.
- `Ask::KeyNames` (R4b, F4's computed keys): yes when every member of the type at the token
  (a union's, `getTypesOfType`) is `undefined`, `null`, `number`, `bigint`, `boolean`, a
  number, bigint or boolean literal, an enum's number or string literal, or a string literal
  whose value `inert_key_name` accepts (F4 run on a template with the name reads it as
  nothing); no otherwise (`any`, `unknown`, `string`, a template literal, `symbol`, an
  intersection, a type parameter, `"constructor"`, `"__proto__"`, an `on…` name).
  `Ask::KeyNamesCalled`: each call signature's return type (none: no). `Ask::KeyNamesMember`:
  the member's declared type (its symbol's, `getTypeOfSymbol`: never the type an `===` narrows
  it to at the read; a callee's too). Gates; each folds in `Ask::Checked`, `Ask::Unreported` over
  the whole file and, for a member or call, `Ask::Declared` at the token (yes only where all
  are). The residual: a JavaScript or `as any` caller, a lying declaration file, a property
  written through a cast or a wider alias of its object (property covariance), a method's
  parameter narrower than the method type it implements (method bivariance), a cast in another
  function, a discriminant narrowed before a callback changes it.
- A file no program can type answers unknown throughout; one no project holds at all (a
  `.tsrx` file no `tsconfig` maps: tsrs refuses the whole snapshot for it) is left out of the
  snapshot, and the rest is opened. An error (a failed request, a session that cannot be
  created) fails the batch: the host falls back to the facts.
- `.tsrx` (feature `tsrx`): the program holds the content mapper's virtual TSX (the backend
  serves `solid_tsrx_mapper` in process for a `tsconfig` whose `contentMappers` names it), so
  each question's span is mapped into that text through the mapper's verbatim runs
  (`solid_tsrx_mapper::virtual_starts`, the same `transform_tsrx` the mapper answers with); a
  token no run copies whole (generated code) is unknown, not asked.

## Invariants

- Only the documented API methods; no internal checker API of tsrs.
- No session for a run that asks nothing.
- Unknown is never reported as no: an untyped value leaves the rule's fast-facts result.

## Tests

`src/lib.rs` (UTF-16 offsets, Solid's declaration paths); in the types workspace,
`solid_types_tsrs` (the pinned version held to `tools/types/Cargo.lock`) and its
`tests/tsrs.rs` (the real tsrs in process, on a scratch project
with a minimal `solid-js` type package): a custom primitive's accessor proven and fixed, a
`() => T` and a custom collection's `.map` disproven, a dependency's body edit skipped by the
declaration signature and its type change asking again, an unsaved text typed from its
overlay, a `.tsrx` component typed through the content mapper as its `.tsx` equivalent is (and
the fast facts kept where no `tsconfig` maps `.tsrx`). `solid_project/tests/types.rs` covers the store's side with a fake oracle, the CLI's
and the server's tests the hosts.
