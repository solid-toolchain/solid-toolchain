<!-- solid/no-write-in-pure-computation: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-write-in-pure-computation` | a signal's or store's setter called by its name directly in a pure owned scope, only as the call-graph facts prove it (`solid_semantic::calls`, `CheckCx::calls`): the scope is a function literal given in place to a proven `createMemo` (its compute), or to a proven `createEffect`/`createRenderEffect` whose effect half is a literal too (the compute half), or a component rendered only by tags naming its own binding and not escaping; the setter is the standard `const` tuple's of a proven `createStore`, or of a proven `createSignal` over a value provably not a function with no options or a plain literal leaving `ownedWrite` off; the write is in the scope's own body (`Reach::Yes`), not in a function it holds (helper, IIFE, `untrack`, `runWithOwner(null, …)`), not in JSX it holds, not in a component's parameter defaults; the scope is created only by the module's own code (no escaping function, which another module or a cleanup may run, reaches a site creating it or a function enclosing it, and no site creating it sits in the props or children of a component other than Solid's `Show`/`For`/`Switch`/`Match` (`Site::props`: getters it may read in its cleanup): Solid's guard stands down during disposal), and nothing in a module referencing `onCleanup`; not a write the client build never runs (`CheckCx::reach`: after a `return`, under a test folded false); nothing in a module mentioning `isServer` or `import.meta.env.SSR`. Solid 2.0.4's dev build throws there (`REACTIVE_WRITE_IN_OWNED_SCOPE`) | none (report only) |

## check-readme-decisions

| `no-write-in-pure-computation` | the pure scopes, the setters, whether the write runs there | `solid_semantic::purity` (PR #10's own engine: component shapes, helper fixed point, `await` order, array callbacks) | facts: `solid_semantic::calls` (proven primitives, `Role::Compute`, `Rendered::Written` with no escape and only render sites, the standard tuple's setter, `PrimitiveCall::value_first`, `Calls::region` = `Reach::Yes`, opacity, escapes and sites for the reach from escaping functions, `Site::props`), the mode facts (`CheckCx::reach`: client `Never`); kept in the rule: the options literal, JSX depth, parameter lists, `onCleanup` references, the `isServer` mention |

## check-readme-facts

- `no-write-in-pure-computation`: the call graph (`calls`), imports, scoping, server code.

## compiler-readme

| `solid/no-write-in-pure-computation` | a signal's or store's setter called directly in `createMemo`'s compute function, the compute half of `createEffect`/`createRenderEffect` (both halves written in place) or the setup of a component the module renders by its own name and nowhere else (Solid 2 throws, `REACTIVE_WRITE_IN_OWNED_SCOPE`); only what the call-graph facts prove: no helper, IIFE, `untrack`, JSX, alias, `ownedWrite`/derived/optimistic signal, exported or passed component, component parameter default; no scope that an escaping function (another module, a cleanup) may create, since Solid's guard stands down during disposal; nothing in a module referencing `onCleanup` or mentioning `isServer`; no fix |

## architecture

- `solid/no-write-in-pure-computation`: a signal's or store's setter called by its name directly
  in a pure owned scope, where Solid 2.0.4's dev build throws (`REACTIVE_WRITE_IN_OWNED_SCOPE`),
  decided only from the call-graph facts' confident core (`solid_semantic::calls`): the scope a
  proven `createMemo` compute, a proven `createEffect`/`createRenderEffect` compute half with a
  literal effect half, or a component rendered only by tags naming its own binding and not
  escaping; the setter the standard tuple's of a proven `createStore` or of a proven
  `createSignal` over a non-function value with no options or a plain literal leaving
  `ownedWrite` off; the write in the scope's own body (`Reach::Yes`), not in JSX it holds nor
  in a component's parameter defaults. The scope created only by the module's own code: no
  function that escapes (another module, a cleanup) reaches a site creating it or a function
  enclosing it (Solid's guard stands down during disposal), and no such site sits in the
  props or children of a component other than Solid's `Show`/`For`/`Switch`/`Match`
  (`Site::props`: getters the component may read in its cleanup); nothing in a module
  referencing `onCleanup`. Nothing in a module mentioning `isServer` or `import.meta.env.SSR`. Report only.
  A light walk (a necessary condition, linear: JSX depth per function) gates building the call
  graph.

## lint-design-status

✅ shipped, narrowed (facts: `solid_semantic::calls`' confident core: a proven `createMemo` compute, `createEffect`/`createRenderEffect` compute half with a literal effect half, or a component rendered only by its own tag and not escaping; the standard setter of a proven `createSignal` (value, no `ownedWrite`) or `createStore`; the write directly in the scope (`Reach::Yes`), not in JSX or a component's parameter defaults; the scope created only by the module's own code, out of reach of every escaping function and outside any foreign component's props (`Site::props`), and nothing where `onCleanup` is referenced (Solid's guard stands down during disposal); nothing where `isServer` is mentioned; report only)

## lint-design-plan

writes through helpers, `untrack`, IIFEs, exported components and derived computations only with facts that prove them (`Reach::Yes` through calls, cross-module render sites) ([`docs/rules/no-write-in-pure-computation.md`](rules/no-write-in-pure-computation.md))

## lint-comparison

- [`no-write-in-pure-computation`](../rules/no-write-in-pure-computation.md): rebuilt on the call-graph facts, report only
