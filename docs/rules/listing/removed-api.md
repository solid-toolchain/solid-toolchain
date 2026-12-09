<!-- solid/removed-api: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/removed-api` | an import of a Solid 1.x name from `solid-js`/`@solidjs/web` that does not link (`Ask::MissingExport`), or from a 1.x subpath that loads nowhere (`Ask::MissingModule`, one report at the module), only where TypeScript does not check the file and no alias touches Solid; a removed 1.x attribute form the host's web output refuses (`solid_plan::effective::Verdict::RemovedAttribute` in `CheckCx::host_modes`, every one), only in a check-only host (`CheckCx::host_compiles`) and where TypeScript reports no TS2322 there; `<Ctx.Provider>` where `Ctx` is a module-level, unexported `createContext` result of `solid-js` that is only used as a JSX tag or `useContext` argument (no `Provider` in Solid 2: the element throws), not where TypeScript reports TS2339 there | `isEqual as equalFn`, where `isEqual` links (`Ask::Renamed`) |

## compiler-readme

| `solid/removed-api` | a Solid 1.x import that does not link or resolve under Solid 2.0.4 (`createResource`, `onMount`, `equalFn`, `solid-js/web`, ...), decided from the installed packages, so only with a project host (`solid-check`, the language server), only in JavaScript TypeScript neither checks nor can emit (TS2305/TS2307 otherwise); a removed 1.x attribute form (`classList`, `on:`, `oncapture:`, `attr:`, `bool:`, `use:`) where the configured web output refuses it (`render.generate`; in `check()` its own `generate`), in a check-only host (a compile reports its own `solid/removed-attribute` error), not where TypeScript reports TS2322 there; `<Ctx.Provider>` of a local `createContext` result nothing else can give a `Provider` (the element throws in Solid 2), not where TypeScript reports TS2339; fix: `isEqual as equalFn` only |

## architecture

- `solid/removed-api`: Solid 1.x APIs and forms that fail under Solid 2.0.4. An import of a 1.x
  name from `solid-js`/`@solidjs/web` that does not link (`Ask::MissingExport`, the runtime link
  fact), or from a 1.x subpath that loads nowhere (`Ask::MissingModule`, one report at the
  module), only where TypeScript does not check the file (TS2305/TS2307 otherwise) and no
  alias touches Solid; a name only where the module keeps a use of it that may run in the
  host's build (`CheckCx::import_use`: import retention, `solid_semantic::retained`, with the
  mode facts and `CheckCx::module_build`; a build that leaves Solid external drops an unused
  import, and then nothing fails); fixed only `equalFn` → `isEqual as equalFn` where `isEqual`
  links (`Ask::Renamed`). The link facts answer for every copy of the package the workspace
  holds (a bundler may resolve from another root), and the coverage fact follows what an
  editor attests of its inferred project (`solid_project::InferredProject`). And a removed 1.x attribute form where the host's web output refuses it:
  the compiler's own verdict (`solid_plan::effective::Verdict::RemovedAttribute`, every one) in
  the modes the host's render configuration names (`CheckCx::host_modes`), renamed, only in a
  check-only host (`CheckCx::host_compiles`: a compile reports its own error) and where
  TypeScript reports no TS2322 in the attribute (`Ask::Rejected`). Nothing without a project
  host for the imports, nothing for an unknown or universal output. And `<Ctx.Provider>` where
  `Ctx` is a module-level, unexported `const` holding `solid-js`'s `createContext` result and
  every value reference to it is a JSX tag name or `useContext`'s argument (Solid 2's context
  has no `Provider`: the element throws), not where TypeScript reports TS2339 there.

## lint-design-status

✅ shipped, narrowed (1.x imports proven not to link or resolve under every installed copy and `exports` condition set, only in JavaScript TypeScript neither checks nor can emit: TS2305/TS2307 otherwise; the removed 1.x JSX forms as the configured web compile's own verdict, in check-only hosts, where TypeScript reports no TS2322: the compile reports its own error; `<Ctx.Provider>` of a local context nothing else can give one) ([`docs/rules/removed-api.md`](rules/removed-api.md))

## lint-design-plan

—

## lint-comparison

- [`removed-api`](../rules/removed-api.md): 1.x imports that do not link the compile's removed-attribute verdict, renamed, and a local context's `.Provider`
