# solid_semantic

## Purpose

Facts about a module, computed once on the untouched tree: scoping, JSX classification, static
values, lazy/refresh/server-function sites, source names, DCE, built-in shadowing, `<Show>`
lowering; and, for the rules and the tools, imports, value origins, component shapes and
server-only code. Callers ask only for the facts they need (`Needs`).

## Layer

Analysis: above `solid_syntax`, below `solid_plan`.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax` (plus oxc_semantic).
- **Used by:** `solid_plan`, `solid_emit_dom`, `solid_emit_ssr`, `solid_passes`,
  `solid_compile`; `solid_diff` (dev, golden facts test).

## Key types and entry points

- `analyze(&Module, Needs, &AnalysisOptions) -> Facts`, `Needs`, `AnalysisOptions` (the key
  facts and plans depend on, shared with `solid_plan`), `Facts`: `src/lib.rs`. Its halves, for
  a caller that keeps the scopes between analyses of one tree (`solid_compile::Session`):
  `needs_scoping`, `build_scoping`, `analyze_scoped(&Module, Scoping, ..)`,
  `Facts::into_scoping`.
<!-- no-unassigned-vars:begin -->
- `script::is_script(&Program)` (`src/script.rs`): whether a file has no module syntax (no
  `import`, no `export`, no `import x = require`), so may be a classic script whose top-level
  bindings are global; `solid/no-unassigned-vars` leaves those alone.
<!-- no-unassigned-vars:end -->
- `current::check(&Module, &Scoping)` (`src/current.rs`): whether a scoping, and the ids in
  the tree, are what building the scoping of the tree now gives; what `solid_compile::Session`
  asserts in debug builds before a new generation of an unchanged tree reuses its scoping.
- `Stamps` (`src/stamps.rs`, ARCHITECTURE.md D3): the ids semantic analysis writes into the
  tree (node, scope, symbol, reference, label), recorded in visit order and written into a fresh
  parse of the same source, so a cached analysis lines up with it without analyzing again.
- Fact families: `bindings` (`BindingFacts`, `StaticValues`, `Visible`), `jsx` (`JsxFacts`,
  `Dynamic`, `Extents`), `lazy`, `refresh` (`RefreshFacts`), `server` (`ServerFacts`),
  `source_names`, `dce`, `names` (`TakenNames`), `shadowing` (`BuiltinShadowing`, and
  `shadowing_at`: the same rule asked in a scope where no tag is written yet), `show`
  (`ShowFacts`), `static_value`: one module each under `src/`.
- Facts for the lint rules and the project host, computed on demand from a tree and its scopes
  (no `Needs` flag: the JSX transform does not read them, so a compile never computes them):
  `imports` (`Imports::find`: the value imports by local symbol, `is_solid`, `from_solid`,
  `imports_solid`, `is_solid_module`) and `origins` (`Origins::find`: what each binding never
  written is known to hold from its declaration: one of Solid's primitives (`Primitive`), an
  array, a function or class of its own type, a value that is no function; `Origins::accessor`
  (`Accessor::{Yes, No, Unknown}`, anything imported from Solid being no accessor),
  `Origins::is_array` (an expression known to be an array: a literal, `Array.from`/`of`,
  `Object.keys`/`values`/`entries`, array methods of an array, a binding holding one, an
  array-typed assertion or `as const`), and `reads_arguments` (a function's own `arguments`,
  from the scopes)). `solid_check`'s rules and `solid_project`'s `no-accessor-as-prop` read
  them; what they cannot settle goes to the module summaries (D8) and the type layer (D12).
  Two more decide what the rules look at: `components` (`ComponentShapes::find`: the
  component-shaped functions, eslint-plugin-solid's rule: JSX of their own, not lowercase-named,
  render props, callbacks of a non-PascalCase call, IIFEs, methods or class fields; its
  `Finder` decides on the events of a caller's walk, `Finder::reads` naming the nodes it needs,
  so the rules' shared walk and the facts API's table walk find them without walking again;
  the facts API exposes them as `component_shapes`) and `server::ServerOnly` (`find`: the code
  that runs only on the server: functions and modules with the directive, by the
  server-function pass's own test `server::has_directive`, and to a fixed point the module's
  unexported functions referenced only from server code; `holds(span)`). The component shapes
  are not the refresh pass's registrations (`refresh`: top-level, capitalized, at most one
  parameter, JSX or not): neither set holds the other, and each stays its consumer's.
  And `calls` (`Calls::find`, FACTS.md G, P and U, one walk and one linear pass; every answer
  sound in the conservative direction, unknown where the text proves nothing): which calls name
  Solid 2's primitives (`SolidPrimitive`, by import from `solid-js`, `@solidjs/signals` or, for
  what it re-exports, `@solidjs/web`; plain aliases and namespace imports), `proven` only when
  the host attests the specifier (`Host::resolves`; `Host::UNKNOWN` attests nothing; the
  checker passes `Host::SOLID`: Solid 1.x is out of scope, so the packages are Solid 2.0.4's by
  premise, minus the specifiers the bundler's aliases redirect, `Host::aliased`), with the callbacks each
  receives and their `Role`, the run-time arity (unknown after a spread) and the tuple's getter
  and setter; every function's sites (calls of plain bindings through aliases in any source
  order, IIFEs, callbacks Solid runs, component tags), each `certain` or not (branches, loops,
  short-circuits, defaults, JSX, earlier jumps, `new`, uninitialized bindings), and whether it
  escapes (`Escape`); `eval` or `with` make the module opaque; `Calls::region`
  (`Reach::{Yes, No, Unknown}`: two breadth-first passes, `Yes` only along certain synchronous
  sites, pulled and later sites always `Unknown`, `async` bodies never `Yes`);
  `Calls::rendered` (`Rendered::{Written, No, Unused, Unknown}`: a render site written here under
  Solid's JSX, only ever called, unused, or escaping); and every binding's classified value uses
  (`Calls::uses`, `Calls::closed`; a member chain read where it ends, or passed on). `solid_check`
  exposes it as `CheckCx::calls`; an exported function rendered in another module is `Unknown`
  (no reverse query over importers).
  `events` (for `solid/event-handlers`): `binding` (the compiler's and the runtime's event rule,
  `jsx::is_event_name`, moved here from the plan and the SSR spread), `attribute_path` (a spread
  makes every attribute a runtime prop), `Value` (a function, a bound handler, a truthy
  constant, unknown: from the tree and `Origins`), `HANDLERS`/`declared_handler`/`handler_name`
  (Solid 2.0.4's declared handler names) and `react_spelling` (`onDoubleClick`, `on<Event>Capture`).
  <!-- no-invalid-server-capture: begin -->
  `server::invalid_captures` (module, scoping, server options): the server-function pass's
  capture check walking on past its first error (the pass's own `ServerFacts::error` is the
  first), with the pass's gate (the directive's text; never a module-level file):
  `solid/no-invalid-server-capture` reads it (`tests/server_captures.rs`).
  <!-- no-invalid-server-capture: end -->

## Invariants

- Read-only: `analyze` takes `&Module`; facts own their data and refer to the tree by `NodeId`
  and `SymbolId`, never by reference, so no fact can observe a tree a pass has changed.
- Facts read only `AnalysisOptions` (static marker, refresh, server, built-ins, lower show,
  conditional memoization, universal planning), never printing options (dev, hydratable,
  source maps, wrappers, delegation): those live in the emitters' option types, which this
  crate cannot name. What a mode changes about meaning is an explicit field, never read from
  the mode; the DOM and SSR compiles of one module share a key. `checks_js` (the host's
  `checkJs`) is read by no fact or plan, only by the checks' TypeScript scope.
- Static values follow one rule in every mode (`src/bindings.rs`): scoping picks the
  declaration, and it is seen wherever a read of it can succeed (imports and function
  declarations everywhere in scope; a never-reassigned `const` or `let` except before its
  declarator in the function that declares it, where every read is in the temporal dead zone;
  a `var` only where provably assigned: in its function, after every declaration of it, each
  run unconditionally).
- Decisions are keyed by node/symbol identity. Where Babel parity needs text positions (refresh
  signatures, comment placement) the crate reads them from the module, not from another pass's
  output.
- Only the requested `Needs` (and what they depend on) are computed.

## Tests

`tests/bindings.rs`, `tests/events.rs`, `tests/components.rs` (component shapes and what is not one, a walk
handing the finder only its nodes, server-only code), `tests/jsx.rs`, `tests/names.rs`,
`tests/calls.rs` (primitive identity, the #9, #10 and #18 reviews' reproducers: indirect
calls, escapes, factories, class methods, registries, `.call` and member calls, hoisting,
type-only references, component-shaped non-components; soundness probes; deep chains, many
functions and aliases, deep nesting), `tests/origins.rs` (primitives by
symbol and shadowing, arrays and what is not one, accessors known yes, no and unknown, the
import table, `arguments` reads) and a unit test in `src/static_value.rs`: `cargo test -p
solid_semantic`. Golden facts over the probes:
`crates/solid_diff/tests/facts.rs` against `crates/solid_diff/facts.golden`.
