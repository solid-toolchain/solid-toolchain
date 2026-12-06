<!-- solid/no-module-scope-reactive-primitive: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-module-scope-reactive-primitive` | a proven `createSignal(value)` (not a derived signal) in the module's own body, run there by the server build (M), in an SSR compile (the host's `module_build` and `server_render`), or, in a project host, where the build fact proves a server build renders the export holding the tag per request (`CheckCx::loads`, gated on `Ask::Rendered` at that export: from an SSR entry's `render` or default export calling `@solidjs/web`'s renderer, through the tags each run evaluates), whose setter's only use is a call by name with a parameter or member read (props), in a component the module renders by a tag that M proves runs in the server build directly in an export, the export's own code and the component's proven to run to the tag and the write (research F1's completion list; an earlier sibling component counts where the list proves it returns, the export's own props in the tag are the premise's, #276): every render the server runs shares it (`docs/rules/no-module-scope-reactive-primitive.md`) | none (a design change) |

## check-readme-facts

- `no-module-scope-reactive-primitive`: the host's build (`loads`, `server_render`; the project's per-request render fact through `Ask::Rendered`), the call graph (`Calls::primitive`, `Calls::uses`, `Calls::runs`, `Calls::sites`), the mode facts (`reach`, for a candidate only), the completion oracle and `executes`' chains (`completes_oracle`, for a candidate only), the constants (`value`), server code.

## compiler-readme

| `solid/no-module-scope-reactive-primitive` | in an SSR compile (or where a project's graph proves the server renders the component's exported holder per request), a `createSignal(value)` at a module's top level whose setter a component the module renders on the server writes with a non-constant value: every render the server runs shares it; no fix |

## architecture

- `solid/no-module-scope-reactive-primitive`: a proven `createSignal(value)` (`Calls::primitive`,
  `value_first`, its setter bound) created in the module's own body where the server build runs
  it (`CheckCx::reach`), in an SSR compile (`module_build` the server's, `server_render` true),
  or in a project host where the build fact proves a server build renders the export holding
  the tag per request (`CheckCx::loads`, the `Ask::Rendered` gate at that export; loading the
  module is not enough; a test runner's file is silent), whose setter's only use (`Calls::uses`)
  is a call with a parameter or member read (`CheckCx::value`'s source) in a component this
  module renders by a tag (`Calls::runs`: `Scheduled(Render)`) held directly by an export, at a
  point and from a tag M proves runs in the server build. No fix. One walk of the module, only when a write survives (`Check::run`).

## lint-design-status

✅ shipped, narrowed to an SSR compile or an export a project's graph proves the server renders per request (from a Vite app's SSR entry rendering with `@solidjs/web`, through rendered tags): a top-level `createSignal(value)` whose setter a component the module renders on the server writes once, from props, at a tag directly in an export

## lint-design-plan

—

## lint-comparison

- [`no-module-scope-reactive-primitive`](../rules/no-module-scope-reactive-primitive.md): an SSR compile's (or a Vite SSR entry's per-request render's) top-level signal a server-rendered component writes; call graph, mode facts, the host's build, the project's per-request render fact
