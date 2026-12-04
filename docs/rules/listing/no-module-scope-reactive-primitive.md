<!-- solid/no-module-scope-reactive-primitive: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-module-scope-reactive-primitive` | a proven `createSignal(value)` (not a derived signal) in the module's own body, run there by the server build (M), in an SSR compile only (the host's `module_build` and `server_render`; a project host does not know which modules its server build loads: silent), whose setter's only use is a call by name with a parameter or member read (props; not a prop constant at every render site, by per-prop constancy (`CheckCx::prop_constancy`: a component rendered only by this module's tags, each passing a constant, text children or nothing at the key, no spread)), in a component the module renders by a tag that M proves runs in the server build directly in an export: on the server every request shares it (`docs/rules/no-module-scope-reactive-primitive.md`) | none (a design change) |

## check-readme-facts

- `no-module-scope-reactive-primitive`: the host's build (`module_build`, `server_render`), the call graph (`Calls::primitive`, `Calls::uses`, `Calls::runs`, `Calls::sites`), the mode facts (`reach`, for a candidate only), the constants (`value`), server code.

## compiler-readme

| `solid/no-module-scope-reactive-primitive` | in an SSR compile, a `createSignal(value)` at a module's top level whose setter a component the module renders on the server writes with a non-constant value: every request shares it; no fix |

## architecture

- `solid/no-module-scope-reactive-primitive`: a proven `createSignal(value)` (`Calls::primitive`,
  `value_first`, its setter bound) created in the module's own body where the server build runs
  it (`CheckCx::reach`), in an SSR compile (`module_build` the server's, `server_render` true;
  a project host and a test runner's file are silent), whose setter's only use (`Calls::uses`)
  is a call with a parameter or member read (`CheckCx::value`'s source; not the writer's
  `props.key` at a key `CheckCx::prop_constant` proves constant: every request writes the same
  value) in a component this
  module renders by a tag (`Calls::runs`: `Scheduled(Render)`) held directly by an export, at a
  point and from a tag M proves runs in the server build. No fix. One walk of the module, only when a write survives (`Check::run`).

## lint-design-status

✅ shipped, narrowed to an SSR compile: a top-level `createSignal(value)` whose setter a component the module renders on the server writes once, from props, at a tag directly in an export

## lint-design-plan

—

## lint-comparison

- [`no-module-scope-reactive-primitive`](../rules/no-module-scope-reactive-primitive.md): an SSR compile's top-level signal a server-rendered component writes; call graph, mode facts, the host's build
