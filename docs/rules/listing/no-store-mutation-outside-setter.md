<!-- solid/no-store-mutation-outside-setter: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-store-mutation-outside-setter` | a depth-one write (assignment, update, `delete`) to the binding `Calls::tracked` says holds a proven store (`createStore`, `createOptimisticStore` tuple's first element, `createProjection`'s result; identity built with `CheckCx::solid_host`; its root a fresh object or array literal), in the own code of a timer's callback written in place (`Scheduled::Timer`, `Calls::runs`) that no site of the module calls (`Calls::sites`), not `async` nor a generator, in a module that writes no timer global and names no global object; only a project host's proven client build (`Host::ask_redirects`, `CheckCx::module_build`); or in the own code of a native element's `onX` listener whose tag executes proves runs (`Entry::Listener`), where no draft of the store can be open (ruling HI + OD: no site calls the listener, every setter call passes a callback that cannot dispatch, the store never nested, its setter never escaping, no projection in the module). Only where TypeScript accepts the write (`report_where_accepted`, TS2339/2540/2542/2551/2704/2790/7053); not in server-only code ([`docs/rules/no-store-mutation-outside-setter.md`](../../docs/rules/no-store-mutation-outside-setter.md)) | none |

## check-readme-facts

- `no-store-mutation-outside-setter`: the call graph (`Calls::tracked`, `primitive_calls`, `enclosing`, `sites`, `runs`, `when`, `bound`, `get`), executes (`Entry::Timer`, `Entry::Listener`), facts M2 (`never_delivered`, `may_reach_elements`) and F4, the host's resolver and build, the unresolved timer and global-object references, the coverage fact and `Ask::Rejected` (`report_where_accepted`), server code.

## compiler-readme

| `solid/no-store-mutation-outside-setter` | a write to a Solid store's read proxy one level deep (`state.key = value`, `state.key++`, `delete state.key`), on the binding of a proven `createStore`/`createOptimisticStore`/`createProjection` over a fresh literal, in the own code of a timer's callback written in place (the client build), which no site of the module calls, or of a native element's `onX` listener where no draft of the store can be open (every setter call's callback provably dispatches nothing): no setter can be open there, and Solid 2 ignores the write; only where TypeScript accepts the write; only in the project checker (CLI, language server): a compile cannot attest its bundler's build and resolution, and reports nothing; no fix |

## architecture

- `solid/no-store-mutation-outside-setter`: a depth-one write (assignment, update, `delete`) to
  the binding that holds a proven store's proxy (`Calls::tracked`: `createStore`,
  `createOptimisticStore`, `createProjection`) over a fresh object or array literal, in the
  own code of a timer's callback written in place that no site of the module calls
  (`Calls::runs`, `Calls::sites`), in a module that replaces no timer global, or of a native
  element's `onX` listener where no draft of the store can be open (ruling HI + OD); only a project
  host's proven client build (`Host::ask_redirects`, `CheckCx::module_build`). No setter or projection draft is open there, and
  Solid 2.0.4's store traps ignore the write. Only where TypeScript accepts the write
  (`report_where_accepted`). No fix. A walk of its own, in a module holding a proven store.

## lint-design-status

✅ shipped, narrowed to a depth-one write to a proven store binding over a fresh literal root, in the own code of a client-build timer callback written in place or of a native element's listener (a project host), where no setter can be open; only where TypeScript accepts the write; report only ([`docs/rules/no-store-mutation-outside-setter.md`](rules/no-store-mutation-outside-setter.md))

## lint-design-plan

deeper paths, aliases, helpers, effects (follow-up issue)

## lint-comparison

- [`no-store-mutation-outside-setter`](../rules/no-store-mutation-outside-setter.md): narrowed to depth-one writes in client timers and native listeners (a project host), where no setter can be open; report only
